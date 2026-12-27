use obdium::{
    scalar::{Scalar, Unit},
    BankNumber,
};
use obdium::{Command, SensorNumber, Service, OBD, PAUSE_OBD_COUNT};
use serde::Serialize;
use std::sync::atomic::Ordering;
use std::{
    ops::{Deref, DerefMut},
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};
use tauri::{Emitter, WebviewWindow};

use crate::blocking::spawn_polling_thread;
use crate::bridge::{
    lock_if_current, publish_if_current, CustomPid, ACTIVE_OBD, CUSTOM_PIDS_TRACKED,
};
use crate::live_poll_metrics::{LivePidMetricStore, LivePidMetricsSnapshot};
use crate::poll_schedule::{
    run_poll_schedule, PollJob, PollPriority, PollSchedule, PollScheduleSnapshot, StepOutcome,
};

struct LiveSession {
    owner: Arc<Mutex<OBD>>,
    window: Arc<WebviewWindow>,
    session_id: String,
    pid_metrics: Arc<Mutex<LivePidMetricStore>>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct PollScheduleMetricsEvent {
    session_id: String,
    metrics: PollScheduleSnapshot,
    pid_metrics: LivePidMetricsSnapshot,
}

impl LiveSession {
    fn lock(&self) -> Option<LivePollObdGuard<'_>> {
        let mut inner = lock_if_current(&ACTIVE_OBD, &self.owner, OBD::is_connected)?;
        // The OBD mutex scopes collection to this live-poll group; queued interactive reads run
        // only after the guard takes and clears the batch.
        inner.begin_live_poll_metrics();
        Some(LivePollObdGuard {
            inner,
            pid_metrics: Arc::clone(&self.pid_metrics),
        })
    }

    fn publish<const N: usize>(&self, cards: [(&str, Scalar); N]) -> bool {
        publish_cards(
            &ACTIVE_OBD,
            &self.owner,
            OBD::is_connected,
            &self.session_id,
            cards,
            |card| {
                let _ = self.window.emit("update-card", card);
            },
        )
    }
}

struct LivePollObdGuard<'a> {
    inner: MutexGuard<'a, OBD>,
    pid_metrics: Arc<Mutex<LivePidMetricStore>>,
}

impl Deref for LivePollObdGuard<'_> {
    type Target = OBD;

    fn deref(&self) -> &Self::Target {
        &self.inner
    }
}

impl DerefMut for LivePollObdGuard<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.inner
    }
}

impl Drop for LivePollObdGuard<'_> {
    fn drop(&mut self) {
        let Some(batch) = self.inner.take_live_poll_metrics() else {
            return;
        };
        if let Ok(mut metrics) = self.pid_metrics.lock() {
            metrics.record(batch);
        }
    }
}

