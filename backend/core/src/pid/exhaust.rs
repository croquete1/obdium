use std::time::{Duration, Instant};

use crate::isotp::{parse_elm_classic_can_reply, CanId, IsoTpError};
use crate::{
    scalar::{Scalar, Unit},
    BankNumber, Command, SensorNumber, OBD,
};

impl OBD {
    // Commanded exhaust gas recirculation
    pub fn commanded_egr(&mut self) -> Scalar {
        let response = self.query(Command::new_pid(b"012C"));
        decode_egr(&response, 0x2C)
    }

    // Exhaust gas recirculation error
    pub fn egr_error(&mut self) -> Scalar {
        let response = self.query(Command::new_pid(b"012D"));
        decode_egr(&response, 0x2D)
    }

    pub fn catalyst_temp(&mut self, bank: BankNumber, sensor: SensorNumber) -> Scalar {
        let (pid, command) = match (bank, sensor) {
            (BankNumber::Bank1, SensorNumber::Sensor1) => (0x3C, b"013C"),
            (BankNumber::Bank2, SensorNumber::Sensor1) => (0x3D, b"013D"),
            (BankNumber::Bank1, SensorNumber::Sensor2) => (0x3E, b"013E"),
            (BankNumber::Bank2, SensorNumber::Sensor2) => (0x3F, b"013F"),
            _ => {
                println!("catalyst temperature only supports bank 1, bank 2, sensor 1, and sensor 2 queries.");
                return Scalar::no_data();
            }
        };

        let response = self.query(Command::new_pid(command));
        decode_catalyst_temperature(&response, pid, Some(self.unit_preferences))
    }

    /// Gauge boost = MAP (01 0B) - BARO (01 33), computed only when both
    /// readings come from exactly one ECU, the same ECU, the same connection
    /// session and within `BOOST_PAIR_MAX_SPAN`. Replay never pairs readings:
    /// recordings carry no timestamps and each response is chosen
    /// independently, so a replayed pair is not contemporaneous.
    pub fn boost_guage_pressure(&mut self) -> Scalar {
        let pair = BoostPairContext {
            replay: self.replay_requests,
            generation_before: self.session_generation(),
            started: Instant::now(),
        };
        // Freeze-frame requests become 02 0B / 02 33; their 42 headers fail
        // the exact 41 check below, so no current/freeze mix is possible.
        if pair.replay {
            return Scalar::no_data();
        }
        let map = self.query(Command::new_pid(b"010B"));
        let baro = self.query(Command::new_pid(b"0133"));
        let admissible = pair.check(
            self.session_generation(),
            self.is_connected(),
            pair.started.elapsed(),
        );
        match admissible.and_then(|()| correlated_map_baro_kpa(raw_of(&map), raw_of(&baro))) {
            Ok((map, baro)) => gauge_pressure(
                &Scalar::new(f32::from(map), Unit::KiloPascal, None),
                &Scalar::new(f32::from(baro), Unit::KiloPascal, None),
            ),
            Err(_) => Scalar::no_data(),
        }
    }

    /// Legacy single-value channel represents turbocharger A only.
    pub fn turbocharger_rpm(&mut self) -> Scalar {
        self.turbocharger_rpm_sensors().0
    }

    /// PID 74: independent A/B readings in the documented five-byte layout.
    pub fn turbocharger_rpm_sensors(&mut self) -> (Scalar, Scalar) {
        let response = self.query(Command::new_pid(b"0174"));
        let Ok([support, b, c, d, e]) = response.checked_pid_data::<5>(&[0x41, 0x74]) else {
            return (Scalar::no_data(), Scalar::no_data());
        };
        if support & !0x03 != 0 {
            return (Scalar::no_data(), Scalar::no_data());
        }
        let speed = |mask, bytes| {
            if support & mask == 0 {
                Scalar::no_data()
            } else {
                Scalar::new(f32::from(u16::from_be_bytes(bytes)) * 10.0, Unit::RPM, None)
            }
        };
        (speed(0x01, [b, c]), speed(0x02, [d, e]))
    }

    // TODO!
    pub fn exhaust_gas_temp(&self) -> Scalar {
        Scalar::no_data()
    }
}

fn decode_egr(response: &crate::Response, pid: u8) -> Scalar {
    response.map_checked_pid_data::<1>(&[0x41, pid], |[value]| {
        let percent = match pid {
            0x2C => f32::from(value) * (100.0 / 255.0),
            0x2D => f32::from(value) * (100.0 / 128.0) - 100.0,
            _ => return Scalar::no_data(),
        };
        Scalar::new(percent, Unit::Percent, None)
    })
}

