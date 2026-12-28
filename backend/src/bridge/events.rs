/// Events to bridge the frontend with
/// the backend.
///
/// Includes listening for requests from the frontend
/// to perform actions
///
use super::{
    connection::{self, Admission, Failure, Ticket},
    diagnostic_read::Reads,
    dtc_descriptions::Descriptions,
    dtc_scan::{read_current_dtc_scan, ScanContext},
    pid_catalog::{collect_catalog, send_cached_catalog, CatalogCache},
    ports,
    session_mode::ModeRequest,
    session_request::{capture_session_request, SessionRequest, SessionRequestOrder, UnitRequest},
    terminal, ConnectPayload, ConnectionStatus, VehicleInfo, VehicleInfoExtended, ACTIVE_OBD,
};
use crate::blocking::{
    dispatch_blocking, listen_blocking, listen_coalesced, listen_coalesced_context,
    spawn_polling_thread, Ticker,
};
use crate::bridge::{
    activate_and_publish, custom_pid, lock_if_current, publish_if_current, read_active_session,
    read_owned_session, retire_if_current, retire_owned_session, CUSTOM_PIDS_TRACKED,
};
use crate::{stats::start_live_polling, OBD};
use obdium::adapter_discovery::SerialPortInventory;
use obdium::vin::VIN;
use obdium::{Command, RuntimePaths, PAUSE_OBD_COUNT};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::WebviewWindow;
use tauri::{Emitter, Listener};
use tauri_plugin_fs::FsExt;

// Access the counter while holding ACTIVE_OBD: the identity and owner are
// published and captured together. Zero is reserved for no accepted session.
static ACTIVE_SESSION_ID: AtomicU64 = AtomicU64::new(0);

// "Listen" events
//
// Where the backend "listens" for events from the frontend
// All listen events are prefixed with 'listen'

pub fn listen_track_custom_pid(window: &Arc<WebviewWindow>) {
    for (event, action) in [
        ("track-custom-pid", custom_pid::Action::Track),
        ("remove-custom-pid", custom_pid::Action::Remove),
    ] {
        let reply = Arc::clone(window);
        window.listen(event, move |event| {
            if let Some(status) = custom_pid::change(&CUSTOM_PIDS_TRACKED, action, event.payload())
            {
                let _ = reply.emit("custom-pid-status", status);
            }
        });
    }
}

// Call only while holding the active slot, in the same order as card publication.
fn bind_custom_pids(source: Option<(u64, u32)>) {
    if let Ok(mut registry) = CUSTOM_PIDS_TRACKED.lock() {
        registry.bind(source);
    }
}

#[derive(Clone, serde::Serialize)]
struct ReadinessResult {
    #[serde(flatten)]
    request: SessionRequest,
    tests: [obdium::diagnostics::Test; 11],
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
            read_owned_session(&ACTIVE_OBD, &owner, OBD::get_readiness_status, |tests| {
                let _ =
                    window_arc.emit("update-readiness-tests", ReadinessResult { request, tests });
            });
        },
    );
}

pub fn listen_send_ports(window: &Arc<WebviewWindow>) {
    let target = Arc::clone(window);
    listen_coalesced_context(
        window,
        "get-serial-ports",
        |payload| ports::Query::capture(payload, &CUSTOM_PIDS_TRACKED),
        move |query| {
            query.list(
                &CUSTOM_PIDS_TRACKED,
                SerialPortInventory::discover,
                |reply| {
                    let _ = target.emit("update-serial-ports", reply);
                },
            );
        },
    );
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
    listen_send_dtcs(window, runtime_paths.clone());
    listen_send_readiness_test(window);
    listen_disconnect_elm(window);
    listen_change_obd_settings(window);
    listen_set_unit_preferences(window);
    listen_send_connection_status(window);
    listen_run_user_command(window);

    window.listen("cancel-connection", move |event| {
        if let Some(ticket) = Ticket::parse(event.payload()) {
            if let Ok(mut state) = CUSTOM_PIDS_TRACKED.lock() {
                state.page.attempts.cancel(ticket);
            }
        }
    });
    let listener = Arc::clone(window);
    let worker = Arc::clone(window);
    listen_blocking(
        window,
        "connect-elm",
        move |payload| {
            let request = ConnectPayload::parse(payload)?;
            let ticket = request.ticket;
            match connection::reserve(&ACTIVE_OBD, &CUSTOM_PIDS_TRACKED, request, Instant::now()) {
                Admission::Start(attempt) => Some(attempt.arm()),
                Admission::Ignore => None,
                Admission::Refuse(reason) => {
                    decline_connection(&listener, ticket, reason);
                    None
                }
            }
        },
        move |attempt| {
            let ticket = attempt.ticket();
            match open_connection(&worker, &catalog, runtime_paths.clone(), attempt) {
                Err(reason) => decline_connection(&worker, ticket, reason),
                Ok((obd, session_id)) => {
                    start_session(Arc::clone(&worker), Arc::clone(&catalog), obd, session_id)
                }
            }
        },
    );
}

