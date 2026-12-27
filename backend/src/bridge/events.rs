/// Events to bridge the frontend with
/// the backend.
///
/// Includes listening for requests from the frontend
/// to perform actions
///
use super::{
    dtc_scan::{read_current_dtc_scan, DtcScanEnvelope},
    pid_catalog::{collect_catalog, send_cached_catalog, CatalogCache},
    session_request::{capture_session_request, SessionRequest, SessionRequestOrder},
    ConnectPaylod, ConnectionStatus, Setting, VehicleInfo, VehicleInfoExtended, ACTIVE_OBD,
};
use crate::blocking::{
    dispatch_blocking, listen_blocking, listen_coalesced, listen_coalesced_context,
    spawn_polling_thread, Ticker,
};
use crate::bridge::{
    activate_and_publish, custom_pid, lock_if_current, publish_if_current, read_active_session,
    read_owned_session, retire_if_current, retire_owned_session, FrontendNotification,
    CUSTOM_PIDS_TRACKED,
};
use crate::{connect_obd, stats::start_live_polling, OBD};
use obdium::scalar::UnitPreferences;
use obdium::vin::VIN;
use obdium::{Command, RuntimePaths, PAUSE_OBD_COUNT};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::WebviewWindow;
use tauri::{Emitter, Listener};

// Access the counter while holding ACTIVE_OBD: the identity and owner are
// published and captured together. Zero is reserved for no accepted session.
static ACTIVE_SESSION_ID: AtomicU64 = AtomicU64::new(0);

// "Listen" events
//
// Where the backend "listens" for events from the frontend
// All listen events are prefixed with 'listen'

fn set_request_recording(obd: &mut OBD, checked: bool, selected_path: Option<String>) {
    match selected_path.filter(|path| Path::new(path).is_absolute()) {
        Some(path) => obd.record_requests(checked, path),
        None => obd.record_requests_to_default(checked),
    }
}

pub fn listen_track_custom_pid(window: &Arc<WebviewWindow>) {
    let notifications = Arc::clone(window);
    window.listen("track-custom-pid", move |event| {
        if !custom_pid::track(&CUSTOM_PIDS_TRACKED, event.payload()) {
            let _ = notifications.emit("display-notification", FrontendNotification {
                title: "CUSTOM PID",
                description: "Could not track this parameter. Check its read mode, identifier and tracking limit.",
            });
        }
    });

    window.listen("remove-custom-pid", move |event| {
        custom_pid::remove(&CUSTOM_PIDS_TRACKED, event.payload());
    });
}

#[derive(Clone, serde::Serialize)]
struct ReadinessResult {
    #[serde(flatten)]
    request: SessionRequest,
    outcome: ReadinessOutcome,
    tests: [obdium::diagnostics::Test; 11],
}

#[derive(Clone, Copy, serde::Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum ReadinessOutcome {
    Complete,
    NoData,
    Timeout,
    Disconnected,
    VehicleProtocolUnavailable,
    UnexpectedEcu,
    UnsupportedProtocol,
    UnsupportedPid,
    RecordedProtocolUnavailable,
    RecordingUnavailable,
    InvalidResponse,
    NegativeResponse,
    Partial,
    Ambiguous,
    Failed,
}

