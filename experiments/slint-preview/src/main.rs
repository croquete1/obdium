mod diagnostic_view;
mod ports;
mod preferences;

use obdium::adapter_connection::NativeReadError;
use obdium::adapter_discovery::{ConnectionTarget, SerialPortInventory};
use obdium::diagnostic_session::{
    DiagnosticSession, DiagnosticSessionError, DiagnosticSessionFailure, DiagnosticSessionNotice,
    DiagnosticSessionPhase,
};
use obdium::diagnostic_worker::{DiagnosticRequest, DiagnosticResult, DiagnosticWorker};
use obdium::dtc_transaction::DtcService;
use obdium::live_data::LivePid;
use obdium::preview_services::{session, worker};
use obdium::scalar::UnitPreferences;
use obdium::vin_transaction::VinReadStatus;
use obdium::{RuntimePaths, OBD};
use ports::{format_names, format_target, prepare_target, PortScan, ScanPoll};
use preferences::{PreferencesError, PreferencesStore, UiLanguage};
use session::{Permit, PreviewSession};
use slint::{ComponentHandle, ModelRc, SharedString, Timer, TimerMode, VecModel};
use std::cell::{Cell, RefCell};
use std::io;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{TryRecvError, TrySendError};
use std::time::{Duration, Instant};
use worker::{Completion, DemoWorker};

slint::include_modules!();

impl UiLanguage {
    fn from_index(index: i32) -> Option<Self> {
        match index {
            0 => Some(Self::English),
            1 => Some(Self::PortuguesePortugal),
            _ => None,
        }
    }

    fn index(self) -> i32 {
        match self {
            Self::English => 0,
            Self::PortuguesePortugal => 1,
        }
    }

    fn locale(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::PortuguesePortugal => "pt_PT",
        }
    }

    fn selected_status(self) -> &'static str {
        match self {
            Self::English => "Language saved: English.",
            Self::PortuguesePortugal => "Idioma guardado: Português (Portugal).",
        }
    }

    fn temporary_status(self) -> &'static str {
        match self {
            Self::English => "Language changed for this session; it could not be saved.",
            Self::PortuguesePortugal => {
                "Idioma alterado nesta sessão; não foi possível guardar a preferência."
            }
        }
    }

    fn failed_status(self) -> &'static str {
        match self {
            Self::English => "Language could not be changed; the previous language remains active.",
            Self::PortuguesePortugal => {
                "Não foi possível alterar o idioma; mantém-se o idioma anterior."
            }
        }
    }
}

fn apply_ui_language(
    ui: &PreviewWindow,
    language: UiLanguage,
) -> Result<(), slint::SelectBundledTranslationError> {
    slint::select_bundled_translation(language.locale())?;
    ui.set_language_index(language.index());
    Ok(())
}

fn language_load_status(error: PreferencesError) -> &'static str {
    match error {
        PreferencesError::TooLarge
        | PreferencesError::Malformed
        | PreferencesError::UnsupportedVersion
        | PreferencesError::InvalidValues
        | PreferencesError::CorruptSavedState => {
            "Saved language preference is invalid; its file was preserved. English is active."
        }
        PreferencesError::Read
        | PreferencesError::StorageUnavailable
        | PreferencesError::BackupUnavailable
        | PreferencesError::Write => {
            "Could not load the saved language. English is active until it can be recovered."
        }
    }
}

fn verify_bundled_translation(
    ui: &PreviewWindow,
    language: UiLanguage,
    heading: &str,
    label: &str,
) -> Result<(), std::io::Error> {
    // Exercise the selector callback with persistence disabled in smoke mode.
    ui.invoke_select_language(language.index());
    if ui.get_language_index() != language.index()
        || ui.get_localization_probe().as_str() != heading
        || ui.get_language_label().as_str() != label
        || ui.get_language_status().as_str() != language.temporary_status()
    {
        return Err(std::io::Error::other("bundled translation smoke failed"));
    }
    Ok(())
}

#[cfg(test)]
mod localization_tests {
    use super::UiLanguage;

    #[test]
    fn language_selector_accepts_only_bundled_options() {
        assert_eq!(UiLanguage::from_index(0), Some(UiLanguage::English));
        assert_eq!(
            UiLanguage::from_index(1),
            Some(UiLanguage::PortuguesePortugal)
        );
        for index in [-1, 2, i32::MAX] {
            assert_eq!(UiLanguage::from_index(index), None);
        }
    }
}

fn core_status(core: &OBD) -> &'static str {
    if core.is_connected() {
        "Core: unexpected connected state"
    } else {
        "Core: initialized, disconnected"
    }
}

fn resolve_resource_data_dir() -> Result<PathBuf, io::Error> {
    if let Some(configured) = std::env::var_os("OBDIUM_RESOURCE_DATA_DIR") {
        let path = PathBuf::from(configured);
        if !path.is_absolute() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "OBDIUM_RESOURCE_DATA_DIR must be absolute",
            ));
        }
        return path.is_dir().then_some(path).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "configured OBDium resource directory is unavailable",
            )
        });
    }

    let executable_resources = std::env::current_exe()?
        .parent()
        .map(|directory| directory.join("data"));
    if let Some(path) = executable_resources.filter(|path| path.is_dir()) {
        return Ok(path);
    }

    let development_resources =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../backend/data");
    if development_resources.is_dir() {
        return Ok(development_resources);
    }

    Err(io::Error::new(
        io::ErrorKind::NotFound,
        "OBDium bundled data directory is unavailable",
    ))
}

fn render_session(ui: &PreviewWindow, state: &PreviewSession) {
    ui.set_demo_active(state.is_active());
    if !state.is_active() {
        ui.set_sensor_index(-1);
        ui.set_sensor_detail("".into());
        ui.set_dtc_detail("".into());
    }
    ui.set_sample_available(state.can_request());
    ui.set_rpm_text(state.rpm_text().into());
    let identity = state
        .observed_rpm_sequence()
        .map_or_else(String::new, |sequence| {
            format!("Synthetic sample #{sequence}")
        });
    ui.set_sample_identity(identity.into());
    let preview = if state.is_active() {
        diagnostic_view::synthetic_diagnostic_preview()
    } else {
        String::new()
    };
    ui.set_diagnostic_preview(preview.into());
}

fn native_session_status(session: &DiagnosticSession) -> String {
    if let Some(failure) = session.failure() {
        let cause = failure_status(failure);
        return match session.phase() {
            DiagnosticSessionPhase::Disconnecting | DiagnosticSessionPhase::Stopping => {
                closure_status(&cause, session.phase())
            }
            DiagnosticSessionPhase::Disconnected
                if session.is_closing()
                    || session.notice() == DiagnosticSessionNotice::OperationFailed =>
            {
                closure_status(&cause, session.phase())
            }
            _ => cause,
        };
    }
    notice_status(session.notice())
}

fn begin_native_shutdown(session: &mut DiagnosticSession) -> Option<String> {
    session.begin_shutdown();
    (!session.close_ready()).then(|| native_session_status(session))
}

/// Report the cleanup phase without replacing the original diagnostic cause.
fn closure_status(base: &str, phase: DiagnosticSessionPhase) -> String {
    match phase {
        DiagnosticSessionPhase::Disconnecting => {
            format!("{base} Disconnecting the adapter session…")
        }
        DiagnosticSessionPhase::Stopping => {
            format!("{base} Stopping the native worker…")
        }
        DiagnosticSessionPhase::Disconnected => format!("{base} Session closed."),
        _ => base.to_owned(),
    }
}

fn failure_status(failure: DiagnosticSessionFailure) -> String {
    match failure {
        DiagnosticSessionFailure::ConnectionFailed => {
            "Adapter connection failed; ECU communication was not established.".into()
        }
        DiagnosticSessionFailure::InvalidConnection => {
            "Adapter connection request was rejected; validate the selection again.".into()
        }
        DiagnosticSessionFailure::AdapterUnavailable => {
            "Selected adapter is no longer available.".into()
        }
        DiagnosticSessionFailure::Disconnected => {
            "Adapter is disconnected; probe capabilities before reading.".into()
        }
        DiagnosticSessionFailure::ProbeRequired => {
            "Capability probe required; no diagnostic result was accepted.".into()
        }
        DiagnosticSessionFailure::UnsupportedProtocol => {
            "Native reads support classic CAN only.".into()
        }
        DiagnosticSessionFailure::UnsupportedMeasurement => {
            "This ECU did not report the measurement as supported.".into()
        }
        DiagnosticSessionFailure::UnresolvedLiveScale => {
            "Measurement is unavailable until its ECU-specific scale is verified.".into()
        }
        DiagnosticSessionFailure::NoData => {
            "Adapter or ECU reported NO DATA; no zero value was recorded.".into()
        }
        DiagnosticSessionFailure::TransportFailure => {
            "Diagnostic transport failed; the result was discarded.".into()
        }
        DiagnosticSessionFailure::NegativeResponse { source, code } => format!(
            "{} returned a negative response (code 0x{code:02X}); result discarded.",
            diagnostic_view::source_text(source)
        ),
        DiagnosticSessionFailure::UnexpectedSource(source) => format!(
            "Unexpected ECU {}; response rejected.",
            diagnostic_view::source_text(source)
        ),
        DiagnosticSessionFailure::UnexpectedService {
            source,
            expected,
            actual,
        } => format!(
            "{} returned service 0x{actual:02X}; expected 0x{expected:02X}. Response rejected.",
            diagnostic_view::source_text(source)
        ),
        DiagnosticSessionFailure::InvalidPayload(source) => format!(
            "{} response payload failed validation; result discarded.",
            diagnostic_view::source_text(source)
        ),
        DiagnosticSessionFailure::InvalidResponse => {
            "Diagnostic response could not be validated; result discarded.".into()
        }
        DiagnosticSessionFailure::TimedOut => {
            "Diagnostic operation timed out; result discarded.".into()
        }
        DiagnosticSessionFailure::WorkerUnavailable => {
            "Native diagnostic worker unavailable; no result is current.".into()
        }
        DiagnosticSessionFailure::WorkerBusy => "Native diagnostic worker was busy.".into(),
        DiagnosticSessionFailure::RequestLimitReached => {
            "Diagnostic request limit reached; reconnect required.".into()
        }
        DiagnosticSessionFailure::StaleResponse => "Late or mismatched response discarded.".into(),
    }
}