fn decline_connection(window: &WebviewWindow, ticket: Ticket, reason: Failure) {
    let _ = window.emit(
        "connection-unavailable",
        connection::Declined { ticket, reason },
    );
}

fn open_connection(
    window: &WebviewWindow,
    catalog: &CatalogCache<OBD>,
    paths: RuntimePaths,
    attempt: connection::Attempt<'_>,
) -> Result<(Arc<Mutex<OBD>>, u64), Failure> {
    let (obd, target) = attempt.open(
        Instant::now,
        SerialPortInventory::discover,
        |target, protocol, stop| {
            let mut obd = OBD::with_shutdown_and_runtime_paths(stop, paths);
            obd.connect(target.port(), target.baud(), protocol)?;
            Ok((obd, target))
        },
    )?;
    let owner = Arc::new(Mutex::new(obd));
    let session_id = {
        // Match the watchdog's transport -> active -> catalog lock order.
        let transport = owner.lock().map_err(|_| Failure::Unavailable)?;
        let mut active = ACTIVE_OBD.lock().map_err(|_| Failure::Unavailable)?;
        if active.is_some() {
            return Err(Failure::Active);
        }
        let mut stored = catalog.lock().map_err(|_| Failure::Unavailable)?;
        let session_id = attempt.install(Instant::now, |registry| {
            let previous = ACTIVE_SESSION_ID
                .try_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
                .map_err(|_| Failure::Unavailable)?;
            let session_id = previous + 1;
            *stored = None;
            activate_and_publish(&mut active, &owner, || {
                registry.connected(session_id, transport.source_generation(), target);
            });
            Ok(session_id)
        })?;
        drop(stored);
        let mut status = connection_status(&transport, true);
        status.ticket = Some(attempt.ticket());
        publish_status(window, status, session_id);
        session_id
    };
    Ok((owner, session_id))
}

fn start_session(
    window_arc: Arc<WebviewWindow>,
    catalog: Arc<CatalogCache<OBD>>,
    obd: Arc<Mutex<OBD>>,
    session_id: u64,
) {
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
            let Ok(mut obd) = obd_clone.lock() else {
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
                    bind_custom_pids(None);
                    publish_status(
                        &window_arc_clone,
                        connection_status(&obd, false),
                        ACTIVE_SESSION_ID.load(Ordering::Relaxed),
                    );
                }
                break;
            }
            if obd.take_recording_interruption() {
                let _ = window_arc_clone.emit("recording-interrupted", session_id.to_string());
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
                    bind_custom_pids(None);
                    publish_status(&window_arc, connection_status(obd, false), session_id);
                },
                OBD::disconnect,
            );
        },
    );
}

/// Installed once per window; applies only to the active session.
fn listen_change_obd_settings(window: &Arc<WebviewWindow>) {
    let window_arc = Arc::clone(window);
    let order = Mutex::new(SessionRequestOrder::default());
    listen_coalesced_context(
        window,
        "settings-changed",
        move |payload| ModeRequest::capture(payload, &order, &ACTIVE_OBD, &ACTIVE_SESSION_ID),
        move |(owner, request)| {
            read_owned_session(
                &ACTIVE_OBD,
                &owner,
                |obd| {
                    request.apply(obd, |path| {
                        window_arc
                            .try_fs_scope()
                            .is_some_and(|scope| scope.is_allowed(path))
                    })
                },
                |status| {
                    bind_custom_pids(Some((
                        ACTIVE_SESSION_ID.load(Ordering::Relaxed),
                        status.source_generation,
                    )));
                    let _ = window_arc.emit("settings-status", status);
                },
            );
        },
    );
}

fn listen_send_dtcs(window: &Arc<WebviewWindow>, runtime_paths: RuntimePaths) {
    let descriptions = Descriptions::new(runtime_paths);
    let window_arc = Arc::clone(window);
    let reads = Arc::new(Reads::new(&CUSTOM_PIDS_TRACKED));
    let cancellation = Arc::clone(&reads);
    window.listen("cancel-dtc-scan", move |event| {
        cancellation.cancel(event.payload())
    });
    let admission = Arc::clone(&reads);
    listen_coalesced_context(
        window,
        "get-dtcs",
        move |payload| admission.capture(payload, &ACTIVE_OBD, &ACTIVE_SESSION_ID, Instant::now()),
        move |pending| {
            let _pause = PollingPause::new(&PAUSE_OBD_COUNT);
            read_current_dtc_scan(
                &ACTIVE_OBD,
                pending,
                ScanContext {
                    reads: &reads,
                    descriptions: &descriptions,
                },
                |obd| obd.is_connected().then(|| obd.source_generation()),
                Instant::now,
                OBD::read_trouble_codes,
                |response| {
                    let _ = window_arc.emit("update-dtcs", response);
                },
            );
        },
    );
}