impl ReadinessResult {
    fn from_result(
        request: SessionRequest,
        result: Result<[obdium::diagnostics::Test; 11], obdium::diagnostics::ReadinessStatusError>,
    ) -> Self {
        let (outcome, tests) = match result {
            Ok(tests) => (ReadinessOutcome::Complete, tests),
            Err(error) => {
                use obdium::diagnostics::ReadinessStatusError;
                use obdium::readiness::ReadinessDecodeError;

                let outcome = match error {
                    ReadinessStatusError::Transport(obdium::Error::NoData) => {
                        ReadinessOutcome::NoData
                    }
                    ReadinessStatusError::Transport(
                        obdium::Error::SerialSetupTimeout
                        | obdium::Error::CommandWriteTimeout
                        | obdium::Error::ReplyIdleTimeout
                        | obdium::Error::ReplyDeadlineExceeded,
                    ) => ReadinessOutcome::Timeout,
                    ReadinessStatusError::Transport(
                        obdium::Error::NoConnection | obdium::Error::AdapterReset(_),
                    ) => ReadinessOutcome::Disconnected,
                    ReadinessStatusError::Transport(obdium::Error::VehicleProtocolUnavailable) => {
                        ReadinessOutcome::VehicleProtocolUnavailable
                    }
                    ReadinessStatusError::Address(obdium::PidAddressError::UnsupportedPid(_)) => {
                        ReadinessOutcome::UnsupportedPid
                    }
                    ReadinessStatusError::Address(obdium::PidAddressError::UnexpectedEcu(_)) => {
                        ReadinessOutcome::UnexpectedEcu
                    }
                    ReadinessStatusError::Address(
                        obdium::PidAddressError::UnsupportedProtocol(_)
                        | obdium::PidAddressError::InvalidProtocol(_),
                    ) => ReadinessOutcome::UnsupportedProtocol,
                    ReadinessStatusError::Transport(obdium::Error::Replay(
                        obdium::ReplayError::ProtocolUnavailable,
                    )) => ReadinessOutcome::RecordedProtocolUnavailable,
                    ReadinessStatusError::Transport(obdium::Error::Replay(
                        obdium::ReplayError::InvalidResponse,
                    )) => ReadinessOutcome::InvalidResponse,
                    ReadinessStatusError::Transport(obdium::Error::Replay(_)) => {
                        ReadinessOutcome::RecordingUnavailable
                    }
                    ReadinessStatusError::Transport(obdium::Error::InvalidResponse)
                    | ReadinessStatusError::Decode(
                        ReadinessDecodeError::Transport(_)
                        | ReadinessDecodeError::InvalidLength { .. }
                        | ReadinessDecodeError::InvalidNegativeResponse { .. }
                        | ReadinessDecodeError::UnexpectedService { .. }
                        | ReadinessDecodeError::UnexpectedPid { .. }
                        | ReadinessDecodeError::DuplicateEcu(_),
                    ) => ReadinessOutcome::InvalidResponse,
                    ReadinessStatusError::Decode(ReadinessDecodeError::NegativeResponse {
                        ..
                    }) => ReadinessOutcome::NegativeResponse,
                    ReadinessStatusError::IncompleteResponders
                    | ReadinessStatusError::Decode(ReadinessDecodeError::MultipleResponses {
                        ..
                    }) => ReadinessOutcome::Partial,
                    ReadinessStatusError::AmbiguousResponders => ReadinessOutcome::Ambiguous,
                    _ => ReadinessOutcome::Failed,
                };
                (
                    outcome,
                    [obdium::diagnostics::Test::new("Unknown", false, false); 11],
                )
            }
        };
        Self {
            request,
            outcome,
            tests,
        }
    }
}

/// Capture the original session before entering the blocking queue.
fn listen_send_readiness_test(window: &Arc<WebviewWindow>) {
    let window_arc = Arc::clone(window);
    let order = Mutex::new(SessionRequestOrder::default());
    listen_coalesced_context(
        window,
        "get-readiness-tests",
        move |payload| capture_session_request(payload, &order, &ACTIVE_OBD, &ACTIVE_SESSION_ID),
        move |(owner, request)| {
            let _pause = PollingPause::new(&PAUSE_OBD_COUNT);
            read_owned_session(
                &ACTIVE_OBD,
                &owner,
                OBD::get_readiness_status_checked,
                |result| {
                    let _ = window_arc.emit(
                        "update-readiness-tests",
                        ReadinessResult::from_result(request, result),
                    );
                },
            );
        },
    );
}

pub fn listen_send_ports(window: &Arc<WebviewWindow>) {
    let window_arc = Arc::new(window.clone());
    let window_clone = Arc::clone(&window_arc);
    listen_coalesced(&window_clone, "get-serial-ports", move || {
        println!("sending serial ports!");
        let _ = window_arc.emit("update-serial-ports", OBD::get_open_serial_ports());
    });
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct VinLookup {
    request_id: String,
    vin: String,
}

impl VinLookup {
    fn accept(payload: &str, latest: &Mutex<u128>) -> Option<Self> {
        if payload.len() > 256 {
            return None;
        }
        let request: Self = serde_json::from_str(payload).ok()?;
        let id = super::parse_request_id(&request.request_id)?;
        // Full VIN validation belongs to the core before any database access.
        if request.vin.len() != 17 || !request.vin.is_ascii() {
            return None;
        }
        let mut last = latest.lock().ok()?;
        if id <= *last {
            return None;
        }
        *last = id;
        Some(request)
    }

    fn decode(self, database: &Path) -> VinLookupResult {
        VinLookupResult {
            request_id: self.request_id,
            data: vehicle_info(self.vin, database),
        }
    }
}

#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct VinLookupResult {
    request_id: String,
    data: VehicleInfoExtended,
}