fn notice_status(notice: DiagnosticSessionNotice) -> String {
    match notice {
        DiagnosticSessionNotice::Idle | DiagnosticSessionNotice::Disconnected => {
            "Native session: disconnected; no vehicle communication observed".into()
        }
        DiagnosticSessionNotice::Connecting => {
            "Connecting to the selected adapter; ECU communication is not verified".into()
        }
        DiagnosticSessionNotice::ConnectedNeedsProbe => {
            "Adapter configured; ECU communication is not verified. Probe explicitly.".into()
        }
        DiagnosticSessionNotice::Probing => "Reading protocol and PID capabilities once…".into(),
        DiagnosticSessionNotice::ProbeComplete => {
            "Capability responses observed; this does not guarantee current vehicle liveness".into()
        }
        DiagnosticSessionNotice::ProtocolUnsupported => {
            "Capability responses observed; native live reads support classic CAN only".into()
        }
        DiagnosticSessionNotice::Reading => "Waiting for the requested read-only response…".into(),
        DiagnosticSessionNotice::ReadComplete => {
            "Response observed; probe again before another read. This is not a complete vehicle health report".into()
        }
        DiagnosticSessionNotice::Disconnecting | DiagnosticSessionNotice::CleaningUp => {
            "Closing adapter session and clearing observed results…".into()
        }
        DiagnosticSessionNotice::OperationFailed => {
            "Operation failed; results cleared and the adapter session is closed".into()
        }
        DiagnosticSessionNotice::Cancelling => {
            "Cancelling the operation and closing the adapter session…".into()
        }
        DiagnosticSessionNotice::WaitingForShutdown => {
            "Stopping the native worker before closing; please wait…".into()
        }
        DiagnosticSessionNotice::WorkerUnavailable => {
            "Native diagnostic worker unavailable; no result is current".into()
        }
    }
}

fn has_port_targets(inventory: &Option<SerialPortInventory>) -> bool {
    inventory
        .as_ref()
        .is_some_and(|inventory| !inventory.names().is_empty())
}

fn native_view_options(
    inventory: &Option<SerialPortInventory>,
    scan_pending: bool,
    scanning_enabled: bool,
) -> NativeViewOptions {
    NativeViewOptions {
        ports_available: has_port_targets(inventory),
        scan_pending,
        scanning_enabled,
    }
}

fn with_observation_age(mut detail: String, observed_at: Option<Instant>, now: Instant) -> String {
    if let Some(observed_at) = observed_at {
        let seconds = now.saturating_duration_since(observed_at).as_secs();
        let unit = if seconds == 1 { "second" } else { "seconds" };
        detail.push_str(&format!("\nResponse batch completed {seconds} {unit} ago"));
    }
    detail
}

fn session_error_status(error: DiagnosticSessionError) -> &'static str {
    match error {
        DiagnosticSessionError::InvalidState => "Request rejected in the current session state",
        DiagnosticSessionError::Busy => "Native diagnostic worker is busy",
        DiagnosticSessionError::WorkerUnavailable => "Native diagnostic worker unavailable",
        DiagnosticSessionError::SequenceExhausted => {
            "Session request limit reached; reconnect required"
        }
        DiagnosticSessionError::MissingCapabilitySnapshot => "Probe capabilities before reading",
        DiagnosticSessionError::CapabilityProbeRequired => {
            "Probe capabilities again before another read"
        }
        DiagnosticSessionError::UnsupportedProtocol => "Native live reads support classic CAN only",
        DiagnosticSessionError::UnsupportedMeasurement => {
            "Measurement was not reported as supported"
        }
        DiagnosticSessionError::UnresolvedLiveScale => {
            "Measurement is unavailable until its ECU-specific scale is verified"
        }
        DiagnosticSessionError::UnsupportedReadiness => {
            "No responding ECU reported readiness PID 01 as supported"
        }
    }
}

fn dtc_service_at(index: i32) -> Option<DtcService> {
    match index {
        0 => Some(DtcService::Confirmed),
        1 => Some(DtcService::Pending),
        2 => Some(DtcService::Permanent),
        _ => None,
    }
}

fn render_preferences(
    ui: &PreviewWindow,
    store: Option<&PreferencesStore>,
    allow_import: bool,
    unit_preferences: &Cell<UnitPreferences>,
) {
    let Some(store) = store else {
        unit_preferences.set(UnitPreferences::default());
        ui.set_preferences_import_available(false);
        ui.set_preferences_backup_available(false);
        ui.set_preferences_status("Preference storage is unavailable".into());
        return;
    };

    ui.set_preferences_import_available(allow_import);
    ui.set_preferences_backup_available(store.backup_available().unwrap_or(false));
    let status = match store.load() {
        Ok(Some(preferences)) => {
            unit_preferences.set(preferences.native_unit_preferences());
            preferences.summary()
        }
        Ok(None) => {
            unit_preferences.set(UnitPreferences::default());
            "No imported preference snapshot is stored".to_owned()
        }
        Err(PreferencesError::CorruptSavedState) => {
            unit_preferences.set(UnitPreferences::default());
            "Saved preferences are corrupt; existing files were preserved. Restore a valid backup if available.".to_owned()
        }
        Err(_) => {
            unit_preferences.set(UnitPreferences::default());
            "Could not read the saved preference snapshot".to_owned()
        }
    };
    ui.set_preferences_status(status.into());
}

fn preferences_error_status(error: PreferencesError) -> String {
    format!("Preference operation failed: {error}")
}

#[derive(Clone, Copy)]
struct NativeViewOptions {
    ports_available: bool,
    scan_pending: bool,
    scanning_enabled: bool,
}

fn render_native_session(
    ui: &PreviewWindow,
    session: &DiagnosticSession,
    has_target: bool,
    demo_active: bool,
    options: NativeViewOptions,
    unit_preferences: UnitPreferences,
) {
    let NativeViewOptions {
        ports_available,
        scan_pending,
        scanning_enabled,
    } = options;
    let now = Instant::now();
    let phase = session.phase();
    let active = phase != DiagnosticSessionPhase::Disconnected || session.is_closing();
    let supported = session
        .capabilities()
        .map(diagnostic_view::supported_live_pids)
        .unwrap_or_default();
    let mut names = vec![SharedString::from(
        "Select a reported-supported measurement",
    )];
    names.extend(
        supported
            .iter()
            .map(|&pid| SharedString::from(diagnostic_view::live_pid_label(pid))),
    );
    ui.set_live_names(ModelRc::new(VecModel::from(names)));
    let selected_index = usize::try_from(ui.get_live_index()).ok();
    if session.capabilities().is_none()
        || selected_index.is_none_or(|index| index > supported.len())
    {
        ui.set_live_index(0);
    }
    ui.set_native_active(active);
    ui.set_native_status(native_session_status(session).into());
    ui.set_capability_detail(
        with_observation_age(
            session
                .capabilities()
                .map(diagnostic_view::observed_capability_detail)
                .unwrap_or_default(),
            session.capabilities_observed_at(),
            now,
        )
        .into(),
    );
    ui.set_live_detail(
        with_observation_age(
            session
                .live_read()
                .map(|read| diagnostic_view::observed_live_detail(read, unit_preferences))
                .unwrap_or_default(),
            session.live_observed_at(),
            now,
        )
        .into(),
    );
    let selected_pid = ui.get_live_index().checked_sub(1).and_then(|index| {
        session
            .capabilities()
            .and_then(|snapshot| diagnostic_view::live_pid_at(snapshot, index))
    });
    let chart = diagnostic_view::observed_live_chart(
        session.live_history(),
        selected_pid,
        now,
        unit_preferences,
    );
    ui.set_live_chart_detail(chart.instruction.into());
    ui.set_live_trends(ModelRc::new(VecModel::from(
        chart
            .series
            .into_iter()
            .map(|series| LiveTrend {
                source: series.source.into(),
                summary: series.summary.into(),
                commands: series.commands.into(),
            })
            .collect::<Vec<_>>(),
    )));
    ui.set_native_dtc_detail(
        with_observation_age(
            session
                .dtc_read()
                .map(diagnostic_view::observed_dtc_detail)
                .unwrap_or_default(),
            session.dtc_observed_at(),
            now,
        )
        .into(),
    );
    ui.set_readiness_detail(
        with_observation_age(
            session
                .readiness_read()
                .map(diagnostic_view::observed_readiness_detail)
                .unwrap_or_default(),
            session.readiness_observed_at(),
            now,
        )
        .into(),
    );
    let vin_read = session.vin_read();
    ui.set_vin_result_present(vin_read.is_some());
    ui.set_vin_no_data(vin_read.is_some_and(|read| read.status() == VinReadStatus::NoData));
    ui.set_vin_replies(ModelRc::new(VecModel::from(
        vin_read
            .into_iter()
            .flat_map(|read| read.replies())
            .map(|reply| EcuVinRow {
                source: diagnostic_view::source_text(reply.source()).into(),
                value: reply.vin().as_str().into(),
            })
            .collect::<Vec<_>>(),
    )));
    ui.set_vin_missing_sources(ModelRc::new(VecModel::from(
        vin_read
            .into_iter()
            .flat_map(|read| read.missing_sources())
            .copied()
            .map(|source| SharedString::from(diagnostic_view::source_text(source)))
            .collect::<Vec<_>>(),
    )));
    if let Some(observed_at) = session.vin_observed_at() {
        let age_seconds = now.saturating_duration_since(observed_at).as_secs();
        ui.set_vin_age_value(age_seconds.to_string().into());
        ui.set_vin_age_singular(age_seconds == 1);
    } else {
        ui.set_vin_age_value("".into());
        ui.set_vin_age_singular(false);
    }
    ui.set_connection_ready(has_target && session.can_connect() && !demo_active);
    ui.set_probe_available(session.can_probe());
    ui.set_live_selection_available(
        supported
            .first()
            .is_some_and(|pid| session.can_read_live(*pid)),
    );
    ui.set_live_read_available(selected_pid.is_some_and(|pid| session.can_read_live(pid)));
    ui.set_dtc_read_available(session.can_read_dtcs());
    ui.set_readiness_read_available(session.can_read_readiness());
    ui.set_vin_read_available(session.can_read_vin());
    ui.set_disconnect_available(session.can_disconnect());
    ui.set_cancel_available(session.can_cancel());
    ui.set_selection_available(ports_available && session.can_connect());
    ui.set_port_scan_available(scanning_enabled && !scan_pending && session.can_connect());
}

