/// Events to bridge the frontend with
/// the backend.
///
/// Includes listening for requests from the frontend
/// to perform actions
///
use super::{
    dtc_scan::{build_dtc_scan, SCAN_SERVICES},
    ConnectPaylod, ConnectionStatus, Setting, VehicleInfo, VehicleInfoExtended, ACTIVE_OBD,
};
use crate::blocking::{
    dispatch_blocking, listen_blocking, listen_coalesced, spawn_polling_thread, Ticker,
};
use crate::bridge::{
    activate_and_publish, install_snapshot_if_current, read_active_session, retire_if_current,
    CustomPid, SessionSnapshot, CUSTOM_PIDS_TRACKED,
};
use crate::{connect_obd, track_data, OBD};
use obdium::dicts::{PidInfo, PID_INFOS};
use obdium::scalar::UnitPreferences;
use obdium::vin::VIN;
use obdium::{Command, RuntimePaths, PAUSE_OBD_COUNT};
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::WebviewWindow;
use tauri::{Emitter, Listener};

// "Listen" events
//
// Where the backend "listens" for events from the frontend
// All listen events are prefixed with 'listen'

fn collect_pid_catalog(obd: &Arc<Mutex<OBD>>) -> Vec<PidInfo> {
    PAUSE_OBD_COUNT.fetch_add(1, Ordering::Relaxed);
    std::thread::sleep(Duration::from_millis(50));
    let pids = {
        let mut obd = obd.lock().unwrap();
        obd.get_service_supported_pids("01")
    };

    println!("Supported pids list: \n{:?}", pids);

    let supported_pids: Vec<&String> = { pids.values().flatten().collect() };

    let mut supported_pids_info = PID_INFOS.to_owned();
    supported_pids_info
        .iter_mut()
        .for_each(|pid| pid.supported = supported_pids.contains(&&pid.pid.to_string()));
    supported_pids_info.sort_by_key(|b| std::cmp::Reverse(b.supported));

    if supported_pids_info.is_empty() {
        supported_pids_info = PID_INFOS.to_vec();
    }

    PAUSE_OBD_COUNT.fetch_sub(1, Ordering::Relaxed);
    println!("Supported pids: {supported_pids_info:?}");

    supported_pids_info
}

fn set_request_recording(obd: &mut OBD, checked: bool, selected_path: Option<String>) {
    match selected_path.filter(|path| Path::new(path).is_absolute()) {
        Some(path) => obd.record_requests(checked, path),
        None => obd.record_requests_to_default(checked),
    }
}

pub fn listen_track_custom_pid(window: &Arc<WebviewWindow>) {
    window.listen("track-custom-pid", move |event| {
        let payload = event.payload();
        println!("Request to track custom pid: {payload}");

        let mut pids = CUSTOM_PIDS_TRACKED.lock().unwrap();
        let custom_pid: CustomPid = match serde_json::from_str(payload) {
            Ok(p) => p,
            Err(e) => {
                println!("Failed to parse pid payload: {e}");
                return;
            }
        };

        // println!("Tracking PID {:?}", &custom_pid);
        pids.insert(custom_pid.name.clone(), custom_pid);
    });

    window.listen("remove-custom-pid", move |event| {
        let pid_name = event.payload();
        println!("Request to remove custom pid: {pid_name}");

        let mut pids = CUSTOM_PIDS_TRACKED.lock().unwrap();
        pids.remove(pid_name);
    });
}

/// Installed once per window; reads only the active session.
fn listen_send_readiness_test(window: &Arc<WebviewWindow>) {
    let window_arc = Arc::clone(window);
    listen_coalesced(window, "get-readiness-tests", move || {
        PAUSE_OBD_COUNT.fetch_add(1, Ordering::Relaxed);
        std::thread::sleep(Duration::from_millis(50));
        read_active_session(
            &ACTIVE_OBD,
            |obd| obd.get_readiness_status(),
            |tests| {
                let _ = window_arc.emit("update-readiness-tests", tests);
            },
        );
        PAUSE_OBD_COUNT.fetch_sub(1, Ordering::Relaxed);
    });
}

pub fn listen_send_ports(window: &Arc<WebviewWindow>) {
    let window_arc = Arc::new(window.clone());
    let window_clone = Arc::clone(&window_arc);
    listen_coalesced(&window_clone, "get-serial-ports", move || {
        println!("sending serial ports!");
        let _ = window_arc.emit("update-serial-ports", OBD::get_open_serial_ports());
    });
}