fn decode_catalyst_temperature(
    response: &crate::Response,
    pid: u8,
    preferences: Option<crate::scalar::UnitPreferences>,
) -> Scalar {
    response.map_checked_pid_data::<2>(&[0x41, pid], |bytes| {
        Scalar::new(
            f32::from(u16::from_be_bytes(bytes)) / 10.0 - 40.0,
            Unit::Celsius,
            preferences,
        )
    })
}

/// Difference of two available absolute-pressure measurements, in PSI.
/// This arithmetic alone does not establish common ECU or sample freshness.
fn raw_of(response: &crate::Response) -> &str {
    response.raw_response.as_deref().unwrap_or_default()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum BoostCorrelationError {
    #[error(transparent)]
    Transport(#[from] IsoTpError),
    #[error("expected exactly one responding ECU, got {0}")]
    NotSingleEcu(usize),
    #[error("invalid MAP/BARO payload from {0:?}")]
    InvalidPayload(CanId),
    #[error("MAP from {map:?} and BARO from {baro:?} are different ECUs")]
    DifferentEcus { map: CanId, baro: CanId },
    #[error("connection session changed or ended between MAP and BARO")]
    SessionChanged,
    #[error("MAP and BARO were {0:?} apart, beyond the pairing window")]
    Stale(Duration),
}

/// Maximum span from the MAP request to the BARO reply.
///
/// Basis (engineering bound, not a J1979 value; not measured on hardware):
/// the ELM327 waits at most `ATST` x 4 ms for a reply, 0x32 x 4 = 200 ms by
/// default, and OBDium never changes `ATST`. Two single-frame CAN requests
/// therefore take about 2 x 200 ms plus serial transfer (well under 10 ms
/// each at 38400 baud), so 1 s keeps a margin of more than 2x. A slower pair
/// means a protocol search (`SEARCHING...`), retries or a stalled adapter;
/// such samples are reported as no data rather than paired. The window is
/// far below the 5 s per-transaction `ADAPTER_REPLY_DEADLINE`, by design.
///
/// Known unavailability: boost is always no data in demo/replay (recordings
/// carry no timing and responses are picked independently) and on non-CAN
/// protocols (replies carry no CAN ID to correlate).
pub const BOOST_PAIR_MAX_SPAN: Duration = Duration::from_millis(1000);

struct BoostPairContext {
    replay: bool,
    generation_before: u64,
    started: Instant,
}

impl BoostPairContext {
    fn check(
        &self,
        generation_after: u64,
        connected: bool,
        elapsed: Duration,
    ) -> Result<(), BoostCorrelationError> {
        if !connected || generation_after != self.generation_before {
            return Err(BoostCorrelationError::SessionChanged);
        }
        if elapsed > BOOST_PAIR_MAX_SPAN {
            return Err(BoostCorrelationError::Stale(elapsed));
        }
        Ok(())
    }
}

/// One-byte Mode 01 value from exactly one identified ECU.
fn single_ecu_byte(raw: &str, pid: u8) -> Result<(CanId, u8), BoostCorrelationError> {
    let replies = parse_elm_classic_can_reply(raw)?;
    let [reply] = replies.as_slice() else {
        return Err(BoostCorrelationError::NotSingleEcu(replies.len()));
    };
    match reply.payload.as_slice() {
        [0x41, actual, value] if *actual == pid => Ok((reply.ecu, *value)),
        _ => Err(BoostCorrelationError::InvalidPayload(reply.ecu)),
    }
}

/// MAP and BARO in kPa, only when both come from the same single ECU.
/// The caller still owns session identity and request timing.
pub fn correlated_map_baro_kpa(
    map_raw: &str,
    baro_raw: &str,
) -> Result<(u8, u8), BoostCorrelationError> {
    let (map_ecu, map) = single_ecu_byte(map_raw, 0x0B)?;
    let (baro_ecu, baro) = single_ecu_byte(baro_raw, 0x33)?;
    if map_ecu != baro_ecu {
        return Err(BoostCorrelationError::DifferentEcus {
            map: map_ecu,
            baro: baro_ecu,
        });
    }
    Ok((map, baro))
}

fn gauge_pressure(map: &Scalar, baro: &Scalar) -> Scalar {
    fn in_psi(value: &Scalar) -> Option<f32> {
        if !value.value.is_finite() || value.value < 0.0 {
            return None;
        }
        match value.unit {
            Unit::PSI => Some(value.value),
            Unit::KiloPascal => value.convert(Unit::PSI).map(|v| v.value),
            Unit::Pascal => value
                .convert(Unit::KiloPascal)
                .and_then(|v| v.convert(Unit::PSI))
                .map(|v| v.value),
            _ => None,
        }
    }

    match (in_psi(map), in_psi(baro)) {
        (Some(map), Some(baro)) => Scalar::new(map - baro, Unit::PSI, None),
        _ => Scalar::no_data(),
    }
}

#[cfg(test)]
mod exhaust_reading_tests {
    use super::*;
    use crate::Response;

    fn fixture(payload: &str) -> Response {
        Response {
            payload: Some(payload.into()),
            ..Default::default()
        }
    }

    #[test]
    fn boost_requires_both_absolute_pressures() {
        let valid = Scalar::new(100.0, Unit::KiloPascal, None);
        for invalid in [
            Scalar::no_data(),
            Scalar::new(100.0, Unit::Percent, None),
            Scalar::new(f32::NAN, Unit::KiloPascal, None),
            Scalar::new(-1.0, Unit::KiloPascal, None),
        ] {
            assert_eq!(gauge_pressure(&valid, &invalid).unit, Unit::NoData);
            assert_eq!(gauge_pressure(&invalid, &valid).unit, Unit::NoData);
        }
    }

    #[test]
    fn boost_preserves_vacuum_zero_and_positive_pressure() {
        let baro = Scalar::new(100.0, Unit::KiloPascal, None);
        for (map, difference) in [(0.0, -100.0), (100.0, 0.0), (200.0, 100.0)] {
            let map = Scalar::new(map, Unit::KiloPascal, None);
            let result = gauge_pressure(&map, &baro);
            assert_eq!(result.unit, Unit::PSI);
            assert!((result.value - difference / 6.895).abs() < 0.0001);
        }
    }

    #[test]
    fn boost_normalizes_pressure_preferences() {
        let map = Scalar::new(20.0, Unit::PSI, None);
        let baro = Scalar::new(10.0, Unit::PSI, None);
        let result = gauge_pressure(&map, &baro);
        assert_eq!(result.unit, Unit::PSI);
        assert_eq!(result.value, 10.0);

        let map = Scalar::new(200_000.0, Unit::Pascal, None);
        let baro = Scalar::new(100.0, Unit::KiloPascal, None);
        let result = gauge_pressure(&map, &baro);
        assert_eq!(result.unit, Unit::PSI);
        assert!((result.value - 100.0 / 6.895).abs() < 0.0001);
    }

    #[test]
    fn egr_preserves_zero_and_distinct_signed_error() {
        for (pid, payload, expected) in [
            (0x2C, "41 2C 00", 0.0),
            (0x2C, "41 2C FF", 100.0),
            (0x2D, "41 2D 00", -100.0),
            (0x2D, "41 2D 80", 0.0),
            (0x2D, "41 2D FF", 99.21875),
        ] {
            let result = decode_egr(&fixture(payload), pid);
            assert_eq!(result.unit, Unit::Percent);
            assert!((result.value - expected).abs() < 0.0001);
        }
    }

    #[test]
    fn egr_rejects_malformed_and_wrong_identifier() {
        for payload in [
            "NO DATA",
            "41 2C",
            "41 2C GG",
            "41 2D 00",
            "42 2C 00",
            "41 2C 00 00",
        ] {
            let result = decode_egr(&fixture(payload), 0x2C);
            assert_eq!(result.unit, Unit::NoData);
        }
    }

    #[test]
    fn catalyst_temperature_checks_all_four_slots_and_boundaries() {
        for pid in 0x3C..=0x3F {
            for (bytes, expected) in [("00 00", -40.0), ("01 90", 0.0), ("FF FF", 6513.5)] {
                let response = fixture(&format!("41 {pid:02X} {bytes}"));
                let result = decode_catalyst_temperature(&response, pid, None);
                assert_eq!(result.unit, Unit::Celsius);
                assert_eq!(result.value, expected);
            }
        }
    }

    #[test]
    fn catalyst_parser_preserves_valid_reply_and_rejects_truncation() {
        let obd = OBD::new();
        let reply = obd.parse_pid_response("7E8 04 41 3C 01 90\r").unwrap();
        let result = decode_catalyst_temperature(&reply, 0x3C, None);
        assert_eq!(result.unit, Unit::Celsius);
        assert_eq!(result.value, 0.0);
        for payload in ["41 3C 01", "41 3C 01 GG", "41 3D 01 90", "42 3C 01 90"] {
            let result = decode_catalyst_temperature(&fixture(payload), 0x3C, None);
            assert_eq!(result.unit, Unit::NoData);
        }
    }
}

/// Canonical exhaust temperature evidence for one responding ECU.
/// The sensor array is ordered 1 through 4; None means the support bit is clear.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExhaustTemperatureReading {
    pub ecu: CanId,
    pub pid: u8,
    pub raw: [u8; 9],
    /// Signed tenths of a degree Celsius; no floating-point rounding.
    pub tenths_celsius: [Option<i32>; 4],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ExhaustTemperatureError {
    #[error("Unsupported exhaust temperature PID {0:#04x}")]
    UnsupportedPid(u8),
    #[error(transparent)]
    Transport(#[from] IsoTpError),
    #[error("Invalid exhaust temperature response from {0:?}")]
    InvalidPayload(CanId),
    #[error("Unknown exhaust temperature support bits from {0:?}")]
    UnknownSupportBits(CanId),
}

/// Decode a complete collected classic CAN Mode 01 transaction for the
/// historical nine-byte PID 78/79 profile. The caller establishes the
/// vehicle, session, protocol, addressing and request correlation.
/// No automatic requests, sensor location inference or freeze-frame fallback.
pub fn decode_can_exhaust_temperatures(
    pid: u8,
    raw: &str,
) -> Result<Vec<ExhaustTemperatureReading>, ExhaustTemperatureError> {
    if !matches!(pid, 0x78 | 0x79) {
        return Err(ExhaustTemperatureError::UnsupportedPid(pid));
    }
    parse_elm_classic_can_reply(raw)?
        .into_iter()
        .map(|reply| {
            let [0x41, actual, data @ ..] = reply.payload.as_slice() else {
                return Err(ExhaustTemperatureError::InvalidPayload(reply.ecu));
            };
            let data: [u8; 9] = data
                .try_into()
                .map_err(|_| ExhaustTemperatureError::InvalidPayload(reply.ecu))?;
            if *actual != pid {
                return Err(ExhaustTemperatureError::InvalidPayload(reply.ecu));
            }
            if data[0] & 0xF0 != 0 {
                return Err(ExhaustTemperatureError::UnknownSupportBits(reply.ecu));
            }
            let tenths_celsius = std::array::from_fn(|index| {
                (data[0] & (1 << index) != 0).then(|| {
                    let offset = 1 + index * 2;
                    i32::from(u16::from_be_bytes([data[offset], data[offset + 1]])) - 400
                })
            });
            Ok(ExhaustTemperatureReading {
                ecu: reply.ecu,
                pid,
                raw: data,
                tenths_celsius,
            })
        })
        .collect()
}

#[cfg(test)]
mod exhaust_temperature_tests {
    use super::*;

    #[test]
    fn interleaved_ecus_keep_independent_sensor_slots_and_raw_evidence() {
        let raw = "18DAF110 10 0B 41 78 02 00 00 01\r7E8 10 0B 41 78 05 01 90 FF\r18DAF110 21 91 FF FF 00 00\r7E8 21 FF 19 00 00 00";
        let readings = decode_can_exhaust_temperatures(0x78, raw).unwrap();
        assert_eq!(readings.len(), 2);
        assert_eq!(readings[0].ecu, CanId::Standard(0x7E8));
        assert_eq!(readings[0].pid, 0x78);
        assert_eq!(readings[0].raw, [5, 1, 0x90, 0xFF, 0xFF, 0x19, 0, 0, 0]);
        assert_eq!(
            readings[0].tenths_celsius,
            [Some(0), None, Some(6000), None]
        );
        assert_eq!(readings[1].ecu, CanId::Extended(0x18DAF110));
        assert_eq!(readings[1].tenths_celsius, [None, Some(1), None, None]);
    }

    #[test]
    fn bank_two_preserves_signed_and_fractional_temperature_boundaries() {
        let raw = "7E8 10 0B 41 79 0F 00 00 01\r7E8 21 8F 01 91 FF FF 00 00";
        let readings = decode_can_exhaust_temperatures(0x79, raw).unwrap();
        assert_eq!(readings[0].pid, 0x79);
        assert_eq!(
            readings[0].tenths_celsius,
            [Some(-400), Some(-1), Some(1), Some(65135)]
        );
        let absent = "7E8 10 0B 41 79 00 FF FF FF\r7E8 21 FF FF FF FF FF";
        assert_eq!(
            decode_can_exhaust_temperatures(0x79, absent).unwrap()[0].tenths_celsius,
            [None; 4]
        );
    }

    #[test]
    fn invalid_layouts_and_incomplete_transport_are_not_measurements() {
        for raw in [
            "7E8 10 0B 41 79 0F 00 00 01\r7E8 21 8F 01 91 FF FF",
            "7E8 10 0A 41 78 01 00 00 00\r7E8 21 00 00 00 00",
            "7E8 10 0C 41 78 01 00 00 00\r7E8 21 00 00 00 00 00 00",
            "7E8 10 0B 42 78 01 00 00 00\r7E8 21 00 00 00 00 00",
            "7E8 10 0B 41 78 01 00 00 00",
            "7E8 10 0B 41 78 01 00 00 00\r7E8 22 00 00 00 00 00",
            "7E8 03 7F 01 11",
            "NO DATA",
        ] {
            assert!(decode_can_exhaust_temperatures(0x78, raw).is_err(), "{raw}");
        }
        let unknown = "7E8 10 0B 41 78 81 00 00 00\r7E8 21 00 00 00 00 00";
        assert_eq!(
            decode_can_exhaust_temperatures(0x78, unknown),
            Err(ExhaustTemperatureError::UnknownSupportBits(
                CanId::Standard(0x7E8)
            ))
        );
        assert_eq!(
            decode_can_exhaust_temperatures(0x77, ""),
            Err(ExhaustTemperatureError::UnsupportedPid(0x77))
        );
    }
}

#[cfg(test)]
mod boost_correlation_tests {
    use super::*;

    fn context(generation: u64) -> BoostPairContext {
        BoostPairContext {
            replay: false,
            generation_before: generation,
            started: Instant::now(),
        }
    }

    #[test]
    fn pair_within_one_session_and_window_is_admissible() {
        assert_eq!(context(7).check(7, true, BOOST_PAIR_MAX_SPAN), Ok(()));
    }

    #[test]
    fn session_change_or_disconnect_between_readings_is_rejected() {
        assert_eq!(
            context(7).check(8, true, Duration::ZERO),
            Err(BoostCorrelationError::SessionChanged)
        );
        assert_eq!(
            context(7).check(7, false, Duration::ZERO),
            Err(BoostCorrelationError::SessionChanged)
        );
    }

    #[test]
    fn readings_beyond_the_window_are_stale() {
        let late = BOOST_PAIR_MAX_SPAN + Duration::from_millis(1);
        assert_eq!(
            context(7).check(7, true, late),
            Err(BoostCorrelationError::Stale(late))
        );
    }

    #[test]
    fn same_single_ecu_yields_both_values() {
        assert_eq!(
            correlated_map_baro_kpa("7E8 03 41 0B 96", "7E8 03 41 33 64"),
            Ok((150, 100))
        );
    }

    #[test]
    fn different_ecus_are_rejected() {
        assert_eq!(
            correlated_map_baro_kpa("7E8 03 41 0B 96", "7E9 03 41 33 64"),
            Err(BoostCorrelationError::DifferentEcus {
                map: CanId::Standard(0x7E8),
                baro: CanId::Standard(0x7E9),
            })
        );
    }

    #[test]
    fn multiple_ecus_are_not_silently_reduced_to_one() {
        assert_eq!(
            correlated_map_baro_kpa("7E8 03 41 0B 96\r7E9 03 41 0B 50", "7E8 03 41 33 64"),
            Err(BoostCorrelationError::NotSingleEcu(2))
        );
    }

    #[test]
    fn absent_unidentified_or_wrong_pid_is_rejected() {
        for (map, baro) in [
            ("NO DATA", "7E8 03 41 33 64"),
            ("", "7E8 03 41 33 64"),
            ("41 0B 96", "41 33 64"),
            ("7E8 03 41 0C 96", "7E8 03 41 33 64"),
            ("7E8 02 41 0B", "7E8 03 41 33 64"),
        ] {
            assert!(
                correlated_map_baro_kpa(map, baro).is_err(),
                "{map:?} / {baro:?}"
            );
        }
    }
}