pub fn listen_decode_vin(window: &Arc<WebviewWindow>, runtime_paths: RuntimePaths) {
    let target = Arc::clone(window);
    let latest = Mutex::new(0);
    listen_coalesced_context(
        window,
        "decode-vin",
        move |payload| VinLookup::accept(payload, &latest),
        move |request| {
            let result = request.decode(&runtime_paths.vpic_database());
            let _ = target.emit("decode-vin-result", result);
        },
    );
}

fn vehicle_info(typed: String, database: &Path) -> VehicleInfoExtended {
    let Ok(vin) = VIN::new_with_database_path(typed, database) else {
        return VehicleInfoExtended {
            error_msg: "VIN information unavailable.".into(),
            ..Default::default()
        };
    };

    let error_message = if vin.checksum().is_ok() {
        "Decoded successfully.".into()
    } else {
        "VIN check digit mismatch. Verify the input.".into()
    };

    VehicleInfoExtended {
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
        automatic_crash_notification: vin.automatic_crash_notification().unwrap_or("N/A".into()),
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
    }
}

pub fn listen_connect_elm(window: &Arc<WebviewWindow>, runtime_paths: RuntimePaths) {
    let window_arc = Arc::new(window.clone());
    let window_clone = Arc::clone(&window_arc);

    let catalog: Arc<CatalogCache<OBD>> = Arc::new(Mutex::new(None));
    let listener_catalog = Arc::clone(&catalog);
    let listener_window = Arc::clone(window);
    listen_coalesced_context(
        window,
        "get-pids",
        capture_active_session,
        move |(owner, session_id)| {
            send_cached_catalog(
                &ACTIVE_OBD,
                &owner,
                session_id,
                &listener_catalog,
                OBD::is_connected,
                |pids| {
                    let _ = listener_window.emit("update-pids", pids);
                },
            );
        },
    );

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

            let session_id = {
                // Match the watchdog's OBD -> active -> catalog lock order.
                let Ok(transport) = obd.lock() else { return };
                let Ok(mut active) = ACTIVE_OBD.lock() else {
                    return;
                };
                let Ok(mut stored) = catalog.lock() else {
                    return;
                };
                let Ok(previous) =
                    ACTIVE_SESSION_ID
                        .try_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
                else {
                    eprintln!("Session identity exhausted; connection not installed");
                    return;
                };
                let session_id = previous + 1;
                *stored = None;
                drop(stored);
                activate_and_publish(&mut active, &obd, || {
                    let band = transport.serial_port_baud_rate().unwrap_or_default();
                    let port = transport.serial_port_name().unwrap_or_default();
                    do_send_connection_status(
                        &window_arc,
                        &transport,
                        format!("Connected to port {port} on {band} baud"),
                        true,
                        Some(session_id),
                    );
                });
                session_id
            };

            do_send_vehicle_details(&window_arc, &obd, session_id);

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
                                Some(ACTIVE_SESSION_ID.load(Ordering::Relaxed)),
                            );
                        }
                        break;
                    }
                }
            });

            collect_catalog(
                &ACTIVE_OBD,
                &obd,
                session_id,
                &catalog,
                OBD::is_connected,
                OBD::collect_pid_inventory,
                |pids| {
                    let _ = window_arc.emit("update-pids", pids);
                },
            );
            // Avoid racing capability discovery for the same transport.
            // The first step rechecks ownership even if discovery failed.
            start_live_polling(&window_arc, &obd, session_id);
        }
    });
}

// Disconnect and catalog requests carry the session seen by the UI. Reject an absent,
// malformed or noncanonical identity before capturing any transport.
fn parse_session_id(payload: &str) -> Option<u64> {
    if payload.len() > 22 {
        return None;
    }
    let id: String = serde_json::from_str(payload).ok()?;
    let value = id.parse::<u64>().ok()?;
    (value != 0 && id == value.to_string()).then_some(value)
}

fn capture_active_session(payload: &str) -> Option<(Arc<Mutex<OBD>>, u64)> {
    let session_id = parse_session_id(payload)?;
    let active = ACTIVE_OBD.lock().ok()?;
    if session_id != ACTIVE_SESSION_ID.load(Ordering::Relaxed) {
        return None;
    }
    Some((Arc::clone(active.as_ref()?), session_id))
}