// TODO: This is an eye sore.
pub fn listen_decode_vin(window: &WebviewWindow, runtime_paths: RuntimePaths) {
    let window_arc = Arc::new(window.clone());
    let window_clone = Arc::clone(&window_arc);
    listen_blocking(&window_clone, "decode-vin", move |payload| {
        // Typed input is normalised here; the core validator stays strict.
        let typed = payload.replace('"', "");
        let vin = match VIN::new_with_database_path(
            typed.trim().to_ascii_uppercase(),
            runtime_paths.vpic_database(),
        ) {
            Ok(vin) => vin,
            Err(err) => {
                // emit error
                let v_info = VehicleInfoExtended {
                    error_msg: format!("{}", err),
                    ..Default::default()
                };

                let _ = window_arc.emit("decode-vin-result", v_info);
                return;
            }
        };

        let error_message = {
            if let Err(error) = vin.checksum() {
                format!("{}", error)
            } else {
                "Decoded successfully.".to_string()
            }
        };

        let v_info = VehicleInfoExtended {
            error_msg: error_message,
            vin: vin.get_vin().to_string(),
            make: vin.get_vehicle_make().unwrap_or("N/A".into()),
            model: vin.get_vehicle_model().unwrap_or("N/A".into()),
            model_year: vin.get_model_year().unwrap_or(-1).to_string(),
            engine_model: vin.get_engine_model().unwrap_or("N/A".into()),
            cylinder_count: vin.get_cylinder_count().unwrap_or(-1).to_string(),
            axel_count: vin.get_axle_count().unwrap_or(-1).to_string(),
            traction_control: vin.traction_control().unwrap_or("N/A".into()),
            plant_country: vin.get_plant_country().unwrap_or("N/A".into()),
            plant_city: vin.get_plant_city().unwrap_or("N/A".into()),
            plant_state: vin.get_plant_state().unwrap_or("N/A".into()),
            semi_auto_headlamp_beam_switching: vin
                .semiauto_headlamp_beam_switching()
                .unwrap_or("N/A".into()),
            dynamic_brake_support: vin.dynamic_brake_support().unwrap_or("N/A".into()),
            airbag_locations_knee: vin.airbag_locations_knee().unwrap_or("N/A".into()),
            airbag_locations_side: vin.airbag_locations_side().unwrap_or("N/A".into()),
            body_style: vin.get_body_class().unwrap_or("N/A".into()),
            fuel_type: vin.get_fuel_type().unwrap_or("N/A".into()),
            fuel_delivery_type: vin.get_fuel_delivery_type().unwrap_or("N/A".into()),
            engine_manufacturer: vin.get_engine_manufacturer().unwrap_or("N/A".into()),
            anti_lock_braking_system: vin.abs_availablility().unwrap_or("N/A".into()),
            transmission_style: vin.get_transmission_style().unwrap_or("N/A".into()),
            steering_location: vin.get_steering_location().unwrap_or("N/A".into()),
            keyless_ignition: vin.keyless_ignition_availability().unwrap_or("N/A".into()),
            top_speed: vin.get_vehicle_top_speed().unwrap_or(-1).to_string(),
            daytime_running_light: vin.daytime_running_light().unwrap_or("N/A".into()),
            window_auto_reverse: vin.windows_auto_reverse().unwrap_or("N/A".into()),
            airbag_locations_front: vin.airbag_locations_front().unwrap_or("N/A".into()),
            front_wheel_size: vin.get_front_wheel_size().unwrap_or(-1).to_string(),
            rear_wheel_size: vin.get_rear_wheel_size().unwrap_or(-1).to_string(),
            automatic_crash_notification: vin
                .automatic_crash_notification()
                .unwrap_or("N/A".into()),
            trim: vin.vehicle_trim().unwrap_or("N/A".into()),
            transmission_speeds: vin.get_transmission_speeds().unwrap_or(-1).to_string(),
            vehicle_base_price: vin.get_vehicle_base_price().unwrap_or(-1.0).to_string(),
            number_of_rows: vin.number_of_rows().unwrap_or(-1).to_string(),
            number_of_seats: vin.number_of_seats().unwrap_or(-1).to_string(),
            brake_system: vin.get_brake_system().unwrap_or("N/A".into()),
            engine_displacement: vin.get_engine_displacement().unwrap_or(-1.0).to_string(),
            gross_vehicle_weight_rating: vin.get_vehicle_weight_rating().unwrap_or("N/A".into()),
            airbag_locations_curtain: vin.airbag_locations_curtain().unwrap_or("N/A".into()),
            backup_camera: vin.backup_camera().unwrap_or("N/A".into()),
            drive_type: vin.get_drive_type().unwrap_or("N/A".into()),
            vehicle_manufacturer: vin.get_vehicle_manufacturer().unwrap_or("N/A".into()),
        };

        let _ = window_arc.emit("decode-vin-result", v_info);
    });
}