// Refresh even if a rejected reply changed the visible request state.
fn accept_completion(state: &mut PreviewSession, reply: Completion, now: Instant) -> bool {
    let previous = state.rpm_text();
    let expired = state.expire(now);
    let accepted = state.complete(reply.ticket, reply.sample, now);
    expired || accepted || state.rpm_text() != previous
}

#[derive(Debug, PartialEq, Eq)]
enum WorkerEvent {
    Unchanged,
    Changed,
    Disconnected,
}

fn handle_worker_event(
    state: &mut PreviewSession,
    result: Result<Completion, TryRecvError>,
    now: Instant,
) -> WorkerEvent {
    match result {
        Ok(reply) => {
            if accept_completion(state, reply, now) {
                WorkerEvent::Changed
            } else {
                WorkerEvent::Unchanged
            }
        }
        Err(TryRecvError::Empty) => WorkerEvent::Unchanged,
        Err(TryRecvError::Disconnected) => {
            state.stop();
            WorkerEvent::Disconnected
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Dispatch {
    Submitted,
    NotReady,
    Busy,
    Disconnected,
    RequestFailed,
}

fn dispatch_sample(
    state: &mut PreviewSession,
    now: Instant,
    submit: impl FnOnce(Permit) -> Result<(), TrySendError<Permit>>,
) -> Dispatch {
    if !state.can_request() {
        return Dispatch::NotReady;
    }
    let Some(permit) = state.request(now).and_then(|ticket| state.permit(ticket)) else {
        state.stop();
        return Dispatch::RequestFailed;
    };
    let ticket = permit.ticket();
    match submit(permit) {
        Ok(()) => Dispatch::Submitted,
        Err(TrySendError::Full(_)) => {
            state.cancel(ticket);
            Dispatch::Busy
        }
        Err(TrySendError::Disconnected(_)) => {
            state.stop();
            Dispatch::Disconnected
        }
    }
}

fn dispatch_feedback(dispatch: &Dispatch) -> Option<&'static str> {
    match dispatch {
        Dispatch::Submitted => Some("Sample requested"),
        Dispatch::NotReady => None,
        Dispatch::Busy => Some("Demo worker busy; request again"),
        Dispatch::Disconnected => Some("Demo worker unavailable"),
        Dispatch::RequestFailed => Some("Could not start sample request"),
    }
}

fn stopped_demo_feedback(worker_available: bool) -> &'static str {
    if worker_available {
        "Demo stopped"
    } else {
        "Demo worker unavailable"
    }
}

fn request_demo_sample(
    ui: &PreviewWindow,
    state: &mut PreviewSession,
    worker_slot: &mut Option<DemoWorker>,
) {
    let Some(worker) = worker_slot.as_ref() else {
        state.stop();
        ui.set_demo_available(false);
        ui.set_demo_status("Demo worker unavailable".into());
        return;
    };
    let dispatch = dispatch_sample(state, Instant::now(), |permit| worker.submit(permit));
    if dispatch == Dispatch::Disconnected {
        worker_slot.take();
        ui.set_demo_available(false);
    }
    if let Some(feedback) = dispatch_feedback(&dispatch) {
        ui.set_demo_status(feedback.into());
    }
}

#[derive(Clone, Copy, Debug)]
enum SmokePhase {
    WorkerProbe(u64),
    WorkerLive(u64),
    WorkerDtcs(u64),
    WorkerVin(u64),
    WorkerShutdown,
    Startup,
    FirstSample,
    RepeatSample,
    Stopped(Instant),
    RestartSample,
    AwaitStale,
}

#[derive(Clone, Copy)]
struct SmokeFailureContext {
    phase: SmokePhase,
    started: Instant,
    phase_started: Instant,
}
const SMOKE_DEADLINE: Duration = Duration::from_secs(25);

fn smoke_idle(ui: &PreviewWindow) -> bool {
    !ui.get_demo_active()
        && !ui.get_sample_available()
        && ui.get_rpm_text().as_str() == "Unavailable"
        && ui.get_sample_identity().is_empty()
        && ui.get_diagnostic_preview().is_empty()
        && ui.get_sensor_index() == -1
        && ui.get_sensor_detail().is_empty()
        && ui.get_dtc_detail().is_empty()
}

fn smoke_pending(ui: &PreviewWindow) -> bool {
    ui.get_demo_active()
        && !ui.get_sample_available()
        && ui.get_rpm_text().as_str() == "Waiting for sample"
        && ui.get_sample_identity().is_empty()
}

fn smoke_sample(ui: &PreviewWindow, sequence: u64) -> bool {
    ui.get_demo_active()
        && ui.get_sample_available()
        && ui.get_rpm_text().as_str() == "1726 rpm (synthetic)"
        && ui.get_sample_identity().as_str() == format!("Synthetic sample #{sequence}").as_str()
        && ui.get_diagnostic_preview().contains("CAN 7E8: 0 km/h")
        && ui
            .get_diagnostic_preview()
            .contains("CAN 7E8: Load=no, Coolant=no, RPM=yes, Speed=yes")
        && ui
            .get_diagnostic_preview()
            .contains("CAN 7E9: Load=no, Coolant=no, RPM=no, Speed=yes")
}

fn smoke_stale(ui: &PreviewWindow) -> bool {
    ui.get_demo_active()
        && ui.get_sample_available()
        && ui.get_rpm_text().as_str() == "Stale sample — request again"
        && ui.get_sample_identity().is_empty()
}

fn report_smoke_failure(
    reason: &str,
    phase: SmokePhase,
    started: Instant,
    phase_started: Instant,
    now: Instant,
    ui: Option<&PreviewWindow>,
) {
    let elapsed_ms = now.saturating_duration_since(started).as_millis();
    let phase_elapsed_ms = now.saturating_duration_since(phase_started).as_millis();
    let Some(ui) = ui else {
        eprintln!(
            "Native window smoke failed: reason={reason}; phase={phase:?}; elapsed_ms={elapsed_ms}; phase_elapsed_ms={phase_elapsed_ms}; window=unavailable"
        );
        return;
    };

    eprintln!(
        "Native window smoke failed: reason={reason}; phase={phase:?}; elapsed_ms={elapsed_ms}; phase_elapsed_ms={phase_elapsed_ms}; visible={}; demo_available={}; core_status={:?}; demo_active={}; sample_available={}; rpm={:?}; demo_status={:?}",
        ui.window().is_visible(),
        ui.get_demo_available(),
        ui.get_core_status().as_str(),
        ui.get_demo_active(),
        ui.get_sample_available(),
        ui.get_rpm_text().as_str(),
        ui.get_demo_status().as_str(),
    );
}

fn quit_smoke_event_loop(passed: &Cell<bool>) {
    if let Err(error) = slint::quit_event_loop() {
        passed.set(false);
        eprintln!("Window smoke shutdown failed: {error}");
    }
}

// Exercise the actual generated callbacks and worker using the real event loop.
// No physical connection, port enumeration or keyboard/mouse input.
fn smoke_diagnostic_details(ui: &PreviewWindow) -> bool {
    ui.invoke_inspect_sensor(0);
    let rpm_ok = ui.get_sensor_index() == 0
        && ui.get_sensor_detail().as_str()
            == "SYNTHETIC recorded RPM support: CAN 7E8=yes, CAN 7E9=no";
    ui.invoke_inspect_sensor(-1);
    let invalid_sensor_clears = ui.get_sensor_index() == -1 && ui.get_sensor_detail().is_empty();
    ui.invoke_inspect_sensor(1);
    let speed_ok = ui.get_sensor_index() == 1
        && ui.get_sensor_detail().as_str()
            == "SYNTHETIC recorded Speed support: CAN 7E8=yes, CAN 7E9=yes";

    ui.invoke_inspect_dtc(0);
    let confirmed = ui.get_dtc_detail();
    let confirmed_ok = confirmed.contains("Confirmed DTCs")
        && confirmed.contains("CAN 7E8: P143C")
        && confirmed.contains("CAN 7E9: no reply");
    ui.invoke_inspect_dtc(1);
    let pending = ui.get_dtc_detail();
    let pending_ok = pending.contains("Pending DTCs")
        && pending.contains("CAN 7E8: Zero codes reported")
        && pending.contains("CAN 7E9: P143C");
    ui.invoke_inspect_dtc(-1);
    let invalid_dtc_clears = ui.get_dtc_detail().is_empty();
    ui.invoke_inspect_dtc(2);
    let permanent = ui.get_dtc_detail();
    let permanent_ok = permanent.contains("Permanent DTCs")
        && permanent.contains("CAN 7E9: Zero codes reported")
        && permanent.contains("CAN 7E8: no reply");

    rpm_ok
        && invalid_sensor_clears
        && speed_ok
        && confirmed_ok
        && pending_ok
        && invalid_dtc_clears
        && permanent_ok
}

fn native_worker_smoke_step(
    phase: SmokePhase,
    native: &RefCell<DiagnosticWorker>,
    ui: &PreviewWindow,
) -> Result<Option<SmokePhase>, String> {
    if !smoke_idle(ui) {
        return Err("diagnostic worker changed the disconnected demo UI".to_owned());
    }

    match phase {
        SmokePhase::WorkerProbe(sequence) => {
            let result = { native.borrow_mut().poll() };
            let completion = match result {
                Ok(None) => return Ok(Some(phase)),
                Ok(Some(completion)) => completion,
                Err(error) => return Err(format!("offline capability probe failed: {error:?}")),
            };
            if completion.sequence != sequence
                || !matches!(
                    completion.result,
                    DiagnosticResult::Probe(Err(NativeReadError::Disconnected))
                )
            {
                return Err("offline capability probe did not report Disconnected".to_owned());
            }
            let submitted = {
                native
                    .borrow_mut()
                    .submit(DiagnosticRequest::ReadLive(LivePid::EngineSpeed))
            };
            let sequence =
                submitted.map_err(|error| format!("offline RPM request failed: {error:?}"))?;
            Ok(Some(SmokePhase::WorkerLive(sequence)))
        }
        SmokePhase::WorkerLive(sequence) => {
            let result = { native.borrow_mut().poll() };
            let completion = match result {
                Ok(None) => return Ok(Some(phase)),
                Ok(Some(completion)) => completion,
                Err(error) => return Err(format!("offline RPM request failed: {error:?}")),
            };
            if completion.sequence != sequence
                || !matches!(
                    completion.result,
                    DiagnosticResult::Live(Err(NativeReadError::Disconnected))
                )
            {
                return Err("offline RPM request did not report Disconnected".to_owned());
            }
            let submitted = {
                native
                    .borrow_mut()
                    .submit(DiagnosticRequest::ReadDtcs(DtcService::Confirmed))
            };
            let sequence = submitted
                .map_err(|error| format!("offline confirmed DTC request failed: {error:?}"))?;
            Ok(Some(SmokePhase::WorkerDtcs(sequence)))
        }
        SmokePhase::WorkerDtcs(sequence) => {
            let result = { native.borrow_mut().poll() };
            let completion = match result {
                Ok(None) => return Ok(Some(phase)),
                Ok(Some(completion)) => completion,
                Err(error) => {
                    return Err(format!("offline confirmed DTC request failed: {error:?}"))
                }
            };
            if completion.sequence != sequence
                || !matches!(
                    completion.result,
                    DiagnosticResult::Dtcs(Err(NativeReadError::Disconnected))
                )
            {
                return Err("offline confirmed DTC request did not report Disconnected".to_owned());
            }
            let submitted = { native.borrow_mut().submit(DiagnosticRequest::ReadVin) };
            let sequence =
                submitted.map_err(|error| format!("offline VIN request failed: {error:?}"))?;
            Ok(Some(SmokePhase::WorkerVin(sequence)))
        }
        SmokePhase::WorkerVin(sequence) => {
            let result = { native.borrow_mut().poll() };
            let completion = match result {
                Ok(None) => return Ok(Some(phase)),
                Ok(Some(completion)) => completion,
                Err(error) => return Err(format!("offline VIN request failed: {error:?}")),
            };
            if completion.sequence != sequence
                || !matches!(
                    completion.result,
                    DiagnosticResult::Vin(Err(NativeReadError::Disconnected))
                )
            {
                return Err("offline VIN request did not report Disconnected".to_owned());
            }
            native.borrow_mut().begin_shutdown();
            Ok(Some(SmokePhase::WorkerShutdown))
        }
        SmokePhase::WorkerShutdown => {
            let result = { native.borrow_mut().poll_shutdown() };
            match result {
                Ok(false) => Ok(Some(phase)),
                Ok(true) => Ok(Some(SmokePhase::Startup)),
                Err(error) => Err(format!("diagnostic worker shutdown failed: {error}")),
            }
        }
        _ => Ok(None),
    }
}

fn fail_window_smoke(
    reason: &str,
    context: SmokeFailureContext,
    now: Instant,
    ui: Option<&PreviewWindow>,
    native: &RefCell<DiagnosticWorker>,
    passed: &Cell<bool>,
) {
    passed.set(false);
    native.borrow_mut().begin_shutdown();
    report_smoke_failure(
        reason,
        context.phase,
        context.started,
        context.phase_started,
        now,
        ui,
    );
    quit_smoke_event_loop(passed);
}

// Exercise disconnected native requests and synthetic UI callbacks using the event loop.
// No connection request, host port discovery or vehicle command is made.
fn start_window_smoke(
    ui: &PreviewWindow,
    timer: &Timer,
    passed: Rc<Cell<bool>>,
    runtime_paths: RuntimePaths,
) -> std::io::Result<()> {
    let started = Instant::now();
    let mut native_worker = DiagnosticWorker::spawn_with_runtime_paths(runtime_paths)?;
    let sequence = native_worker
        .submit(DiagnosticRequest::Probe)
        .map_err(|error| {
            std::io::Error::other(format!(
                "offline capability probe submission failed: {error:?}"
            ))
        })?;
    let native = RefCell::new(native_worker);
    let weak = ui.as_weak();
    let deadline = started + SMOKE_DEADLINE;
    let phase = Cell::new(SmokePhase::WorkerProbe(sequence));
    let phase_started = Cell::new(started);

    timer.start(TimerMode::Repeated, Duration::from_millis(50), move || {
        let now = Instant::now();
        let current = phase.get();
        let Some(ui) = weak.upgrade() else {
            fail_window_smoke(
                "window handle was dropped",
                SmokeFailureContext {
                    phase: current,
                    started,
                    phase_started: phase_started.get(),
                },
                now,
                None,
                &native,
                &passed,
            );
            return;
        };
        if now >= deadline {
            fail_window_smoke(
                "overall deadline expired",
                SmokeFailureContext {
                    phase: current,
                    started,
                    phase_started: phase_started.get(),
                },
                now,
                Some(&ui),
                &native,
                &passed,
            );
            return;
        }
        if !ui.get_demo_available()
            || ui.get_core_status().as_str() != "Core: initialized, disconnected"
        {
            fail_window_smoke(
                "core or synthetic demo worker unavailable",
                SmokeFailureContext {
                    phase: current,
                    started,
                    phase_started: phase_started.get(),
                },
                now,
                Some(&ui),
                &native,
                &passed,
            );
            return;
        }

        let mut next = current;
        match current {
            SmokePhase::WorkerProbe(_)
            | SmokePhase::WorkerLive(_)
            | SmokePhase::WorkerDtcs(_)
            | SmokePhase::WorkerVin(_)
            | SmokePhase::WorkerShutdown => match native_worker_smoke_step(current, &native, &ui) {
                Ok(Some(next_phase)) => next = next_phase,
                Ok(None) => {
                    fail_window_smoke(
                        "invalid diagnostic worker smoke phase",
                        SmokeFailureContext {
                            phase: current,
                            started,
                            phase_started: phase_started.get(),
                        },
                        now,
                        Some(&ui),
                        &native,
                        &passed,
                    );
                    return;
                }
                Err(reason) => {
                    fail_window_smoke(
                        &reason,
                        SmokeFailureContext {
                            phase: current,
                            started,
                            phase_started: phase_started.get(),
                        },
                        now,
                        Some(&ui),
                        &native,
                        &passed,
                    );
                    return;
                }
            },
            SmokePhase::Startup if !ui.window().is_visible() => {}
            SmokePhase::Startup if smoke_idle(&ui) => {
                ui.invoke_toggle_demo();
                if smoke_pending(&ui) {
                    next = SmokePhase::FirstSample;
                } else {
                    fail_window_smoke(
                        "synthetic demo did not start with a pending sample",
                        SmokeFailureContext {
                            phase: current,
                            started,
                            phase_started: phase_started.get(),
                        },
                        now,
                        Some(&ui),
                        &native,
                        &passed,
                    );
                    return;
                }
            }
            SmokePhase::FirstSample if !ui.window().is_visible() || smoke_pending(&ui) => {}
            SmokePhase::FirstSample if smoke_sample(&ui, 1) => {
                if !smoke_diagnostic_details(&ui) {
                    fail_window_smoke(
                        "synthetic sensor or DTC details did not match the fixture",
                        SmokeFailureContext {
                            phase: current,
                            started,
                            phase_started: phase_started.get(),
                        },
                        now,
                        Some(&ui),
                        &native,
                        &passed,
                    );
                    return;
                }
                ui.invoke_request_sample();
                if smoke_pending(&ui) {
                    next = SmokePhase::RepeatSample;
                } else {
                    fail_window_smoke(
                        "repeat synthetic sample did not become pending",
                        SmokeFailureContext {
                            phase: current,
                            started,
                            phase_started: phase_started.get(),
                        },
                        now,
                        Some(&ui),
                        &native,
                        &passed,
                    );
                    return;
                }
            }
            SmokePhase::RepeatSample if !ui.window().is_visible() || smoke_pending(&ui) => {}
            SmokePhase::RepeatSample if smoke_sample(&ui, 2) => {
                ui.invoke_request_sample();
                if !smoke_pending(&ui) {
                    fail_window_smoke(
                        "third synthetic request did not become pending before cancellation",
                        SmokeFailureContext {
                            phase: current,
                            started,
                            phase_started: phase_started.get(),
                        },
                        now,
                        Some(&ui),
                        &native,
                        &passed,
                    );
                    return;
                }
                ui.invoke_toggle_demo();
                if !smoke_idle(&ui) {
                    fail_window_smoke(
                        "cancelling the third synthetic request did not clear the session",
                        SmokeFailureContext {
                            phase: current,
                            started,
                            phase_started: phase_started.get(),
                        },
                        now,
                        Some(&ui),
                        &native,
                        &passed,
                    );
                    return;
                }
                ui.invoke_inspect_sensor(0);
                ui.invoke_inspect_dtc(0);
                if ui.get_sensor_detail().is_empty()
                    && ui.get_dtc_detail().is_empty()
                    && ui.get_sensor_index() == -1
                {
                    next = SmokePhase::Stopped(now);
                } else {
                    fail_window_smoke(
                        "stopping the synthetic session retained diagnostic details",
                        SmokeFailureContext {
                            phase: current,
                            started,
                            phase_started: phase_started.get(),
                        },
                        now,
                        Some(&ui),
                        &native,
                        &passed,
                    );
                    return;
                }
            }
            SmokePhase::Stopped(stopped)
                if ui.window().is_visible()
                    && smoke_idle(&ui)
                    && ui.get_demo_status().as_str() == "Demo stopped" =>
            {
                if now
                    .checked_duration_since(stopped)
                    .is_some_and(|age| age >= Duration::from_millis(250))
                {
                    ui.invoke_toggle_demo();
                    if smoke_pending(&ui) {
                        next = SmokePhase::RestartSample;
                    } else {
                        fail_window_smoke(
                            "synthetic demo restart did not become pending",
                            SmokeFailureContext {
                                phase: current,
                                started,
                                phase_started: phase_started.get(),
                            },
                            now,
                            Some(&ui),
                            &native,
                            &passed,
                        );
                        return;
                    }
                }
            }
            SmokePhase::RestartSample if !ui.window().is_visible() || smoke_pending(&ui) => {}
            SmokePhase::RestartSample if smoke_sample(&ui, 1) => {
                next = SmokePhase::AwaitStale;
            }
            SmokePhase::AwaitStale if !ui.window().is_visible() || smoke_sample(&ui, 1) => {}
            SmokePhase::AwaitStale if smoke_stale(&ui) => {
                ui.invoke_toggle_demo();
                if smoke_idle(&ui) && ui.get_demo_status().as_str() == "Demo stopped" {
                    passed.set(true);
                    quit_smoke_event_loop(&passed);
                } else {
                    fail_window_smoke(
                        "stale sample shutdown postcondition failed",
                        SmokeFailureContext {
                            phase: current,
                            started,
                            phase_started: phase_started.get(),
                        },
                        now,
                        Some(&ui),
                        &native,
                        &passed,
                    );
                }
                return;
            }
            _ => {}
        }

        if std::mem::discriminant(&current) != std::mem::discriminant(&next) {
            phase_started.set(now);
        }
        phase.set(next);
    });
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let smoke = std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--smoke-test");
    let runtime_paths = RuntimePaths::for_current_user(resolve_resource_data_dir()?)?;
    if !smoke {
        runtime_paths.ensure_app_data_dir()?;
    }
    let ui = PreviewWindow::new()?;
    let preferences_store = Rc::new(if smoke {
        None
    } else {
        PreferencesStore::for_current_user().ok()
    });
    let stored_language = if smoke {
        Ok(None)
    } else if let Some(store) = preferences_store.as_ref().as_ref() {
        store.load_ui_language()
    } else {
        Err(PreferencesError::StorageUnavailable)
    };
    let (initial_language, initial_status) = match stored_language {
        Ok(Some(language)) => (language, None),
        Ok(None) => (UiLanguage::English, None),
        Err(error) => (UiLanguage::English, Some(language_load_status(error))),
    };
    let (active_at_start, startup_status) = match apply_ui_language(&ui, initial_language) {
        Ok(()) => (initial_language, initial_status),
        Err(error) if initial_language == UiLanguage::PortuguesePortugal && !smoke => {
            apply_ui_language(&ui, UiLanguage::English)?;
            eprintln!("Saved PT-PT translation unavailable; using English: {error}");
            (
                UiLanguage::English,
                Some("Saved language is unavailable; English is active."),
            )
        }
        Err(error) => return Err(Box::new(error)),
    };
    let active_language = Rc::new(Cell::new(active_at_start));
    ui.set_language_status(startup_status.unwrap_or("").into());
    let unit_preferences = Rc::new(Cell::new(UnitPreferences::default()));
    render_preferences(
        &ui,
        preferences_store.as_ref().as_ref(),
        !smoke,
        &unit_preferences,
    );
    let core = OBD::new_with_runtime_paths(runtime_paths.clone());
    ui.set_core_status(core_status(&core).into());
    let state = Rc::new(RefCell::new(PreviewSession::default()));
    let (worker, thread) = DemoWorker::spawn()?;
    // Explicitly close both channels after the event loop, even if the UI
    // retains callback closures until component destruction.
    let worker = Rc::new(RefCell::new(Some(worker)));
    ui.set_demo_available(true);
    let weak = ui.as_weak();
    let callback_active_language = Rc::clone(&active_language);
    let callback_preferences_store = Rc::clone(&preferences_store);
    ui.on_select_language(move |index| {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        let Some(language) = UiLanguage::from_index(index) else {
            ui.set_language_index(callback_active_language.get().index());
            return;
        };
        match apply_ui_language(&ui, language) {
            Ok(()) => {
                callback_active_language.set(language);
                let saved = callback_preferences_store
                    .as_ref()
                    .as_ref()
                    .is_some_and(|store| store.save_ui_language(language).is_ok());
                ui.set_language_status(
                    if saved {
                        language.selected_status()
                    } else {
                        language.temporary_status()
                    }
                    .into(),
                );
            }
            Err(error) => {
                let active = callback_active_language.get();
                ui.set_language_index(active.index());
                ui.set_language_status(active.failed_status().into());
                eprintln!("Slint translation selection failed: {error}");
            }
        }
    });
    if smoke {
        verify_bundled_translation(
            &ui,
            UiLanguage::PortuguesePortugal,
            "Pré-visualização da aplicação nativa",
            "Idioma",
        )?;
        verify_bundled_translation(
            &ui,
            UiLanguage::English,
            "Native desktop migration preview",
            "Language",
        )?;
        ui.set_language_status(SharedString::default());
    }
    let choices = diagnostic_view::synthetic_sensor_choices();
    let mut names = vec![SharedString::from("Select a recorded sensor")];
    names.extend(
        choices
            .iter()
            .map(|choice| SharedString::from(choice.label)),
    );
    ui.set_sensor_names(ModelRc::new(VecModel::from(names)));
    let weak = ui.as_weak();
    ui.on_inspect_sensor(move |index| {
        if let Some(ui) = weak.upgrade() {
            let detail = diagnostic_view::sensor_detail(&choices, ui.get_demo_active(), index);
            ui.set_sensor_index(if detail.is_empty() { -1 } else { index });
            ui.set_sensor_detail(detail.into());
        }
    });
    let weak = ui.as_weak();
    ui.on_inspect_dtc(move |index| {
        if let Some(ui) = weak.upgrade() {
            let detail = diagnostic_view::synthetic_dtc_detail(ui.get_demo_active(), index);
            ui.set_dtc_detail(detail.into());
        }
    });
    render_session(&ui, &state.borrow());

    let weak = ui.as_weak();
    let callback_preferences_store = Rc::clone(&preferences_store);
    let callback_unit_preferences = Rc::clone(&unit_preferences);
    ui.on_import_preferences(move || {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        ui.set_restore_preferences_confirmed(false);
        if !ui.get_preferences_import_available() {
            return;
        }
        let Some(store) = callback_preferences_store.as_ref() else {
            ui.set_preferences_status("Preference storage is unavailable".into());
            return;
        };
        let selected_file = rfd::FileDialog::new()
            .add_filter("JSON preferences", &["json"])
            .pick_file();
        let Some(path) = selected_file else {
            return;
        };
        match store.import_file(&path) {
            Ok(_) => render_preferences(&ui, Some(store), true, &callback_unit_preferences),
            Err(error) => ui.set_preferences_status(preferences_error_status(error).into()),
        }
    });

    let weak = ui.as_weak();
    let callback_preferences_store = Rc::clone(&preferences_store);
    let callback_unit_preferences = Rc::clone(&unit_preferences);
    ui.on_restore_preferences(move || {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        if !ui.get_restore_preferences_confirmed() || !ui.get_preferences_backup_available() {
            return;
        }
        ui.set_restore_preferences_confirmed(false);
        let Some(store) = callback_preferences_store.as_ref() else {
            ui.set_preferences_status("Preference storage is unavailable".into());
            return;
        };
        match store.restore_backup() {
            Ok(_) => render_preferences(&ui, Some(store), true, &callback_unit_preferences),
            Err(error) => {
                render_preferences(&ui, Some(store), true, &callback_unit_preferences);
                ui.set_preferences_status(preferences_error_status(error).into());
            }
        }
    });

    let port_scan = Rc::new(RefCell::new(None::<PortScan>));
    let port_inventory = Rc::new(RefCell::new(None::<SerialPortInventory>));
    let prepared_target = Rc::new(RefCell::new(None::<ConnectionTarget>));
    let native_session = Rc::new(RefCell::new(DiagnosticSession::new_with_runtime_paths(
        runtime_paths.clone(),
    )));
    // Automated window smoke must not access host hardware discovery.
    ui.set_port_scan_available(!smoke);
    let weak = ui.as_weak();
    let callback_scan = Rc::clone(&port_scan);
    let callback_inventory = Rc::clone(&port_inventory);
    let callback_prepared = Rc::clone(&prepared_target);
    let callback_session = Rc::clone(&native_session);
    ui.on_scan_ports(move || {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        let mut pending = callback_scan.borrow_mut();
        if smoke
            || pending.is_some()
            || !ui.get_port_scan_available()
            || !callback_session.borrow().can_connect()
        {
            return;
        }
        // Revoke the old snapshot before a refresh, even if spawning fails.
        callback_prepared.borrow_mut().take();
        callback_inventory.borrow_mut().take();
        ui.set_connection_ready(false);
        ui.set_port_index(-1);
        ui.set_port_names(ModelRc::new(VecModel::<SharedString>::default()));
        ui.set_selection_available(false);
        ui.set_selection_status("No connection target selected".into());
        match PortScan::start() {
            Ok(scan) => {
                *pending = Some(scan);
                ui.set_port_scan_available(false);
                ui.set_port_status("Enumerating serial ports…".into());
            }
            Err(_) => {
                ui.set_port_status("Could not start port discovery".into());
                ui.set_port_scan_available(!smoke);
            }
        }
    });

    let weak = ui.as_weak();
    let callback_inventory = Rc::clone(&port_inventory);
    let callback_prepared = Rc::clone(&prepared_target);
    let callback_session = Rc::clone(&native_session);
    ui.on_prepare_connection(move |port, baud, protocol| {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        callback_prepared.borrow_mut().take();
        if smoke {
            return;
        }
        if !callback_session.borrow().can_connect() {
            ui.set_selection_status(
                "Disconnect the active adapter before selecting another".into(),
            );
            return;
        }
        let inventory = callback_inventory.borrow();
        let target = inventory
            .as_ref()
            .and_then(|inventory| prepare_target(inventory, port, baud, protocol));
        match target {
            Some(target) => {
                ui.set_selection_status(format_target(&target).into());
                *callback_prepared.borrow_mut() = Some(target);
                ui.set_connection_ready(!ui.get_demo_active());
            }
            None => {
                ui.set_selection_status("Invalid or unavailable selection".into());
                ui.set_connection_ready(false);
            }
        }
    });

    let weak = ui.as_weak();
    let callback_prepared = Rc::clone(&prepared_target);
    ui.on_invalidate_connection_selection(move || {
        callback_prepared.borrow_mut().take();
        if let Some(ui) = weak.upgrade() {
            ui.set_connection_ready(false);
        }
    });

    let weak = ui.as_weak();
    let callback_prepared = Rc::clone(&prepared_target);
    let callback_session = Rc::clone(&native_session);
    let callback_inventory = Rc::clone(&port_inventory);
    let callback_scan = Rc::clone(&port_scan);
    let callback_unit_preferences = Rc::clone(&unit_preferences);
    ui.on_connect_adapter(move || {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        let target = callback_prepared.borrow_mut().take();
        let mut session = callback_session.borrow_mut();
        let outcome = match target {
            Some(target) if !ui.get_demo_active() => session.connect(target),
            Some(_) => {
                ui.set_selection_status(
                    "Stop the synthetic demo, then validate the selection again".into(),
                );
                ui.set_connection_ready(false);
                return;
            }
            None => {
                ui.set_selection_status(
                    "Validate the current port selection before connecting".into(),
                );
                ui.set_connection_ready(false);
                return;
            }
        };
        if outcome.is_ok() {
            ui.set_selection_status(
                "Adapter connection requested; ECU communication is not verified".into(),
            );
        }
        let error = outcome.err().map(session_error_status);
        render_native_session(
            &ui,
            &session,
            callback_prepared.borrow().is_some(),
            ui.get_demo_active(),
            native_view_options(
                &callback_inventory.borrow(),
                callback_scan.borrow().is_some(),
                !smoke,
            ),
            callback_unit_preferences.get(),
        );
        if let Some(error) = error {
            ui.set_native_status(error.into());
        }
    });

    let weak = ui.as_weak();
    let callback_session = Rc::clone(&native_session);
    let callback_prepared = Rc::clone(&prepared_target);
    let callback_inventory = Rc::clone(&port_inventory);
    let callback_scan = Rc::clone(&port_scan);
    let callback_unit_preferences = Rc::clone(&unit_preferences);
    ui.on_select_live_pid(move |_| {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        let session = callback_session.borrow();
        render_native_session(
            &ui,
            &session,
            callback_prepared.borrow().is_some(),
            ui.get_demo_active(),
            native_view_options(
                &callback_inventory.borrow(),
                callback_scan.borrow().is_some(),
                !smoke,
            ),
            callback_unit_preferences.get(),
        );
    });

    let weak = ui.as_weak();
    let callback_session = Rc::clone(&native_session);
    let callback_prepared = Rc::clone(&prepared_target);
    let callback_inventory = Rc::clone(&port_inventory);
    let callback_scan = Rc::clone(&port_scan);
    let callback_unit_preferences = Rc::clone(&unit_preferences);
    ui.on_probe_adapter(move || {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        let mut session = callback_session.borrow_mut();
        let error = session.probe().err().map(session_error_status);
        render_native_session(
            &ui,
            &session,
            callback_prepared.borrow().is_some(),
            ui.get_demo_active(),
            native_view_options(
                &callback_inventory.borrow(),
                callback_scan.borrow().is_some(),
                !smoke,
            ),
            callback_unit_preferences.get(),
        );
        if let Some(error) = error {
            ui.set_native_status(error.into());
        }
    });

    let weak = ui.as_weak();
    let callback_session = Rc::clone(&native_session);
    let callback_prepared = Rc::clone(&prepared_target);
    let callback_inventory = Rc::clone(&port_inventory);
    let callback_scan = Rc::clone(&port_scan);
    let callback_unit_preferences = Rc::clone(&unit_preferences);
    ui.on_read_live(move |index| {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        let mut session = callback_session.borrow_mut();
        let pid = index.checked_sub(1).and_then(|index| {
            session
                .capabilities()
                .and_then(|snapshot| diagnostic_view::live_pid_at(snapshot, index))
        });
        let outcome = pid.map_or(Err(DiagnosticSessionError::UnsupportedMeasurement), |pid| {
            session.read_live(pid)
        });
        let error = outcome.err().map(session_error_status);
        render_native_session(
            &ui,
            &session,
            callback_prepared.borrow().is_some(),
            ui.get_demo_active(),
            native_view_options(
                &callback_inventory.borrow(),
                callback_scan.borrow().is_some(),
                !smoke,
            ),
            callback_unit_preferences.get(),
        );
        if let Some(error) = error {
            ui.set_native_status(error.into());
        }
    });

    let weak = ui.as_weak();
    let callback_session = Rc::clone(&native_session);
    let callback_prepared = Rc::clone(&prepared_target);
    let callback_inventory = Rc::clone(&port_inventory);
    let callback_scan = Rc::clone(&port_scan);
    let callback_unit_preferences = Rc::clone(&unit_preferences);
    ui.on_read_dtcs(move |index| {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        let mut session = callback_session.borrow_mut();
        let outcome = dtc_service_at(index)
            .map_or(Err(DiagnosticSessionError::InvalidState), |service| {
                session.read_dtcs(service)
            });
        let error = outcome.err().map(session_error_status);
        render_native_session(
            &ui,
            &session,
            callback_prepared.borrow().is_some(),
            ui.get_demo_active(),
            native_view_options(
                &callback_inventory.borrow(),
                callback_scan.borrow().is_some(),
                !smoke,
            ),
            callback_unit_preferences.get(),
        );
        if let Some(error) = error {
            ui.set_native_status(error.into());
        }
    });

    let weak = ui.as_weak();
    let callback_session = Rc::clone(&native_session);
    let callback_prepared = Rc::clone(&prepared_target);
    let callback_inventory = Rc::clone(&port_inventory);
    let callback_scan = Rc::clone(&port_scan);
    let callback_unit_preferences = Rc::clone(&unit_preferences);
    ui.on_read_readiness(move || {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        let mut session = callback_session.borrow_mut();
        let error = session.read_readiness().err().map(session_error_status);
        render_native_session(
            &ui,
            &session,
            callback_prepared.borrow().is_some(),
            ui.get_demo_active(),
            native_view_options(
                &callback_inventory.borrow(),
                callback_scan.borrow().is_some(),
                !smoke,
            ),
            callback_unit_preferences.get(),
        );
        if let Some(error) = error {
            ui.set_native_status(error.into());
        }
    });

    let weak = ui.as_weak();
    let callback_session = Rc::clone(&native_session);
    let callback_prepared = Rc::clone(&prepared_target);
    let callback_inventory = Rc::clone(&port_inventory);
    let callback_scan = Rc::clone(&port_scan);
    let callback_unit_preferences = Rc::clone(&unit_preferences);
    ui.on_read_vin(move || {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        let mut session = callback_session.borrow_mut();
        let error = session.read_vin().err().map(session_error_status);
        render_native_session(
            &ui,
            &session,
            callback_prepared.borrow().is_some(),
            ui.get_demo_active(),
            native_view_options(
                &callback_inventory.borrow(),
                callback_scan.borrow().is_some(),
                !smoke,
            ),
            callback_unit_preferences.get(),
        );
        if let Some(error) = error {
            ui.set_native_status(error.into());
        }
    });

    let weak = ui.as_weak();
    let callback_session = Rc::clone(&native_session);
    let callback_prepared = Rc::clone(&prepared_target);
    let callback_inventory = Rc::clone(&port_inventory);
    let callback_scan = Rc::clone(&port_scan);
    let callback_unit_preferences = Rc::clone(&unit_preferences);
    ui.on_disconnect_adapter(move || {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        let mut session = callback_session.borrow_mut();
        let error = session.disconnect().err().map(session_error_status);
        render_native_session(
            &ui,
            &session,
            callback_prepared.borrow().is_some(),
            ui.get_demo_active(),
            native_view_options(
                &callback_inventory.borrow(),
                callback_scan.borrow().is_some(),
                !smoke,
            ),
            callback_unit_preferences.get(),
        );
        if let Some(error) = error {
            ui.set_native_status(error.into());
        }
    });

    let weak = ui.as_weak();
    let callback_session = Rc::clone(&native_session);
    let callback_prepared = Rc::clone(&prepared_target);
    let callback_inventory = Rc::clone(&port_inventory);
    let callback_scan = Rc::clone(&port_scan);
    let callback_unit_preferences = Rc::clone(&unit_preferences);
    ui.on_cancel_operation(move || {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        let mut session = callback_session.borrow_mut();
        let error = session.cancel().err().map(session_error_status);
        render_native_session(
            &ui,
            &session,
            callback_prepared.borrow().is_some(),
            ui.get_demo_active(),
            native_view_options(
                &callback_inventory.borrow(),
                callback_scan.borrow().is_some(),
                !smoke,
            ),
            callback_unit_preferences.get(),
        );
        if let Some(error) = error {
            ui.set_native_status(error.into());
        }
    });

    let weak = ui.as_weak();
    let callback_state = Rc::clone(&state);
    let callback_worker = Rc::clone(&worker);
    let callback_session = Rc::clone(&native_session);
    ui.on_toggle_demo(move || {
        if let Some(ui) = weak.upgrade() {
            let mut state = callback_state.borrow_mut();
            let mut worker_slot = callback_worker.borrow_mut();
            if state.is_active() {
                state.stop();
                ui.set_demo_status(stopped_demo_feedback(worker_slot.is_some()).into());
            } else if !callback_session.borrow().can_connect() {
                ui.set_demo_status("Disconnect the adapter before starting synthetic demo".into());
            } else if worker_slot.is_some() {
                if state.start() {
                    request_demo_sample(&ui, &mut state, &mut worker_slot);
                } else {
                    ui.set_demo_status("Could not start demo session".into());
                }
            }
            render_session(&ui, &state);
        }
    });

    let weak = ui.as_weak();
    let callback_state = Rc::clone(&state);
    let callback_worker = Rc::clone(&worker);
    ui.on_request_sample(move || {
        if let Some(ui) = weak.upgrade() {
            let mut state = callback_state.borrow_mut();
            request_demo_sample(&ui, &mut state, &mut callback_worker.borrow_mut());
            render_session(&ui, &state);
        }
    });

    let timer = Timer::default();
    let weak = ui.as_weak();
    let timer_state = Rc::clone(&state);
    let timer_worker = Rc::clone(&worker);
    let timer_scan = Rc::clone(&port_scan);
    let timer_inventory = Rc::clone(&port_inventory);
    let timer_prepared = Rc::clone(&prepared_target);
    let timer_native = Rc::clone(&native_session);
    let timer_unit_preferences = Rc::clone(&unit_preferences);
    let mut last_age_refresh = Instant::now();
    timer.start(TimerMode::Repeated, Duration::from_millis(50), move || {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        let mut scan_changed = false;
        {
            let mut pending = timer_scan.borrow_mut();
            if let Some(scan) = pending.as_ref() {
                if let ScanPoll::Finished(result) = scan.poll() {
                    pending.take();
                    scan_changed = true;
                    match result {
                        Ok(inventory) => {
                            let names: Vec<SharedString> = inventory
                                .names()
                                .iter()
                                .map(|name| SharedString::from(name.as_str()))
                                .collect();
                            ui.set_selection_available(!names.is_empty() && !smoke);
                            ui.set_port_names(ModelRc::new(VecModel::from(names)));
                            ui.set_port_index(-1);
                            ui.set_port_status(format_names(inventory.names()).into());
                            *timer_inventory.borrow_mut() = Some(inventory);
                        }
                        Err(message) => {
                            ui.set_selection_available(false);
                            ui.set_port_status(message.into());
                        }
                    }
                    ui.set_port_scan_available(!smoke);
                }
            }
        }
        let mut state = timer_state.borrow_mut();
        let mut changed = state.expire(Instant::now());
        let mut worker_slot = timer_worker.borrow_mut();
        if let Some(worker) = worker_slot.as_ref() {
            let result = worker.receive();
            match handle_worker_event(&mut state, result, Instant::now()) {
                WorkerEvent::Unchanged => {}
                WorkerEvent::Changed => changed = true,
                WorkerEvent::Disconnected => {
                    worker_slot.take();
                    ui.set_demo_available(false);
                    ui.set_demo_status("Demo worker unavailable".into());
                    changed = true;
                }
            }
        }
        if changed {
            if worker_slot.is_some() {
                ui.set_demo_status("".into());
            }
            render_session(&ui, &state);
        }
        drop(worker_slot);
        drop(state);

        let now = Instant::now();
        let native_changed = timer_native.borrow_mut().poll();
        let age_refresh_due = {
            let session = timer_native.borrow();
            (session.capabilities().is_some()
                || session.live_read().is_some()
                || session.dtc_read().is_some())
                && now.saturating_duration_since(last_age_refresh) >= Duration::from_secs(1)
        };
        if native_changed || scan_changed || age_refresh_due {
            let session = timer_native.borrow();
            let inventory = timer_inventory.borrow();
            render_native_session(
                &ui,
                &session,
                timer_prepared.borrow().is_some(),
                ui.get_demo_active(),
                native_view_options(&inventory, timer_scan.borrow().is_some(), !smoke),
                timer_unit_preferences.get(),
            );
            last_age_refresh = now;
        }
        if timer_native.borrow().close_ready() && slint::quit_event_loop().is_err() {
            ui.set_native_status("Worker stopped; retrying desktop shutdown safely…".into());
        }
    });

    let close_session = Rc::clone(&native_session);
    let close_weak = ui.as_weak();
    ui.window().on_close_requested(move || {
        let mut session = close_session.borrow_mut();
        if let Some(status) = begin_native_shutdown(&mut session) {
            if let Some(ui) = close_weak.upgrade() {
                ui.set_native_status(status.into());
            }
            slint::CloseRequestResponse::KeepWindowShown
        } else {
            slint::CloseRequestResponse::HideWindow
        }
    });

    let smoke_timer = Timer::default();
    let smoke_passed = Rc::new(Cell::new(false));
    if smoke {
        ui.set_restore_preferences_confirmed(true);
        ui.invoke_import_preferences();
        if ui.get_restore_preferences_confirmed() {
            return Err(
                std::io::Error::other("Restore confirmation survived import request").into(),
            );
        }
        start_window_smoke(&ui, &smoke_timer, Rc::clone(&smoke_passed), runtime_paths)?;
    }
    let result = ui.run();
    smoke_timer.stop();
    timer.stop();
    port_scan.borrow_mut().take();
    state.borrow_mut().stop();
    drop(worker.borrow_mut().take());
    thread
        .join()
        .map_err(|_| std::io::Error::other("synthetic demo worker panicked"))?;
    result?;
    if smoke {
        if !smoke_passed.get() {
            return Err(std::io::Error::other("Native window smoke check failed").into());
        }
        println!(
            "Native window smoke passed: disconnected probe/live/DTC/VIN guards, startup, repeat, cancellation, restart, staleness and shutdown"
        );
    }
    Ok(())
}

#[cfg(all(test, feature = "test-support"))]
mod core_boundary_tests {
    use super::*;
    use crate::session::Observation;
    use obdium::adapter_discovery::ConnectionTarget;
    use obdium::diagnostic_session::DiagnosticSessionTestWorker;
    use obdium::diagnostic_worker::{CapabilitySnapshot, DiagnosticCompletion, SubmitError};
    use obdium::live_data::LiveReadError;
    use obdium::scalar::{Scalar, Unit};
    use std::collections::VecDeque;
    use std::io;

    #[derive(Default)]
    struct FailureSessionWorkerState {
        sequence: u64,
        submitted_requests: usize,
        completions: VecDeque<DiagnosticCompletion>,
        shutdown_requested: bool,
        shutdown_complete: bool,
    }

    struct FailureSessionWorker(Rc<RefCell<FailureSessionWorkerState>>);

    impl DiagnosticSessionTestWorker for FailureSessionWorker {
        fn submit(&mut self, _request: DiagnosticRequest) -> Result<u64, SubmitError> {
            let mut state = self.0.borrow_mut();
            state.sequence = state
                .sequence
                .checked_add(1)
                .ok_or(SubmitError::Exhausted)?;
            state.submitted_requests += 1;
            Ok(state.sequence)
        }

        fn poll(&mut self) -> Result<Option<DiagnosticCompletion>, SubmitError> {
            Ok(self.0.borrow_mut().completions.pop_front())
        }

        fn begin_shutdown(&mut self) {
            self.0.borrow_mut().shutdown_requested = true;
        }

        fn poll_shutdown(&mut self) -> io::Result<bool> {
            Ok(self.0.borrow().shutdown_complete)
        }
    }

    fn queue_session_result(
        state: &Rc<RefCell<FailureSessionWorkerState>>,
        result: DiagnosticResult,
    ) {
        let mut state = state.borrow_mut();
        let sequence = state.sequence;
        let now = Instant::now();
        state.completions.push_back(DiagnosticCompletion {
            sequence,
            started: now,
            finished: now,
            result,
        });
    }

    fn failure_session_waiting_for_disconnect() -> (
        DiagnosticSession,
        Rc<RefCell<FailureSessionWorkerState>>,
        ConnectionTarget,
    ) {
        let state = Rc::new(RefCell::new(FailureSessionWorkerState::default()));
        let factory_state = Rc::clone(&state);
        let mut session = DiagnosticSession::with_test_worker_factory(move || {
            Ok(Box::new(FailureSessionWorker(Rc::clone(&factory_state))))
        });
        let target = ConnectionTarget::test_fixture().expect("synthetic connection target");

        session.connect(target.clone()).expect("connect request");
        queue_session_result(&state, DiagnosticResult::Connect(Ok(())));
        assert!(session.poll());

        session.probe().expect("capability probe");
        let capabilities =
            CapabilitySnapshot::from_offline_automatic_probe("A6", "7E8 06 41 00 00 18 00 00")
                .expect("synthetic CAN capability evidence");
        queue_session_result(&state, DiagnosticResult::Probe(Ok(capabilities)));
        assert!(session.poll());
        assert!(session.can_read_live(LivePid::EngineSpeed));

        session
            .read_live(LivePid::EngineSpeed)
            .expect("explicit live read");
        queue_session_result(
            &state,
            DiagnosticResult::Live(Err(NativeReadError::Live(
                LiveReadError::NegativeResponse {
                    source_ecu: obdium::pid_support::EcuSource::Can11(0x7E8),
                    code: 0x12,
                },
            ))),
        );
        assert!(session.poll());
        assert_eq!(session.phase(), DiagnosticSessionPhase::Disconnecting);
        assert_eq!(session.notice(), DiagnosticSessionNotice::CleaningUp);
        assert_eq!(
            session.failure(),
            Some(DiagnosticSessionFailure::NegativeResponse {
                source: obdium::pid_support::EcuSource::Can11(0x7E8),
                code: 0x12,
            })
        );
        (session, state, target)
    }

    #[test]
    fn failure_cause_formatting_does_not_decide_cleanup_state() {
        let closing_failures = [
            DiagnosticSessionFailure::TransportFailure,
            DiagnosticSessionFailure::TimedOut,
            DiagnosticSessionFailure::WorkerBusy,
            DiagnosticSessionFailure::StaleResponse,
        ];
        for failure in closing_failures {
            let cause = failure_status(failure);
            assert!(
                !cause.contains("Closing the adapter session")
                    && !cause.contains("Session closed."),
                "{failure:?} mixed cleanup state into the primary cause: {cause}"
            );
        }
    }

    #[test]
    fn native_failure_presentation_tracks_disconnect_completion_and_reconnect_gate() {
        let (mut session, state, target) = failure_session_waiting_for_disconnect();
        let closing = native_session_status(&session);
        assert!(
            closing.contains("CAN 7E8 returned a negative response (code 0x12); result discarded.")
        );
        assert!(closing.ends_with("Disconnecting the adapter session…"));
        assert!(!closing.contains("Session closed."));
        assert!(!session.can_connect());

        let requests_before_reconnect = state.borrow().submitted_requests;
        assert_eq!(
            session.connect(target.clone()),
            Err(DiagnosticSessionError::InvalidState)
        );
        assert_eq!(state.borrow().submitted_requests, requests_before_reconnect);

        queue_session_result(&state, DiagnosticResult::Disconnected);
        assert!(session.poll());
        assert_eq!(session.phase(), DiagnosticSessionPhase::Disconnected);
        assert!(session.can_connect());
        let closed = native_session_status(&session);
        assert!(
            closed.contains("CAN 7E8 returned a negative response (code 0x12); result discarded.")
        );
        assert!(closed.ends_with("Session closed."));
    }

    #[test]
    fn native_failure_presentation_survives_pending_shutdown_until_worker_stops() {
        let (mut session, state, target) = failure_session_waiting_for_disconnect();
        let close_status = begin_native_shutdown(&mut session)
            .expect("window close remains pending until worker shutdown completes");

        assert_eq!(session.phase(), DiagnosticSessionPhase::Stopping);
        assert!(state.borrow().shutdown_requested);
        assert!(!session.can_connect());
        assert!(!session.close_ready());
        assert_eq!(
            session.connect(target),
            Err(DiagnosticSessionError::InvalidState)
        );

        let closing = close_status;
        assert!(
            closing.contains("CAN 7E8 returned a negative response (code 0x12); result discarded.")
        );
        assert!(closing.ends_with("Stopping the native worker…"));
        assert!(!closing.contains("Session closed."));
        assert!(!session.poll());
        assert_eq!(native_session_status(&session), closing);
        assert!(!session.close_ready());

        state.borrow_mut().shutdown_complete = true;
        assert!(session.poll());
        assert_eq!(session.phase(), DiagnosticSessionPhase::Disconnected);
        assert!(session.close_ready());
        assert!(!session.can_connect());
        let closed = native_session_status(&session);
        assert!(
            closed.contains("CAN 7E8 returned a negative response (code 0x12); result discarded.")
        );
        assert!(closed.ends_with("Session closed."));
    }

    #[test]
    fn demo_feedback_does_not_claim_connection_or_sample_success() {
        assert_eq!(
            dispatch_feedback(&Dispatch::Submitted),
            Some("Sample requested")
        );
        assert_eq!(dispatch_feedback(&Dispatch::NotReady), None);
        assert_eq!(
            dispatch_feedback(&Dispatch::Busy),
            Some("Demo worker busy; request again")
        );
        assert_eq!(
            dispatch_feedback(&Dispatch::Disconnected),
            Some("Demo worker unavailable")
        );
        assert_eq!(
            dispatch_feedback(&Dispatch::RequestFailed),
            Some("Could not start sample request")
        );
        assert_eq!(stopped_demo_feedback(true), "Demo stopped");
        let unavailable = stopped_demo_feedback(false);
        assert_eq!(unavailable, "Demo worker unavailable");
    }

    #[test]
    fn linked_core_constructor_stays_disconnected() {
        let core = OBD::new();
        assert_eq!(core_status(&core), "Core: initialized, disconnected");
        assert_eq!(core.serial_port_name(), None);
    }

    #[test]
    fn sample_boundary_distinguishes_zero_and_invalid_values() {
        let zero = Scalar::new(0.0, Unit::RPM, None);
        assert_eq!(Observation::from_scalar(&zero).text(), "0 rpm (synthetic)");
        assert_eq!(
            Observation::from_scalar(&Scalar::no_data()),
            Observation::NoData
        );
        for sample in [
            Scalar::new(10.0, Unit::Volts, None),
            Scalar::new(f32::NAN, Unit::RPM, None),
            Scalar::new(f32::INFINITY, Unit::RPM, None),
            Scalar::new(-1.0, Unit::RPM, None),
        ] {
            assert_eq!(Observation::from_scalar(&sample), Observation::Invalid);
        }
    }

    #[test]
    fn rejected_clock_order_refreshes_pending_state_but_stale_reply_does_not() {
        let now = Instant::now();
        let mut state = PreviewSession::default();
        assert!(state.start());
        let old = state.request(now).expect("old ticket");
        assert!(state.cancel(old));
        let started = now + Duration::from_secs(1);
        let ticket = state.request(started).expect("current ticket");
        assert_eq!(state.rpm_text(), "Waiting for sample");
        assert!(!accept_completion(
            &mut state,
            Completion {
                ticket: old,
                sample: Observation::Rpm(100.0),
            },
            started
        ));
        assert_eq!(state.rpm_text(), "Waiting for sample");
        assert!(accept_completion(
            &mut state,
            Completion {
                ticket,
                sample: Observation::Rpm(100.0),
            },
            now
        ));
        assert_eq!(state.rpm_text(), "Invalid request clock");
    }

    #[test]
    fn worker_disconnection_is_visible_even_when_demo_is_inactive() {
        let now = Instant::now();
        let mut state = PreviewSession::default();
        assert_eq!(
            handle_worker_event(&mut state, Err(TryRecvError::Empty), now),
            WorkerEvent::Unchanged
        );
        assert_eq!(
            handle_worker_event(&mut state, Err(TryRecvError::Disconnected), now),
            WorkerEvent::Disconnected
        );
        assert!(!state.is_active());
        assert_eq!(state.rpm_text(), "Unavailable");
    }

    #[test]
    fn worker_disconnection_revokes_pending_request_and_rejects_late_sample() {
        let now = Instant::now();
        let mut state = PreviewSession::default();
        assert!(state.start());
        let ticket = state.request(now).expect("ticket");
        let permit = state.permit(ticket).expect("permit");
        assert_eq!(
            handle_worker_event(&mut state, Err(TryRecvError::Empty), now),
            WorkerEvent::Unchanged
        );
        assert!(permit.is_live(now));
        assert_eq!(
            handle_worker_event(&mut state, Err(TryRecvError::Disconnected), now),
            WorkerEvent::Disconnected
        );
        assert!(!permit.is_live(now));
        assert!(!state.is_active());
        assert_eq!(state.rpm_text(), "Unavailable");
        assert_eq!(
            handle_worker_event(
                &mut state,
                Ok(Completion {
                    ticket,
                    sample: Observation::Rpm(1726.0),
                }),
                now
            ),
            WorkerEvent::Unchanged
        );
    }

    #[test]
    fn manual_dispatch_is_single_flight_and_clears_previous_sample() {
        let now = Instant::now();
        let mut state = PreviewSession::default();
        assert_eq!(
            dispatch_sample(&mut state, now, |_| panic!("inactive session")),
            Dispatch::NotReady
        );
        assert!(state.start());
        let mut first = None;
        assert_eq!(
            dispatch_sample(&mut state, now, |permit| {
                first = Some(permit);
                Ok(())
            }),
            Dispatch::Submitted
        );
        let first = first.expect("first permit");
        assert!(!state.can_request());
        assert_eq!(
            dispatch_sample(&mut state, now, |_| panic!("duplicate request")),
            Dispatch::NotReady
        );
        assert!(state.complete(first.ticket(), Observation::Rpm(1726.0), now));
        assert!(state.can_request());
        assert_eq!(state.rpm_text(), "1726 rpm (synthetic)");
        assert_eq!(
            dispatch_sample(&mut state, now, |permit| {
                assert_ne!(permit.ticket(), first.ticket());
                Ok(())
            }),
            Dispatch::Submitted
        );
        assert_eq!(state.rpm_text(), "Waiting for sample");
        assert!(!state.complete(first.ticket(), Observation::Rpm(0.0), now));
    }

    #[test]
    fn full_queue_cancels_only_current_request_and_allows_manual_retry() {
        let now = Instant::now();
        let mut state = PreviewSession::default();
        assert!(state.start());
        let mut rejected = None;
        assert_eq!(
            dispatch_sample(&mut state, now, |permit| {
                rejected = Some(permit.clone());
                Err(TrySendError::Full(permit))
            }),
            Dispatch::Busy
        );
        assert!(state.is_active());
        assert!(state.can_request());
        assert_eq!(state.rpm_text(), "Unavailable");
        assert!(!rejected.expect("rejected permit").is_live(now));
        assert_eq!(
            dispatch_sample(&mut state, now, |_| Ok(())),
            Dispatch::Submitted
        );
    }

    #[test]
    fn disconnected_dispatch_revokes_permit_and_stops_session() {
        let now = Instant::now();
        let mut state = PreviewSession::default();
        assert!(state.start());
        let mut rejected = None;
        assert_eq!(
            dispatch_sample(&mut state, now, |permit| {
                rejected = Some(permit.clone());
                Err(TrySendError::Disconnected(permit))
            }),
            Dispatch::Disconnected
        );
        assert!(!state.is_active());
        assert!(!state.can_request());
        assert!(!rejected.expect("rejected permit").is_live(now));
        assert_eq!(state.rpm_text(), "Unavailable");
    }

    #[test]
    fn late_completion_updates_timeout_without_publishing_sample() {
        let now = Instant::now();
        let mut state = PreviewSession::default();
        assert!(state.start());
        let ticket = state.request(now).expect("ticket");
        let reply = Completion {
            ticket,
            sample: Observation::Rpm(1726.0),
        };
        assert!(accept_completion(
            &mut state,
            reply,
            now + Duration::from_secs(2)
        ));
        assert_eq!(state.rpm_text(), "Timed out");
        let duplicate = Completion {
            ticket,
            sample: Observation::Rpm(0.0),
        };
        assert!(!accept_completion(
            &mut state,
            duplicate,
            now + Duration::from_secs(2)
        ));
        assert_eq!(state.rpm_text(), "Timed out");
    }
}