/// Installed once per window; reports only the active session.
fn listen_send_connection_status(window: &Arc<WebviewWindow>) {
    let window_arc = Arc::clone(window);
    listen_coalesced(window, "get-connection-status", move || {
        send_current_connection(&window_arc)
    });
}

fn send_current_connection(window: &WebviewWindow) {
    read_active_session(
        &ACTIVE_OBD,
        |obd| connection_status(obd, obd.is_connected()),
        |status| {
            // read_active_session holds the active-slot lock here.
            publish_status(window, status, ACTIVE_SESSION_ID.load(Ordering::Relaxed));
        },
    );
}

// Only explicitly read-only standard OBD queries and adapter identification
// are accepted here. Never forward the JSON envelope or arbitrary commands.
struct TerminalQuery {
    command: Command,
    adapter_info: bool,
}

fn terminal_read_only_query(payload: &str) -> Option<(terminal::Ticket, TerminalQuery)> {
    let (ticket, command) = terminal::Ticket::parse(payload)?;
    if command.len() > 4 || !command.is_ascii() {
        return None;
    }
    let command = command.to_ascii_uppercase();
    let adapter_info = command == "ATI";
    let bytes = command.as_bytes();
    let pid_read = bytes.len() == 4 && Command::is_parameter_read(bytes);
    if !adapter_info && !pid_read && !matches!(command.as_str(), "03" | "07" | "0A") {
        return None;
    }
    Some((
        ticket,
        TerminalQuery {
            command: Command::new_arb(&command),
            adapter_info,
        },
    ))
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

/// One accepted page, generation and request. Never dispatch an unscoped
/// command or coalesce a different operation into an existing flight.
fn listen_run_user_command(window: &Arc<WebviewWindow>) {
    let window_arc = Arc::clone(window);
    let in_flight = Arc::new(AtomicBool::new(false));
    let order = Mutex::new(SessionRequestOrder::default());
    window.listen("terminal-command", move |event| {
        let received = std::time::Instant::now();
        let Some((ticket, query)) = terminal_read_only_query(event.payload()) else {
            return;
        };
        if !ticket.current(&CUSTOM_PIDS_TRACKED) {
            return;
        }
        let Some(owner) = ticket
            .request
            .capture_owner(&order, &ACTIVE_OBD, &ACTIVE_SESSION_ID)
        else {
            return;
        };
        let window = Arc::clone(&window_arc);
        let emit = move |reply: terminal::Output<'_>| {
            let _ = window.emit("update-command-output", reply);
        };
        let Some(flight) = TerminalFlight::try_acquire(&in_flight) else {
            ticket.publish(&CUSTOM_PIDS_TRACKED, terminal::Reply::Busy, emit);
            return;
        };
        dispatch_blocking(move || {
            let _flight = flight;
            let _pause = PollingPause::new(&PAUSE_OBD_COUNT);
            std::thread::sleep(Duration::from_millis(50));
            ticket.run(
                &ACTIVE_OBD,
                &owner,
                &CUSTOM_PIDS_TRACKED,
                |obd| {
                    (
                        obd.is_connected(),
                        obd.source_generation(),
                        obd.request_mode(),
                        received.elapsed(),
                    )
                },
                |obd| {
                    execute_terminal_query(
                        obd,
                        query,
                        OBD::send_command,
                        OBD::get_at_response,
                        OBD::get_pid_response,
                    )
                },
                emit,
            );
        });
    });
}