pub fn listen_connect_elm(window: &Arc<WebviewWindow>, runtime_paths: RuntimePaths) {
    let window_arc = Arc::new(window.clone());
    let window_clone = Arc::clone(&window_arc);

    // Install once for the window, rather than capturing a new catalog on
    // every connect. Both publication and replacement use active -> catalog
    // lock order, and neither path takes the OBD lock while holding active.
    let catalog = Arc::new(Mutex::new(
        None::<SessionSnapshot<Mutex<OBD>, Vec<PidInfo>>>,
    ));
    let listener_catalog = Arc::clone(&catalog);
    let listener_window = Arc::clone(window);
    window.listen("get-pids", move |_| {
        let Ok(active) = ACTIVE_OBD.lock() else {
            return;
        };
        let Ok(snapshot) = listener_catalog.lock() else {
            return;
        };
        if let Some(pids) = snapshot
            .as_ref()
            .and_then(|value| value.for_active(&active))
        {
            let _ = listener_window.emit("update-pids", pids);
        }
    });

    // Session-scoped requests are installed once and resolve the active
    // session per request; never capture a connection in a listener.
    listen_send_dtcs(window);
    listen_send_readiness_test(window);
    listen_disconnect_elm(window);
    listen_change_obd_settings(window);
    listen_set_unit_preferences(window);
    listen_send_connection_status(window);
    listen_run_user_command(window);

    listen_blocking(&window_clone, "connect-elm", move |payload| {
        let payload = payload.as_str();
        let connect_payload: ConnectPaylod = match serde_json::from_str(payload) {
            Ok(p) => p,
            Err(e) => {
                println!("Failed to parse connect payload: {e}");
                return;
            }
        };

        let obd = connect_obd(
            &window_arc,
            connect_payload.serial_port,
            connect_payload.baud_rate,
            connect_payload.protocol,
            runtime_paths.clone(),
        );

        if let Some(obd) = obd {
            let obd = Arc::new(Mutex::new(obd));

            {
                // Match the watchdog's OBD -> active -> catalog lock order.
                let transport = obd.lock().unwrap();
                let mut active = ACTIVE_OBD.lock().unwrap();
                *catalog.lock().unwrap() = None;
                activate_and_publish(&mut active, &obd, || {
                    let band = transport.serial_port_baud_rate().unwrap_or_default();
                    let port = transport.serial_port_name().unwrap_or_default();
                    do_send_connection_status(
                        &window_arc,
                        &transport,
                        format!("Connected to port {port} on {band} baud"),
                        true,
                    );
                });
            }

            // Usually called once
            do_send_vehicle_details(&window_arc, &obd);

            // Live tracking data
            track_data(&window_arc, &obd);

            // Dedicated thread: waiting for the session lock can take as long
            // as an adapter request, which must not occupy an async worker.
            let window_arc_clone = Arc::clone(&window_arc);
            let obd_clone = Arc::clone(&obd);
            spawn_polling_thread("obd-disconnect-watch", move || {
                let mut ticker = Ticker::new(Duration::from_secs(1));
                ticker.tick();
                loop {
                    ticker.tick();
                    let Ok(obd) = obd_clone.lock() else {
                        break;
                    };
                    // Existing lock order: session OBD, then active slot. A
                    // superseded watcher must never retire a replacement.
                    let Ok(mut active) = ACTIVE_OBD.lock() else {
                        break;
                    };
                    if !active
                        .as_ref()
                        .is_some_and(|current| Arc::ptr_eq(current, &obd_clone))
                    {
                        break;
                    }
                    if !obd.is_connected() {
                        // Keep the active slot locked through notification so
                        // replacement cannot install between check and emit.
                        if retire_if_current(&mut active, &obd_clone) {
                            do_send_connection_status(
                                &window_arc_clone,
                                &obd,
                                "Connection dropped".to_string(),
                                false,
                            );
                        }
                        break;
                    }
                }
            });

            let snapshot = SessionSnapshot::new(&obd, collect_pid_catalog(&obd));
            {
                let active = ACTIVE_OBD.lock().unwrap();
                let mut stored = catalog.lock().unwrap();
                if let Some(pids) = install_snapshot_if_current(&active, &mut stored, snapshot) {
                    // A get-pids request can arrive before acquisition finishes.
                    // Publish on completion as well as in response to requests.
                    let _ = window_arc.emit("update-pids", pids);
                }
            }
        }
    });
}