/// Capture the requested owner before queueing; never retire a replacement.
fn listen_disconnect_elm(window: &Arc<WebviewWindow>) {
    let window_arc = Arc::clone(window);
    listen_coalesced_context(
        window,
        "disconnect-elm",
        capture_active_session,
        move |(owner, session_id)| {
            let _pause = PollingPause::new(&PAUSE_OBD_COUNT);
            retire_owned_session(
                &ACTIVE_OBD,
                &owner,
                |obd| {
                    do_send_connection_status(
                        &window_arc,
                        obd,
                        "Connection dropped".to_string(),
                        false,
                        Some(session_id),
                    );
                },
                OBD::disconnect,
            );
        },
    );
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
    let order = Mutex::new(SessionRequestOrder::default());
    listen_coalesced_context(
        window,
        "get-dtcs",
        move |payload| capture_session_request(payload, &order, &ACTIVE_OBD, &ACTIVE_SESSION_ID),
        move |(owner, request)| {
            read_current_dtc_scan(
                &ACTIVE_OBD,
                &owner,
                OBD::is_connected,
                OBD::read_trouble_codes,
                |scan| {
                    let _ = window_arc.emit("update-dtcs", DtcScanEnvelope { request, scan });
                },
            );
        },
    );
}

/// Installed once per window; reports only the active session.
fn listen_send_connection_status(window: &Arc<WebviewWindow>) {
    let window_arc = Arc::clone(window);
    listen_coalesced(window, "get-connection-status", move || {
        read_active_session(
            &ACTIVE_OBD,
            |obd| connection_status(obd, String::new(), obd.is_connected(), None),
            |mut status| {
                // read_active_session holds the active-slot lock here.
                status.session_id = Some(ACTIVE_SESSION_ID.load(Ordering::Relaxed).to_string());
                let _ = window_arc.emit("connection-status", status);
            },
        );
    });
}

// Only explicitly read-only standard OBD queries and adapter identification
// are accepted here. Never forward the JSON envelope or arbitrary commands.
struct TerminalQuery {
    command: Command,
    adapter_info: bool,
}

fn terminal_read_only_query(payload: &str) -> Option<TerminalQuery> {
    // At most four ASCII command characters plus the two JSON quotes.
    // Reject escapes, whitespace, extra fields and noncanonical envelopes.
    if payload.len() > 6 {
        return None;
    }
    let command = serde_json::from_str::<String>(payload).ok()?;
    if !command.is_ascii() || payload.len() != command.len() + 2 {
        return None;
    }
    let command = command.to_ascii_uppercase();
    let adapter_info = command == "ATI";
    let bytes = command.as_bytes();
    let pid_read = bytes.len() == 4 && Command::is_parameter_read(bytes);
    if !adapter_info && !pid_read && !matches!(command.as_str(), "03" | "07" | "0A") {
        return None;
    }
    Some(TerminalQuery {
        command: Command::new_arb(&command),
        adapter_info,
    })
}

fn execute_terminal_query<T, R, E>(
    transport: &mut T,
    query: TerminalQuery,
    send: impl FnOnce(&mut T, &mut Command) -> Result<(), E>,
    read_at: impl FnOnce(&mut T) -> Result<R, E>,
    read_pid: impl FnOnce(&mut T) -> Result<R, E>,
) -> Result<R, E> {
    let TerminalQuery {
        mut command,
        adapter_info,
    } = query;
    send(transport, &mut command)?;
    if adapter_info {
        read_at(transport)
    } else {
        read_pid(transport)
    }
}
struct TerminalFlight(Arc<AtomicBool>);

impl TerminalFlight {
    fn try_acquire(flag: &Arc<AtomicBool>) -> Option<Self> {
        flag.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .ok()
            .map(|_| Self(Arc::clone(flag)))
    }
}

impl Drop for TerminalFlight {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

struct PollingPause<'a>(&'a AtomicUsize);

impl<'a> PollingPause<'a> {
    fn new(count: &'a AtomicUsize) -> Self {
        count.fetch_add(1, Ordering::Relaxed);
        Self(count)
    }
}