// One ownership check per bounded group, after its last read. A retired
// session cannot send any of the group or advance to another polling step.
fn publish_cards<T, const N: usize>(
    slot: &Mutex<Option<Arc<Mutex<T>>>>,
    owner: &Arc<Mutex<T>>,
    connected: impl FnOnce(&T) -> bool,
    session_id: &str,
    cards: [(&str, Scalar); N],
    mut emit: impl FnMut(Card<'_>),
) -> bool {
    publish_if_current(slot, owner, connected, |_| {
        for (name, value) in cards {
            emit(Card::from_scalar(session_id, name, value));
        }
    })
}

macro_rules! update {
    ($session:expr, $($name:expr => $val:expr),* $(,)?) => {
        if !$session.publish([$(($name, $val)),*]) {
            return StepOutcome::Stop;
        }
    };
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Card<'a> {
    session_id: &'a str,
    name: &'a str,
    unit: String,
    value: f32,
}

impl<'a> Card<'a> {
    fn from_scalar(session_id: &'a str, name: &'a str, scalar: Scalar) -> Self {
        // Preserve the measured precision for charts and other consumers.
        // Display formatting belongs at the presentation boundary.
        let scalar = if scalar.value.is_finite() && scalar.unit != Unit::NoData {
            scalar
        } else {
            Scalar::no_data()
        };
        Self {
            session_id,
            name,
            unit: scalar.unit.as_str().to_string().to_uppercase(),
            value: scalar.value,
        }
    }
}

/// Start live polling for a session: one thread and one schedule for every
/// polling group, so at most one live request is in flight per session.
/// The schedule ends when a group finds the session retired or disconnected.
pub(crate) fn start_live_polling(
    window: &Arc<WebviewWindow>,
    obd: &Arc<Mutex<OBD>>,
    session_id: u64,
) {
    let session = LiveSession {
        window: Arc::clone(window),
        owner: Arc::clone(obd),
        session_id: session_id.to_string(),
        pid_metrics: Arc::new(Mutex::new(LivePidMetricStore::default())),
    };
    let jobs = vec![
        critical_frequency_calls(),
        high_frequency_calls(),
        frequent_calls(),
        less_frequent_calls(),
        oxygen_sensors(),
        once_calls(),
        custom_pid_calls(),
    ];
    spawn_polling_thread("obd-live-poll", move || {
        let schedule = PollSchedule::new(jobs, std::time::Instant::now());
        let metrics_window = Arc::clone(&session.window);
        let metrics_session_id = session.session_id.clone();
        let metrics_pid = Arc::clone(&session.pid_metrics);
        run_poll_schedule(
            session,
            schedule,
            || PAUSE_OBD_COUNT.load(Ordering::Relaxed) > 0,
            move |metrics| {
                // This bounded event carries validated command IDs and timings, never payloads.
                let pid_metrics = metrics_pid
                    .lock()
                    .map(|metrics| metrics.snapshot())
                    .unwrap_or_default();
                let event = PollScheduleMetricsEvent {
                    session_id: metrics_session_id.clone(),
                    metrics,
                    pid_metrics,
                };
                let _ = metrics_window.emit("poll-schedule-metrics", event);
            },
        );
    });
}

fn critical_frequency_calls() -> PollJob<LiveSession> {
    PollJob::every(Duration::from_millis(500), move |session: &LiveSession| {
        let Some(mut obd) = session.lock() else {
            return StepOutcome::Stop;
        };

        let rpm = obd.rpm();
        let turbocharger_rpm = obd.turbocharger_rpm();
        let vehicle_speed = obd.vehicle_speed();

        drop(obd);

        update!(
            session,
            "Vehicle Speed" => vehicle_speed,
            "Engine Speed" => rpm,
            "Turbocharger RPM" => turbocharger_rpm,
        );
        StepOutcome::Continue
    })
    .with_priority("critical-frequency", PollPriority::Critical)
}

fn high_frequency_calls() -> PollJob<LiveSession> {
    let mut cycle = 0;
    PollJob::every(Duration::from_secs(1), move |session: &LiveSession| {
        cycle = (cycle + 1) % 5;

        match cycle {
            0 => {
                // Cycle 1
                let (
                    maf_air_flow_rate,
                    engine_fuel_rate,
                    engine_oil_pressure,
                    drivers_demand_engine_torque,
                    actual_engine_torque,
                ) = {
                    let Some(mut obd) = session.lock() else {
                        return StepOutcome::Stop;
                    };

                    (
                        obd.maf_air_flow_rate(),
                        obd.engine_fuel_rate(),
                        obd.engine_oil_pressure(),
                        obd.drivers_demand_engine_torque(),
                        obd.actual_engine_torque(),
                    )
                };

                update!(
                    session,
                    "MAF Airflow Rate" => maf_air_flow_rate,
                    "Engine Fuel Rate" => engine_fuel_rate,
                    "Engine Oil Pressure" => engine_oil_pressure,
                    "Drivers Demand Engine Torque" => drivers_demand_engine_torque,
                    "Actual Engine Torque" => actual_engine_torque,
                );
            }
            1 => {
                // Cycle 2
                let (
                    engine_load,
                    ref_engine_torque,
                    fuel_pressure,
                    fuel_rail_pressure,
                    fuel_rail_gauge_pressure,
                ) = {
                    let Some(mut obd) = session.lock() else {
                        return StepOutcome::Stop;
                    };
                    (
                        obd.engine_load(),
                        obd.reference_engine_torque(),
                        obd.fuel_pressure(),
                        obd.fuel_rail_pressure(),
                        obd.fuel_rail_guage_pressure(),
                    )
                };

                update!(
                    session,
                    "Engine Load" => engine_load,
                    "Reference Engine Torque" => ref_engine_torque,
                    "Fuel Pressure" => fuel_pressure,
                    "Fuel Rail Pressure" => fuel_rail_pressure,
                    "Fuel Rail Gauge Pressure" => fuel_rail_gauge_pressure,
                );
            }
            2 => {
                // Cycle 3
                let (
                    cylinder_fuel_rate,
                    max_air_flow_rate_maf,
                    timing_advance,
                    boost_guage_pressure,
                ) = {
                    let Some(mut obd) = session.lock() else {
                        return StepOutcome::Stop;
                    };
                    (
                        obd.cylinder_fuel_rate(),
                        obd.max_air_flow_rate_from_maf(),
                        obd.timing_advance(),
                        obd.boost_guage_pressure(),
                    )
                };

                update!(
                    session,
                    "Cylinder Fuel Rate" => cylinder_fuel_rate,
                    "MAF Maximum Airflow Rate" => max_air_flow_rate_maf,
                    "Timing Advance" => timing_advance,
                    "Boost Gauge Pressure" => boost_guage_pressure,
                );
            }
            3 => {
                // Cycle 4
                let (throttle_pos, rel_throttle_pos, abs_throttle_b, abs_throttle_c, accel_pedal_d) = {
                    let Some(mut obd) = session.lock() else {
                        return StepOutcome::Stop;
                    };
                    (
                        obd.throttle_position(),
                        obd.relative_throttle_pos(),
                        obd.abs_throttle_position_b(),
                        obd.abs_throttle_position_c(),
                        obd.acc_pedal_position_d(),
                    )
                };

                update!(
                    session,
                    "Throttle Pos." => throttle_pos,
                    "Relative Throttle Pos." => rel_throttle_pos,
                    "Abs. Throttle Pos. (D)" => abs_throttle_b,
                    "Abs. Throttle Pos. (C)" => abs_throttle_c,
                    "Accelerator Pedal Pos. (D)" => accel_pedal_d,
                );
            }
            4 => {
                // Cycle 5
                let (acc_pedal_pos_e, acc_pedal_pos_f, engine_torque_data) = {
                    let Some(mut obd) = session.lock() else {
                        return StepOutcome::Stop;
                    };
                    (
                        obd.acc_pedal_position_e(),
                        obd.acc_pedal_position_f(),
                        obd.engine_percent_torque_data(),
                    )
                };

                update!(
                    session,
                    "Idle Engine Torque" => engine_torque_data.0,
                    "Engine Point 1 Torque" => engine_torque_data.1,
                    "Engine Point 2 Torque" => engine_torque_data.2,
                    "Engine Point 3 Torque" => engine_torque_data.3,
                    "Engine Point 4 Torque" => engine_torque_data.4,
                    "Accelerator Pedal Pos. (E)" => acc_pedal_pos_e,
                    "Accelerator Pedal Pos. (F)" => acc_pedal_pos_f,
                );
            }
            _ => unreachable!(),
        }
        StepOutcome::Continue
    })
    .with_priority("high-frequency-cycle", PollPriority::High)
}

fn frequent_calls() -> PollJob<LiveSession> {
    let mut cycles = 0;
    PollJob::every(Duration::from_secs(4), move |session: &LiveSession| {
        cycles = (cycles + 1) % 2;
        match cycles {
            0 => {
                let (stft_bank_1, intake_air_temp, intake_manifold_abs_pressure) = {
                    let Some(mut obd) = session.lock() else {
                        return StepOutcome::Stop;
                    };
                    (
                        obd.short_term_fuel_trim(&BankNumber::Bank1),
                        obd.intake_air_temp(),
                        obd.intake_manifold_abs_pressure(),
                    )
                };

                update!(session,
                    "Short Term Fuel Trim (Bank 1)" => stft_bank_1,
                    "Intake Air Temp." => intake_air_temp,
                    "Intake Manifold Abs. Pressure" => intake_manifold_abs_pressure
                );
            }
            1 => {
                let stft_bank_2 = {
                    let Some(mut obd) = session.lock() else {
                        return StepOutcome::Stop;
                    };
                    obd.short_term_fuel_trim(&BankNumber::Bank2)
                };

                update!(
                    session,
                    "Short Term Fuel Trim (Bank 2)" => stft_bank_2,
                );
            }
            _ => unreachable!(),
        }
        StepOutcome::Continue
    })
    .with_priority("frequent-cycle", PollPriority::Normal)
}

fn less_frequent_calls() -> PollJob<LiveSession> {
    let mut cycles = 0;
    PollJob::every(Duration::from_secs(3), move |session: &LiveSession| {
        cycles = (cycles + 1) % 4;

        match cycles {
            0 => {
                let (
                    ltft_bank_1,
                    ltft_bank_2,
                    coolant_temp,
                    coolant_temp_sensors,
                    engine_oil_temp,
                    engine_oil_temp_ext,
                    engine_oil_temp_sensors,
                ) = {
                    let Some(mut obd) = session.lock() else {
                        return StepOutcome::Stop;
                    };
                    (
                        obd.long_term_fuel_trim(&BankNumber::Bank1),
                        obd.long_term_fuel_trim(&BankNumber::Bank2),
                        obd.coolant_temp(),
                        obd.coolant_temp_sensors(),
                        obd.engine_oil_temp(Service::Mode01),
                        obd.engine_oil_temp(Service::Mode22),
                        obd.engine_oil_temp_sensors(),
                    )
                };

                update!(
                    session,
                    "Long Term Fuel Trim (Bank 1)" => ltft_bank_1,
                    "Long Term Fuel Trim (Bank 2)" => ltft_bank_2,
                    "Coolant Temp." => coolant_temp,
                    "Engine Oil Temp. (Mode 22)" => engine_oil_temp_ext,
                    "Engine Oil Temp. (Mode 01)" => engine_oil_temp,
                    "Coolant Temp. (Sensors: A)" => coolant_temp_sensors.0,
                    "Coolant Temp. (Sensors: B)" => coolant_temp_sensors.1,
                    "Engine Oil Temp. (Sensors: A)" => engine_oil_temp_sensors.0,
                    "Engine Oil Temp. (Sensors: B)" => engine_oil_temp_sensors.1,
                );
            }
            1 => {
                let (
                    commanded_egr,
                    egr_error,
                    catalyst_temp_b1_s1,
                    catalyst_temp_b1_s2,
                    catalyst_temp_b2_s1,
                    catalyst_temp_b2_s2,
                ) = {
                    let Some(mut obd) = session.lock() else {
                        return StepOutcome::Stop;
                    };
                    (
                        obd.commanded_egr(),
                        obd.egr_error(),
                        obd.catalyst_temp(BankNumber::Bank1, SensorNumber::Sensor1),
                        obd.catalyst_temp(BankNumber::Bank1, SensorNumber::Sensor2),
                        obd.catalyst_temp(BankNumber::Bank2, SensorNumber::Sensor1),
                        obd.catalyst_temp(BankNumber::Bank2, SensorNumber::Sensor2),
                    )
                };

                update!(
                    session,
                    "Catalyst Temp. (Bank 1: Sensor 1)" => catalyst_temp_b1_s1,
                    "Catalyst Temp. (Bank 1: Sensor 2)" => catalyst_temp_b1_s2,
                    "Catalyst Temp. (Bank 2: Sensor 1)" => catalyst_temp_b2_s1,
                    "Catalyst Temp. (Bank 2: Sensor 2)" => catalyst_temp_b2_s2,
                    "Commanded EGR" => commanded_egr,
                    "EGR Error" => egr_error,
                );
            }
            2 => {
                let (barometric_pressure, ambient_air_temp, max_values_for, fuel_injection_timing) = {
                    let Some(mut obd) = session.lock() else {
                        return StepOutcome::Stop;
                    };
                    (
                        obd.abs_barometric_pressure(),
                        obd.ambient_air_temp(),
                        obd.max_values_for(),
                        obd.fuel_injection_timing(),
                    )
                };

                update!(
                    session,
                    "Absolute Barometric Pressure" => barometric_pressure,
                    "Ambient Air Temp." => ambient_air_temp,
                    "Fuel Injection Timing" => fuel_injection_timing,
                    "Maximum AFR Value" => max_values_for.0,
                    "Maximum O2 Sensor Voltage" => max_values_for.1,
                    "Maximum O2 Sensor Current" => max_values_for.2,
                    "Maximum Intake Abs. Pressure" => max_values_for.3,
                );
            }
            3 => {
                let (
                    commanded_evap_purge,
                    evap_sys_vapor_pressure,
                    control_mod_voltage,
                    engine_runtime,
                ) = {
                    let Some(mut obd) = session.lock() else {
                        return StepOutcome::Stop;
                    };
                    (
                        obd.commanded_evap_purge(),
                        obd.evap_system_vapor_pressure(),
                        obd.control_module_voltage(),
                        obd.engine_runtime(),
                    )
                };

                update!(
                    session,
                    "Commanded EVAP Purge" => commanded_evap_purge,
                    "EVAP System Vapor Pressure" =>evap_sys_vapor_pressure,
                    "Control Module Voltage" => control_mod_voltage,
                    "Engine Runtime (Session)" => engine_runtime,
                );
            }
            _ => unreachable!(),
        }
        StepOutcome::Continue
    })
    .with_priority("less-frequent-cycle", PollPriority::Background)
}

fn oxygen_sensors() -> PollJob<LiveSession> {
    let mut cycles = 0;
    PollJob::every(Duration::from_secs(6), move |session: &LiveSession| {
        cycles = (cycles + 1) % 4;

        match cycles {
            0 => {
                let (o2_sensor_1, o2_sensor_2, o2_sensor_3, o2_sensor_4) = {
                    let Some(mut obd) = session.lock() else {
                        return StepOutcome::Stop;
                    };
                    (
                        obd.read_oxygen_sensor(&SensorNumber::Sensor1),
                        obd.read_oxygen_sensor(&SensorNumber::Sensor2),
                        obd.read_oxygen_sensor(&SensorNumber::Sensor3),
                        obd.read_oxygen_sensor(&SensorNumber::Sensor4),
                    )
                };

                update!(
                    session,
                    "O2 Sensor (1) Voltage (1)" => o2_sensor_1.0,
                    "O2 Sensor (1) STFT" => o2_sensor_1.1,
                    "O2 Sensor (2) Voltage (1)" => o2_sensor_2.0,
                    "O2 Sensor (2) STFT" => o2_sensor_2.1,
                    "O2 Sensor (3) Voltage (1)" => o2_sensor_3.0,
                    "O2 Sensor (3) STFT" => o2_sensor_3.1,
                    "O2 Sensor (4) Voltage (1)" => o2_sensor_4.0,
                    "O2 Sensor (4) STFT" => o2_sensor_4.1,
                );
            }
            1 => {
                let (
                    o2_sensor_af_ratio_1,
                    o2_sensor_af_ratio_2,
                    o2_sensor_af_ratio_3,
                    o2_sensor_af_ratio_4,
                ) = {
                    let Some(mut obd) = session.lock() else {
                        return StepOutcome::Stop;
                    };
                    (
                        obd.read_oxygen_sensor_abcd(&SensorNumber::Sensor1),
                        obd.read_oxygen_sensor_abcd(&SensorNumber::Sensor2),
                        obd.read_oxygen_sensor_abcd(&SensorNumber::Sensor3),
                        obd.read_oxygen_sensor_abcd(&SensorNumber::Sensor4),
                    )
                };

                update!(
                    session,
                    "O2 Sensor (1) AFR" => o2_sensor_af_ratio_1.0,
                    "O2 Sensor (1) Voltage (2)" => o2_sensor_af_ratio_1.1,
                    "O2 Sensor (2) AFR" => o2_sensor_af_ratio_2.0,
                    "O2 Sensor (2) Voltage (2)" => o2_sensor_af_ratio_2.1,
                    "O2 Sensor (3) AFR" => o2_sensor_af_ratio_3.0,
                    "O2 Sensor (3) Voltage (2)" => o2_sensor_af_ratio_3.1,
                    "O2 Sensor (4) AFR" => o2_sensor_af_ratio_4.0,
                    "O2 Sensor (4) Voltage (2)" => o2_sensor_af_ratio_4.1,
                );
            }
            2 => {
                let (o2_sensor_5, o2_sensor_6, o2_sensor_7, o2_sensor_8) = {
                    let Some(mut obd) = session.lock() else {
                        return StepOutcome::Stop;
                    };
                    (
                        obd.read_oxygen_sensor(&SensorNumber::Sensor5),
                        obd.read_oxygen_sensor(&SensorNumber::Sensor6),
                        obd.read_oxygen_sensor(&SensorNumber::Sensor7),
                        obd.read_oxygen_sensor(&SensorNumber::Sensor8),
                    )
                };

                update!(
                    session,
                    "O2 Sensor (5) Voltage (1)" => o2_sensor_5.0,
                    "O2 Sensor (5) STFT" => o2_sensor_5.1,
                    "O2 Sensor (6) Voltage (1)" => o2_sensor_6.0,
                    "O2 Sensor (6) STFT" => o2_sensor_6.1,
                    "O2 Sensor (7) Voltage (1)" => o2_sensor_7.0,
                    "O2 Sensor (7) STFT" => o2_sensor_7.1,
                    "O2 Sensor (8) Voltage (1)" => o2_sensor_8.0,
                    "O2 Sensor (8) STFT" => o2_sensor_8.1,
                );
            }
            3 => {
                let (
                    o2_sensor_af_ratio_5,
                    o2_sensor_af_ratio_6,
                    o2_sensor_af_ratio_7,
                    o2_sensor_af_ratio_8,
                ) = {
                    let Some(mut obd) = session.lock() else {
                        return StepOutcome::Stop;
                    };
                    (
                        obd.read_oxygen_sensor_abcd(&SensorNumber::Sensor5),
                        obd.read_oxygen_sensor_abcd(&SensorNumber::Sensor6),
                        obd.read_oxygen_sensor_abcd(&SensorNumber::Sensor7),
                        obd.read_oxygen_sensor_abcd(&SensorNumber::Sensor8),
                    )
                };

                update!(
                    session,
                        "O2 Sensor (5) AFR" => o2_sensor_af_ratio_5.0,
                        "O2 Sensor (5) Voltage (2)" => o2_sensor_af_ratio_5.1,
                        "O2 Sensor (6) AFR" => o2_sensor_af_ratio_6.0,
                        "O2 Sensor (6) Voltage (2)" => o2_sensor_af_ratio_6.1,
                        "O2 Sensor (7) AFR" => o2_sensor_af_ratio_7.0,
                        "O2 Sensor (7) Voltage (2)" => o2_sensor_af_ratio_7.1,
                        "O2 Sensor (8) AFR" => o2_sensor_af_ratio_8.0,
                        "O2 Sensor (8) Voltage (2)" => o2_sensor_af_ratio_8.1,
                );
            }
            _ => unreachable!(),
        }
        StepOutcome::Continue
    })
    .with_priority("oxygen-sensor-cycle", PollPriority::Background)
}

fn custom_pid_calls() -> PollJob<LiveSession> {
    PollJob::every(Duration::from_secs(1), move |session: &LiveSession| {
        // Copy the tracked list so add/remove requests never wait behind
        // adapter I/O. A poisoned list only skips custom PIDs this round;
        // it must not end the session's other polling groups.
        let pids: Vec<CustomPid> = match CUSTOM_PIDS_TRACKED.lock() {
            Ok(pids) => pids.values().cloned().collect(),
            Err(_) => return StepOutcome::Continue,
        };
        for pid in &pids {
            let result = {
                let Some(mut obd) = session.lock() else {
                    return StepOutcome::Stop;
                };
                let response = obd.query(Command::new_arb(&pid.command));
                obd.calculate_dynamic_equation(&pid.equation, &pid.unit, &response)
            };
            if let Ok(scalar) = result {
                update!(session, &pid.name => scalar);
            }
        }
        StepOutcome::Continue
    })
    .with_priority("custom-pid-cycle", PollPriority::Normal)
}

fn once_calls() -> PollJob<LiveSession> {
    // Once calls
    PollJob::once(move |session: &LiveSession| {
        let Some(mut obd) = session.lock() else {
            return StepOutcome::Stop;
        };
        let warm_ups = obd.warm_ups_since_codes_cleared();
        let dist_since = obd.distance_traveled_since_codes_cleared();
        let dist_with = obd.distance_traveled_with_mil();
        let time_since = obd.time_since_codes_cleared();
        let time_with = obd.time_run_with_mil();
        let odometer = obd.odometer();
        let ethanol_fuel_percent = obd.ethanol_fuel_percentage();
        let engine_oil_life = obd.engine_oil_life();
        drop(obd);

        update!(
            session,
                "Warm-Ups Since Codes Cleared" => warm_ups,
                "Dist. Since Codes Cleared" => dist_since,
                "Dist. With Check Engine Light" => dist_with,
                "Time Since Codes Cleared" => time_since,
                "Time With Check Engine Light" => time_with,
                "Odometer" => odometer,
                "Ethanol Fuel Percentage" => ethanol_fuel_percent,
                "Engine Oil Life" => engine_oil_life,
        );
        StepOutcome::Continue
    })
    .with_priority("one-time", PollPriority::Normal)
}

#[cfg(test)]
mod card_publication_tests {
    use super::*;

    #[test]
    fn card_groups_require_the_original_connected_owner_at_publication() {
        let owner = Arc::new(Mutex::new(true));
        let active = Mutex::new(Some(Arc::clone(&owner)));
        let session_id = u64::MAX.to_string();
        let publish = || {
            let mut events = Vec::new();
            let sent = publish_cards(
                &active,
                &owner,
                |alive| *alive,
                &session_id,
                [
                    ("zero", Scalar::new(0.0, Unit::RPM, None)),
                    ("ratio", Scalar::new(0.125, Unit::Ratio, None)),
                ],
                |card| {
                    assert!(active.try_lock().is_err());
                    assert!(owner.try_lock().is_err());
                    events.push(serde_json::to_value(card).unwrap());
                },
            );
            (sent, events)
        };
        let (sent, events) = publish();
        assert!(sent);
        assert_eq!(
            events,
            vec![
                serde_json::json!({"sessionId":session_id,"name":"zero","unit":"RPM","value":0.0}),
                serde_json::json!({"sessionId":session_id,"name":"ratio","unit":"","value":0.125}),
            ]
        );
        *owner.lock().unwrap() = false;
        assert_eq!(publish(), (false, vec![]));
        *owner.lock().unwrap() = true;
        *active.lock().unwrap() = Some(Arc::new(Mutex::new(true)));
        assert_eq!(publish(), (false, vec![]));
        *active.lock().unwrap() = None;
        assert_eq!(publish(), (false, vec![]));
    }

    #[test]
    fn published_measurements_preserve_fractional_values_and_sign() {
        for (value, unit, expected_unit) in [
            (0.1, Unit::Volts, "V"),
            (0.9, Unit::Volts, "V"),
            (0.95, Unit::Ratio, ""),
            (1.05, Unit::Ratio, ""),
            (0.02, Unit::GramsPerSecond, "G/S"),
            (-0.125, Unit::Milliampere, "MA"),
            (1726.25, Unit::RPM, "RPM"),
        ] {
            let card = Card::from_scalar("7", "synthetic", Scalar::new(value, unit, None));
            let event = serde_json::to_value(card).unwrap();
            assert_eq!(event["name"], "synthetic");
            assert_eq!(event["unit"], expected_unit);
            assert!((event["value"].as_f64().unwrap() - f64::from(value)).abs() < 0.000001);
        }
    }

    #[test]
    fn genuine_zero_is_distinct_from_unavailable_or_nonfinite() {
        let zero = Card::from_scalar("7", "synthetic", Scalar::new(0.0, Unit::Volts, None));
        let event = serde_json::to_value(zero).unwrap();
        assert_eq!(event["unit"], "V");
        assert_eq!(event["value"].as_f64(), Some(0.0));

        for invalid in [
            Scalar::no_data(),
            Scalar::new(f32::NAN, Unit::Volts, None),
            Scalar::new(f32::INFINITY, Unit::Volts, None),
            Scalar::new(f32::NEG_INFINITY, Unit::Volts, None),
        ] {
            let event = serde_json::to_value(Card::from_scalar("7", "synthetic", invalid)).unwrap();
            assert_eq!(event["unit"], "NO DATA");
            assert_eq!(event["value"].as_f64(), Some(0.0));
        }
    }
}

#[cfg(test)]
mod poll_metrics_tests {
    use super::PollScheduleMetricsEvent;
    use crate::live_poll_metrics::LivePidMetricStore;
    use crate::poll_schedule::{PollJob, PollPriority, PollSchedule, StepOutcome};
    use obdium::{Command, PollCommandId, PollQueryBatch, PollQueryObservation, PollQueryOutcome};
    use std::time::{Duration, Instant};

    #[test]
    fn polling_metrics_are_correlated_to_a_session_and_omit_vehicle_payloads() {
        let schedule = PollSchedule::new(
            vec![PollJob::<()>::named_every(
                "critical-frequency",
                PollPriority::Critical,
                std::time::Duration::from_millis(500),
                |_| StepOutcome::Continue,
            )],
            Instant::now(),
        );
        let started_at = Instant::now();
        let command =
            PollCommandId::from_command(&Command::new_pid(b"010C")).expect("standard PID is valid");
        let mut pid_metrics = LivePidMetricStore::default();
        pid_metrics.record(PollQueryBatch {
            observations: vec![PollQueryObservation {
                command,
                started_at,
                elapsed: Duration::from_millis(12),
                outcome: PollQueryOutcome::Reply,
            }],
            dropped: 0,
        });
        let event = PollScheduleMetricsEvent {
            session_id: "42".to_owned(),
            metrics: schedule.metrics_snapshot(),
            pid_metrics: pid_metrics.snapshot(),
        };
        let value = serde_json::to_value(event).expect("metrics event serializes");

        assert_eq!(value["sessionId"], "42");
        assert_eq!(value["metrics"]["jobs"][0]["name"], "critical-frequency");
        assert_eq!(value["pidMetrics"]["pids"][0]["command"], "010C");
        assert_eq!(value["pidMetrics"]["pids"][0]["requested"], 1);
        assert_eq!(value["pidMetrics"]["pids"][0]["observed"], 1);
        assert_eq!(value["pidMetrics"]["pids"][0]["completedReplies"], 1);
        assert!(value.get("ecu").is_none());
        assert!(value.get("vin").is_none());
        assert!(value["pidMetrics"]["pids"][0].get("rawResponse").is_none());
    }
}