/// Installed once per window. Retires whichever session is active.
fn listen_disconnect_elm(window: &Arc<WebviewWindow>) {
    let window_arc = Arc::clone(window);
    listen_blocking(window, "disconnect-elm", move |_payload| {
        PAUSE_OBD_COUNT.fetch_add(1, Ordering::Relaxed);
        std::thread::sleep(Duration::from_millis(50));

        let maybe_obd = ACTIVE_OBD.lock().ok().and_then(|mut active| active.take());
        if let Some(obd_arc) = maybe_obd {
            if let Ok(mut obd) = obd_arc.lock() {
                do_send_connection_status(
                    &window_arc,
                    &obd,
                    "Connection dropped".to_string(),
                    false,
                );
                obd.disconnect();
            }
        }

        PAUSE_OBD_COUNT.fetch_sub(1, Ordering::Relaxed);
    });
}

/// Installed once per window; applies only to the active session.
fn listen_change_obd_settings(window: &Arc<WebviewWindow>) {
    listen_blocking(window, "settings-changed", move |payload| {
        let setting: Setting = match serde_json::from_str(&payload) {
            Ok(p) => p,
            Err(e) => {
                println!("Failed to parse setting payload: {e}");
                return;
            }
        };

        read_active_session(
            &ACTIVE_OBD,
            |obd| match setting.t_id.as_str() {
                "record-responses" => {
                    set_request_recording(obd, setting.checked, setting.data.clone());
                }
                "replay-responses" => obd.replay_requests(setting.checked),
                // Freeze-frame selection is unavailable until snapshot identity is validated.
                _ => (),
            },
            |()| {},
        );
    });
}

fn listen_send_dtcs(window: &Arc<WebviewWindow>) {
    let window_arc = Arc::clone(window);
    listen_coalesced(window, "get-dtcs", move || {
        read_active_session(
            &ACTIVE_OBD,
            |obd| {
                std::thread::sleep(Duration::from_secs(1));
                // Read-only services 03, 07 and 0A; each outcome is kept separately.
                let results = SCAN_SERVICES
                    .into_iter()
                    .map(|service| (service, obd.read_trouble_codes(service)))
                    .collect();
                build_dtc_scan(results)
            },
            |scan| {
                let _ = window_arc.emit("update-dtcs", scan);
            },
        );
    });
}

/// Installed once per window; reports only the active session.
fn listen_send_connection_status(window: &Arc<WebviewWindow>) {
    let window_arc = Arc::clone(window);
    listen_coalesced(window, "get-connection-status", move || {
        read_active_session(
            &ACTIVE_OBD,
            |obd| connection_status(obd, String::new(), obd.is_connected()),
            |status| {
                let _ = window_arc.emit("connection-status", status);
            },
        );
    });
}

/// Installed once per window; sends only to the session active at request time.
fn listen_run_user_command(window: &Arc<WebviewWindow>) {
    let window_arc = Arc::clone(window);
    listen_blocking(window, "terminal-command", move |payload| {
        PAUSE_OBD_COUNT.fetch_add(1, Ordering::Relaxed);
        std::thread::sleep(Duration::from_millis(50));

        let command = payload.as_str();

        let obd_arc = {
            let active = ACTIVE_OBD.lock().unwrap();
            active.clone()
        };

        if let Some(obd_arc) = obd_arc {
            let mut obd = obd_arc.lock().unwrap();
            if let Err(err) = obd.send_command(&mut Command::new_arb(command)) {
                do_send_command_output(&window_arc, format!("Response: {}", err));
            }

            match obd.get_pid_response() {
                Ok(response) => {
                    do_send_command_output(
                        &window_arc,
                        format!(
                            "Response: {}",
                            response
                                .raw_response()
                                .unwrap_or("n/a".to_string())
                                .replace("\n", " ")
                        ),
                    );
                }
                Err(err) => {
                    do_send_command_output(&window_arc, format!("Response: {}", err));
                }
            }
        }

        PAUSE_OBD_COUNT.fetch_sub(1, Ordering::Relaxed);
    });
}

/// Installed once per window; applies only to the active session.
fn listen_set_unit_preferences(window: &Arc<WebviewWindow>) {
    listen_blocking(window, "set-unit-preferences", move |payload| {
        let payload = payload.as_str();
        println!("Setting unit preference to {}", payload);
        let unit_preferences: UnitPreferences = match serde_json::from_str(payload) {
            Ok(unit_preferences) => unit_preferences,
            Err(err) => {
                println!("error serializing UnitPreferences from frontned: {err}");
                return;
            }
        };
        read_active_session(
            &ACTIVE_OBD,
            |obd| obd.set_unit_preferences(unit_preferences),
            |()| {},
        );
    });
}