/// Installed once per window; applies only to the active session.
fn listen_set_unit_preferences(window: &Arc<WebviewWindow>) {
    let window_arc = Arc::clone(window);
    let order = Mutex::new(SessionRequestOrder::default());
    listen_coalesced_context(
        window,
        "set-unit-preferences",
        move |payload| UnitRequest::capture(payload, &order, &ACTIVE_OBD, &ACTIVE_SESSION_ID),
        move |(owner, change)| {
            read_owned_session(
                &ACTIVE_OBD,
                &owner,
                |obd| {
                    if !obd.is_connected() {
                        return false;
                    }
                    obd.set_unit_preferences(change.preferences);
                    true
                },
                |applied| {
                    if applied {
                        let _ = window_arc.emit("unit-preferences-applied", change.request);
                    }
                },
            );
        },
    );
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

/// The caller holds the active slot. Use the validated settings on both
/// initial success and page reload, without querying the driver again.
fn publish_status(window: &WebviewWindow, status: ConnectionStatus, session_id: u64) {
    if let Some(reply) = scoped_status(&CUSTOM_PIDS_TRACKED, status, session_id) {
        let _ = window.emit("connection-status", reply);
    }
}

fn scoped_status(
    registry: &Mutex<custom_pid::Registry>,
    mut status: ConnectionStatus,
    session_id: u64,
) -> Option<ConnectionStatus> {
    if status.connected {
        let registry = registry.lock().ok()?;
        let target = registry.target(session_id)?;
        status.serial_port = target.port().to_owned();
        status.baud_rate = target.baud();
    }
    status.session_id = Some(session_id.to_string());
    Some(status)
}

fn connection_status(obd: &OBD, connected: bool) -> ConnectionStatus {
    ConnectionStatus {
        ticket: None,
        connected,
        request_mode: obd.request_mode(),
        source_generation: obd.source_generation(),
        session_id: None,
        message: if connected {
            "Adapter connected."
        } else {
            "Connection dropped"
        }
        .into(),
        serial_port: String::new(),
        baud_rate: 0,
        protocol: obd.get_protocol_number(),
    }
}

#[cfg(test)]
mod connection_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn demo_status_echoes_the_attempt_once_and_reloads_without_a_physical_target() {
        let registry = Mutex::new(custom_pid::Registry::default());
        let mut obd = OBD::new();
        obd.connect("DEMO MODE", 0, 0).unwrap();
        let ticket = json!({"pageGeneration":1,"requestId":1});
        let mut first = connection_status(&obd, true);
        first.ticket = Ticket::parse(&ticket.to_string());
        assert!(scoped_status(&registry, first.clone(), 42).is_none());
        registry
            .lock()
            .unwrap()
            .connected(42, 0, ports::Target::Demo);
        let mut expected = json!({
            "connected":true, "ticket":ticket, "sessionId":"42", "sourceGeneration":0,
            "requestMode":"replay", "serialPort":"DEMO MODE", "baudRate":0, "protocol":0,
            "message":"Adapter connected."
        });
        let reply = scoped_status(&registry, first, 42).unwrap();
        assert_eq!(serde_json::to_value(reply).unwrap(), expected);
        registry
            .lock()
            .unwrap()
            .page_loaded(
                r#""manual-00000000000000010000000000000001""#,
                Instant::now(),
            )
            .unwrap();
        expected.as_object_mut().unwrap().remove("ticket");
        let current = scoped_status(&registry, connection_status(&obd, true), 42).unwrap();
        assert_eq!(serde_json::to_value(current).unwrap(), expected);
        assert!(scoped_status(&registry, connection_status(&obd, true), 43).is_none());
        registry.lock().unwrap().bind(None);
        assert!(scoped_status(&registry, connection_status(&obd, true), 42).is_none());
        let retired = scoped_status(&registry, connection_status(&obd, false), 42).unwrap();
        assert_eq!(retired.session_id.as_deref(), Some("42"));
        assert!(!retired.connected && retired.serial_port.is_empty());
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
        let result = serde_json::to_value(ReadinessResult { request, tests }).unwrap();
        assert_eq!(result["sessionId"], "7");
        assert_eq!(result["requestId"], format!("{:032x}", 4));
        assert_eq!(result["tests"], serde_json::to_value(tests).unwrap());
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
    use crate::bridge::session_mode::set_request_mode;
    use obdium::RequestMode;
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

        assert!(set_request_mode(
            &mut obd,
            RequestMode::Record,
            Some(&relative_path),
            |_| true
        ));
        assert!(obd.is_recording());
        drop(obd);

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

        assert!(!set_request_mode(
            &mut obd,
            RequestMode::Record,
            Some(&selected_path),
            |_| false
        ));
        assert!(!selected_path.exists());
        assert!(!obd_default_path.exists());
        assert!(set_request_mode(
            &mut obd,
            RequestMode::Record,
            Some(&selected_path),
            |_| true
        ));
        assert!(obd.is_recording());
        drop(obd);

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

    fn envelope(command: &str) -> String {
        format!(
            r#"{{"pageId":"00000000000000010000000000000001","request":{{"sessionId":"5","requestId":"00000000000000020000000000000002"}},"sourceGeneration":0,"command":{command}}}"#
        )
    }

    #[test]
    fn terminal_requires_a_scoped_request_for_even_an_allowed_read() {
        for command in [r#""ATI""#, r#""010C""#, r#""03""#] {
            assert!(terminal_read_only_query(command).is_none());
            assert!(terminal_read_only_query(&envelope(command)).is_some());
        }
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
            assert!(
                terminal_read_only_query(&envelope(payload)).is_none(),
                "{payload:?}"
            );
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
            let (_, query) = terminal_read_only_query(&envelope(payload)).unwrap();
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
        let (_, query) = terminal_read_only_query(&envelope("\"010C\"")).unwrap();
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
        let (_, query) = terminal_read_only_query(&envelope("\"010C\"")).unwrap();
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