impl Drop for PollingPause<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Installed once per window; capture the owner at reception, never after
/// queuing. Arbitrary commands are not idempotent and must not be coalesced.
fn listen_run_user_command(window: &Arc<WebviewWindow>) {
    let window_arc = Arc::clone(window);
    let in_flight = Arc::new(AtomicBool::new(false));
    window.listen("terminal-command", move |event| {
        let payload = event.payload();
        let Some(query) = terminal_read_only_query(payload) else {
            do_send_command_output(
                &window_arc,
                "Response: Only standard read-only terminal queries are supported".to_string(),
            );
            return;
        };
        let Some(owner) = ACTIVE_OBD.lock().ok().and_then(|active| active.clone()) else {
            do_send_command_output(&window_arc, "Response: No active connection".to_string());
            return;
        };
        let Some(flight) = TerminalFlight::try_acquire(&in_flight) else {
            do_send_command_output(&window_arc, "Response: Terminal busy".to_string());
            return;
        };
        let window = Arc::clone(&window_arc);
        dispatch_blocking(move || {
            let _flight = flight;
            let _pause = PollingPause::new(&PAUSE_OBD_COUNT);
            std::thread::sleep(Duration::from_millis(50));
            read_owned_session(
                &ACTIVE_OBD,
                &owner,
                |obd| {
                    execute_terminal_query(
                        obd,
                        query,
                        OBD::send_command,
                        OBD::get_at_response,
                        OBD::get_pid_response,
                    )
                },
                |result| {
                    let message = match result {
                        Ok(response) => format!(
                            "Response: {}",
                            response
                                .raw_response()
                                .unwrap_or_else(|| "n/a".to_string())
                                .replace('\n', " ")
                        ),
                        Err(error) => format!("Response: {error}"),
                    };
                    do_send_command_output(&window, message);
                },
            );
        });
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

fn do_send_vehicle_details(window: &Arc<WebviewWindow>, obd: &Arc<Mutex<OBD>>, session_id: u64) {
    let owner = Arc::clone(obd);
    let window = Arc::clone(window);
    dispatch_blocking(move || {
        read_current_vehicle_details(
            &ACTIVE_OBD,
            &owner,
            session_id,
            OBD::is_connected,
            |obd| {
                let _pause = PollingPause::new(&PAUSE_OBD_COUNT);
                obd.get_vin_checked().ok()
            },
            |details| {
                let _ = window.emit("vehicle-details", details);
            },
        );
    });
}

fn read_current_vehicle_details<T>(
    slot: &Mutex<Option<Arc<Mutex<T>>>>,
    owner: &Arc<Mutex<T>>,
    session_id: u64,
    connected: impl Fn(&T) -> bool,
    read: impl FnOnce(&mut T) -> Option<VIN>,
    publish: impl FnOnce(VehicleInfo),
) {
    let vin = {
        let Some(mut transport) = lock_if_current(slot, owner, &connected) else {
            return;
        };
        let Some(vin) = read(&mut transport) else {
            return;
        };
        vin
    };

    // VPIC lookups can block. Hold neither the adapter nor the active slot.
    let details = VehicleInfo {
        session_id: session_id.to_string(),
        vin: vin.get_vin().to_owned(),
        make: vin.get_vehicle_make().unwrap_or_else(|_| "??".into()),
        model: vin.get_vehicle_model().unwrap_or_else(|_| "??".into()),
    };

    publish_if_current(slot, owner, connected, |_| publish(details));
}

pub fn do_send_connection_status(
    window: &WebviewWindow,
    obd: &OBD,
    message: String,
    connected: bool,
    session_id: Option<u64>,
) {
    let conn_status = connection_status(obd, message, connected, session_id);
    println!("connection status: {conn_status:?}");
    let _ = window.emit("connection-status", conn_status);
}

fn connection_status(
    obd: &OBD,
    message: String,
    connected: bool,
    session_id: Option<u64>,
) -> ConnectionStatus {
    ConnectionStatus {
        connected,
        session_id: session_id.map(|id| id.to_string()),
        message,
        serial_port: obd.serial_port_name().unwrap_or_default(),
        baud_rate: obd.serial_port_baud_rate().unwrap_or_default(),
        protocol: obd.get_protocol_number(),
    }
}

#[cfg(test)]
mod vehicle_detail_tests {
    use super::*;

    fn synthetic_vin() -> VIN {
        VIN::new_offline("A".repeat(17)).unwrap()
    }

    #[test]
    fn current_vehicle_is_published_once_with_the_original_session() {
        let owner = Arc::new(Mutex::new(true));
        let active = Mutex::new(Some(Arc::clone(&owner)));
        let mut published = None;
        read_current_vehicle_details(
            &active,
            &owner,
            u64::MAX,
            |live| *live,
            |_| {
                assert!(active.try_lock().is_ok());
                Some(synthetic_vin())
            },
            |details| {
                assert!(active.try_lock().is_err());
                published = Some(serde_json::to_value(details).unwrap());
            },
        );
        let data = published.unwrap();
        assert_eq!(data["sessionId"], u64::MAX.to_string());
        assert_eq!(data["vin"], "A".repeat(17));
        assert_eq!(data["make"], "??");
        assert_eq!(data["model"], "??");
    }

    #[test]
    fn queued_vehicle_read_skips_retired_replaced_or_dead_owners() {
        let owner = Arc::new(Mutex::new(true));
        let check = |current| {
            read_current_vehicle_details(
                &Mutex::new(current),
                &owner,
                1,
                |live| *live,
                |_| panic!("stale vehicle request"),
                |_| panic!("stale vehicle result"),
            );
        };
        check(None);
        check(Some(Arc::new(Mutex::new(true))));
        *owner.lock().unwrap() = false;
        check(Some(Arc::clone(&owner)));
    }

    #[test]
    fn failed_or_disconnected_vehicle_reads_do_not_publish() {
        let owner = Arc::new(Mutex::new(true));
        let active = Mutex::new(Some(Arc::clone(&owner)));
        for disconnected in [false, true] {
            let mut did_read = false;
            read_current_vehicle_details(
                &active,
                &owner,
                1,
                |live| *live,
                |live| {
                    did_read = true;
                    *live = !disconnected;
                    disconnected.then(synthetic_vin)
                },
                |_| panic!("failed vehicle result"),
            );
            assert!(did_read);
        }
    }

    #[test]
    fn replacement_during_vehicle_read_prevents_publication() {
        let owner = Arc::new(Mutex::new(true));
        let active = Mutex::new(Some(Arc::clone(&owner)));
        let mut did_read = false;
        read_current_vehicle_details(
            &active,
            &owner,
            1,
            |live| *live,
            |_| {
                did_read = true;
                *active.lock().unwrap() = Some(Arc::new(Mutex::new(true)));
                Some(synthetic_vin())
            },
            |_| panic!("superseded vehicle result"),
        );
        assert!(did_read);
    }
}

#[cfg(test)]
mod readiness_result_tests {
    use super::*;

    #[test]
    fn readiness_response_includes_both_ids_and_preserves_every_monitor() {
        let request = SessionRequest {
            session_id: "7".into(),
            request_id: format!("{:032x}", 4),
        };
        let mut tests = [obdium::diagnostics::Test::new("Unknown", false, false); 11];
        tests[0] = obdium::diagnostics::Test::new("Catalyst", true, false);
        tests[10] = obdium::diagnostics::Test::new("Misfire", true, true);
        let result =
            serde_json::to_value(ReadinessResult::from_result(request, Ok(tests))).unwrap();
        assert_eq!(result["sessionId"], "7");
        assert_eq!(result["requestId"], format!("{:032x}", 4));
        assert_eq!(result["outcome"], "complete");
        assert_eq!(result["tests"], serde_json::to_value(tests).unwrap());
    }

    #[test]
    fn readiness_failures_are_sanitized_and_keep_unknown_monitors() {
        for (error, expected) in [
            (
                obdium::diagnostics::ReadinessStatusError::Transport(obdium::Error::NoData),
                "no_data",
            ),
            (
                obdium::diagnostics::ReadinessStatusError::Transport(
                    obdium::Error::ReplyDeadlineExceeded,
                ),
                "timeout",
            ),
            (
                obdium::diagnostics::ReadinessStatusError::Transport(obdium::Error::NoConnection),
                "disconnected",
            ),
            (
                obdium::diagnostics::ReadinessStatusError::Transport(
                    obdium::Error::VehicleProtocolUnavailable,
                ),
                "vehicle_protocol_unavailable",
            ),
            (
                obdium::diagnostics::ReadinessStatusError::Transport(
                    obdium::Error::InvalidResponse,
                ),
                "invalid_response",
            ),
            (
                obdium::diagnostics::ReadinessStatusError::Decode(
                    obdium::readiness::ReadinessDecodeError::NegativeResponse {
                        ecu: obdium::isotp::CanId::Standard(0x7E8),
                        code: 0x12,
                    },
                ),
                "negative_response",
            ),
            (
                obdium::diagnostics::ReadinessStatusError::Decode(
                    obdium::readiness::ReadinessDecodeError::MultipleResponses {
                        refusals: vec![(obdium::isotp::CanId::Standard(0x7E8), 0x12)],
                        positives: vec![],
                    },
                ),
                "partial",
            ),
            (
                obdium::diagnostics::ReadinessStatusError::Address(
                    obdium::PidAddressError::UnexpectedEcu(obdium::pid_support::EcuSource::Can11(
                        0x7E8,
                    )),
                ),
                "unexpected_ecu",
            ),
            (
                obdium::diagnostics::ReadinessStatusError::Address(
                    obdium::PidAddressError::UnsupportedProtocol(3),
                ),
                "unsupported_protocol",
            ),
            (
                obdium::diagnostics::ReadinessStatusError::Transport(obdium::Error::Replay(
                    obdium::ReplayError::ProtocolUnavailable,
                )),
                "recorded_protocol_unavailable",
            ),
            (
                obdium::diagnostics::ReadinessStatusError::Transport(obdium::Error::Replay(
                    obdium::ReplayError::InvalidResponse,
                )),
                "invalid_response",
            ),
            (
                obdium::diagnostics::ReadinessStatusError::Transport(obdium::Error::Replay(
                    obdium::ReplayError::EndOfRequestStream,
                )),
                "recording_unavailable",
            ),
            (
                obdium::diagnostics::ReadinessStatusError::Address(
                    obdium::PidAddressError::UnsupportedPid(1),
                ),
                "unsupported_pid",
            ),
            (
                obdium::diagnostics::ReadinessStatusError::IncompleteResponders,
                "partial",
            ),
            (
                obdium::diagnostics::ReadinessStatusError::AmbiguousResponders,
                "ambiguous",
            ),
            (
                obdium::diagnostics::ReadinessStatusError::Transport(
                    obdium::Error::AdapterReadWriteError("private adapter bytes".into()),
                ),
                "failed",
            ),
        ] {
            let result = serde_json::to_value(ReadinessResult::from_result(
                SessionRequest {
                    session_id: "7".into(),
                    request_id: format!("{:032x}", 4),
                },
                Err(error),
            ))
            .unwrap();
            assert_eq!(result["outcome"], expected);
            let tests = result["tests"].as_array().unwrap();
            assert_eq!(tests.len(), 11);
            assert!(tests.iter().all(|test| test["name"] == "Unknown"
                && test["available"] == false
                && test["complete"] == false));
            assert!(!result.to_string().contains("private adapter bytes"));
            assert!(!result.to_string().contains("7E8"));
            assert_eq!(result["sessionId"], "7");
            assert_eq!(result["requestId"], format!("{:032x}", 4));
        }
    }
}

#[cfg(test)]
mod vin_lookup_tests {
    use super::*;

    fn payload(id: u128, vin: &str) -> String {
        serde_json::json!({"requestId": format!("{id:032x}"), "vin": vin}).to_string()
    }

    #[test]
    fn only_a_bounded_newer_vin_request_can_replace_pending_work() {
        let latest = Mutex::new(0);
        let input = "A".repeat(17);
        let valid = payload(2, &input);
        let extra = valid.replace('}', ",\"other\":1}");
        for invalid in [
            format!("\"{input}\""),
            payload(0, &input),
            payload(3, &"A".repeat(18)),
            payload(4, &format!("{}é", "A".repeat(15))),
            format!("{}{valid}", " ".repeat(256)),
            valid.replace("requestId", "unknown"),
            valid.replace("0000", "FFFF"),
            extra,
        ] {
            assert!(VinLookup::accept(&invalid, &latest).is_none());
        }
        assert!(VinLookup::accept(&valid, &latest).is_some());
        assert!(VinLookup::accept(&valid, &latest).is_none());
        assert!(VinLookup::accept(&payload(1, &input), &latest).is_none());
        assert!(VinLookup::accept(&payload(3, &input), &latest).is_some());
    }

    #[test]
    fn vin_replies_echo_only_the_request_id_and_the_validated_lookup() {
        let latest = Mutex::new(0);
        for (id, input, accepted) in [
            (1, "A".repeat(17), true),
            (2, format!("{}I", "A".repeat(16)), false),
            (3, format!("{}\\", "A".repeat(16)), false),
        ] {
            let request = VinLookup::accept(&payload(id, &input), &latest).unwrap();
            let result = serde_json::to_value(request.decode(Path::new(""))).unwrap();
            assert_eq!(result["requestId"], format!("{id:032x}"));
            assert!(result["data"].get("requestId").is_none());
            if accepted {
                assert_eq!(result["data"]["vin"], input);
            } else {
                assert_eq!(result["data"]["vin"], "");
                assert_eq!(result["data"]["error_msg"], "VIN information unavailable.");
                assert!(!result.to_string().contains(&input));
            }
        }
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

#[cfg(test)]
mod terminal_request_tests {
    use super::*;

    #[test]
    fn disconnect_and_catalog_require_a_canonical_nonzero_session_identity() {
        for payload in [
            "",
            "null",
            "{}",
            "1",
            "\"0\"",
            "\"01\"",
            "\"-1\"",
            "\"18446744073709551616\"",
        ] {
            assert_eq!(parse_session_id(payload), None, "{payload:?}");
        }
        assert_eq!(parse_session_id("\"1\""), Some(1));
        assert_eq!(parse_session_id("\"18446744073709551615\""), Some(u64::MAX));
    }

    #[test]
    fn terminal_rejects_noncanonical_and_non_read_only_payloads() {
        for payload in [
            "",
            "null",
            "{}",
            "[]",
            "42",
            "\"\"",
            "\"   \"",
            "\"\\t\"",
            "\"ATI\\r\\n\"",
            "\"ATI\\u0000\"",
            "\"\\u0041TI\"",
            " \"ATI\"",
            "\"ATI\" ",
            "\"ATZ\"",
            "\"04\"",
            "\"0800\"",
            "\"2200\"",
            "\"010G\"",
            "\"010C0\"",
            "\"01 0C\"",
            "\"010C\r\"",
        ] {
            assert!(terminal_read_only_query(payload).is_none(), "{payload:?}");
        }
        let oversized = serde_json::to_string(&"A".repeat(4096)).unwrap();
        assert!(terminal_read_only_query(&oversized).is_none());
    }

    #[test]
    fn terminal_sends_validated_bytes_and_selects_the_matching_reader() {
        for (payload, bytes, reader) in [
            ("\"ati\"", "ATI", "AT"),
            ("\"010c\"", "010C", "PID"),
            ("\"0902\"", "0902", "PID"),
            ("\"03\"", "03", "PID"),
            ("\"07\"", "07", "PID"),
            ("\"0A\"", "0A", "PID"),
        ] {
            let query = terminal_read_only_query(payload).unwrap();
            let mut calls = Vec::new();
            let result = execute_terminal_query(
                &mut calls,
                query,
                |calls, command| {
                    calls.push(command.as_bytes());
                    Ok::<(), &str>(())
                },
                |calls| {
                    calls.push(b"AT".to_vec());
                    Ok("reply")
                },
                |calls| {
                    calls.push(b"PID".to_vec());
                    Ok("reply")
                },
            );
            assert_eq!(result, Ok("reply"));
            assert_eq!(
                calls,
                [bytes.as_bytes().to_vec(), reader.as_bytes().to_vec()]
            );
        }
    }

    #[test]
    fn terminal_query_does_not_read_after_rejected_send() {
        let query = terminal_read_only_query("\"010C\"").unwrap();
        let mut calls = Vec::new();
        let result = execute_terminal_query(
            &mut calls,
            query,
            |calls, command| {
                calls.push(command.as_bytes());
                Err::<(), _>("rejected")
            },
            |_| panic!("unexpected adapter read"),
            |_| panic!("unexpected PID read"),
        );
        assert_eq!(result, Err::<(), _>("rejected"));
        assert_eq!(calls, [b"010C".to_vec()]);
    }

    #[test]
    fn accepted_terminal_send_preserves_read_failure() {
        let query = terminal_read_only_query("\"010C\"").unwrap();
        let mut calls = Vec::new();
        let result = execute_terminal_query(
            &mut calls,
            query,
            |calls, command| {
                calls.push(command.as_bytes());
                Ok::<(), &str>(())
            },
            |_| panic!("unexpected adapter read"),
            |calls| {
                calls.push(b"PID".to_vec());
                Err::<&str, _>("read failed")
            },
        );
        assert_eq!(result, Err("read failed"));
        assert_eq!(calls, [b"010C".to_vec(), b"PID".to_vec()]);
    }
    #[test]
    fn terminal_busy_and_pause_guards_release_on_unwind() {
        let busy = Arc::new(AtomicBool::new(false));
        let count = AtomicUsize::new(2);
        let result = std::panic::catch_unwind(|| {
            let _flight = TerminalFlight::try_acquire(&busy).unwrap();
            let _pause = PollingPause::new(&count);
            assert!(TerminalFlight::try_acquire(&busy).is_none());
            assert_eq!(count.load(Ordering::Relaxed), 3);
            panic!("synthetic unwind");
        });
        assert!(result.is_err());
        assert_eq!(count.load(Ordering::Relaxed), 2);
        assert!(TerminalFlight::try_acquire(&busy).is_some());
    }
}