// Calls to the frontend from the backend
// where the backend umprompty tells the
// frontend to do something.
//
// In this case, the frontend would be listening for these events.

pub fn do_send_command_output(window: &Arc<WebviewWindow>, msg: String) {
    let _ = window.emit("update-command-output", msg);
}

pub fn do_send_vehicle_details(window: &Arc<WebviewWindow>, obd: &Arc<Mutex<OBD>>) {
    let obd = Arc::clone(obd);
    let window = Arc::clone(window);
    dispatch_blocking(move || {
        PAUSE_OBD_COUNT.fetch_add(1, Ordering::Relaxed);
        std::thread::sleep(Duration::from_millis(4000));
        // A poisoned session must not leave live polling paused forever.
        let Ok(mut obd) = obd.lock() else {
            PAUSE_OBD_COUNT.fetch_sub(1, Ordering::Relaxed);
            return;
        };

        // send the vin and vehicle details to the frontend
        match obd.get_vin() {
            Some(vin) => {
                let make = match vin.get_vehicle_make() {
                    Ok(make) => make,
                    Err(err) => {
                        println!(
                            "failed to resolve vehicle make from vin: '{}'",
                            vin.get_vin()
                        );
                        println!("error: {err}");
                        "??".to_string()
                    }
                };

                let model = match vin.get_vehicle_model() {
                    Ok(model) => model,
                    Err(err) => {
                        println!(
                            "failed to resolve vehicle model from vin: '{}'",
                            vin.get_vin()
                        );
                        println!("error: {err}");
                        "??".to_string()
                    }
                };

                let v_info = VehicleInfo {
                    vin: vin.get_vin().to_string(),
                    make,
                    model,
                };

                let _ = window.emit("vehicle-details", v_info);
            }
            None => {
                println!("error: getting vin. vin is none.");
            }
        };

        PAUSE_OBD_COUNT.fetch_sub(1, Ordering::Relaxed);
    });
}

pub fn do_send_connection_status(
    window: &WebviewWindow,
    obd: &OBD,
    message: String,
    connected: bool,
) {
    let conn_status = connection_status(obd, message, connected);
    println!("connection status: {conn_status:?}");
    let _ = window.emit("connection-status", conn_status);
}

fn connection_status(obd: &OBD, message: String, connected: bool) -> ConnectionStatus {
    ConnectionStatus {
        connected,
        message,
        serial_port: obd.serial_port_name().unwrap_or_default(),
        baud_rate: obd.serial_port_baud_rate().unwrap_or_default(),
        protocol: obd.get_protocol_number(),
    }
}

#[cfg(test)]
mod record_path_tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_TEMP_DIR: AtomicU64 = AtomicU64::new(0);

    fn unique_temp_dir() -> PathBuf {
        let sequence = NEXT_TEMP_DIR.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "obdium-record-path-{}-{sequence}",
            std::process::id()
        ))
    }

    #[test]
    fn relative_frontend_fallback_records_in_app_data() {
        let root = unique_temp_dir();
        let app_data_dir = root.join("user-data");
        let runtime_paths = RuntimePaths::new(root.join("resources"), &app_data_dir).unwrap();
        runtime_paths.ensure_app_data_dir().unwrap();
        let default_path = runtime_paths.requests_log();
        let relative_path = PathBuf::from(format!(
            "obdium-relative-recording-{}.json",
            std::process::id()
        ));
        assert!(!relative_path.exists(), "relative test path already exists");
        let mut obd = OBD::new_with_runtime_paths(runtime_paths);

        set_request_recording(
            &mut obd,
            true,
            Some(relative_path.to_string_lossy().into_owned()),
        );

        let wrote_relative_path = relative_path.exists();
        if wrote_relative_path {
            std::fs::remove_file(&relative_path).unwrap();
        }
        assert!(default_path.is_file());
        assert!(!wrote_relative_path);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn absolute_file_dialog_path_remains_supported() {
        let root = unique_temp_dir();
        let app_data_dir = root.join("user-data");
        let runtime_paths = RuntimePaths::new(root.join("resources"), &app_data_dir).unwrap();
        runtime_paths.ensure_app_data_dir().unwrap();
        let selected_path = root.join("selected.json");
        let obd_default_path = runtime_paths.requests_log();
        let mut obd = OBD::new_with_runtime_paths(runtime_paths);

        set_request_recording(
            &mut obd,
            true,
            Some(selected_path.to_string_lossy().into_owned()),
        );

        assert!(selected_path.is_file());
        assert!(!obd_default_path.exists());
        std::fs::remove_dir_all(root).unwrap();
    }
}
