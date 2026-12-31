#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod catalogue_space;
mod choice;
mod console;
mod custom_pid_monitor;
mod diagnostic_view;
mod display_preferences;
mod dtc_lookup;
mod import_dialog;
mod imported_connection;
mod monitor;
mod native_ages;
mod oem_profiles;
mod pid_inventory;
mod ports;
mod preferences;
mod recorded_dtc;
mod recorded_nrc;
mod recorded_readiness;
mod recorded_trends;
mod recorded_vin;
mod recording;
mod replay_worker;
mod report_export;
mod session_recording;
mod staged_file;
mod upgrade_profile;
mod vehicle_frame;
mod vin_view;
mod visual_evidence;

use obdium::adapter_connection::{DtcRead, NativeReadError};
use obdium::adapter_discovery::{ConnectionTarget, SerialPortInventory};
use obdium::capability_cache::{CacheComparison, CapabilityCache};
use obdium::custom_pid::{
    CustomPidDefinition, CustomPidDefinitionError, CustomPidMode, CustomPidReadStatus,
};
use obdium::diagnostic_session::vehicle_scan::{ScanReport, ScanState, VehicleScan};
use obdium::diagnostic_session::{
    AdapterFailureKind, DiagnosticSession, DiagnosticSessionError, DiagnosticSessionFailure,
    DiagnosticSessionNotice, DiagnosticSessionPhase,
};
use obdium::diagnostic_worker::{DiagnosticRequest, DiagnosticResult, DiagnosticWorker};
use obdium::dtc_transaction::DtcService;
use obdium::live_data::{LivePid, LiveRead};
use obdium::oem_offline::{OemPackage, BUILT_IN_REGISTRY};
use obdium::preview_services::{session, worker};
use obdium::readiness::{ReadinessRead, ReadinessReadStatus};
use obdium::scalar::UnitPreferences;
use obdium::vin_transaction::VinReadStatus;
use obdium::{ReplayError, RuntimePaths, OBD};
use ports::{format_names, prepare_target, selection_number, PortScan, PortScanError, ScanPoll};
use preferences::{PreferencesError, PreferencesStore, UiLanguage};
use recording::RecordingSummary;
use replay_worker::{ReplayEvent, ReplaySubmitError, ReplayWorker};
use session::{Permit, PreviewSession, SampleDisplay};
use slint::{ComponentHandle, Model, ModelRc, SharedString, Timer, TimerMode, VecModel};
use std::cell::{Cell, RefCell};
use std::io;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{TryRecvError, TrySendError};
use std::time::{Duration, Instant};
use worker::{Completion, DemoWorker};

const REPLAY_LIVE_PIDS: [LivePid; 8] = [
    LivePid::EngineLoad,
    LivePid::CoolantTemperature,
    LivePid::EngineSpeed,
    LivePid::VehicleSpeed,
    LivePid::IntakeAirTemperature,
    LivePid::ThrottlePosition,
    LivePid::ManifoldAbsolutePressure,
    LivePid::MassAirFlow,
];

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

    fn selected_status(self) -> UiStatus {
        match self {
            Self::English => UiStatus::LanguageEnglishSaved,
            Self::PortuguesePortugal => UiStatus::LanguagePortugueseSaved,
        }
    }

    fn temporary_status(self) -> UiStatus {
        match self {
            Self::English => UiStatus::LanguageEnglishTemporary,
            Self::PortuguesePortugal => UiStatus::LanguagePortugueseTemporary,
        }
    }

    fn failed_status(self) -> UiStatus {
        match self {
            Self::English => UiStatus::LanguageEnglishChangeFailed,
            Self::PortuguesePortugal => UiStatus::LanguagePortugueseChangeFailed,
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

fn localized_live_pid_name(ui: &PreviewWindow, pid: LivePid) -> SharedString {
    match pid {
        LivePid::EngineLoad => ui.get_engine_load_label(),
        LivePid::CoolantTemperature => ui.get_coolant_temperature_label(),
        LivePid::EngineSpeed => ui.get_engine_speed_label(),
        LivePid::VehicleSpeed => ui.get_vehicle_speed_label(),
        LivePid::IntakeAirTemperature => ui.get_intake_air_temperature_label(),
        LivePid::ManifoldAbsolutePressure => ui.get_manifold_absolute_pressure_label(),
        LivePid::MassAirFlow => ui.get_mass_air_flow_label(),
        LivePid::ThrottlePosition => ui.get_throttle_position_label(),
    }
}

fn refresh_workspace_choices(
    ui: &PreviewWindow,
    choices: &[diagnostic_view::SensorChoice],
    supported: &[LivePid],
) {
    refresh_demo_sensor_names(ui, choices);
    refresh_live_pid_names(ui, supported);
    refresh_recording_replay_names(ui);
    vehicle_frame::refresh_choices(ui);
}

fn refresh_demo_sensor_names(ui: &PreviewWindow, choices: &[diagnostic_view::SensorChoice]) {
    let mut names = vec![ui.get_demo_sensor_select_label()];
    names.extend(
        choices
            .iter()
            .map(|choice| localized_live_pid_name(ui, choice.pid)),
    );
    ui.set_sensor_names(ModelRc::new(VecModel::from(names)));
}

fn pid_choices(
    ui: &PreviewWindow,
    prompt: SharedString,
    pids: &[LivePid],
) -> ModelRc<SharedString> {
    let mut names = vec![prompt];
    names.extend(pids.iter().map(|&pid| {
        let name = localized_live_pid_name(ui, pid);
        match pid.read_code() {
            Some(code) if pid.requires_verified_ecu_scale() => {
                format!("{name} · {code} · {}", ui.get_raw_only_label()).into()
            }
            Some(code) => format!("{name} · {code}").into(),
            None => name,
        }
    }));
    ModelRc::new(VecModel::from(names))
}

fn refresh_live_pid_names(ui: &PreviewWindow, pids: &[LivePid]) {
    ui.set_live_names(pid_choices(ui, ui.get_live_pid_select_label(), pids));
}

// A recorded response belongs to its request, even after another item is selected.
fn replay_response_index(pid: LivePid) -> i32 {
    REPLAY_LIVE_PIDS
        .iter()
        .position(|&candidate| candidate == pid)
        .and_then(|index| i32::try_from(index + 1).ok())
        .unwrap_or_default()
}

fn refresh_recording_replay_names(ui: &PreviewWindow) {
    ui.set_recording_replay_names(pid_choices(
        ui,
        ui.get_recording_replay_pid_select_label(),
        &REPLAY_LIVE_PIDS,
    ));
    if !(0..=REPLAY_LIVE_PIDS.len() as i32).contains(&ui.get_recording_replay_index()) {
        ui.set_recording_replay_index(0);
    }
}

fn replay_live_pid(index: i32) -> Option<LivePid> {
    usize::try_from(index)
        .ok()
        .and_then(|index| index.checked_sub(1))
        .and_then(|index| REPLAY_LIVE_PIDS.get(index).copied())
}

fn model_string_at(model: &ModelRc<SharedString>, index: usize) -> Option<String> {
    model.row_data(index).map(|value| value.to_string())
}

fn slint_capability_detail_rows(
    rows: Vec<diagnostic_view::CapabilityDetailRow>,
) -> Vec<CapabilityDetailRow> {
    rows.into_iter()
        .map(|row| CapabilityDetailRow {
            kind: match row.kind {
                diagnostic_view::CapabilityDetailKind::ObservedHeading => {
                    CapabilityDetailKind::ObservedHeading
                }
                diagnostic_view::CapabilityDetailKind::SyntheticHeading => {
                    CapabilityDetailKind::SyntheticHeading
                }
                diagnostic_view::CapabilityDetailKind::Protocol => CapabilityDetailKind::Protocol,
                diagnostic_view::CapabilityDetailKind::UnsupportedProtocol => {
                    CapabilityDetailKind::UnsupportedProtocol
                }
                diagnostic_view::CapabilityDetailKind::EcuSupport => {
                    CapabilityDetailKind::EcuSupport
                }
                diagnostic_view::CapabilityDetailKind::SyntheticFixtureError => {
                    CapabilityDetailKind::SyntheticFixtureError
                }
            },
            source: row.source.into(),
            protocol_number: row.protocol_number,
            pid: match row.pid {
                diagnostic_view::CapabilityPidName::Readiness => CapabilityPidName::Readiness,
                diagnostic_view::CapabilityPidName::EngineLoad => CapabilityPidName::EngineLoad,
                diagnostic_view::CapabilityPidName::CoolantTemperature => {
                    CapabilityPidName::CoolantTemperature
                }
                diagnostic_view::CapabilityPidName::EngineSpeed => CapabilityPidName::EngineSpeed,
                diagnostic_view::CapabilityPidName::VehicleSpeed => CapabilityPidName::VehicleSpeed,
                diagnostic_view::CapabilityPidName::IntakeAirTemperature => {
                    CapabilityPidName::IntakeAirTemperature
                }
                diagnostic_view::CapabilityPidName::ManifoldAbsolutePressure => {
                    CapabilityPidName::ManifoldAbsolutePressure
                }
                diagnostic_view::CapabilityPidName::MassAirFlow => CapabilityPidName::MassAirFlow,
                diagnostic_view::CapabilityPidName::ThrottlePosition => {
                    CapabilityPidName::ThrottlePosition
                }
            },
            status: slint_capability_support_status(row.status),
        })
        .collect()
}

fn slint_capability_support_status(
    status: diagnostic_view::CapabilitySupportStatus,
) -> CapabilitySupportStatus {
    match status {
        diagnostic_view::CapabilitySupportStatus::Supported => CapabilitySupportStatus::Supported,
        diagnostic_view::CapabilitySupportStatus::Unsupported => {
            CapabilitySupportStatus::Unsupported
        }
        diagnostic_view::CapabilitySupportStatus::Unknown => CapabilitySupportStatus::Unknown,
        diagnostic_view::CapabilitySupportStatus::ScaleUnverified => {
            CapabilitySupportStatus::ScaleUnverified
        }
    }
}

fn slint_sensor_support_rows(
    rows: &[diagnostic_view::CapabilitySupportRow],
) -> Vec<SensorSupportRow> {
    rows.iter()
        .map(|row| SensorSupportRow {
            source: row.source.clone().into(),
            status: slint_capability_support_status(row.status),
        })
        .collect()
}

fn slint_capability_pid_name(pid: LivePid) -> CapabilityPidName {
    match pid {
        LivePid::EngineLoad => CapabilityPidName::EngineLoad,
        LivePid::CoolantTemperature => CapabilityPidName::CoolantTemperature,
        LivePid::EngineSpeed => CapabilityPidName::EngineSpeed,
        LivePid::VehicleSpeed => CapabilityPidName::VehicleSpeed,
        LivePid::IntakeAirTemperature => CapabilityPidName::IntakeAirTemperature,
        LivePid::ManifoldAbsolutePressure => CapabilityPidName::ManifoldAbsolutePressure,
        LivePid::MassAirFlow => CapabilityPidName::MassAirFlow,
        LivePid::ThrottlePosition => CapabilityPidName::ThrottlePosition,
    }
}

fn language_load_status(error: PreferencesError) -> UiStatus {
    match error {
        PreferencesError::TooLarge
        | PreferencesError::Malformed
        | PreferencesError::UnsupportedVersion
        | PreferencesError::InvalidValues
        | PreferencesError::CorruptSavedState => UiStatus::LanguageSavedPreferenceInvalid,
        PreferencesError::Read
        | PreferencesError::StorageUnavailable
        | PreferencesError::BackupUnavailable
        | PreferencesError::Write => UiStatus::LanguageSavedPreferenceUnavailable,
    }
}

fn differing_monitors(rows: ModelRc<ReadinessResultRow>) -> ModelRc<ReadinessResultRow> {
    // Use the typed monitor identity. Reserved bits and unidentified replies
    // are not evidence that two ECUs describe the same monitor.
    let mut groups: Vec<Vec<ReadinessResultRow>> = Vec::new();
    for row in rows.iter().filter(|row| {
        row.kind == ReadinessDisplayKind::Monitor
            && !row.source.is_empty()
            && !matches!(
                row.monitor,
                ReadinessMonitorName::Unknown | ReadinessMonitorName::Reserved
            )
    }) {
        if let Some(group) = groups.iter_mut().find(|group| {
            group
                .first()
                .is_some_and(|first| first.monitor == row.monitor)
        }) {
            group.push(row);
        } else {
            groups.push(vec![row]);
        }
    }
    let mut differences = Vec::new();
    for group in groups {
        let Some(first) = group.first() else { continue };
        let distinct = group.iter().any(|row| row.source != first.source);
        if distinct
            && group.iter().any(|row| {
                row.availability != first.availability || row.completeness != first.completeness
            })
        {
            differences.extend(group);
        }
    }
    ModelRc::new(VecModel::from(differences))
}

fn reporting_sources(
    rows: &ModelRc<DtcResultRow>,
    code: &str,
) -> std::collections::BTreeSet<SharedString> {
    rows.iter()
        .filter(|row| !row.source.is_empty() && reports_code(row, code))
        .map(|row| row.source)
        .collect()
}

fn reports_code(row: &DtcResultRow, code: &str) -> bool {
    row.kind == DtcResultKind::Codes && row.lookup_codes.iter().any(|entry| entry == code)
}

fn display_source(source: SharedString, prefix: SharedString) -> SharedString {
    if let Some(address) = source.strip_prefix(diagnostic_view::LEGACY_PREFIX) {
        if address.len() == 2 && address.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return format!("{prefix} {address}").into();
        }
    }
    source
}

fn frame_sources(
    values: impl Iterator<Item = SharedString>,
    all: SharedString,
    legacy: SharedString,
) -> FrameChoices {
    let mut keys = vec![SharedString::default()];
    for value in values {
        if !value.is_empty() && !keys.contains(&value) {
            keys.push(value);
        }
    }
    let labels = std::iter::once(all)
        .chain(
            keys.iter()
                .skip(1)
                .map(|key| display_source(key.clone(), legacy.clone())),
        )
        .collect::<Vec<_>>();
    FrameChoices {
        keys: ModelRc::new(VecModel::from(keys)),
        labels: ModelRc::new(VecModel::from(labels)),
    }
}

fn native_warning(row: &NativeFrameRow) -> bool {
    matches!(
        row.kind,
        NativeFrameKind::Negative
            | NativeFrameKind::Missing
            | NativeFrameKind::NoData
            | NativeFrameKind::Unsupported
    )
}

fn recorded_warning(row: &RecordedFrame) -> bool {
    row.fault != UiStatus::None
        || row.no_data
        || row.empty_response
        || row.source.is_empty()
        || row.response != FrameResponse::Positive
}

fn select_frames<T: Clone + 'static>(
    rows: ModelRc<T>,
    index: i32,
    sources: FrameChoices,
    key: fn(&T) -> &SharedString,
) -> ModelRc<T> {
    use slint::ModelExt;
    let Some(source) = usize::try_from(index)
        .ok()
        .and_then(|i| sources.keys.row_data(i))
        .filter(|s| !s.is_empty())
    else {
        return rows;
    };
    // An adapter-level failure cannot be attributed to or excluded by a single ECU.
    ModelRc::new(rows.filter(move |row| key(row).is_empty() || *key(row) == source))
}

fn filter_capabilities(rows: ModelRc<CapabilityDetailRow>, selection: i32) -> CapabilityView {
    use CapabilitySupportStatus as Status;
    let mut result = CapabilityView::default();
    let mut visible = Vec::new();
    let compare = selection == 5;
    let filtered = (1..=4).contains(&selection) || compare;
    // The closed PID enum bounds the groups. Keep evidence in input
    // order within each PID and never compare unidentified replies.
    let mut groups: Vec<Vec<CapabilityDetailRow>> = Vec::new();
    for row in rows.iter() {
        // Keep the source, protocol and any fixture error in every view.
        if row.kind == CapabilityDetailKind::EcuSupport {
            let (index, count) = match row.status {
                Status::Supported => (1, &mut result.supported),
                Status::Unsupported => (2, &mut result.unsupported),
                Status::Unknown => (3, &mut result.unknown),
                Status::ScaleUnverified => (4, &mut result.unverified),
            };
            *count += 1;
            if compare && row.pid != CapabilityPidName::None && !row.source.is_empty() {
                if let Some(group) = groups
                    .iter_mut()
                    .find(|group| group.first().is_some_and(|first| first.pid == row.pid))
                {
                    group.push(row);
                } else {
                    groups.push(vec![row]);
                }
                continue;
            }
            if index != selection {
                continue;
            }
        }
        if filtered {
            visible.push(row);
        }
    }
    for group in groups {
        let Some(first) = group.first() else { continue };
        if group.iter().any(|row| row.source != first.source)
            && group.iter().any(|row| row.status != first.status)
        {
            visible.extend(group);
        }
    }
    result.rows = if filtered {
        ModelRc::new(VecModel::from(visible))
    } else {
        rows
    };
    result
}

enum ResponseCategory {
    Valid,
    Invalid,
    Missing,
    Other,
}

fn review_readings<T: Clone + 'static>(
    rows: ModelRc<T>,
    classify: impl Fn(&T) -> ResponseCategory,
) -> (ReadingCounts, ModelRc<T>) {
    let mut counts = ReadingCounts::default();
    let mut attention = Vec::new();
    for row in rows.iter() {
        match classify(&row) {
            ResponseCategory::Valid => {
                counts.valid += 1;
                continue;
            }
            ResponseCategory::Invalid => counts.invalid += 1,
            ResponseCategory::Missing => counts.missing += 1,
            ResponseCategory::Other => counts.unresolved += 1,
        }
        attention.push(row);
    }
    (counts, ModelRc::new(VecModel::from(attention)))
}

// Recorded Mode 01 replies expose three or four complete octets.
// Payloads are displayed as space-separated hexadecimal octets. Scan
// byte boundaries so overlapping matches such as AA AA AA remain visible.
fn replay_hits<'a>(
    payload: &'a str,
    pattern: &'a str,
    prefix: bool,
) -> impl Iterator<Item = usize> + 'a {
    payload
        .as_bytes()
        .windows(pattern.len().max(1))
        .step_by(3)
        .enumerate()
        .take(if prefix { 1 } else { usize::MAX })
        .filter(move |(_, bytes)| *bytes == pattern.as_bytes())
        .map(|(offset, _)| offset + 1)
}

fn replay_pattern(query: &str) -> Option<String> {
    if query.len() > 32 {
        return None;
    }
    let mut pattern = String::new();
    for token in query.split_ascii_whitespace() {
        let bytes = token
            .strip_prefix("0x")
            .or_else(|| token.strip_prefix("0X"))
            .unwrap_or(token);
        if bytes.is_empty()
            || !bytes.len().is_multiple_of(2)
            || !bytes.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return None;
        }
        for (i, ch) in bytes.chars().enumerate() {
            if i % 2 == 0 && !pattern.is_empty() {
                pattern.push(' ');
            }
            pattern.push(ch.to_ascii_uppercase());
        }
    }
    (pattern.len() <= 11).then_some(pattern)
}

// Fold Portuguese labels for search only. Never rewrite a protocol identifier,
// command draft, measurement or stored profile.
fn search_label(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' => 'a',
            'é' | 'ê' => 'e',
            'í' => 'i',
            'ó' | 'ô' | 'õ' => 'o',
            'ú' | 'ü' => 'u',
            'ç' => 'c',
            other => other,
        })
        .collect()
}

fn filter_console_options(
    options: ModelRc<ConsoleOption>,
    query: SharedString,
    category: i32,
) -> ModelRc<ConsoleOption> {
    // Limit work on pasted input without matching a silently truncated code.
    if query.len() > 256 {
        return ModelRc::default();
    }
    let query = query.to_lowercase();
    let terms = query.split_whitespace().collect::<Vec<_>>();
    let byte_pair = (terms.len() == 2
        && terms
            .iter()
            .all(|term| term.len() == 2 && term.bytes().all(|c| c.is_ascii_hexdigit())))
    .then(|| terms.concat());
    let labels = terms
        .iter()
        .map(|term| search_label(term))
        .collect::<Vec<_>>();
    let matches = options
        .iter()
        .filter(|item| category == 0 || item.category == category)
        .filter(|item| {
            let code = item.code.to_ascii_lowercase();
            if let Some(pair) = &byte_pair {
                return code == *pair;
            }
            let label = search_label(&item.label);
            terms
                .iter()
                .zip(&labels)
                .all(|(term, folded)| code.contains(*term) || label.contains(folded))
        })
        .collect::<Vec<_>>();
    ModelRc::new(VecModel::from(matches))
}

fn configure_measurements(ui: &PreviewWindow) {
    let choices = ui.global::<ChoiceLookup>();
    choices.on_unique_position(choice::unique_position);
    choices.on_matching_positions(choice::matching_positions);
    ui.on_filter_console_options(filter_console_options);
    ui.on_console_draft_option(|options, draft| {
        options
            .iter()
            .find(|item| item.code.eq_ignore_ascii_case(&draft))
            .unwrap_or_default()
    });
    let catalogue = ui.as_weak();
    ui.on_filter_catalogue(move |rows, query, section, values_only| {
        let Some(window) = catalogue.upgrade() else {
            return ModelRc::default();
        };
        if query.len() > 256 {
            return ModelRc::default();
        }
        let query = query.to_lowercase();
        let mut matches = rows
            .iter()
            .filter(|row| {
                if !(0..6).contains(&row.section)
                    || (values_only && row.problem != CatalogueProblem::None)
                {
                    return false;
                }
                if query.is_empty() {
                    return row.section == section;
                }
                let name = window.invoke_catalogue_field(row.attribute).to_lowercase();
                let value = window.invoke_catalogue_value(row.clone()).to_lowercase();
                query
                    .split_whitespace()
                    .all(|term| name.contains(term) || value.contains(term))
            })
            .collect::<Vec<_>>();
        matches.sort_by_key(|row| row.section);
        ModelRc::new(VecModel::from(matches))
    });
    ui.on_recording_usage(|bytes, entries| {
        let (requests, storage) = obdium::diagnostic_session::recording::recording_usage(
            bytes.max(0) as usize,
            entries.max(0) as usize,
        );
        RecordingUsage { requests, storage }
    });
    ui.on_monitor_sources(|rows, all, legacy| {
        frame_sources(rows.iter().map(|r| r.source), all, legacy)
    });
    ui.on_select_monitor(|rows, index, sources| select_frames(rows, index, sources, |r| &r.source));
    ui.on_filter_limits(|rows, selection| {
        use slint::ModelExt;
        let relation = match selection {
            1 => LimitPosition::Below,
            2 => LimitPosition::Within,
            3 => LimitPosition::Above,
            4 => LimitPosition::Unavailable,
            _ => return rows,
        };
        ModelRc::new(rows.filter(move |row| row.relation == relation))
    });
    ui.on_limit_summary(|rows| {
        let mut summary = LimitSummary::default();
        let mut attention = Vec::new();
        for row in rows.iter() {
            match row.relation {
                LimitPosition::Within => summary.within += 1,
                LimitPosition::Below => summary.below += 1,
                LimitPosition::Above => summary.above += 1,
                LimitPosition::Unavailable => summary.unavailable += 1,
            }
            if row.relation != LimitPosition::Within
                || row.support != MonitorSupport::Advertised
                || row.kind != MonitorKind::Raw
                || row.inverted
            {
                attention.push(row);
            }
        }
        summary.attention = ModelRc::new(VecModel::from(attention));
        summary
    });
    ui.on_next_inventory_index(|options, current| {
        options
            .iter()
            .find(|&index| index > current)
            .or_else(|| options.row_data(0))
            .unwrap_or_default()
    });
    ui.on_filter_capabilities(filter_capabilities);
    ui.on_oem_sources(|rows, all, legacy| {
        frame_sources(
            rows.iter()
                .filter(oem_profiles::starts_group)
                .map(|row| row.label),
            all,
            legacy,
        )
    });
    ui.on_search_oem(oem_profiles::search);
    ui.on_review_oem(|rows, index, choices, attention| {
        let source = usize::try_from(index)
            .ok()
            .and_then(|i| choices.keys.row_data(i))
            .filter(|s| !s.is_empty());
        ModelRc::new(VecModel::from(oem_profiles::review(
            rows.iter(),
            source.as_deref(),
            attention,
        )))
    });
    ui.on_scan_sources(|rows, all, legacy| {
        frame_sources(
            rows.iter()
                .filter(|row| row.kind == OemRowKind::EcuHeading)
                .map(|row| row.label),
            all,
            legacy,
        )
    });
    let scan_ui = ui.as_weak();
    ui.on_review_scan(move |rows| {
        let Some(window) = scan_ui.upgrade() else {
            return ScanReview::default();
        };
        let mut review = ScanReview::default();
        let mut visible = Vec::new();
        let mut heading = None;
        let mut general = true;
        for row in rows.iter() {
            if row.kind == OemRowKind::EcuHeading {
                general = false;
                heading = Some(row);
                continue;
            }
            if window.invoke_scan_alert(row.clone()) {
                review.alerts += 1;
                review.conflicts += i32::from(window.invoke_oem_invalid(row.kind));
                if let Some(source) = heading.take() {
                    visible.push(source);
                }
            } else if !general {
                continue;
            }
            visible.push(row);
        }
        review.rows = ModelRc::new(VecModel::from(visible));
        review
    });
    ui.on_select_scan_rows(|rows, index, sources| {
        let Some(source) = usize::try_from(index)
            .ok()
            .and_then(|i| sources.keys.row_data(i))
            .filter(|s| !s.is_empty())
        else {
            return rows;
        };
        // General evidence precedes the first ECU heading and applies to all sources.
        let mut include = true;
        let visible = rows
            .iter()
            .filter(|row| {
                if row.kind == OemRowKind::EcuHeading {
                    include = row.label == source;
                }
                include
            })
            .collect::<Vec<_>>();
        ModelRc::new(VecModel::from(visible))
    });
    ui.on_reading_summary(|rows| {
        let (counts, attention) = review_readings(rows, |row| match row.kind {
            LiveResultKind::Value if !row.source.is_empty() => ResponseCategory::Valid,
            LiveResultKind::InvalidMeasurement => ResponseCategory::Invalid,
            LiveResultKind::NoReply => ResponseCategory::Missing,
            _ => ResponseCategory::Other,
        });
        ReadingSummary { counts, attention }
    });
    ui.on_custom_summary(|rows| {
        let (counts, attention) = review_readings(rows, |row| match row.kind {
            CustomPidResultKind::Value
                if !row.source.is_empty()
                    && (row.equivalent_unit.is_empty() || !row.equivalent_value.is_empty()) =>
            {
                ResponseCategory::Valid
            }
            CustomPidResultKind::InvalidMeasurement => ResponseCategory::Invalid,
            CustomPidResultKind::NoReply => ResponseCategory::Missing,
            _ => ResponseCategory::Other,
        });
        CustomSummary { counts, attention }
    });
    ui.on_has_reading_bytes(|rows| {
        rows.iter().any(|r| {
            r.kind == LiveResultKind::Value && !r.source.is_empty() && !r.payload.is_empty()
        })
    });
    ui.on_replay_sources(|rows, all, legacy| {
        frame_sources(rows.iter().map(|r| r.sample.source), all, legacy)
    });
    ui.on_select_replay(|rows, index, sources| {
        select_frames(rows, index, sources, |r| &r.sample.source)
    });
    ui.on_valid_replay_query(|query| replay_pattern(&query).is_some());
    ui.on_replay_match(|payload, query, prefix| {
        let Some(pattern) = replay_pattern(&query).filter(|s| !s.is_empty()) else {
            return ReplayMatch::default();
        };
        let mut hits = replay_hits(&payload, &pattern, prefix);
        let Some(first) = hits.next() else {
            return ReplayMatch::default();
        };
        ReplayMatch {
            first: first as i32,
            last: (first + pattern.len() / 3) as i32,
            count: (1 + hits.count()) as i32,
            pattern: pattern.into(),
        }
    });
    ui.on_search_replay(|rows, query, prefix| {
        use slint::ModelExt;
        match replay_pattern(&query) {
            Some(pattern) if pattern.is_empty() => rows,
            Some(pattern) => {
                ModelRc::new(rows.filter(move |row| {
                    replay_hits(&row.payload, &pattern, prefix).next().is_some()
                }))
            }
            None => ModelRc::default(),
        }
    });
    ui.on_replay_slice(|rows, page, size| {
        let start = (page.max(0) as usize).saturating_mul(size.max(0) as usize);
        let end = start
            .saturating_add(size.max(0) as usize)
            .min(rows.row_count());
        let visible = (start..end)
            .filter_map(|index| rows.row_data(index))
            .collect::<Vec<_>>();
        ModelRc::new(VecModel::from(visible))
    });
    ui.on_replay_warnings(|rows| {
        use slint::ModelExt;
        ModelRc::new(
            rows.filter(|row| row.kind != ReplayKind::Measurement || row.sample.source.is_empty()),
        )
    });
    ui.on_group_replay(|rows| {
        let mut negative = Vec::new();
        let mut pending = Vec::new();
        let mut missing = Vec::new();
        let mut scale = Vec::new();
        let mut anonymous = Vec::new();
        for row in rows.iter() {
            match row.kind {
                ReplayKind::Negative => negative.push(row),
                ReplayKind::ResponsePending => pending.push(row),
                ReplayKind::Empty | ReplayKind::NoData => missing.push(row),
                ReplayKind::Measurement if row.sample.source.is_empty() => anonymous.push(row),
                ReplayKind::Measurement => {}
                // Includes scale-specific readings in the chart branch.
                _ => scale.push(row),
            }
        }
        let model = |rows: Vec<ReplayRow>| ModelRc::new(VecModel::from(rows));
        ReplayIssues {
            negative: model(negative),
            pending: model(pending),
            missing: model(missing),
            scale: model(scale),
            anonymous: model(anonymous),
        }
    });
    ui.on_has_replay_bytes(|rows| {
        rows.iter().any(|r| {
            r.kind == ReplayKind::Measurement
                && !r.sample.source.is_empty()
                && !r.payload.is_empty()
        })
    });
    ui.on_dtc_sources(|rows, all, legacy| {
        frame_sources(
            rows.iter()
                .filter(|r| matches!(r.kind, DtcResultKind::Codes | DtcResultKind::ZeroCodes))
                .map(|r| r.source),
            all,
            legacy,
        )
    });
    ui.on_select_dtc(|rows, index, sources| {
        use slint::ModelExt;
        let Some(source) = usize::try_from(index)
            .ok()
            .and_then(|i| sources.keys.row_data(i))
            .filter(|s| !s.is_empty())
        else {
            return rows;
        };
        ModelRc::new(rows.filter(move |row| {
            row.source == source
                || row.source.is_empty()
                || matches!(
                    row.kind,
                    DtcResultKind::NoReply | DtcResultKind::NoValidatedReplies
                )
        }))
    });
    ui.on_focus_dtc(|rows, code| {
        if obdium::dtc_reference::DtcKey::parse(&code).is_none() {
            return rows;
        }
        let sources = reporting_sources(&rows, &code);
        if sources.is_empty() {
            return rows;
        }
        // Keep every continuation from a matching ECU, even if the code only
        // occurs in its last chunk. Unattributed evidence stays in view.
        ModelRc::new(VecModel::from(
            rows.iter()
                .filter(|row| {
                    row.source.is_empty()
                        || sources.contains(&row.source)
                        || matches!(
                            row.kind,
                            DtcResultKind::NoReply | DtcResultKind::NoValidatedReplies
                        )
                })
                .collect::<Vec<_>>(),
        ))
    });
    ui.on_dtc_reporters(|rows, code, legacy| {
        if obdium::dtc_reference::DtcKey::parse(&code).is_none() {
            return SharedString::default();
        }
        // Continuations repeat the source. Never attribute a missing reply
        // or a code omitted from the displayed evidence to an ECU.
        reporting_sources(&rows, &code)
            .into_iter()
            .map(|source| display_source(source, legacy.clone()).to_string())
            .collect::<Vec<_>>()
            .join(" · ")
            .into()
    });
    ui.on_dtc_breakdown(|rows| {
        use slint::ModelExt;
        let mut counts = DtcBreakdown::default();
        // Keep only the first identified source and whether another
        // source reported the code. Continuations do not add ECUs.
        let mut codes = std::collections::BTreeMap::new();
        for row in rows.iter() {
            match row.kind {
                DtcResultKind::Codes => {
                    counts.reported += i32::from(!row.continuation);
                    for code in row
                        .lookup_codes
                        .iter()
                        .filter(|code| obdium::dtc_reference::DtcKey::parse(code).is_some())
                    {
                        let (first, shared) = codes
                            .entry(code)
                            .or_insert((SharedString::default(), false));
                        if first.is_empty() {
                            *first = row.source.clone();
                        } else if !row.source.is_empty() && *first != row.source {
                            *shared = true;
                        }
                    }
                }
                DtcResultKind::ZeroCodes => counts.zero += 1,
                DtcResultKind::NoReply => counts.missing += 1,
                DtcResultKind::NoValidatedReplies => counts.unverified += 1,
            }
        }
        let shared = codes
            .iter()
            .filter(|(_, (_, multiple))| *multiple)
            .map(|(code, _)| code.clone())
            .collect::<Vec<_>>();
        counts.shared_codes = ModelRc::new(VecModel::from(shared));
        counts.lookup_codes = ModelRc::new(VecModel::from(codes.into_keys().collect::<Vec<_>>()));
        counts.attention = ModelRc::new(rows.filter(|r| r.kind != DtcResultKind::ZeroCodes));
        counts
    });
    ui.on_readiness_sources(|rows, all, legacy| {
        frame_sources(
            rows.iter()
                .filter(|r| r.kind == ReadinessDisplayKind::EcuSummary && !r.source.is_empty())
                .map(|r| r.source),
            all,
            legacy,
        )
    });
    ui.on_focus_readiness(|rows, index, sources| {
        use slint::ModelExt;
        let Some(source) = usize::try_from(index)
            .ok()
            .and_then(|i| sources.keys.row_data(i))
            .filter(|s| !s.is_empty())
        else {
            return rows;
        };
        // Keep every summary and every unresolved monitor in its ECU group.
        ModelRc::new(rows.filter(move |row| {
            row.kind != ReadinessDisplayKind::Monitor
                || !row.can_hide
                || row.source.is_empty()
                || row.source == source
        }))
    });
    ui.on_differing_monitors(differing_monitors);
    ui.on_readiness_attention(|rows| {
        use slint::ModelExt;
        ModelRc::new(rows.filter(|row| !row.can_hide))
    });
    ui.on_grouped_count(|value| match u64::try_from(value) {
        Ok(number) => diagnostic_view::grouped_count(number).into(),
        Err(_) => "—".into(),
    });
    ui.on_source_label(display_source);
    ui.on_native_sources(|rows, all, legacy| {
        frame_sources(rows.iter().map(|r| r.sample.source), all, legacy)
    });
    ui.on_recorded_sources(|rows, all, legacy| {
        frame_sources(rows.iter().map(|r| r.source), all, legacy)
    });
    ui.on_native_warning(|row| native_warning(&row));
    ui.on_recorded_warning(|row| recorded_warning(&row));
    ui.on_native_attention(|rows| {
        use slint::ModelExt;
        ModelRc::new(rows.filter(native_warning))
    });
    ui.on_recorded_attention(|rows| {
        use slint::ModelExt;
        ModelRc::new(rows.filter(recorded_warning))
    });
    ui.on_select_native_frames(|rows, index, sources| {
        select_frames(rows, index, sources, |r| &r.sample.source)
    });
    ui.on_select_recorded_frames(|rows, index, sources| {
        select_frames(rows, index, sources, |r| &r.source)
    });
    ui.on_measurement_text(|text, index| {
        if UiLanguage::from_index(index) == Some(UiLanguage::PortuguesePortugal) {
            // OEM units can contain punctuation. Only localize the numeric prefix.
            let number = text.split(' ').next().unwrap_or_default();
            if number.contains('.') && number.parse::<f64>().is_ok() {
                return text.replacen('.', ",", 1).into();
            }
        }
        text
    });
}

fn verify_manual_selection(ui: &PreviewWindow) -> io::Result<()> {
    let snapshot = obdium::diagnostic_worker::CapabilitySnapshot::from_offline_automatic_probe(
        "A6",
        "7E8 06 41 00 00 18 00 00",
    )
    .map_err(|_| io::Error::other("Invalid synthetic PID support"))?;
    refresh_live_pid_names(ui, &diagnostic_view::supported_live_pids(&snapshot));
    let names = ui.get_live_names();
    if names.row_count() != 3
        || !names
            .row_data(1)
            .is_some_and(|label| label.ends_with(" · 010C"))
        || !names
            .row_data(2)
            .is_some_and(|label| label.ends_with(" · 010D"))
    {
        return Err(io::Error::other(
            "Supported Mode 01 codes missing from selector",
        ));
    }
    ui.on_live_code_index(move |code| diagnostic_view::live_code_index(Some(&snapshot), &code));
    let sent = Rc::new(Cell::new(false));
    let observed = Rc::clone(&sent);
    ui.on_read_live(move |_| observed.set(true));
    for (code, index) in [("010c", 1), ("010C 04", 0), ("010D", 2), ("04", 0)] {
        ui.invoke_select_live_code(code.into());
        if ui.get_live_index() != index || sent.get() {
            return Err(io::Error::other(
                "Manual PID selection or read isolation failed",
            ));
        }
    }
    refresh_live_pid_names(ui, &[]);
    Ok(())
}

fn verify_bundled_translation(
    ui: &PreviewWindow,
    language: UiLanguage,
    heading: &str,
    label: &str,
) -> Result<(), std::io::Error> {
    // Exercise the selector callback with persistence disabled in smoke mode.
    ui.invoke_select_language(language.index());
    console::verify_window(ui, language)?;
    pid_inventory::verify_window(ui, language)?;
    display_preferences::verify_window(ui, language)?;
    let (reading, warning) = match language {
        UiLanguage::PortuguesePortugal => ("-2,50", "Comprimento da resposta não verificado"),
        UiLanguage::English => ("-2.50", "Response length not verified"),
    };
    let no_data = RecordedFrame {
        entry: "3".into(),
        frame: "0A".into(),
        no_data: true,
        ..Default::default()
    };
    let expected = match language {
        UiLanguage::PortuguesePortugal => "Registo 3 · Quadro 0x0A · O adaptador indicou NO DATA",
        UiLanguage::English => "Entry 3 · Frame 0x0A · Adapter reported NO DATA",
    };
    if ui.invoke_recorded_frame_text(no_data) != expected {
        return Err(io::Error::other(
            "Recorded frame NO DATA translation failed",
        ));
    }
    let mut recorded = RecordedFrame {
        entry: "3".into(),
        frame: "0A".into(),
        source: "CAN 7E8".into(),
        ..Default::default()
    };
    let (frame_label, absent) = match language {
        UiLanguage::PortuguesePortugal => (
            "Registo 3 · Quadro 0x0A · CAN 7E8 · Bytes originais ",
            "Sem código associado",
        ),
        UiLanguage::English => (
            "Entry 3 · Frame 0x0A · CAN 7E8 · Raw bytes ",
            "No associated code",
        ),
    };
    for (code, expected, bytes) in [
        ("P0300", "P0300", "42 02 0A 03 00"),
        ("", absent, "42 02 0A 00 00"),
    ] {
        recorded.payload = bytes.into();
        recorded.code = code.into();
        if ui.invoke_recorded_frame_text(recorded.clone()).as_str()
            != format!("{frame_label}{bytes} · {expected}")
        {
            return Err(io::Error::other("Recorded frame translation failed"));
        }
    }
    recorded.payload = "42 0C 0A 1A F9".into();
    recorded.pid = CapabilityPidName::EngineSpeed;
    recorded.value = "1726.25".into();
    recorded.unit = "RPM".into();
    let rpm = match language {
        UiLanguage::PortuguesePortugal => "Rotação do motor: 1726,25 RPM",
        UiLanguage::English => "Engine speed: 1726.25 RPM",
    };
    if ui.invoke_recorded_frame_text(recorded).as_str()
        != format!("{frame_label}42 0C 0A 1A F9 · {rpm}")
    {
        return Err(io::Error::other("Recorded measurement translation failed"));
    }
    verify_recorded_units(ui, language)?;
    verify_recorded_frame_responses(ui, language)?;
    let raw_label = match language {
        UiLanguage::PortuguesePortugal => "bruto",
        UiLanguage::English => "raw",
    };
    let row = CustomPidResultRow {
        source: "CAN 7E8".into(),
        equivalent_value: "".into(),
        equivalent_unit: "".into(),
        value: "-2.50".into(),
        unit: "N.m".into(),
        payload: "62 F1 00 01".into(),
        negative_response: "".into(),
        kind: CustomPidResultKind::Value,
    };
    for (unit, localized) in [
        ("N.m", "N.m"),
        ("Nm", "N·m"),
        ("count", "contagem"),
        ("°", "°"),
        ("g/s", "g/s"),
        ("ratio", "relação"),
        ("mg/stroke", "mg/curso"),
        ("mins", "min"),
        ("Kg/s", "kg/s"),
    ] {
        let expected_unit = match language {
            UiLanguage::English if matches!(unit, "ratio" | "mg/stroke" | "count") => unit,
            _ => localized,
        };
        for (kind, suffix) in [
            (OemRowKind::Value, String::new()),
            (OemRowKind::UnverifiedValue, format!(" | {warning}")),
        ] {
            let sample = oem_profiles::measurement_row(kind, "ECU 1.2", "-2.50", unit);
            if ui.invoke_oem_row_text(sample).as_str()
                != format!("ECU 1.2: {reading} {expected_unit}{suffix}")
            {
                return Err(io::Error::other("OEM unit localization failed"));
            }
        }
        let sample = CustomPidResultRow {
            unit: unit.into(),
            ..row.clone()
        };
        if ui.invoke_custom_pid_result_row_text(sample).as_str()
            != format!("CAN 7E8: {reading} {expected_unit} — {raw_label}: 62 F1 00 01")
        {
            return Err(io::Error::other("Custom unit localization failed"));
        }
    }
    for (number, english, portuguese) in [
        ("3.5", "Equivalent ≈ 3.5 ft·lbf", "Equivalente ≈ 3,5 ft·lbf"),
        (
            "",
            "Conversion to ft·lbf unavailable",
            "Conversão para ft·lbf indisponível",
        ),
    ] {
        let sample = CustomPidResultRow {
            unit: "Nm".into(),
            equivalent_unit: "ft-lb".into(),
            equivalent_value: number.into(),
            ..row.clone()
        };
        let suffix = if language == UiLanguage::English {
            english
        } else {
            portuguese
        };
        if ui.invoke_custom_pid_result_row_text(sample).as_str()
            != format!("CAN 7E8: {reading} N·m — {raw_label}: 62 F1 00 01 · {suffix}")
        {
            return Err(io::Error::other("Custom unit equivalent mismatch"));
        }
    }
    let invalid = CustomPidResultRow {
        kind: CustomPidResultKind::InvalidMeasurement,
        ..row.clone()
    };
    let expected_error = match language {
        UiLanguage::English => "CAN 7E8: invalid measurement",
        UiLanguage::PortuguesePortugal => "CAN 7E8: medição inválida",
    };
    if ui.invoke_custom_pid_result_row_text(invalid) != expected_error {
        return Err(io::Error::other(
            "Invalid custom PID measurement was displayed",
        ));
    }
    if ui.invoke_custom_pid_result_row_text(row).as_str()
        != format!("CAN 7E8: {reading} N.m — {raw_label}: 62 F1 00 01")
    {
        return Err(io::Error::other("Custom PID localization smoke failed"));
    }
    if ui.get_language_index() != language.index()
        || ui.get_localization_probe().as_str() != heading
        || ui.get_language_label().as_str() != label
        || ui.get_language_status_key() != language.temporary_status()
        || ui.get_language_status().is_empty()
    {
        return Err(std::io::Error::other("bundled translation smoke failed"));
    }
    Ok(())
}

fn verify_observation_labels(ui: &PreviewWindow, language: UiLanguage) -> io::Result<()> {
    let (port, zero, one, many) = match language {
        UiLanguage::PortuguesePortugal => ("Pesquisa de portas série concluída com 1 resultado. O adaptador e o veículo ainda não foram verificados.", "Observado há 0 segundos", "Observado há 1 segundo", "Observado há 2 segundos"),
        UiLanguage::English => ("Serial-port scan complete: 1 result. Adapter and vehicle remain unverified.", "Observed 0 seconds ago", "Observed 1 second ago", "Observed 2 seconds ago"),
    };
    ui.set_port_count(1);
    if ui.get_port_status().as_str() != port {
        return Err(io::Error::other("Serial port singular smoke failed"));
    }
    ui.set_port_count(2);
    for (age, expected) in [("0", zero), ("1", one), ("2", many), ("", "")] {
        ui.set_vin_age_value(age.into());
        ui.set_vehicle_scan_age_value(age.into());
        if ui.get_vin_age_description().as_str() != expected
            || ui.get_scan_age_description().as_str() != expected
        {
            return Err(io::Error::other(
                "Observation age localization smoke failed",
            ));
        }
    }
    Ok(())
}

fn verify_probe_labels(ui: &PreviewWindow, protocol: &str, labels: &[&str; 10]) -> io::Result<()> {
    use obdium::diagnostic_worker::CapabilitySnapshot;
    let original = ui.get_native_capability_rows();
    let kwp = "86 F1 10 41 00 00 00 00 01 C9";
    let can11 = "7E8 06 41 00 00 00 00 00";
    let can29 = "18DAF110 06 41 00 00 00 00 00";
    let replies = [
        "41 6B 10 41 00 00 00 00 01 81",
        "48 6B 10 41 00 00 00 00 01 EB",
        "48 6B 10 41 00 00 00 00 01 05",
        kwp,
        kwp,
        can11,
        can29,
        can11,
        can29,
    ];
    for (number, reply) in (1..).zip(replies) {
        let snapshot =
            CapabilitySnapshot::from_offline_automatic_probe(&format!("A{number}"), reply)
                .map_err(|_| io::Error::other("Invalid synthetic protocol fixture"))?;
        let rows =
            slint_capability_detail_rows(diagnostic_view::observed_capability_rows(&snapshot));
        ui.set_native_capability_rows(ModelRc::new(VecModel::from(rows)));
        if ui.get_native_capability_row_one().as_str()
            != format!("PID 00 · {protocol} {number} · {}", labels[number])
        {
            return Err(io::Error::other("PID 00 protocol localization failed"));
        }
    }
    ui.set_native_capability_rows(original);
    for (report, reply) in [("A6", can29), ("A7", can11), ("A6", "NO DATA")] {
        if CapabilitySnapshot::from_offline_automatic_probe(report, reply).is_ok() {
            return Err(io::Error::other("Unverified protocol accepted"));
        }
    }
    Ok(())
}

fn verify_protocol_translations(ui: &PreviewWindow) -> io::Result<()> {
    ui.set_selection_host("COM4 · 115200 Bd".into());
    for (language, labels) in [
        (
            UiLanguage::PortuguesePortugal,
            [
                "Automático",
                "SAE J1850 PWM (41,6 kbit/s)",
                "SAE J1850 VPW (10,4 kbit/s)",
                "ISO 9141-2 (inicialização a 5 baud, 10,4 kbit/s)",
                "ISO 14230-4 KWP (inicialização a 5 baud, 10,4 kbit/s)",
                "ISO 14230-4 KWP (inicialização rápida, 10,4 kbit/s)",
                "ISO 15765-4 CAN (ID de 11 bits, 500 kbit/s)",
                "ISO 15765-4 CAN (ID de 29 bits, 500 kbit/s)",
                "ISO 15765-4 CAN (ID de 11 bits, 250 kbit/s)",
                "ISO 15765-4 CAN (ID de 29 bits, 250 kbit/s)",
            ],
        ),
        (
            UiLanguage::English,
            [
                "Automatic",
                "SAE J1850 PWM (41.6 kbit/s)",
                "SAE J1850 VPW (10.4 kbit/s)",
                "ISO 9141-2 (5-baud init, 10.4 kbit/s)",
                "ISO 14230-4 KWP (5-baud init, 10.4 kbit/s)",
                "ISO 14230-4 KWP (fast init, 10.4 kbit/s)",
                "ISO 15765-4 CAN (11-bit ID, 500 kbit/s)",
                "ISO 15765-4 CAN (29-bit ID, 500 kbit/s)",
                "ISO 15765-4 CAN (11-bit ID, 250 kbit/s)",
                "ISO 15765-4 CAN (29-bit ID, 250 kbit/s)",
            ],
        ),
    ] {
        apply_ui_language(ui, language).map_err(io::Error::other)?;
        let choices = ui.get_protocol_choices();
        let (requested, protocol, slow, fast) = match language {
            UiLanguage::PortuguesePortugal => (
                "Protocolo pedido",
                "Protocolo",
                "KWP · início a 5 baud",
                "KWP · início rápido",
            ),
            UiLanguage::English => (
                "Requested protocol",
                "Protocol",
                "KWP · 5-baud init",
                "KWP · fast init",
            ),
        };
        let short = [
            labels[0],
            "J1850 PWM",
            "J1850 VPW",
            "ISO 9141-2",
            slow,
            fast,
        ];
        if choices.row_count() != labels.len()
            || short
                .iter()
                .enumerate()
                .any(|(i, label)| choices.row_data(i).as_deref() != Some(*label))
        {
            return Err(io::Error::other("Protocol selector localization failed"));
        }
        for (index, bits, rate) in [(6, 11, 500), (7, 29, 500), (8, 11, 250), (9, 29, 250)] {
            let expected = match language {
                UiLanguage::PortuguesePortugal => format!("CAN {bits} bits {rate} kbit/s"),
                UiLanguage::English => format!("CAN {bits}-bit {rate} kbit/s"),
            };
            if choices.row_data(index).as_deref() != Some(expected.as_str()) {
                return Err(io::Error::other("CAN selector localization failed"));
            }
        }
        let units = ui.get_unit_choices();
        if units.row_count() != CUSTOM_PID_UNITS.len() + 1 {
            return Err(io::Error::other("Custom unit count changed"));
        }
        for (index, unit) in CUSTOM_PID_UNITS.iter().copied().enumerate() {
            let expected = match (language, unit) {
                (UiLanguage::PortuguesePortugal, "ratio") => "relação",
                (UiLanguage::PortuguesePortugal, "mg/stroke") => "mg/curso",
                (UiLanguage::PortuguesePortugal, "count") => "contagem",
                (_, "Nm") => "N·m",
                (_, "ft-lb") => "ft·lbf",
                (UiLanguage::English, "gal/h") => "US gal/h",
                (UiLanguage::PortuguesePortugal, "gal/h") => "gal EUA/h",
                (_, "mins") => "min",
                (_, "Kg/s") => "kg/s",
                _ => unit,
            };
            if units.row_data(index + 1).as_deref() != Some(expected) {
                return Err(io::Error::other("Custom unit selector mismatch"));
            }
        }
        for (number, label) in (0..).zip(labels) {
            let (_, selection) = ports::selection_parameters(2, number)
                .ok_or_else(|| io::Error::other("Invalid protocol choice"))?;
            ui.set_selection_protocol(selection_number(selection));
            if ui.get_selection_detail().as_str()
                != format!("COM4 · 115200 Bd · {requested} · {label}")
            {
                return Err(io::Error::other("Protocol selection localization failed"));
            }
        }
        verify_probe_labels(ui, protocol, &labels)?;
    }
    ui.set_selection_host("".into());
    if !ui.get_selection_detail().is_empty() {
        return Err(io::Error::other("Stale protocol selection"));
    }
    Ok(())
}

fn verify_restore_confirmation(ui: &PreviewWindow) -> io::Result<()> {
    ui.invoke_prepare_visual_evidence(6, 0, true, true, false);
    ui.set_restore_preferences_confirmed(true);
    ui.invoke_prepare_visual_evidence(1, 0, true, true, false);
    if ui.get_restore_preferences_confirmed() {
        return Err(io::Error::other("Restore confirmation survived navigation"));
    }
    ui.set_restore_preferences_confirmed(true);
    ui.invoke_import_preferences();
    if ui.get_restore_preferences_confirmed() {
        return Err(io::Error::other(
            "Restore confirmation survived import request",
        ));
    }
    Ok(())
}

fn smoke_intake_replay() -> io::Result<ReplayRow> {
    use obdium::replay::{
        RecordedLiveOutcome, RecordedLiveRead, RecordedLiveReply, RecordedLiveValue,
    };
    use obdium::scalar::{Scalar, Unit};
    let pid = LivePid::IntakeAirTemperature;
    let read = RecordedLiveRead {
        entry: 4,
        pid,
        outcome: RecordedLiveOutcome::Replies(vec![RecordedLiveReply {
            source: Some(obdium::isotp::CanId::Standard(0x7E9)),
            payload: vec![0x41, 0x0F, 0x27],
            value: RecordedLiveValue::Measurement(Scalar {
                value: -1.0,
                unit: Unit::Celsius,
            }),
        }]),
    };
    recording::replay_rows(pid, &read)
        .map_err(io::Error::other)?
        .pop()
        .ok_or_else(|| io::Error::other("Missing recorded intake temperature"))
}

fn verify_recorded_units(ui: &PreviewWindow, language: UiLanguage) -> io::Result<()> {
    use preferences::display_units::DisplayUnits;
    let entries: Vec<recording::RecordingEntry> = serde_json::from_str(
        r#"[
        {"request":"020D01","request_type":"Arbitrary","response":"7E8 04 42 0D 01 64"},
        {"request":"020501","request_type":"Arbitrary","response":"7E8 04 42 05 01 29"},
        {"request":"020F01","request_type":"Arbitrary","response":"7E9 04 42 0F 01 27"}
    ]"#,
    )?;
    let (rows, limited) = recording::recorded_frames(&entries);
    let [speed, temperature, intake] = rows.as_slice() else {
        return Err(io::Error::other("Missing recorded unit fixtures"));
    };
    let (mph, fahrenheit) = match language {
        UiLanguage::PortuguesePortugal => (
            "Velocidade do veículo: 62,14 mph",
            "Temperatura do líquido de refrigeração: 33,8 °F",
        ),
        UiLanguage::English => ("Vehicle speed: 62.14 mph", "Coolant temperature: 33.8 °F"),
    };
    let (intake_f, replay_f) = match language {
        UiLanguage::PortuguesePortugal => (
            "Temperatura do ar de admissão: 30,2 °F",
            "Registo 4 · CAN 7E9 · 30,2 °F · Bytes originais 41 0F 27",
        ),
        UiLanguage::English => (
            "Intake air temperature: 30.2 °F",
            "Entry 4 · CAN 7E9 · 30.2 °F · Raw bytes 41 0F 27",
        ),
    };
    let replay = smoke_intake_replay()?;
    let preferences = DisplayUnits::from_indices(2, 0)
        .ok_or_else(|| io::Error::other("Invalid speed selection"))?
        .apply(UnitPreferences::default());
    apply_recorded_units(ui, preferences);
    if limited
        || !ui.invoke_recorded_frame_text(speed.clone()).ends_with(mph)
        || !ui
            .invoke_recorded_frame_text(temperature.clone())
            .ends_with("1 °C")
    {
        return Err(io::Error::other("Recorded speed preference failed"));
    }
    let preferences = DisplayUnits::from_indices(2, 2)
        .ok_or_else(|| io::Error::other("Invalid temperature selection"))?
        .apply(UnitPreferences::default());
    apply_recorded_units(ui, preferences);
    if !ui
        .invoke_recorded_frame_text(temperature.clone())
        .ends_with(fahrenheit)
        || !ui
            .invoke_recorded_frame_text(intake.clone())
            .ends_with(intake_f)
        || ui.invoke_replay_row_text(replay.clone()) != replay_f
    {
        return Err(io::Error::other("Recorded temperature preference failed"));
    }
    apply_recorded_units(ui, UnitPreferences::default());
    if !ui
        .invoke_recorded_frame_text(speed.clone())
        .ends_with("100 km/h")
        || !ui
            .invoke_recorded_frame_text(temperature.clone())
            .ends_with("1 °C")
        || !ui
            .invoke_recorded_frame_text(intake.clone())
            .ends_with("-1 °C")
        || !ui.invoke_replay_row_text(replay).contains(" · -1 °C · ")
    {
        return Err(io::Error::other("Recorded unit restore failed"));
    }
    Ok(())
}

fn verify_preference_translations(ui: &PreviewWindow) -> io::Result<()> {
    ui.set_preference_summary(PreferenceSummary {
        loaded: true,
        save_dtcs: true,
        auto_connect: true,
        speed: "mph".into(),
        torque: "Nm".into(),
        pressure: "PSI".into(),
        ..Default::default()
    });
    for (language, diagnostics, precedence, safety) in [
        (
            UiLanguage::PortuguesePortugal,
            "Guardar DTC: sim. Verificar códigos automaticamente: não.",
            "As escolhas locais têm prioridade sobre cada uma das seis unidades importadas.",
            "A ligação automática na aplicação nativa continua desativada.",
        ),
        (
            UiLanguage::English,
            "Save DTCs: yes. Check codes automatically: no.",
            "Local choices take priority over each of the six imported units.",
            "Native auto-connect remains disabled.",
        ),
    ] {
        apply_ui_language(ui, language).map_err(io::Error::other)?;
        let text = ui.get_preferences_detail();
        if ![diagnostics, precedence, safety, "mph", "PSI", "N·m"]
            .iter()
            .all(|part| text.contains(*part))
        {
            return Err(io::Error::other(
                "Preference summary language switch failed",
            ));
        }
    }
    ui.set_preference_summary(PreferenceSummary::default());
    if !ui.get_preferences_detail().is_empty() {
        return Err(io::Error::other("Stale preference summary"));
    }
    Ok(())
}

fn verify_demo_translations(ui: &PreviewWindow) -> io::Result<()> {
    use session::Observation;
    render_demo_preview(ui, true);
    render_demo_reading(ui, SampleDisplay::Observed(Observation::Rpm(0.5)), Some(42));
    for (language, rpm, identity, heading, reading, missing) in [
        (
            UiLanguage::PortuguesePortugal,
            "0,5 rpm (simulação)",
            "Amostra sintética n.º 42",
            "Velocidade do veículo — respostas observadas",
            "CAN 7E8: 0 km/h — bruto: 41 0D 00",
            "CAN 7E9: sem resposta",
        ),
        (
            UiLanguage::English,
            "0.5 rpm (synthetic)",
            "Synthetic sample #42",
            "Vehicle speed — observed responses",
            "CAN 7E8: 0 km/h — raw: 41 0D 00",
            "CAN 7E9: no reply",
        ),
    ] {
        apply_ui_language(ui, language).map_err(io::Error::other)?;
        let rows = ui.get_demo_live_rows();
        if ui.get_rpm_text().as_str() != rpm
            || ui.get_sample_identity().as_str() != identity
            || ui.get_demo_live_heading().as_str() != heading
            || rows.row_count() != 2
            || !rows
                .row_data(0)
                .is_some_and(|row| ui.invoke_live_result_row_text(row).as_str() == reading)
            || !rows
                .row_data(1)
                .is_some_and(|row| ui.invoke_live_result_row_text(row).as_str() == missing)
        {
            return Err(io::Error::other("Synthetic sample language switch failed"));
        }
    }
    for language in [UiLanguage::English, UiLanguage::PortuguesePortugal] {
        apply_ui_language(ui, language).map_err(io::Error::other)?;
        let localized = |english, portuguese| match language {
            UiLanguage::English => english,
            UiLanguage::PortuguesePortugal => portuguese,
        };
        for (value, expected) in [
            (0.0, localized("0 rpm (synthetic)", "0 rpm (simulação)")),
            (
                1726.25,
                localized("1726.25 rpm (synthetic)", "1726,25 rpm (simulação)"),
            ),
        ] {
            render_demo_reading(
                ui,
                SampleDisplay::Observed(Observation::Rpm(value)),
                Some(42),
            );
            if ui.get_rpm_text().as_str() != expected {
                return Err(io::Error::other(format!(
                    "Unexpected synthetic RPM for {language:?}: {value}"
                )));
            }
        }
        for invalid in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -0.25, 16384.0] {
            render_demo_reading(
                ui,
                SampleDisplay::Observed(Observation::Rpm(invalid)),
                Some(42),
            );
            if ui.get_rpm_text().as_str() != localized("Invalid measurement", "Medição inválida")
                || !ui.get_sample_identity().is_empty()
            {
                return Err(io::Error::other(format!(
                    "Invalid synthetic RPM was displayed as a reading for {language:?}"
                )));
            }
        }
        for (display, expected) in [
            (
                SampleDisplay::Pending,
                localized("Waiting for sample", "A aguardar a amostra"),
            ),
            (
                SampleDisplay::Timeout,
                localized("Timed out", "Tempo de espera esgotado"),
            ),
            (
                SampleDisplay::InvalidClock,
                localized(
                    "Invalid request clock",
                    "Referência temporal do pedido inválida",
                ),
            ),
            (
                SampleDisplay::Stale,
                localized(
                    "Stale sample — request again",
                    "Amostra desatualizada — volte a pedir uma leitura",
                ),
            ),
            (
                SampleDisplay::Observed(Observation::NoData),
                localized("No data", "Sem dados"),
            ),
            (
                SampleDisplay::Observed(Observation::Invalid),
                localized("Invalid measurement", "Medição inválida"),
            ),
            (
                SampleDisplay::Observed(Observation::SourceTimeout),
                localized(
                    "Source read timed out",
                    "Tempo de espera pela leitura da fonte esgotado",
                ),
            ),
            (
                SampleDisplay::Observed(Observation::SourceDisconnected),
                localized("Source disconnected", "Fonte desligada"),
            ),
            (
                SampleDisplay::Observed(Observation::Unsupported),
                localized("Unsupported observation", "Observação não suportada"),
            ),
            (
                SampleDisplay::Observed(Observation::SourceFailure),
                localized("Source read failed", "Falha na leitura da fonte"),
            ),
            (
                SampleDisplay::Unavailable,
                localized("Unavailable", "Indisponível"),
            ),
        ] {
            render_demo_reading(ui, SampleDisplay::Observed(Observation::Rpm(0.5)), Some(42));
            render_demo_reading(ui, display, None);
            if ui.get_rpm_text().as_str() != expected || !ui.get_sample_identity().is_empty() {
                return Err(io::Error::other(format!(
                    "Synthetic reading status failed for {language:?}: {expected}"
                )));
            }
        }
    }
    render_demo_preview(ui, false);
    Ok(())
}

fn verify_offline_coverage(ui: &PreviewWindow) -> io::Result<()> {
    use obdium::oem_offline::{EcuReport, OfflineReport};
    use obdium::oem_registry::RegistryError;
    use obdium::pid_support::EcuSource;
    let mut report = OfflineReport {
        ecus: vec![
            EcuReport {
                source: EcuSource::Can11(0x7e8),
                profile: Ok("synthetic".into()),
                readings: Vec::new(),
            },
            EcuReport {
                source: EcuSource::Can11(0x7e9),
                profile: Err(RegistryError::InvalidSoftware),
                readings: Vec::new(),
            },
        ],
        unreadable: 3,
    };
    render_oem_report(ui, OemStatus::Evaluated, Some(&report));
    for (language, expected) in [
        (
            UiLanguage::PortuguesePortugal,
            "ECU com perfil OEM: 1 · Sem perfil: 1 · Respostas ilegíveis: 3",
        ),
        (
            UiLanguage::English,
            "ECUs with OEM profiles: 1 · Without a profile: 1 · Unreadable replies: 3",
        ),
    ] {
        apply_ui_language(ui, language).map_err(io::Error::other)?;
        if ui.get_offline_coverage_text().as_str() != expected {
            return Err(io::Error::other("Offline coverage translation failed"));
        }
        let origin = match language {
            UiLanguage::PortuguesePortugal => "Protocolo antigo 0A",
            UiLanguage::English => "Legacy 0A",
        };
        let heading = oem_profiles::row(OemRowKind::EcuHeading, "Legacy 0A", "");
        let measurement = oem_profiles::measurement_row(OemRowKind::Value, "Legacy 0A", "42", "V");
        if scan_measurement_label(ui, "MAP", "Legacy 0A") != format!("MAP | {origin}")
            || scan_measurement_label(ui, "MAP", "") != "MAP"
            || ui.invoke_oem_row_text(heading).as_str() != format!("ECU {origin}")
            || ui.invoke_oem_row_text(measurement).as_str() != "Legacy 0A: 42 V"
        {
            return Err(io::Error::other("OEM origin or measurement label changed"));
        }
        for (error, pt, en) in [
            (
                RegistryError::InvalidSoftware,
                "Resposta de versão de software inválida",
                "Invalid software version reply",
            ),
            (
                RegistryError::ConflictingSoftware,
                "Versões de software contraditórias",
                "Conflicting software versions",
            ),
            (
                RegistryError::SoftwareNegativeResponse,
                "Resposta negativa ao pedido de versão de software",
                "Negative response to the software version request",
            ),
        ] {
            let row = oem_profiles::profile_row(EcuSource::Can11(0x7e9), Err(&error));
            let reason = match language {
                UiLanguage::PortuguesePortugal => pt,
                UiLanguage::English => en,
            };
            if ui.invoke_oem_row_text(row).as_str() != format!("CAN 7E9 | {reason}") {
                return Err(io::Error::other("Software evidence translation failed"));
            }
            let legacy = oem_profiles::profile_row(EcuSource::Legacy(0x0A), Err(&error));
            if ui.invoke_oem_row_text(legacy).as_str() != format!("{origin} | {reason}") {
                return Err(io::Error::other("Legacy OEM origin translation failed"));
            }
        }
    }
    report.ecus.clear();
    render_oem_report(ui, OemStatus::Evaluated, Some(&report));
    if ui.get_offline_coverage_text().as_str() != "No ECU supplied usable OEM identification data."
    {
        return Err(io::Error::other("Empty OEM evidence not reported"));
    }
    render_oem_report(ui, OemStatus::None, None);
    if !ui.get_offline_coverage_text().is_empty() || ui.get_oem_rows().row_count() != 0 {
        return Err(io::Error::other("Stale offline coverage"));
    }
    Ok(())
}

fn verify_scan_coverage(ui: &PreviewWindow) -> io::Result<()> {
    for (language, expected, unavailable) in [
        (
            UiLanguage::PortuguesePortugal,
            "ECU detetadas: 2 · Correspondências OEM únicas: 1 · Apenas OBD genérico: 1",
            "Registo OEM indisponível. Apenas valores OBD genéricos.",
        ),
        (
            UiLanguage::English,
            "ECUs detected: 2 · Unique OEM matches: 1 · Generic OBD only: 1",
            "OEM registry unavailable. Generic OBD values only.",
        ),
    ] {
        apply_ui_language(ui, language).map_err(io::Error::other)?;
        ui.set_scan_coverage(scan_coverage(2, 1));
        let row = oem_profiles::row(OemRowKind::RegistryUnavailable, "", "");
        if ui.get_scan_coverage_text().as_str() != expected
            || ui.invoke_oem_row_text(row.clone()).as_str() != unavailable
        {
            return Err(io::Error::other("OEM coverage translation failed"));
        }
        ui.set_vehicle_scan_rows(ModelRc::new(VecModel::from(vec![row])));
        ui.set_vehicle_scan_age_present(true);
        clear_scan_display(ui, VehicleScanStatus::None);
        if !ui.get_scan_coverage_text().is_empty()
            || ui.get_vehicle_scan_rows().row_count() != 0
            || ui.get_vehicle_scan_age_present()
        {
            return Err(io::Error::other("Previous vehicle remained visible"));
        }
    }
    Ok(())
}

fn verify_partial_scan_translations(ui: &PreviewWindow) -> io::Result<()> {
    for (language, status) in [
        (
            UiLanguage::PortuguesePortugal,
            "Identificação concluída com resultados parciais. Algumas leituras previstas estão indisponíveis.",
        ),
        (
            UiLanguage::English,
            "Identification finished with partial results. Some planned readings are unavailable.",
        ),
    ] {
        apply_ui_language(ui, language).map_err(io::Error::other)?;
        if ui
            .invoke_vehicle_scan_status_text(VehicleScanStatus::Partial)
            .as_str()
            != status
        {
            return Err(io::Error::other("Partial scan translation failed"));
        }
        let mut groups = EcuGroups::default();
        groups.add_live_read(ui, &diagnostic_view::synthetic_diagnostic_preview(), UnitPreferences::default());
        let rows = groups.into_rows();
        let (reading, missing) = match language {
            UiLanguage::PortuguesePortugal => ("Velocidade do veículo | CAN 7E8: 0 km/h — bruto: 41 0D 00", "Velocidade do veículo | CAN 7E9: Sem resposta"),
            UiLanguage::English => ("Vehicle speed | CAN 7E8: 0 km/h — raw: 41 0D 00", "Vehicle speed | CAN 7E9: No reply"),
        };
        if rows.len() != 4
            || ui.invoke_oem_row_text(rows[1].clone()).as_str() != reading
            || ui.invoke_oem_row_text(rows[3].clone()).as_str() != missing
        {
            return Err(io::Error::other("Scan response bytes or missing ECU mismatch"));
        }
        for (state, pt, en) in [
            (diagnostic_view::LiveDisplayKind::InvalidMeasurement, "medição inválida", "invalid measurement"),
            (diagnostic_view::LiveDisplayKind::NoValidatedReadings, "Não foram validadas leituras da ECU", "No validated ECU readings"),
            (diagnostic_view::LiveDisplayKind::UnverifiedScale, "Medição indisponível até ser verificada a escala específica da ECU", "Measurement unavailable until its ECU-specific scale is verified"),
        ] {
            let expected = match language {
                UiLanguage::PortuguesePortugal => pt,
                UiLanguage::English => en,
            };
            let row = oem_profiles::row(scan_measurement_kind(state), "MAP | CAN 7E8", "");
            if ui.invoke_oem_row_text(row).as_str() != format!("MAP | CAN 7E8: {expected}") {
                return Err(io::Error::other("Scan measurement translation failed"));
            }
        }
        for (kind, pt, en) in [
            (
                OemRowKind::VinNoReply,
                "CAN 7E9: sem resposta ao pedido de VIN",
                "CAN 7E9: no VIN reply",
            ),
            (
                OemRowKind::ReadinessNoReply,
                "CAN 7E9: sem resposta ao pedido de prontidão",
                "CAN 7E9: no readiness reply",
            ),
            (
                OemRowKind::DtcNoReply,
                "CAN 7E9: sem resposta ao pedido de códigos de avaria confirmados",
                "CAN 7E9: no reply for confirmed trouble codes",
            ),
            (
                OemRowKind::ReadinessUnsupported,
                "CAN 7E9: PID 01 não suportado",
                "CAN 7E9: PID 01 unsupported",
            ),
        ] {
            let expected = match language {
                UiLanguage::PortuguesePortugal => pt,
                UiLanguage::English => en,
            };
            let row = oem_profiles::row(kind, "CAN 7E9", "");
            if ui.invoke_oem_row_text(row).as_str() != expected {
                return Err(io::Error::other("ECU response translation failed"));
            }
        }
    }
    Ok(())
}

fn verify_forget_status_translations(ui: &PreviewWindow) -> io::Result<()> {
    for (kind, pt, en) in [
        (OemRowKind::CacheClockInvalid, "As capacidades não foram guardadas. Verifique a data e a hora do sistema.", "Capabilities were not saved. Check the system date and time."),
        (OemRowKind::CacheNoIdentity, "As capacidades não foram guardadas porque não foi possível determinar um VIN único.", "Capabilities were not saved because no unique VIN was available."),
        (OemRowKind::CacheNoProbe, "As capacidades não foram guardadas por falta de dados do protocolo ou das capacidades.", "Capabilities were not saved because the protocol or capability data was missing."),
    ] {
        for (language, expected) in [(UiLanguage::PortuguesePortugal, pt), (UiLanguage::English, en)] {
            apply_ui_language(ui, language).map_err(io::Error::other)?;
            let row = oem_profiles::row(kind, "", "");
            if ui.invoke_oem_row_text(row).as_str() != expected {
                return Err(io::Error::other("Capability storage translation failed"));
            }
        }
    }
    for (status, pt, en) in [
        (
            ForgetStatus::Forgotten,
            "As capacidades guardadas foram removidas.",
            "Remembered capabilities were forgotten",
        ),
        (
            ForgetStatus::Failed,
            "Não foi possível remover as capacidades. Podem continuar guardadas.",
            "Could not forget the saved capabilities. They may still be stored.",
        ),
        (ForgetStatus::None, "", ""),
    ] {
        ui.set_forget_status(status);
        for (language, expected) in [
            (UiLanguage::PortuguesePortugal, pt),
            (UiLanguage::English, en),
        ] {
            apply_ui_language(ui, language).map_err(io::Error::other)?;
            if ui.get_capability_cache_status().as_str() != expected {
                return Err(io::Error::other(
                    "Capability removal language switch failed",
                ));
            }
        }
    }
    Ok(())
}

fn verify_vin_steps(ui: &PreviewWindow, language: UiLanguage) -> io::Result<()> {
    let (sequence, no_data, incomplete, unsupported, missing, peer) = match language {
        UiLanguage::English => (
            "0902 checks support with 0900, then the message count with 0901 before reading the VIN. No automatic retry.",
            "0901 · NO DATA. The VIN request stopped before 0902.",
            "0901 · Missing replies. The VIN request stopped before 0902.",
            "0900 · No ECU reported support for both 0901 and 0902.",
            "Legacy 10 · No reply to 0901.",
            "Legacy 10 did not report support for both 0901 and 0902.",
        ),
        UiLanguage::PortuguesePortugal => (
            "Antes de ler o VIN, 0902 verifica o suporte com 0900 e a contagem de mensagens com 0901. Não há nova tentativa automática.",
            "0901 · NO DATA. A leitura do VIN parou antes de 0902.",
            "0901 · Faltam respostas. A leitura do VIN parou antes de 0902.",
            "0900 · Nenhuma ECU indicou suporte para 0901 e 0902 em conjunto.",
            "Protocolo antigo 10 · Sem resposta a 0901.",
            "Protocolo antigo 10 não indicou suporte para 0901 e 0902 em conjunto.",
        ),
    };
    ui.set_legacy_protocol(true);
    ui.set_console_code("0902".into());
    ui.set_console_gate(ConsoleGate::Ready);
    ui.set_vin_last_command("0901".into());
    if ui.get_vin_sequence() != sequence
        || ui.get_console_message() != sequence
        || ui.get_vin_outcome() != no_data
        || ui.invoke_vin_missing_text("Legacy 10".into()) != missing
        || ui.invoke_vin_unsupported_text("Legacy 10".into()) != peer
    {
        return Err(io::Error::other("VIN prerequisite text mismatch"));
    }
    ui.set_vin_no_data(false);
    ui.set_vin_incomplete(true);
    if ui.get_vin_outcome() != incomplete {
        return Err(io::Error::other("VIN prerequisites must not imply a value"));
    }
    ui.set_vin_incomplete(false);
    ui.set_vin_last_command("0900".into());
    ui.set_vin_unsupported(true);
    if ui.get_vin_outcome() != unsupported {
        return Err(io::Error::other("VIN support status lost"));
    }
    ui.set_vin_unsupported(false);
    ui.set_vin_last_command(Default::default());
    ui.set_vin_no_data(true);
    ui.set_console_code(Default::default());
    ui.set_console_gate(ConsoleGate::Idle);
    ui.set_legacy_protocol(false);
    Ok(())
}

fn verify_no_data_messages(ui: &PreviewWindow) -> Result<(), io::Error> {
    let ecu = obdium::pid_support::EcuSource::Can11(0x7e8);
    let report = ScanReport {
        vin_status: Some(VinReadStatus::NoData),
        missing_vin_sources: vec![ecu],
        readiness: Some(ReadinessRead {
            status: ReadinessReadStatus::NoData,
            replies: Vec::new(),
            missing_sources: vec![ecu],
            unsupported_sources: Vec::new(),
        }),
        ..ScanReport::default()
    };
    let mut groups = EcuGroups::default();
    groups.add_response_statuses(&report);
    ui.set_vehicle_scan_rows(ModelRc::new(VecModel::from(groups.into_rows())));
    ui.set_vin_result_present(true);
    ui.set_vin_no_data(true);
    ui.set_custom_pid_display_status_key(CustomPidDisplayStatus::AdapterNoData);
    for (language, vin, pid, readiness, missing_vin, missing_readiness) in [
        (
            UiLanguage::English,
            "NO DATA — the adapter returned no VIN data",
            "NO DATA — the adapter returned no data for this custom PID",
            "NO DATA — the adapter returned no readiness response",
            "CAN 7E8: no VIN reply",
            "CAN 7E8: no readiness reply",
        ),
        (
            UiLanguage::PortuguesePortugal,
            "NO DATA — o adaptador não devolveu dados do VIN",
            "NO DATA — o adaptador não devolveu dados para este PID personalizado",
            "NO DATA — o adaptador não devolveu resposta de prontidão",
            "CAN 7E8: sem resposta ao pedido de VIN",
            "CAN 7E8: sem resposta ao pedido de prontidão",
        ),
    ] {
        apply_ui_language(ui, language).map_err(io::Error::other)?;
        verify_vin_steps(ui, language)?;
        if ui.get_vin_no_data_message().as_str() != vin
            || ui.get_custom_pid_display_status().as_str() != pid
        {
            return Err(io::Error::other(
                "VIN or custom PID NO DATA translation failed",
            ));
        }
        let rows: Vec<_> = ui
            .get_vehicle_scan_rows()
            .iter()
            .map(|row| ui.invoke_oem_row_text(row).to_string())
            .collect();
        if rows
            != [
                vin,
                readiness,
                "ECU CAN 7E8",
                missing_vin,
                missing_readiness,
            ]
        {
            return Err(io::Error::other(
                "Scan lost adapter NO DATA or ECU evidence",
            ));
        }
    }
    clear_scan_display(ui, VehicleScanStatus::None);
    ui.set_vin_result_present(false);
    ui.set_custom_pid_display_status_key(CustomPidDisplayStatus::NoEcuReply);
    if !ui.get_vin_no_data_message().is_empty()
        || ui.get_custom_pid_display_status().as_str() != "Nenhuma ECU respondeu"
    {
        return Err(io::Error::other("Stale NO DATA message"));
    }
    ui.set_vin_no_data(false);
    ui.set_custom_pid_display_status_key(CustomPidDisplayStatus::None);
    Ok(())
}

fn verify_recorded_pending(ui: &PreviewWindow) -> io::Result<()> {
    use obdium::{
        dtc_transaction::DtcService,
        isotp::CanId,
        mid::{Mode06ParseError, MonitorDiscoveryError, RecordedMonitorError},
        replay::{RecordedCanOutcome, RecordedDtcRead, RecordedReadinessRead},
    };
    use slint::Model;
    let ecu = CanId::Standard(0x7EA);
    let code = 0x78;
    let service = DtcService::Pending;
    recorded_dtc::render(
        ui,
        service,
        Ok(RecordedDtcRead {
            entry: 8,
            service,
            outcome: RecordedCanOutcome::Negative { ecu, code },
        }),
    );
    recorded_readiness::render(
        ui,
        Ok(RecordedReadinessRead {
            entry: 9,
            outcome: RecordedCanOutcome::Negative { ecu, code },
        }),
    );
    let query = monitor::Query::parse("10", "01")
        .ok_or_else(|| io::Error::other("Invalid monitor fixture"))?;
    let cause = Mode06ParseError::NegativeResponse { ecu, code };
    for error in [
        RecordedMonitorError::Discovery(MonitorDiscoveryError::Parse(cause)),
        RecordedMonitorError::Result(cause),
    ] {
        monitor::render(ui, query, Err(error));
        for (language, waiting, category) in [
            (
                UiLanguage::PortuguesePortugal,
                "Resposta pendente. Este registo não contém a resposta final.",
                "Pendentes",
            ),
            (
                UiLanguage::English,
                "Response pending. This entry has no final reply.",
                "Pending",
            ),
        ] {
            apply_ui_language(ui, language).map_err(io::Error::other)?;
            let dtc = ui.get_recorded_dtc_message();
            let readiness = ui.get_recorded_readiness_message();
            let detail = format!("{waiting} · CAN 7EA · NRC 0x78");
            if !dtc.contains(category)
                || !dtc.ends_with(&detail)
                || !readiness.ends_with(&detail)
                || ui.get_monitor_message() != waiting
                || ui.get_monitor_identity() != "#10 · MID 01 · CAN 7EA · NRC 0x78"
                || ui.get_recorded_dtc_rows().row_count() != 0
                || ui.get_recorded_readiness_rows().row_count() != 0
                || ui.get_monitor_rows().row_count() != 0
            {
                return Err(io::Error::other(format!(
                    "Recorded pending evidence mismatch: {dtc} / {readiness} / {}",
                    ui.get_monitor_message()
                )));
            }
        }
    }
    Ok(())
}

fn verify_pending_response(
    ui: &PreviewWindow,
    cleanup: CleanupPhase,
    suffix: &str,
    language: UiLanguage,
) -> io::Result<()> {
    use obdium::pid_support::EcuSource;
    let source = EcuSource::Can11(0x7E8);
    let code = 0x78;
    let (generic,dtc)=match language {
        UiLanguage::English=>(
            "CAN 7E8 reported a pending response (NRC 0x78). No final reply was received.",
            "CAN 7E8 reported a pending response for DTC service 0x03 (NRC 0x78). No final reply was received. No automatic retry.",
        ),
        UiLanguage::PortuguesePortugal=>(
            "CAN 7E8 indicou uma resposta pendente (NRC 0x78). Não foi recebida uma resposta final.",
            "CAN 7E8 indicou uma resposta pendente para o serviço DTC 0x03 (NRC 0x78). Não foi recebida uma resposta final. Não há nova tentativa automática.",
        ),
    };
    let (multiple, pending, mismatch) = match language {
        UiLanguage::English => (
            "Service 0x07 · ECU 0x10 · NRC 0x12 / ECU 0x11 · NRC 0x11. No codes displayed. No automatic retry. Positive replies from ECU 0x12.",
            "Service 0x07 · ECU 0x10 · NRC 0x78 / ECU 0x11 · NRC 0x11. NRC 0x78 means no final reply yet. No codes displayed. No automatic retry. Positive replies from ECU 0x12.",
            "Legacy 10: the 0101 count is missing or does not match 03. No codes displayed. Run a new probe.",
        ),
        UiLanguage::PortuguesePortugal => (
            "Serviço 0x07 · ECU 0x10 · NRC 0x12 / ECU 0x11 · NRC 0x11. Os códigos não são apresentados. Não há nova tentativa automática. Respostas positivas de ECU 0x12.",
            "Serviço 0x07 · ECU 0x10 · NRC 0x78 / ECU 0x11 · NRC 0x11. O NRC 0x78 indica que ainda não há resposta final. Os códigos não são apresentados. Não há nova tentativa automática. Respostas positivas de ECU 0x12.",
            "Protocolo antigo 10: falta a contagem de 0101 ou esta não corresponde a 03. Os códigos não são apresentados. Faça uma nova sondagem.",
        ),
    };
    let (vin_pending, vin_refused) = match language {
        UiLanguage::English => (
            "0901 · ECU 0x10 · NRC 0x78 / ECU 0x11 · NRC 0x11. NRC 0x78 means no final reply yet. No VIN displayed. No automatic retry. Positive replies from ECU 0x12.",
            "0901 · ECU 0x10 · NRC 0x12 / ECU 0x11 · NRC 0x11. No VIN displayed. No automatic retry. Positive replies from ECU 0x12.",
        ),
        UiLanguage::PortuguesePortugal => (
            "0901 · ECU 0x10 · NRC 0x78 / ECU 0x11 · NRC 0x11. O NRC 0x78 indica que ainda não há resposta final. O VIN não é apresentado. Não há nova tentativa automática. Respostas positivas de ECU 0x12.",
            "0901 · ECU 0x10 · NRC 0x12 / ECU 0x11 · NRC 0x11. O VIN não é apresentado. Não há nova tentativa automática. Respostas positivas de ECU 0x12.",
        ),
    };
    let vin_failure = |first| DiagnosticSessionFailure::VinRefusals {
        request: obdium::vin_transaction::VinRequest::Count,
        positives: [EcuSource::Legacy(0x12)].into(),
        replies: [
            (EcuSource::Legacy(0x10), first),
            (EcuSource::Legacy(0x11), 0x11),
        ]
        .into(),
    };
    let refusals = |first| DiagnosticSessionFailure::MultipleDtcResponses {
        service: 7,
        positives: [EcuSource::Legacy(0x12)].into(),
        refusals: [
            (EcuSource::Legacy(0x10), first),
            (EcuSource::Legacy(0x11), 0x11),
        ]
        .into(),
    };
    let (multi, partial) = match language {
        UiLanguage::English => (
            "010D · ECU 0x10 · NRC 0x12 / ECU 0x11 · NRC 0x11. No values displayed. No automatic retry.",
            "010D · CAN 7E8 · NRC 0x78. No final reply for NRC 0x78. Positive replies from CAN 7E9. No values displayed. No automatic retry.",
        ),
        UiLanguage::PortuguesePortugal => (
            "010D · ECU 0x10 · NRC 0x12 / ECU 0x11 · NRC 0x11. Os valores não são apresentados. Não há nova tentativa automática.",
            "010D · CAN 7E8 · NRC 0x78. Falta a resposta final para o NRC 0x78. Respostas positivas de CAN 7E9. Os valores não são apresentados. Não há nova tentativa automática.",
        ),
    };
    for (failure, message) in [
        (vin_failure(0x78), vin_pending),
        (vin_failure(0x12), vin_refused),
        (refusals(0x12), multiple),
        (refusals(0x78), pending),
        (
            DiagnosticSessionFailure::DtcCountMismatch(EcuSource::Legacy(0x10)),
            mismatch,
        ),
        (
            DiagnosticSessionFailure::MultipleMode01Responses {
                pid: 0x0D,
                refusals: [
                    (EcuSource::Legacy(0x10), 0x12),
                    (EcuSource::Legacy(0x11), 0x11),
                ]
                .into(),
                positives: [].into(),
            },
            multi,
        ),
        (
            DiagnosticSessionFailure::MultipleMode01Responses {
                pid: 0x0D,
                refusals: [(source, 0x78)].into(),
                positives: [EcuSource::Can11(0x7E9)].into(),
            },
            partial,
        ),
        (
            DiagnosticSessionFailure::NegativeResponse { source, code },
            generic,
        ),
        (
            DiagnosticSessionFailure::DtcNegativeResponse {
                source,
                service: 0x03,
                code,
            },
            dtc,
        ),
    ] {
        let (status, source, code, expected) = native_failure_status(failure);
        NativePresentation {
            status,
            source,
            code,
            expected,
            cleanup,
        }
        .apply(ui);
        if ui.get_native_status().as_str() != format!("{message} {suffix}") {
            return Err(io::Error::other("Pending ECU response or cleanup mismatch"));
        }
    }
    Ok(())
}

fn verify_bundled_status_translations(ui: &PreviewWindow) -> Result<(), io::Error> {
    apply_ui_language(ui, UiLanguage::PortuguesePortugal).map_err(io::Error::other)?;
    ui.set_custom_pid_input_status_key(CustomPidInputStatus::Unsupported);
    if ui.get_custom_pid_input_status().as_str()
        != "Esta definição ainda não está pronta. O modo 01 exige que o inventário desta sessão indique suporte para o PID; o modo 22 exige uma verificação atual em CAN clássico."
    {
        return Err(io::Error::other("PT-PT custom PID support guidance failed"));
    }
    apply_ui_language(ui, UiLanguage::English).map_err(io::Error::other)?;
    if ui.get_custom_pid_input_status().as_str()
        != "This definition is not ready. Mode 01 requires this session's inventory to report PID support; Mode 22 requires a current classic CAN probe."
    {
        return Err(io::Error::other("English custom PID support guidance failed"));
    }
    apply_ui_language(ui, UiLanguage::PortuguesePortugal).map_err(io::Error::other)?;
    ui.set_custom_pid_input_status_key(CustomPidInputStatus::None);
    ui.set_native_status_key(UiStatus::NativeDisconnected);
    ui.set_demo_status_key(UiStatus::DemoStopped);
    ui.set_preferences_status_key(UiStatus::PreferencesSnapshotLoaded);
    ui.set_language_status_key(UiStatus::LanguagePortugueseSaved);
    ui.set_port_count(2);
    ui.set_port_status_key(UiStatus::PortScanComplete);
    ui.set_recording_replay_available(true);
    ui.set_recording_replay_status_key(UiStatus::RecordingReplayUnavailable);
    if ui.get_recording_replay_status().as_str() != "Serviço de reprodução offline indisponível"
    {
        return Err(io::Error::other("PT-PT unavailable replay message failed"));
    }
    ui.set_recording_replay_status_key(UiStatus::RecordingReplayReady);
    refresh_recording_replay_names(ui);
    verify_recorded_scale_warning(ui, UiLanguage::PortuguesePortugal)?;
    ui.set_recording_response_index(replay_response_index(LivePid::EngineSpeed));
    ui.set_recording_replay_index(4);
    ui.set_recording_replay_rows(ModelRc::new(VecModel::from(
        recording::replay_rows(LivePid::EngineSpeed, &smoke_replay_read())
            .map_err(io::Error::other)?,
    )));
    render_recording_summary(
        ui,
        Some(RecordingSummary {
            entry_count: 2,
            non_empty_response_count: 1,
            empty_response_count: 1,
            incomplete_final_entry: false,
        }),
        UiStatus::RecordingImported,
    );
    if ui.get_native_status().as_str()
        != "Sessão nativa: desligada; não foi observada comunicação com o veículo"
        || ui.get_demo_status().as_str() != "Demonstração parada"
        || ui.get_preferences_status().as_str() != "Conjunto de preferências carregado"
        || ui.get_language_status().as_str() != "Idioma guardado: Português (Portugal)"
        || ui.get_port_status().as_str()
            != "Pesquisa de portas série concluída com 2 resultados. O adaptador e o veículo ainda não foram verificados."
        || ui.get_recording_status().as_str()
            != "Gravação carregada para reprodução offline"
        || ui.get_recording_safety_note().as_str()
            != "A reprodução é local e apenas de leitura. Não abre um adaptador. Cada PID avança de forma independente; não é reconstruída uma cronologia global da gravação."
        || ui.get_recording_replay_status().as_str()
            != "Reprodução offline pronta. Os fluxos de resposta PID avançam de forma independente."
        || ui.get_recording_replay_rows().row_data(0).is_none_or(|row|ui.invoke_replay_row_text(row) != "Registo 1 · CAN 7E8 · 1726 RPM · Bytes originais 41 0C 1A F8")
        || ui.get_recording_replay_rows().row_data(1).is_none_or(|row| ui.invoke_replay_row_text(row) != "Registo 1 · CAN 7E9 · Resposta negativa NRC 0x22 · Bytes originais 7F 01 22")
        || ui.get_recording_replay_rows().row_data(2).is_none_or(|row| ui.invoke_replay_row_text(row) != "Registo 1 · CAN 7EA · Resposta pendente (NRC 0x78) · Bytes originais 7F 01 78")
        || ui.get_recording_replay_response_pid().as_str() != "Rotação do motor · 010C"
        || ui.get_recording_replay_index() != 4
        || model_string_at(&ui.get_recording_replay_names(), 4).as_deref() != Some("Velocidade do veículo · 010D")
        || ui.get_recording_entry_summary().as_str() != "Registos: 2"
        || ui.get_recording_non_empty_response_summary().as_str()
            != "Registos com resposta não vazia: 1"
        || ui.get_recording_empty_response_summary().as_str()
            != "Registos com resposta vazia: 1"
        || ui.get_recording_filter_label().as_str() != "Gravações em JSON e JSON Lines"
        || ui.get_preferences_filter_label().as_str() != "Preferências em JSON"
    {
        return Err(io::Error::other("PT-PT dynamic status smoke failed"));
    }
    ui.set_recording_status_key(UiStatus::RecordingPartial);
    if ui.get_recording_status().as_str()
        != "Resumo parcial. A última linha está incompleta. A prontidão gravada, os códigos de avaria, os quadros congelados, os monitores do modo 06 e a análise OEM estão indisponíveis."
    {
        return Err(io::Error::other("Partial recording translation failed"));
    }
    ui.set_recording_status_key(UiStatus::RecordingImported);
    verify_observation_labels(ui, UiLanguage::PortuguesePortugal)?;
    ui.set_native_status_key(UiStatus::NativeUnresolvedLiveScale);
    if ui.get_native_status().as_str()
        != "A medição está indisponível até ser verificada a escala específica da ECU."
    {
        return Err(io::Error::other("PT-PT scale status smoke failed"));
    }
    ui.set_native_status_source("CAN 7E8".into());
    ui.set_native_status_code("0x41".into());
    ui.set_native_status_expected("0x49".into());
    ui.set_native_status_key(UiStatus::NativeFailureUnexpectedService);
    if ui.get_native_status().as_str()
        != "CAN 7E8 devolveu o serviço 0x41; esperava-se 0x49. Resposta rejeitada."
    {
        return Err(io::Error::other("PT-PT service evidence smoke failed"));
    }
    apply_ui_language(ui, UiLanguage::English).map_err(io::Error::other)?;
    if ui.get_native_status().as_str()
        != "CAN 7E8 returned service 0x41; expected 0x49. Response rejected."
    {
        return Err(io::Error::other("English service evidence smoke failed"));
    }
    apply_ui_language(ui, UiLanguage::PortuguesePortugal).map_err(io::Error::other)?;
    ui.set_native_status_expected("".into());
    ui.set_native_status_code("0x22".into());
    ui.set_native_status_key(UiStatus::NativeFailureNegativeResponse);
    if ui.get_native_status().as_str()
        != "CAN 7E8 devolveu uma resposta negativa (código 0x22); resultado descartado."
    {
        return Err(io::Error::other(
            "PT-PT negative response status smoke failed",
        ));
    }
    for (phase, suffix) in [
        (CleanupPhase::Disconnecting, "A desligar o adaptador…"),
        (
            CleanupPhase::Stopping,
            "A parar o processo de diagnóstico nativo…",
        ),
        (CleanupPhase::Closed, "Sessão encerrada."),
    ] {
        ui.set_cleanup_phase(phase);
        if ui.get_native_status().as_str() != format!("CAN 7E8 devolveu uma resposta negativa (código 0x22); resultado descartado. {suffix}") {
            return Err(io::Error::other("PT-PT cleanup status smoke failed"));
        }
        ui.set_native_status_expected("0x03".into());
        ui.set_native_status_key(UiStatus::NativeDtcNegativeResponse);
        if ui.get_native_status().as_str() != format!("CAN 7E8 respondeu negativamente ao serviço DTC 0x03 (NRC 0x22). Não há resultados DTC atuais. Não há nova tentativa automática. {suffix}") {
            return Err(io::Error::other("PT-PT DTC negative response smoke failed"));
        }
        verify_pending_response(ui, phase, suffix, UiLanguage::PortuguesePortugal)?;
        ui.set_native_status_key(UiStatus::NativeCustomPidPending);
        if ui.get_native_status().as_str() != format!("CAN 7E8 indicou uma resposta pendente a um PID personalizado (NRC 0x78). Não foi recebida uma resposta final. {suffix}") {
            return Err(io::Error::other("PT-PT pending Mode 22 response smoke failed"));
        }
        ui.set_native_status_code("0x22".into());
        ui.set_native_status_key(UiStatus::NativeFailureNegativeResponse);
    }
    ui.set_native_status_key(UiStatus::NativeFailureDisconnected);
    ui.set_cleanup_phase(CleanupPhase::Disconnecting);
    if ui.get_native_status().as_str() != "Sem ligação ao adaptador. A encerrar a sessão…" {
        return Err(io::Error::other("PT-PT disconnect cleanup mismatch"));
    }
    ui.set_cleanup_phase(CleanupPhase::Closed);
    if ui.get_native_status().as_str() != "Sem ligação ao adaptador. Sessão encerrada. Volte a ligar o adaptador e verifique as capacidades antes de iniciar uma leitura." {
        return Err(io::Error::other("PT-PT reconnect guidance mismatch"));
    }
    for (status, message) in [
        (
            UiStatus::NativeFailureNoData,
            "O adaptador ou a ECU indicou NO DATA; não foi registado um valor zero.",
        ),
        (
            UiStatus::NativeFailureInvalidResponse,
            "Não foi possível validar a resposta de diagnóstico; resultado descartado.",
        ),
        (
            UiStatus::NativeFailureReplyPending,
            "Operação bloqueada porque ainda se aguardava a resposta a um comando anterior.",
        ),
        (
            UiStatus::NativeFailureNoPendingCommand,
            "Leitura bloqueada porque nenhum comando aguardava resposta.",
        ),
        (
            UiStatus::NativeFailureSerialSetupTimeout,
            "A configuração da porta série excedeu o tempo limite.",
        ),
        (
            UiStatus::NativeFailureCommandWriteTimeout,
            "O envio excedeu o tempo limite. Não foi possível confirmar a entrega do comando.",
        ),
        (
            UiStatus::NativeFailureTimedOut,
            "Tempo limite da operação de diagnóstico excedido; resultado descartado.",
        ),
    ] {
        ui.set_native_status_key(status);
        ui.set_cleanup_phase(CleanupPhase::Disconnecting);
        if ui.get_native_status().as_str() != format!("{message} A desligar o adaptador…") {
            return Err(io::Error::other("PT-PT closing status smoke failed"));
        }
        ui.set_cleanup_phase(CleanupPhase::Closed);
        if ui.get_native_status().as_str() != format!("{message} Sessão encerrada.") {
            return Err(io::Error::other("PT-PT closed status smoke failed"));
        }
    }
    ui.set_cleanup_phase(CleanupPhase::None);
    ui.set_native_status_key(UiStatus::NativeDisconnected);

    apply_ui_language(ui, UiLanguage::English).map_err(io::Error::other)?;
    refresh_recording_replay_names(ui);
    verify_recorded_scale_warning(ui, UiLanguage::English)?;
    if ui.get_native_status().as_str()
        != "Native session: disconnected; no vehicle communication observed"
        || ui.get_demo_status().as_str() != "Demo stopped"
        || ui.get_preferences_status().as_str() != "Preference snapshot loaded"
        || ui.get_language_status().as_str() != "Language saved: Portuguese (Portugal)"
        || ui.get_port_status().as_str()
            != "Serial-port scan complete: 2 results. Adapter and vehicle remain unverified."
        || ui.get_recording_status().as_str() != "Recording loaded for offline replay"
        || ui.get_recording_safety_note().as_str()
            != "Replay is local and read-only. It does not open an adapter. Each PID advances independently; no global recording chronology is reconstructed."
        || ui.get_recording_replay_status().as_str()
            != "Offline replay ready. PID response streams advance independently."
        || ui.get_recording_replay_rows().row_data(0).is_none_or(|row|ui.invoke_replay_row_text(row) != "Entry 1 · CAN 7E8 · 1726 RPM · Raw bytes 41 0C 1A F8")
        || ui.get_recording_replay_rows().row_data(1).is_none_or(|row| ui.invoke_replay_row_text(row) != "Entry 1 · CAN 7E9 · Negative response NRC 0x22 · Raw bytes 7F 01 22")
        || ui.get_recording_replay_rows().row_data(2).is_none_or(|row| ui.invoke_replay_row_text(row) != "Entry 1 · CAN 7EA · Response pending (NRC 0x78) · Raw bytes 7F 01 78")
        || ui.get_recording_replay_response_pid().as_str() != "Engine speed · 010C"
        || ui.get_recording_replay_index() != 4
        || model_string_at(&ui.get_recording_replay_names(), 4).as_deref() != Some("Vehicle speed · 010D")
        || ui.get_recording_entry_summary().as_str() != "Entries: 2"
        || ui.get_recording_non_empty_response_summary().as_str()
            != "Entries with non-empty response: 1"
        || ui.get_recording_empty_response_summary().as_str()
            != "Entries with empty response: 1"
        || ui.get_recording_filter_label().as_str() != "JSON and JSON Lines recordings"
        || ui.get_preferences_filter_label().as_str() != "JSON preferences"
    {
        return Err(io::Error::other("English dynamic status smoke failed"));
    }
    ui.set_recording_status_key(UiStatus::RecordingPartial);
    if ui.get_recording_status().as_str()
        != "Partial summary. The last line is incomplete. Recorded readiness, DTCs, freeze frames, Mode 06 monitors and OEM analysis are unavailable."
    {
        return Err(io::Error::other("Partial recording translation failed"));
    }
    ui.set_recording_status_key(UiStatus::RecordingImported);
    verify_observation_labels(ui, UiLanguage::English)?;
    ui.set_native_status_key(UiStatus::NativeUnresolvedLiveScale);
    if ui.get_native_status().as_str()
        != "Measurement is unavailable until its ECU-specific scale is verified"
    {
        return Err(io::Error::other("English scale status smoke failed"));
    }
    ui.set_native_status_key(UiStatus::NativeFailureNegativeResponse);
    if ui.get_native_status().as_str()
        != "CAN 7E8 returned a negative response (code 0x22); result discarded."
    {
        return Err(io::Error::other(
            "English negative response status smoke failed",
        ));
    }
    for (phase, suffix) in [
        (
            CleanupPhase::Disconnecting,
            "Disconnecting the adapter session…",
        ),
        (CleanupPhase::Stopping, "Stopping the native worker…"),
        (CleanupPhase::Closed, "Session closed."),
    ] {
        ui.set_cleanup_phase(phase);
        let expected =
            format!("CAN 7E8 returned a negative response (code 0x22); result discarded. {suffix}");
        if ui.get_native_status().as_str() != expected {
            return Err(io::Error::other("English cleanup status smoke failed"));
        }
        ui.set_native_status_expected("0x03".into());
        ui.set_native_status_key(UiStatus::NativeDtcNegativeResponse);
        if ui.get_native_status().as_str() != format!("CAN 7E8 returned a negative response for DTC service 0x03 (NRC 0x22). No DTC result is current. No automatic retry. {suffix}") {
            return Err(io::Error::other("English DTC negative response smoke failed"));
        }
        verify_pending_response(ui, phase, suffix, UiLanguage::English)?;
        ui.set_native_status_key(UiStatus::NativeCustomPidPending);
        if ui.get_native_status().as_str() != format!("CAN 7E8 reported a pending custom PID response (NRC 0x78). No final reply was received. {suffix}") {
            return Err(io::Error::other("English pending Mode 22 response smoke failed"));
        }
        ui.set_native_status_code("0x22".into());
        ui.set_native_status_key(UiStatus::NativeFailureNegativeResponse);
    }
    // A failure must not claim closure while cleanup is still running.
    for (status, closing, closed) in [
        (
            UiStatus::NativeFailureDisconnected,
            "Adapter connection unavailable. Closing the session…",
            "Adapter connection unavailable. Session closed. Reconnect and check capabilities before reading.",
        ),
        (
            UiStatus::NativeFailureNoData,
            "Adapter or ECU reported NO DATA; no zero value was recorded. Disconnecting the adapter session…",
            "Adapter or ECU reported NO DATA; no zero value was recorded. Session closed.",
        ),
        (
            UiStatus::NativeFailureInvalidResponse,
            "Diagnostic response could not be validated; result discarded. Disconnecting the adapter session…",
            "Diagnostic response could not be validated; result discarded. Session closed.",
        ),
        (
            UiStatus::NativeFailureTransport,
            "Diagnostic transport failed; the result was discarded. Disconnecting the adapter session…",
            "Diagnostic transport failed; the result was discarded. Session closed.",
        ),
        (UiStatus::NativeFailureReplyPending, "Operation blocked because a previous command was awaiting a reply. Disconnecting the adapter session…", "Operation blocked because a previous command was awaiting a reply. Session closed."),
        (UiStatus::NativeFailureNoPendingCommand, "Read blocked because no command was awaiting a reply. Disconnecting the adapter session…", "Read blocked because no command was awaiting a reply. Session closed."),
        (UiStatus::NativeFailureSerialSetupTimeout, "Serial port configuration timed out. Disconnecting the adapter session…", "Serial port configuration timed out. Session closed."),
        (
            UiStatus::NativeFailureCommandWriteTimeout,
            "Command transmission timed out. Delivery could not be confirmed. Disconnecting the adapter session…",
            "Command transmission timed out. Delivery could not be confirmed. Session closed.",
        ),
        (
            UiStatus::NativeFailureTimedOut,
            "Diagnostic operation timed out; result discarded. Disconnecting the adapter session…",
            "Diagnostic operation timed out; result discarded. Session closed.",
        ),
        (
            UiStatus::NativeFailureWorkerBusy,
            "Native diagnostic worker was busy. Disconnecting the adapter session…",
            "Native diagnostic worker was busy. Session closed.",
        ),
        (
            UiStatus::NativeFailureStaleResponse,
            "Late or mismatched response discarded. Disconnecting the adapter session…",
            "Late or mismatched response discarded. Session closed.",
        ),
    ] {
        ui.set_native_status_key(status);
        ui.set_cleanup_phase(CleanupPhase::Disconnecting);
        if ui.get_native_status().as_str() != closing {
            return Err(io::Error::other("closing status claimed closure"));
        }
        ui.set_cleanup_phase(CleanupPhase::Closed);
        if ui.get_native_status().as_str() != closed {
            return Err(io::Error::other("closed status smoke failed"));
        }
    }
    ui.set_cleanup_phase(CleanupPhase::None);
    ui.set_native_status_source("".into());
    ui.set_native_status_code("".into());
    ui.set_native_status_expected("".into());
    ui.set_native_status_key(UiStatus::NativeDisconnected);
    ui.set_demo_status_key(UiStatus::None);
    ui.set_preferences_status_key(UiStatus::PreferencesStorageUnavailable);
    ui.set_language_status_key(UiStatus::None);
    ui.set_port_count(0);
    ui.set_port_status_key(UiStatus::PortNotScanned);
    render_recording_summary(
        ui,
        Some(RecordingSummary {
            entry_count: 1,
            non_empty_response_count: 1,
            empty_response_count: 0,
            incomplete_final_entry: true,
        }),
        UiStatus::RecordingImported,
    );
    for (language, warning) in [
        (
            UiLanguage::PortuguesePortugal,
            "Resumo parcial. A última linha está incompleta. A prontidão gravada, os códigos de avaria, os quadros congelados, os monitores do modo 06 e a análise OEM estão indisponíveis.",
        ),
        (
            UiLanguage::English,
            "Partial summary. The last line is incomplete. Recorded readiness, DTCs, freeze frames, Mode 06 monitors and OEM analysis are unavailable.",
        ),
    ] {
        apply_ui_language(ui, language).map_err(io::Error::other)?;
        if ui.get_recording_status().as_str() != warning
            || !ui.get_recording_incomplete()
            || !ui.get_recording_summary_present()
        {
            return Err(io::Error::other("Partial recording warning failed"));
        }
    }
    render_recording_summary(ui, None, UiStatus::RecordingNotImported);
    if ui.get_recording_incomplete() || ui.get_recording_summary_present() {
        return Err(io::Error::other("Stale recording summary"));
    }
    Ok(())
}

fn verify_bundled_capability_translations(ui: &PreviewWindow) -> Result<(), io::Error> {
    let mut observed_rows = diagnostic_view::synthetic_capability_rows();
    let Some(heading) = observed_rows.first_mut() else {
        return Err(io::Error::other("capability fixture has no heading"));
    };
    heading.kind = diagnostic_view::CapabilityDetailKind::ObservedHeading;
    observed_rows.push(diagnostic_view::CapabilityDetailRow {
        kind: diagnostic_view::CapabilityDetailKind::UnsupportedProtocol,
        source: String::new(),
        protocol_number: -1,
        pid: diagnostic_view::CapabilityPidName::Readiness,
        status: diagnostic_view::CapabilitySupportStatus::Unknown,
    });
    observed_rows.push(diagnostic_view::CapabilityDetailRow {
        kind: diagnostic_view::CapabilityDetailKind::EcuSupport,
        source: "CAN 7EA".into(),
        protocol_number: -1,
        pid: diagnostic_view::CapabilityPidName::VehicleSpeed,
        status: diagnostic_view::CapabilitySupportStatus::Unknown,
    });
    let scale_status_row = || {
        vec![diagnostic_view::CapabilityDetailRow {
            kind: diagnostic_view::CapabilityDetailKind::EcuSupport,
            source: "CAN 7E8".into(),
            protocol_number: -1,
            pid: diagnostic_view::CapabilityPidName::ManifoldAbsolutePressure,
            status: diagnostic_view::CapabilitySupportStatus::ScaleUnverified,
        }]
    };
    ui.set_native_capability_rows(ModelRc::new(VecModel::from(slint_capability_detail_rows(
        observed_rows.clone(),
    ))));
    ui.set_native_capability_age_present(true);
    ui.set_native_capability_age_value("1".into());
    ui.set_native_capability_age_singular(true);
    ui.set_demo_capability_rows(ModelRc::new(VecModel::from(slint_capability_detail_rows(
        diagnostic_view::synthetic_capability_rows(),
    ))));
    let choices = diagnostic_view::synthetic_sensor_choices();
    let Some(choice) = choices.first() else {
        return Err(io::Error::other(
            "capability fixture has no supported sensor",
        ));
    };
    ui.set_sensor_index(0);
    ui.set_sensor_pid_name(slint_capability_pid_name(choice.pid));
    ui.set_sensor_support_rows(ModelRc::new(VecModel::from(slint_sensor_support_rows(
        &choice.support_rows,
    ))));
    refresh_demo_sensor_names(ui, &choices);
    let live_pids = [
        LivePid::EngineSpeed,
        LivePid::VehicleSpeed,
        LivePid::IntakeAirTemperature,
        LivePid::ThrottlePosition,
    ];
    refresh_live_pid_names(ui, &live_pids);

    apply_ui_language(ui, UiLanguage::PortuguesePortugal).map_err(io::Error::other)?;
    refresh_demo_sensor_names(ui, &choices);
    refresh_live_pid_names(ui, &live_pids);
    if ui.get_native_capability_row_zero().as_str() != "Respostas de suporte do PID 00 observadas"
        || ui.get_native_capability_row_one().as_str()
            != "PID 00 · Protocolo 6 · ISO 15765-4 CAN (ID de 11 bits, 500 kbit/s)"
        || ui.get_native_capability_row_last().as_str()
            != "CAN 7EA: Velocidade do veículo — desconhecido"
        || ui.get_native_capability_row_penultimate().as_str()
            != "A leitura de DTC permanentes e PID personalizados requer CAN clássico."
        || ui.get_native_capability_age_description().as_str()
            != "Conjunto de respostas concluído há 1 segundo"
        || ui.get_demo_capability_row_zero().as_str()
            != "SINTÉTICO — capacidades do PID 00 registadas; apenas exemplo"
        || ui.get_demo_capability_row_two().as_str() != "CAN 7E8: Prontidão PID 01 — não suportado"
        || ui.get_sensor_detail_heading().as_str()
            != "SINTÉTICO — suporte registado de Rotação do motor"
        || ui.get_sensor_support_row_zero().as_str() != "CAN 7E8: suportado"
        || ui.get_live_pid_select_label().as_str()
            != "Selecionar uma medição indicada como suportada"
        || ui.get_demo_sensor_select_label().as_str() != "Escolher sensor"
        || model_string_at(&ui.get_live_names(), 1).as_deref() != Some("Rotação do motor · 010C")
        || model_string_at(&ui.get_live_names(), 3).as_deref()
            != Some("Temperatura do ar de admissão · 010F")
        || model_string_at(&ui.get_live_names(), 4).as_deref()
            != Some("Posição do acelerador · 0111")
        || model_string_at(&ui.get_sensor_names(), 2).as_deref() != Some("Velocidade do veículo")
    {
        return Err(io::Error::other(
            "PT-PT capability localization smoke failed",
        ));
    }

    ui.set_native_capability_rows(ModelRc::new(VecModel::from(slint_capability_detail_rows(
        scale_status_row(),
    ))));
    if ui.get_native_capability_row_zero().as_str()
        != "CAN 7E8: Pressão absoluta do coletor de admissão — suporte reportado; escala por ECU não verificada, medição indisponível"
    {
        return Err(io::Error::other(
            "PT-PT unverified capability scale translation smoke failed",
        ));
    }
    ui.set_native_capability_rows(ModelRc::new(VecModel::from(slint_capability_detail_rows(
        observed_rows.clone(),
    ))));

    apply_ui_language(ui, UiLanguage::English).map_err(io::Error::other)?;
    refresh_demo_sensor_names(ui, &choices);
    refresh_live_pid_names(ui, &live_pids);
    if ui.get_native_capability_row_zero().as_str() != "Observed PID 00 capability responses"
        || ui.get_native_capability_row_one().as_str()
            != "PID 00 · Protocol 6 · ISO 15765-4 CAN (11-bit ID, 500 kbit/s)"
        || ui.get_native_capability_row_last().as_str() != "CAN 7EA: Vehicle speed — unknown"
        || ui.get_native_capability_row_penultimate().as_str()
            != "Permanent DTCs and custom PIDs require classic CAN."
        || ui.get_native_capability_age_description().as_str()
            != "Response batch completed 1 second ago"
        || ui.get_demo_capability_row_zero().as_str()
            != "SYNTHETIC — recorded PID 00 capabilities; example only"
        || ui.get_demo_capability_row_two().as_str() != "CAN 7E8: Readiness PID 01 — unsupported"
        || ui.get_sensor_detail_heading().as_str() != "SYNTHETIC recorded Engine speed support"
        || ui.get_sensor_support_row_zero().as_str() != "CAN 7E8: supported"
        || ui.get_live_pid_select_label().as_str() != "Select a reported-supported measurement"
        || ui.get_demo_sensor_select_label().as_str() != "Select a recorded sensor"
        || model_string_at(&ui.get_live_names(), 1).as_deref() != Some("Engine speed · 010C")
        || model_string_at(&ui.get_live_names(), 3).as_deref()
            != Some("Intake air temperature · 010F")
        || model_string_at(&ui.get_live_names(), 4).as_deref() != Some("Throttle position · 0111")
        || model_string_at(&ui.get_sensor_names(), 2).as_deref() != Some("Vehicle speed")
    {
        return Err(io::Error::other(
            "English capability localization smoke failed",
        ));
    }

    ui.set_native_capability_rows(ModelRc::new(VecModel::from(slint_capability_detail_rows(
        scale_status_row(),
    ))));
    if ui.get_native_capability_row_zero().as_str()
        != "CAN 7E8: Intake manifold absolute pressure — reported supported; ECU-specific scale unverified; measurement unavailable"
    {
        return Err(io::Error::other(
            "English unverified capability scale translation smoke failed",
        ));
    }

    show_native_notice(ui, UiStatus::NativeAdapterCanError);
    if ui.get_native_status().as_str() != "CAN communication error. Session closed." {
        return Err(io::Error::other("English CAN fault smoke failed"));
    }
    apply_ui_language(ui, UiLanguage::PortuguesePortugal).map_err(io::Error::other)?;
    if ui.get_native_status().as_str() != "Erro de comunicação CAN. Sessão encerrada." {
        return Err(io::Error::other("PT-PT CAN fault smoke failed"));
    }
    apply_ui_language(ui, UiLanguage::English).map_err(io::Error::other)?;
    show_native_notice(ui, UiStatus::NativeDisconnected);
    ui.set_native_capability_rows(ModelRc::new(VecModel::from(Vec::new())));
    ui.set_native_capability_age_present(false);
    ui.set_native_capability_age_value("".into());
    ui.set_native_capability_age_singular(false);
    ui.set_demo_capability_rows(ModelRc::new(VecModel::from(Vec::new())));
    ui.set_sensor_index(-1);
    ui.set_sensor_pid_name(CapabilityPidName::None);
    ui.set_sensor_support_rows(ModelRc::new(VecModel::from(Vec::new())));
    Ok(())
}

fn slint_dtc_rows(read: &DtcRead) -> Vec<DtcResultRow> {
    diagnostic_view::dtc_display_rows(read)
        .into_iter()
        .map(|row| DtcResultRow {
            source: row.source.into(),
            codes: row.codes.join(", ").into(),
            lookup_codes: ModelRc::new(VecModel::from(
                row.codes
                    .into_iter()
                    .map(slint::SharedString::from)
                    .collect::<Vec<_>>(),
            )),
            omitted: row.omitted.to_string().into(),
            continuation: row.continuation,
            kind: match row.kind {
                diagnostic_view::DtcDisplayKind::NoValidatedReplies => {
                    DtcResultKind::NoValidatedReplies
                }
                diagnostic_view::DtcDisplayKind::ZeroCodes => DtcResultKind::ZeroCodes,
                diagnostic_view::DtcDisplayKind::Codes => DtcResultKind::Codes,
                diagnostic_view::DtcDisplayKind::NoReply => DtcResultKind::NoReply,
            },
        })
        .collect()
}

fn slint_live_rows(read: &LiveRead, preferences: UnitPreferences) -> Vec<LiveResultRow> {
    diagnostic_view::live_display_rows(read, preferences)
        .into_iter()
        .map(|row| LiveResultRow {
            payload: diagnostic_view::payload_text(row.payload).into(),
            source: row.source.into(),
            value: row.value.into(),
            unit: row.unit.into(),
            kind: match row.kind {
                diagnostic_view::LiveDisplayKind::NoValidatedReadings => {
                    LiveResultKind::NoValidatedReadings
                }
                diagnostic_view::LiveDisplayKind::Value => LiveResultKind::Value,
                diagnostic_view::LiveDisplayKind::InvalidMeasurement => {
                    LiveResultKind::InvalidMeasurement
                }
                diagnostic_view::LiveDisplayKind::NoReply => LiveResultKind::NoReply,
                diagnostic_view::LiveDisplayKind::UnverifiedScale => {
                    LiveResultKind::UnverifiedScale
                }
            },
        })
        .collect()
}

fn slint_readiness_status(
    status: diagnostic_view::ReadinessDisplayStatus,
) -> ReadinessDisplayStatus {
    match status {
        diagnostic_view::ReadinessDisplayStatus::Observed => ReadinessDisplayStatus::Observed,
        diagnostic_view::ReadinessDisplayStatus::NoData => ReadinessDisplayStatus::NoData,
        diagnostic_view::ReadinessDisplayStatus::Unsupported => ReadinessDisplayStatus::Unsupported,
    }
}

fn slint_readiness_monitor_name(
    name: diagnostic_view::ReadinessMonitorName,
) -> ReadinessMonitorName {
    match name {
        diagnostic_view::ReadinessMonitorName::Components => ReadinessMonitorName::Components,
        diagnostic_view::ReadinessMonitorName::FuelSystem => ReadinessMonitorName::FuelSystem,
        diagnostic_view::ReadinessMonitorName::Misfire => ReadinessMonitorName::Misfire,
        diagnostic_view::ReadinessMonitorName::EgrVvtSystem => ReadinessMonitorName::EgrVvtSystem,
        diagnostic_view::ReadinessMonitorName::OxygenSensorHeater => {
            ReadinessMonitorName::OxygenSensorHeater
        }
        diagnostic_view::ReadinessMonitorName::OxygenSensor => ReadinessMonitorName::OxygenSensor,
        diagnostic_view::ReadinessMonitorName::GasolineParticulateFilter => {
            ReadinessMonitorName::GasolineParticulateFilter
        }
        diagnostic_view::ReadinessMonitorName::SecondaryAirSystem => {
            ReadinessMonitorName::SecondaryAirSystem
        }
        diagnostic_view::ReadinessMonitorName::EvaporativeSystem => {
            ReadinessMonitorName::EvaporativeSystem
        }
        diagnostic_view::ReadinessMonitorName::HeatedCatalyst => {
            ReadinessMonitorName::HeatedCatalyst
        }
        diagnostic_view::ReadinessMonitorName::Catalyst => ReadinessMonitorName::Catalyst,
        diagnostic_view::ReadinessMonitorName::ParticulateMatterFilter => {
            ReadinessMonitorName::ParticulateMatterFilter
        }
        diagnostic_view::ReadinessMonitorName::ExhaustGasSensor => {
            ReadinessMonitorName::ExhaustGasSensor
        }
        diagnostic_view::ReadinessMonitorName::Reserved => ReadinessMonitorName::Reserved,
        diagnostic_view::ReadinessMonitorName::BoostPressure => ReadinessMonitorName::BoostPressure,
        diagnostic_view::ReadinessMonitorName::NoxScrMonitor => ReadinessMonitorName::NoxScrMonitor,
        diagnostic_view::ReadinessMonitorName::NmhcCatalyst => ReadinessMonitorName::NmhcCatalyst,
        diagnostic_view::ReadinessMonitorName::Unknown => ReadinessMonitorName::Unknown,
    }
}

fn slint_readiness_row(row: diagnostic_view::ReadinessDisplayRow) -> ReadinessResultRow {
    ReadinessResultRow {
        source: row.source.into(),
        dtc_count: row.dtc_count.into(),
        payload: row.payload.into(),
        mil_on: row.mil_on,
        monitor: slint_readiness_monitor_name(row.monitor),
        availability: match row.availability {
            obdium::readiness::MonitorAvailability::Supported => {
                ReadinessMonitorAvailability::Supported
            }
            obdium::readiness::MonitorAvailability::Unsupported => {
                ReadinessMonitorAvailability::Unsupported
            }
            obdium::readiness::MonitorAvailability::Unknown => {
                ReadinessMonitorAvailability::Unknown
            }
        },
        completeness: match row.completeness {
            obdium::readiness::MonitorCompleteness::Complete => {
                ReadinessMonitorCompleteness::Complete
            }
            obdium::readiness::MonitorCompleteness::Incomplete => {
                ReadinessMonitorCompleteness::Incomplete
            }
            obdium::readiness::MonitorCompleteness::NotApplicable => {
                ReadinessMonitorCompleteness::NotApplicable
            }
            obdium::readiness::MonitorCompleteness::Unknown => {
                ReadinessMonitorCompleteness::Unknown
            }
        },
        kind: match row.kind {
            diagnostic_view::ReadinessDisplayKind::NoValidatedReplies => {
                ReadinessDisplayKind::NoValidatedReplies
            }
            diagnostic_view::ReadinessDisplayKind::EcuSummary => ReadinessDisplayKind::EcuSummary,
            diagnostic_view::ReadinessDisplayKind::Monitor => ReadinessDisplayKind::Monitor,
            diagnostic_view::ReadinessDisplayKind::NoReply => ReadinessDisplayKind::NoReply,
            diagnostic_view::ReadinessDisplayKind::PidUnsupported => {
                ReadinessDisplayKind::PidUnsupported
            }
        },
        ..Default::default()
    }
}

fn slint_readiness_rows(
    rows: Vec<diagnostic_view::ReadinessDisplayRow>,
) -> Vec<ReadinessResultRow> {
    use ReadinessMonitorAvailability as Availability;
    use ReadinessMonitorCompleteness as State;
    let mut result: Vec<ReadinessResultRow> = Vec::with_capacity(rows.len());
    let mut summary: Option<usize> = None;
    for mut row in rows.into_iter().map(slint_readiness_row) {
        if row.kind == ReadinessDisplayKind::EcuSummary {
            summary = Some(result.len());
        } else if row.kind == ReadinessDisplayKind::Monitor {
            // Only a monitor belonging to this reply can be folded.
            if let Some(header) = summary.and_then(|i| result.get_mut(i)) {
                if header.source == row.source {
                    match (row.availability, row.completeness) {
                        (Availability::Supported, State::Complete) => {
                            header.complete_count += 1;
                            row.can_hide = true;
                        }
                        (Availability::Unsupported, State::NotApplicable) => {
                            header.unsupported_count += 1;
                            row.can_hide = true;
                        }
                        (Availability::Supported, State::Incomplete) => {
                            header.incomplete_count += 1
                        }
                        _ => header.unknown_count += 1,
                    }
                }
            }
        } else {
            summary = None;
        }
        result.push(row);
    }
    result
}

fn set_native_readiness_read(
    ui: &PreviewWindow,
    read: Option<&ReadinessRead>,
    observed_at: Option<Instant>,
    now: Instant,
) {
    let Some(read) = read else {
        ui.set_native_readiness_status_key(ReadinessDisplayStatus::None);
        ui.set_native_readiness_rows(ModelRc::new(VecModel::from(Vec::new())));
        native_ages::readiness(ui, None, now);
        return;
    };

    let display = diagnostic_view::readiness_display(read);
    ui.set_native_readiness_status_key(slint_readiness_status(display.status));
    ui.set_native_readiness_rows(ModelRc::new(VecModel::from(slint_readiness_rows(
        display.rows,
    ))));
    native_ages::readiness(ui, observed_at, now);
}

fn verify_bundled_readiness_translations(ui: &PreviewWindow) -> Result<(), io::Error> {
    let replies = obdium::readiness::decode_can_readiness_transaction("7E8 06 41 01 82 01 01 00")
        .map_err(io::Error::other)?;
    let observed = ReadinessRead {
        status: ReadinessReadStatus::Observed,
        replies,
        missing_sources: vec![obdium::pid_support::EcuSource::Can11(0x7E9)],
        unsupported_sources: vec![obdium::pid_support::EcuSource::Can11(0x7EA)],
    };
    let now = Instant::now();
    set_native_readiness_read(ui, Some(&observed), Some(now - Duration::from_secs(1)), now);

    apply_ui_language(ui, UiLanguage::PortuguesePortugal).map_err(io::Error::other)?;
    if ui.get_native_readiness_heading().as_str()
        != "Modo 01, PID 01 — prontidão observada por ECU. Não garante a prontidão de todo o veículo."
        || ui.get_native_readiness_row_count() != 14
        || ui.get_native_readiness_row_zero().as_str()
            != "CAN 7E8: MIL ATIVA; número de DTC comunicados: 2 · Bytes originais 41 01 82 01 01 00"
        || ui.get_native_readiness_row_one().as_str() != "CAN 7E8 · Componentes: não suportado, não aplicável"
        || ui.get_native_readiness_row_three().as_str()
            != "CAN 7E8 · Falhas de combustão: suportado, completo"
        || ui.get_native_readiness_age_description().as_str()
            != "Conjunto de respostas concluído há 1 segundo"
    {
        return Err(io::Error::other(
            "PT-PT observed readiness translation smoke failed",
        ));
    }

    let mut legacy = observed.clone();
    legacy.replies[0].source = obdium::pid_support::EcuSource::Legacy(0x10);
    legacy.missing_sources.clear();
    legacy.unsupported_sources.clear();
    set_native_readiness_read(ui, Some(&legacy), Some(now), now);
    if ui.get_native_readiness_row_zero().as_str()
        != "Protocolo antigo 10: MIL ATIVA; número de DTC comunicados: 2 · Bytes originais 41 01 82 01 01 00"
    {
        return Err(io::Error::other("PT-PT legacy readiness source mismatch"));
    }

    let incomplete = ReadinessRead {
        status: ReadinessReadStatus::Observed,
        replies: obdium::readiness::decode_can_readiness_transaction("7E8 06 41 01 00 11 00 00")
            .map_err(io::Error::other)?,
        missing_sources: Vec::new(),
        unsupported_sources: Vec::new(),
    };
    set_native_readiness_read(ui, Some(&incomplete), None, now);
    if ui.get_native_readiness_row_zero().as_str()
        != "CAN 7E8: MIL INATIVA; número de DTC comunicados: 0 · Bytes originais 41 01 00 11 00 00"
        || ui.get_native_readiness_row_three().as_str()
            != "CAN 7E8 · Falhas de combustão: suportado, incompleto"
        || !ui.get_native_readiness_age_description().is_empty()
    {
        return Err(io::Error::other("PT-PT incomplete monitor smoke failed"));
    }
    apply_ui_language(ui, UiLanguage::English).map_err(io::Error::other)?;
    if ui.get_native_readiness_row_three().as_str() != "CAN 7E8 · Misfire: supported, incomplete"
        || ui.get_native_readiness_row_zero().as_str()
            != "CAN 7E8: MIL OFF; reported DTC count 0 · Raw bytes 41 01 00 11 00 00"
    {
        return Err(io::Error::other("English incomplete monitor smoke failed"));
    }
    apply_ui_language(ui, UiLanguage::PortuguesePortugal).map_err(io::Error::other)?;

    let no_data = ReadinessRead {
        status: ReadinessReadStatus::NoData,
        replies: Vec::new(),
        missing_sources: vec![obdium::pid_support::EcuSource::Can11(0x7E8)],
        unsupported_sources: Vec::new(),
    };
    set_native_readiness_read(ui, Some(&no_data), None, now);
    if ui.get_native_readiness_heading().as_str()
        != "NO DATA — o adaptador não devolveu resposta de prontidão"
        || ui.get_native_readiness_row_count() != 1
        || ui.get_native_readiness_row_zero().as_str() != "CAN 7E8: sem resposta"
    {
        return Err(io::Error::other(
            "PT-PT no-data readiness translation smoke failed",
        ));
    }

    apply_ui_language(ui, UiLanguage::English).map_err(io::Error::other)?;
    if ui.get_native_readiness_heading().as_str()
        != "NO DATA — the adapter returned no readiness response"
        || ui.get_native_readiness_row_zero().as_str() != "CAN 7E8: no reply"
    {
        return Err(io::Error::other("English no-data readiness smoke failed"));
    }
    apply_ui_language(ui, UiLanguage::PortuguesePortugal).map_err(io::Error::other)?;

    let unsupported = ReadinessRead {
        status: ReadinessReadStatus::Unsupported,
        replies: Vec::new(),
        missing_sources: Vec::new(),
        unsupported_sources: vec![obdium::pid_support::EcuSource::Can11(0x7EA)],
    };
    set_native_readiness_read(ui, Some(&unsupported), None, now);
    if ui.get_native_readiness_heading().as_str()
        != "NÃO SUPORTADO — nenhuma ECU sondada anunciou suporte para o PID 01; não foi enviado qualquer pedido"
        || ui.get_native_readiness_row_count() != 1
        || ui.get_native_readiness_row_zero().as_str() != "CAN 7EA: PID 01 não suportado"
    {
        return Err(io::Error::other(
            "PT-PT unsupported readiness translation smoke failed",
        ));
    }

    let no_validated_replies = ReadinessRead {
        status: ReadinessReadStatus::Observed,
        replies: Vec::new(),
        missing_sources: Vec::new(),
        unsupported_sources: Vec::new(),
    };
    set_native_readiness_read(ui, Some(&no_validated_replies), None, now);
    if ui.get_native_readiness_row_count() != 1
        || ui.get_native_readiness_row_zero().as_str()
            != "Não foi validada nenhuma resposta de prontidão da ECU"
    {
        return Err(io::Error::other(
            "PT-PT missing readiness reply translation smoke failed",
        ));
    }

    apply_ui_language(ui, UiLanguage::English).map_err(io::Error::other)?;
    set_native_readiness_read(ui, Some(&observed), Some(now - Duration::from_secs(2)), now);
    if ui.get_native_readiness_heading().as_str()
        != "OBSERVED MODE 01 PID 01 — per-ECU readiness; not a vehicle-wide guarantee"
        || ui.get_native_readiness_row_zero().as_str()
            != "CAN 7E8: MIL ON; reported DTC count 2 · Raw bytes 41 01 82 01 01 00"
        || ui.get_native_readiness_row_three().as_str() != "CAN 7E8 · Misfire: supported, complete"
        || ui.get_native_readiness_age_description().as_str()
            != "Response batch completed 2 seconds ago"
    {
        return Err(io::Error::other(
            "English readiness translation smoke failed",
        ));
    }

    set_native_readiness_read(ui, Some(&legacy), Some(now), now);
    if ui.get_native_readiness_row_zero().as_str()
        != "Legacy 10: MIL ON; reported DTC count 2 · Raw bytes 41 01 82 01 01 00"
    {
        return Err(io::Error::other("English legacy readiness source mismatch"));
    }

    set_native_readiness_read(ui, None, None, now);
    Ok(())
}

fn set_synthetic_dtc_read(ui: &PreviewWindow, read: Option<DtcRead>) {
    let Some(read) = read else {
        ui.set_dtc_service_index(-1);
        ui.set_dtc_rows(ModelRc::new(VecModel::from(Vec::new())));
        return;
    };
    ui.set_dtc_service_index(diagnostic_view::dtc_service_index(read.service));
    ui.set_dtc_rows(ModelRc::new(VecModel::from(slint_dtc_rows(&read))));
}

fn verify_dtc_counts(ui: &PreviewWindow, language: UiLanguage) -> io::Result<()> {
    use obdium::{
        diagnostics::decode_can_dtc_payload, dtc_transaction::EcuDtcReply, pid_support::EcuSource,
    };
    let (one, many, second, seconds) = match language {
        UiLanguage::PortuguesePortugal => (
            " (+1 adicional)",
            " (+2 adicionais)",
            "Conjunto de respostas concluído há 1 segundo",
            "Conjunto de respostas concluído há 2 segundos",
        ),
        UiLanguage::English => (
            " (+1 more)",
            " (+2 more)",
            "Response batch completed 1 second ago",
            "Response batch completed 2 seconds ago",
        ),
    };
    for (count, suffix, continuation) in [
        (4u8, "", ""),
        (5, one, "CAN 7E8: P0004"),
        (6, many, "CAN 7E8: P0004, P0005"),
    ] {
        let mut payload = vec![0x47, count, 0x14, 0x3C];
        for code in 1..count {
            payload.extend([0, code]);
        }
        let codes = decode_can_dtc_payload(&payload)
            .map_err(|_| io::Error::other("Invalid synthetic DTC payload"))?;
        let read = DtcRead {
            service: DtcService::Pending,
            replies: vec![EcuDtcReply {
                ecu: EcuSource::Can11(0x7E8),
                codes,
                payload,
            }],
            missing_sources: Vec::new(),
        };
        ui.set_dtc_rows(ModelRc::new(VecModel::from(slint_dtc_rows(&read))));
        if ui.get_dtc_row_zero().as_str() != format!("CAN 7E8: P143C, P0001, P0002, P0003{suffix}")
            || ui.get_dtc_row_one().as_str() != continuation
            || ui.get_dtc_row_count() != if count > 4 { 2 } else { 1 }
        {
            return Err(io::Error::other(
                "DTC continuation or count translation failed",
            ));
        }
    }
    for (value, expected) in [("1", second), ("2", seconds), ("", "")] {
        ui.set_native_dtc_age_present(!value.is_empty());
        ui.set_native_dtc_age_singular(value == "1");
        ui.set_native_dtc_age_value(value.into());
        if ui.get_native_dtc_age_description().as_str() != expected {
            return Err(io::Error::other("DTC age translation failed"));
        }
    }
    Ok(())
}

fn verify_dtc_categories(ui: &PreviewWindow, expected: [&str; 4]) -> Result<(), io::Error> {
    let choices = ui.get_dtc_categories();
    if choices.row_count() != expected.len()
        || expected
            .iter()
            .enumerate()
            .any(|(i, label)| model_string_at(&choices, i).as_deref() != Some(*label))
    {
        return Err(io::Error::other(
            "DTC category order or translation mismatch",
        ));
    }
    Ok(())
}

fn verify_bundled_dtc_translations(ui: &PreviewWindow) -> Result<(), io::Error> {
    let mut read = diagnostic_view::synthetic_dtc_read(true, 1)
        .ok_or_else(|| io::Error::other("synthetic DTC translation fixture was rejected"))?;
    read.missing_sources
        .push(obdium::pid_support::EcuSource::Can11(0x7EA));
    let rows = slint_dtc_rows(&read);
    let service_index = diagnostic_view::dtc_service_index(read.service);

    ui.set_demo_active(true);
    ui.set_dtc_service_index(service_index);
    ui.set_dtc_rows(ModelRc::new(VecModel::from(rows.clone())));
    ui.set_native_dtc_result_present(true);
    ui.set_native_dtc_service_index(service_index);
    ui.set_native_dtc_rows(ModelRc::new(VecModel::from(rows)));

    apply_ui_language(ui, UiLanguage::PortuguesePortugal).map_err(io::Error::other)?;
    verify_dtc_categories(
        ui,
        [
            "Escolher categoria",
            "Confirmados",
            "Pendentes",
            "Permanentes",
        ],
    )?;
    for (index, expected) in [
        (0, "Códigos de avaria confirmados — respostas observadas"),
        (2, "Códigos de avaria permanentes — respostas observadas"),
    ] {
        ui.set_dtc_service_index(index);
        ui.set_native_dtc_service_index(index);
        if ui.get_dtc_heading().as_str() != expected
            || ui.get_native_dtc_heading().as_str() != expected
        {
            return Err(io::Error::other("PT-PT DTC category mismatch"));
        }
    }
    ui.set_dtc_service_index(service_index);
    ui.set_native_dtc_service_index(service_index);
    if ui.get_dtc_example_heading().as_str() != "EXEMPLO SINTÉTICO — não são dados do veículo"
        || ui.get_dtc_heading().as_str() != "Códigos de avaria pendentes — respostas observadas"
        || ui.get_dtc_row_count() != 3
        || ui.get_dtc_row_zero().as_str() != "CAN 7E8: Zero códigos comunicados"
        || ui.get_dtc_row_one().as_str() != "CAN 7E9: P143C"
        || ui.get_dtc_row_two().as_str() != "CAN 7EA: sem resposta"
        || ui.get_native_dtc_safety_heading().as_str()
            != "RESPOSTA OBSERVADA — não constitui um relatório completo do estado do veículo"
        || ui.get_native_dtc_heading().as_str()
            != "Códigos de avaria pendentes — respostas observadas"
        || ui.get_native_dtc_row_zero().as_str() != "CAN 7E8: Zero códigos comunicados"
        || ui.get_native_dtc_row_one().as_str() != "CAN 7E9: P143C"
        || ui.get_native_dtc_row_two().as_str() != "CAN 7EA: sem resposta"
    {
        return Err(io::Error::other(
            "PT-PT DTC result translation smoke failed",
        ));
    }

    verify_dtc_counts(ui, UiLanguage::PortuguesePortugal)?;
    ui.set_dtc_rows(ModelRc::new(VecModel::from(vec![DtcResultRow {
        source: "".into(),
        codes: "".into(),
        lookup_codes: Default::default(),
        omitted: "".into(),
        continuation: false,
        kind: DtcResultKind::NoValidatedReplies,
    }])));
    if ui.get_dtc_row_zero().as_str() != "Não foi validada nenhuma resposta de ECU" {
        return Err(io::Error::other(
            "PT-PT missing DTC reply translation smoke failed",
        ));
    }
    ui.set_dtc_rows(ModelRc::new(VecModel::from(slint_dtc_rows(&read))));

    ui.set_native_dtc_age_present(true);
    ui.set_native_dtc_age_value("2".into());
    apply_ui_language(ui, UiLanguage::English).map_err(io::Error::other)?;
    verify_dtc_categories(
        ui,
        ["Select a DTC category", "Confirmed", "Pending", "Permanent"],
    )?;
    if ui.get_dtc_example_heading().as_str() != "SYNTHETIC EXAMPLE — not vehicle data"
        || ui.get_dtc_heading().as_str() != "Pending DTCs — observed responses"
        || ui.get_dtc_row_zero().as_str() != "CAN 7E8: Zero codes reported"
        || ui.get_dtc_row_one().as_str() != "CAN 7E9: P143C"
        || ui.get_dtc_row_two().as_str() != "CAN 7EA: no reply"
        || ui.get_native_dtc_row_two().as_str() != "CAN 7EA: no reply"
        || ui.get_native_dtc_age_description().as_str() != "Response batch completed 2 seconds ago"
        || ui.get_native_dtc_safety_heading().as_str()
            != "OBSERVED RESPONSE — not a complete vehicle health report"
    {
        return Err(io::Error::other(
            "English DTC result translation smoke failed",
        ));
    }
    verify_dtc_counts(ui, UiLanguage::English)?;

    ui.set_demo_active(false);
    ui.set_dtc_service_index(-1);
    ui.set_dtc_rows(ModelRc::new(VecModel::from(Vec::new())));
    ui.set_native_dtc_result_present(false);
    ui.set_native_dtc_age_value("".into());
    ui.set_native_dtc_service_index(-1);
    ui.set_native_dtc_rows(ModelRc::new(VecModel::from(Vec::new())));
    Ok(())
}

fn verify_bundled_live_translations(ui: &PreviewWindow) -> Result<(), io::Error> {
    let read = LiveRead {
        pid: LivePid::VehicleSpeed,
        readings: vec![obdium::live_data::EcuLiveReading {
            source: obdium::pid_support::EcuSource::Can11(0x7E8),
            value: obdium::scalar::Scalar::new(0.0, obdium::scalar::Unit::KilometersPerHour, None),
            payload: vec![0x41, 0x0D, 0],
        }],
        missing_sources: vec![obdium::pid_support::EcuSource::Can11(0x7E9)],
    };
    ui.set_live_result_present(true);
    ui.set_live_result_pid_index(diagnostic_view::live_pid_index(read.pid));
    ui.set_live_result_rows(ModelRc::new(VecModel::from(slint_live_rows(
        &read,
        UnitPreferences::default(),
    ))));
    ui.set_live_age_present(true);
    ui.set_live_age_value("1".into());
    ui.set_live_age_singular(true);
    ui.set_live_chart_instruction_key(LiveChartInstructionKind::SelectMeasurement);
    ui.set_live_chart_capacity_reached(false);
    ui.set_live_chart_conversion_failed(false);
    ui.set_live_trends(ModelRc::new(VecModel::from(Vec::new())));

    apply_ui_language(ui, UiLanguage::PortuguesePortugal).map_err(io::Error::other)?;
    if ui.get_live_result_safety_heading().as_str()
        != "RESPOSTA OBSERVADA — não garante que o veículo continue ativo"
        || ui.get_live_result_heading().as_str() != "Velocidade do veículo — respostas observadas"
        || ui.get_live_result_row_count() != 2
        || ui.get_live_result_row_zero().as_str() != "CAN 7E8: 0 km/h — bruto: 41 0D 00"
        || ui.get_live_result_row_one().as_str() != "CAN 7E9: sem resposta"
        || ui.get_live_age_description().as_str() != "Conjunto de respostas concluído há 1 segundo"
        || ui.get_live_chart_instruction().as_str()
            != "Selecione uma medição indicada como suportada para consultar o respetivo histórico."
    {
        return Err(io::Error::other(
            "PT-PT live result translation smoke failed",
        ));
    }

    ui.set_live_result_rows(ModelRc::new(VecModel::from(vec![
        LiveResultRow {
            payload: Default::default(),
            source: "CAN 7E8".into(),
            value: "-2.5".into(),
            unit: "°C".into(),
            kind: LiveResultKind::Value,
        },
        LiveResultRow {
            payload: Default::default(),
            source: diagnostic_view::source_text(obdium::pid_support::EcuSource::Legacy(0x0A))
                .into(),
            value: "-2.5".into(),
            unit: "°C".into(),
            kind: LiveResultKind::Value,
        },
    ])));
    let original_identification = ui.get_identify_after_connect();
    ui.set_identify_after_connect(false);
    if !ui
        .get_vehicle_access_note()
        .as_str()
        .starts_with("Após a ligação, inicie a identificação do veículo manualmente.")
    {
        return Err(io::Error::other(
            "PT-PT identification notice failed (False)",
        ));
    }
    ui.set_identify_after_connect(true);
    if !ui
        .get_vehicle_access_note()
        .as_str()
        .starts_with("A identificação do veículo começa automaticamente após a ligação.")
    {
        return Err(io::Error::other(
            "PT-PT identification notice failed (True)",
        ));
    }
    if ui.get_live_result_row_zero().as_str() != "CAN 7E8: -2,5 °C"
        || ui.get_live_result_row_one().as_str() != "Protocolo antigo 0A: -2,5 °C"
    {
        return Err(io::Error::other("PT-PT decimal display failed"));
    }
    apply_ui_language(ui, UiLanguage::English).map_err(io::Error::other)?;
    if !ui
        .get_vehicle_access_note()
        .as_str()
        .starts_with("Vehicle identification starts automatically after connecting.")
    {
        return Err(io::Error::other(
            "English identification notice failed (True)",
        ));
    }
    ui.set_identify_after_connect(false);
    if !ui
        .get_vehicle_access_note()
        .as_str()
        .starts_with("After connecting, start vehicle identification manually.")
    {
        return Err(io::Error::other(
            "English identification notice failed (False)",
        ));
    }
    ui.set_identify_after_connect(original_identification);
    if ui.get_live_result_row_zero().as_str() != "CAN 7E8: -2.5 °C"
        || ui.get_live_result_row_one().as_str() != "Legacy 0A: -2.5 °C"
    {
        return Err(io::Error::other("English decimal display failed"));
    }
    apply_ui_language(ui, UiLanguage::PortuguesePortugal).map_err(io::Error::other)?;

    for (pid_index, expected) in [
        (0, "Carga do motor — respostas observadas"),
        (
            1,
            "Temperatura do líquido de refrigeração — respostas observadas",
        ),
        (2, "Rotação do motor — respostas observadas"),
        (3, "Velocidade do veículo — respostas observadas"),
        (4, "Temperatura do ar de admissão — respostas observadas"),
        (
            5,
            "Pressão absoluta do coletor de admissão — respostas observadas",
        ),
        (6, "Caudal mássico de ar — respostas observadas"),
        (7, "Posição do acelerador — respostas observadas"),
    ] {
        ui.set_live_result_pid_index(pid_index);
        if ui.get_live_result_heading().as_str() != expected {
            return Err(io::Error::other(
                "PT-PT live heading translation smoke failed",
            ));
        }
    }
    ui.set_live_result_pid_index(diagnostic_view::live_pid_index(read.pid));
    ui.set_live_result_rows(ModelRc::new(VecModel::from(vec![
        LiveResultRow {
            payload: Default::default(),
            source: "".into(),
            value: "".into(),
            unit: "".into(),
            kind: LiveResultKind::NoValidatedReadings,
        },
        LiveResultRow {
            payload: Default::default(),
            source: "CAN 7E9".into(),
            value: "".into(),
            unit: "".into(),
            kind: LiveResultKind::NoReply,
        },
    ])));
    if ui.get_live_result_row_zero().as_str() != "Não foram validadas leituras da ECU"
        || ui.get_live_result_row_one().as_str() != "CAN 7E9: sem resposta"
    {
        return Err(io::Error::other(
            "PT-PT missing live reading translation smoke failed",
        ));
    }
    ui.set_live_result_rows(ModelRc::new(VecModel::from(vec![
        LiveResultRow {
            payload: Default::default(),
            source: "CAN 7E8".into(),
            value: "".into(),
            unit: "".into(),
            kind: LiveResultKind::InvalidMeasurement,
        },
        LiveResultRow {
            payload: Default::default(),
            source: "CAN 7E9".into(),
            value: "".into(),
            unit: "".into(),
            kind: LiveResultKind::NoReply,
        },
    ])));
    if ui.get_live_result_row_zero().as_str() != "CAN 7E8: medição inválida"
        || ui.get_live_result_row_one().as_str() != "CAN 7E9: sem resposta"
    {
        return Err(io::Error::other(
            "PT-PT invalid live reading translation smoke failed",
        ));
    }
    ui.set_live_result_rows(ModelRc::new(VecModel::from(vec![LiveResultRow {
        payload: Default::default(),
        source: "".into(),
        value: "".into(),
        unit: "".into(),
        kind: LiveResultKind::UnverifiedScale,
    }])));
    if ui.get_live_result_row_zero().as_str()
        != "Medição indisponível até ser verificada a escala específica da ECU"
    {
        return Err(io::Error::other(
            "PT-PT unverified live scale translation smoke failed",
        ));
    }
    ui.set_live_result_rows(ModelRc::new(VecModel::from(slint_live_rows(
        &read,
        UnitPreferences::default(),
    ))));
    ui.set_live_chart_instruction_key(LiveChartInstructionKind::NoSuccessfulReads);
    ui.set_live_chart_capacity_reached(true);
    ui.set_live_chart_conversion_failed(true);
    if ui.get_live_chart_instruction().as_str()
        != "Ainda não existem leituras bem-sucedidas. Solicite novamente o mesmo valor para criar uma tendência."
        || ui.get_live_chart_capacity_warning().as_str()
            != "Foi atingido o limite do histórico; algumas séries ECU/PID podem ter sido omitidas."
        || ui.get_live_chart_conversion_warning().as_str()
            != "Uma tendência foi omitida porque a unidade guardada ou o valor convertido era inválido."
    {
        return Err(io::Error::other(
            "PT-PT live chart warning translation smoke failed",
        ));
    }

    ui.set_live_chart_instruction_key(LiveChartInstructionKind::TrendAvailable);
    ui.set_live_chart_capacity_reached(false);
    ui.set_live_chart_conversion_failed(false);
    ui.set_live_trends(ModelRc::new(VecModel::from(vec![LiveTrend {
        source: "CAN 7E8".into(),
        sample_count: "2".into(),
        elapsed_span_value: "2.000".into(),
        elapsed_span_unit: "s".into(),
        sample_singular: false,
        gap_count: "0".into(),
        ends_in_gap: false,
        minimum: "0.0".into(),
        maximum: "62.2".into(),
        latest: "62.2".into(),
        unit: "km/h".into(),
        age_seconds: "8".into(),
        age_singular: false,
        commands: "M 2 50 L 98 50".into(),
        tick_top: "49.7".into(),
        tick_middle: "31.1".into(),
        tick_bottom: "12.5".into(),
    }])));
    let Some(plural_trend) = ui.get_live_trends().row_data(0) else {
        return Err(io::Error::other("Missing translated live trend"));
    };
    if ui.get_live_chart_instruction().as_str()
        != "Tendência baseada em leituras explícitas, executadas uma vez. Cada ECU tem escala vertical própria; os pontos vão do mais antigo ao mais recente."
        || ui.get_live_trend_count() != 1
        || ui.get_live_range_zero().as_str() != "Amplitude observada: 0,0 a 62,2 km/h"
        || ui.get_live_trend_zero().as_str()
            != "2 amostras; mín. 0,0; máx. 62,2; mais recente 62,2 km/h (há 8 segundos)"
        || ui.invoke_live_trend_time_text(plural_trend).as_str()
            != "Amostras por ordem de leitura; duração entre a mais antiga e a mais recente: 2,000 s."
    {
        return Err(io::Error::other("PT-PT live trend translation smoke failed"));
    }

    ui.set_live_trends(ModelRc::new(VecModel::from(vec![LiveTrend {
        source: "CAN 7E8".into(),
        sample_count: "2".into(),
        elapsed_span_value: "250.000".into(),
        elapsed_span_unit: "ms".into(),
        sample_singular: false,
        gap_count: "0".into(),
        ends_in_gap: false,
        minimum: "0.0".into(),
        maximum: "62.2".into(),
        latest: "62.2".into(),
        unit: "km/h".into(),
        age_seconds: "8".into(),
        age_singular: false,
        commands: "M 1 1 L 2 2".into(),
        tick_top: "62.2".into(),
        tick_middle: "31.1".into(),
        tick_bottom: "0.0".into(),
    }])));
    let Some(subsecond_trend) = ui.get_live_trends().row_data(0) else {
        return Err(io::Error::other("Missing translated subsecond live trend"));
    };
    if ui.invoke_live_trend_time_text(subsecond_trend).as_str()
        != "Amostras por ordem de leitura; duração entre a mais antiga e a mais recente: 250,000 ms."
    {
        return Err(io::Error::other(
            "PT-PT subsecond live trend translation smoke failed",
        ));
    }

    ui.set_live_trends(ModelRc::new(VecModel::from(vec![LiveTrend {
        source: "CAN 7E8".into(),
        sample_count: "1".into(),
        elapsed_span_value: "0.000".into(),
        elapsed_span_unit: "ms".into(),
        sample_singular: true,
        gap_count: "1".into(),
        ends_in_gap: true,
        minimum: "0.0".into(),
        maximum: "0.0".into(),
        latest: "0.0".into(),
        unit: "RPM".into(),
        age_seconds: "1".into(),
        age_singular: true,
        commands: "M 50 50".into(),
        tick_top: "0.0543".into(),
        tick_middle: "0.0000".into(),
        tick_bottom: "-0.0543".into(),
    }])));
    let Some(interrupted) = ui.get_live_trends().row_data(0) else {
        return Err(io::Error::other("Missing live trend"));
    };
    if ui.get_live_trend_zero().as_str()
        != "1 amostra; mín. 0,0; máx. 0,0; mais recente 0,0 RPM (há 1 segundo)"
        || ui.invoke_live_trend_time_text(interrupted.clone()).as_str()
            != "Uma única amostra observada; sem eixo temporal."
        || ui.invoke_live_gap_text(interrupted.clone()).as_str()
            != "Interrupções: 1. Cada uma indica um ou mais pedidos sem medição desta ECU. O pedido mais recente não devolveu uma medição desta ECU."
    {
        return Err(io::Error::other(
            "PT-PT singular live trend translation smoke failed",
        ));
    }

    apply_ui_language(ui, UiLanguage::English).map_err(io::Error::other)?;
    if ui.get_live_range_zero().as_str() != "Observed range: 0.0 to 0.0 RPM"
        || ui.get_live_result_safety_heading().as_str()
        != "OBSERVED RESPONSE — not a liveness guarantee"
        || ui.get_live_result_heading().as_str() != "Vehicle speed — observed responses"
        || ui.get_live_result_row_zero().as_str() != "CAN 7E8: 0 km/h — raw: 41 0D 00"
        || ui.get_live_result_row_one().as_str() != "CAN 7E9: no reply"
        || ui.get_live_age_description().as_str() != "Response batch completed 1 second ago"
        || ui.get_live_chart_instruction().as_str()
            != "Trend from explicit one-shot reads. Each ECU has its own vertical scale; points run oldest to newest."
        || ui.get_live_trend_zero().as_str()
            != "1 sample; min 0.0; max 0.0; latest 0.0 RPM (1 second ago)"
        || ui.invoke_live_gap_text(interrupted).as_str()
            != "Gaps: 1. Each represents one or more requests without a measurement from this ECU. No measurement from this ECU on the latest request."
    {
        return Err(io::Error::other("English live result translation smoke failed"));
    }
    for (pid_index, expected) in [
        (0, "Engine load — observed responses"),
        (1, "Coolant temperature — observed responses"),
        (2, "Engine speed — observed responses"),
        (3, "Vehicle speed — observed responses"),
        (4, "Intake air temperature — observed responses"),
        (5, "Intake manifold absolute pressure — observed responses"),
        (6, "Mass air flow — observed responses"),
        (7, "Throttle position — observed responses"),
    ] {
        ui.set_live_result_pid_index(pid_index);
        if ui.get_live_result_heading().as_str() != expected {
            return Err(io::Error::other(
                "English live heading translation smoke failed",
            ));
        }
    }
    ui.set_live_result_pid_index(diagnostic_view::live_pid_index(read.pid));
    ui.set_live_result_rows(ModelRc::new(VecModel::from(vec![
        LiveResultRow {
            payload: Default::default(),
            source: "".into(),
            value: "".into(),
            unit: "".into(),
            kind: LiveResultKind::NoValidatedReadings,
        },
        LiveResultRow {
            payload: Default::default(),
            source: "CAN 7E9".into(),
            value: "".into(),
            unit: "".into(),
            kind: LiveResultKind::NoReply,
        },
    ])));
    if ui.get_live_result_row_zero().as_str() != "No validated ECU readings"
        || ui.get_live_result_row_one().as_str() != "CAN 7E9: no reply"
    {
        return Err(io::Error::other(
            "English missing live reading translation smoke failed",
        ));
    }
    ui.set_live_result_rows(ModelRc::new(VecModel::from(vec![
        LiveResultRow {
            payload: Default::default(),
            source: "CAN 7E8".into(),
            value: "".into(),
            unit: "".into(),
            kind: LiveResultKind::InvalidMeasurement,
        },
        LiveResultRow {
            payload: Default::default(),
            source: "CAN 7E9".into(),
            value: "".into(),
            unit: "".into(),
            kind: LiveResultKind::NoReply,
        },
    ])));
    if ui.get_live_result_row_zero().as_str() != "CAN 7E8: invalid measurement" {
        return Err(io::Error::other(
            "English invalid live reading translation smoke failed",
        ));
    }
    ui.set_live_result_rows(ModelRc::new(VecModel::from(vec![LiveResultRow {
        payload: Default::default(),
        source: "".into(),
        value: "".into(),
        unit: "".into(),
        kind: LiveResultKind::UnverifiedScale,
    }])));
    if ui.get_live_result_row_zero().as_str()
        != "Measurement unavailable until its ECU-specific scale is verified"
    {
        return Err(io::Error::other(
            "English unverified live scale translation smoke failed",
        ));
    }

    ui.set_live_result_present(false);
    ui.set_live_result_pid_index(-1);
    ui.set_live_result_rows(ModelRc::new(VecModel::from(Vec::new())));
    ui.set_live_age_present(false);
    ui.set_live_age_value("".into());
    ui.set_live_age_singular(false);
    ui.set_live_chart_instruction_key(LiveChartInstructionKind::SelectMeasurement);
    ui.set_live_chart_capacity_reached(false);
    ui.set_live_chart_conversion_failed(false);
    ui.set_live_trends(ModelRc::new(VecModel::from(Vec::new())));
    Ok(())
}

#[cfg(test)]
mod localization_tests {
    use super::{
        language_load_status, native_session_status, preferences_error_status,
        recording_error_status, replay_error_status, replay_live_pid, session_error_status,
        UiLanguage, UiStatus,
    };
    use crate::preferences::PreferencesError;
    use obdium::diagnostic_session::{
        AdapterFailureKind, DiagnosticSessionError, DiagnosticSessionNotice,
    };
    use obdium::live_data::LivePid;
    use obdium::ReplayError;

    #[test]
    fn response_pending_keeps_origin_and_is_distinct_from_a_final_negative_reply() {
        use obdium::diagnostic_session::DiagnosticSessionFailure;
        use obdium::pid_support::EcuSource;
        let source = EcuSource::Can11(0x7EA);
        for service in [None, Some(0x03), Some(0x07), Some(0x0A)] {
            let present = |code| {
                super::native_failure_status(match service {
                    Some(service) => DiagnosticSessionFailure::DtcNegativeResponse {
                        source,
                        service,
                        code,
                    },
                    None => DiagnosticSessionFailure::NegativeResponse { source, code },
                })
            };
            let negative = present(0x22);
            let pending = present(0x78);
            assert_ne!(pending.0, negative.0);
            assert_eq!(
                negative.0,
                if service.is_some() {
                    UiStatus::NativeDtcNegativeResponse
                } else {
                    UiStatus::NativeFailureNegativeResponse
                }
            );
            assert_eq!(pending.1, "CAN 7EA");
            assert_eq!(negative.1, pending.1);
            assert_eq!(negative.2, "0x22");
            assert_eq!(pending.2, "0x78");
            assert_eq!(
                pending.3,
                service
                    .map(|value| format!("0x{value:02X}"))
                    .unwrap_or_default()
            );
            assert_eq!(negative.3, pending.3);
        }
    }

    #[test]
    fn correlated_failures_keep_ecu_and_service_evidence() {
        use obdium::diagnostic_session::DiagnosticSessionFailure;
        use obdium::pid_support::EcuSource;

        let (status, source, code, expected) =
            super::native_failure_status(DiagnosticSessionFailure::NegativeResponse {
                source: EcuSource::Can11(0x7E8),
                code: 0x78,
            });
        assert_eq!(status, UiStatus::NativeResponsePending);
        assert_eq!(source, "CAN 7E8");
        assert_eq!(code, "0x78");
        assert!(expected.is_empty());

        let (status, source, code, expected) =
            super::native_failure_status(DiagnosticSessionFailure::UnexpectedService {
                source: EcuSource::Can11(0x7E9),
                expected: 0x49,
                actual: 0x41,
            });
        assert_eq!(status, UiStatus::NativeFailureUnexpectedService);
        assert_eq!(source, "CAN 7E9");
        assert_eq!(code, "0x41");
        assert_eq!(expected, "0x49");

        let (status, source, code, service) =
            super::native_failure_status(DiagnosticSessionFailure::DtcNegativeResponse {
                source: EcuSource::Can29(0x18DAF110),
                service: 0x07,
                code: 0x78,
            });
        assert_eq!(status, UiStatus::NativeDtcResponsePending);
        assert_eq!(
            source,
            super::diagnostic_view::source_text(EcuSource::Can29(0x18DAF110))
        );
        assert_eq!(code, "0x78");
        assert_eq!(service, "0x07");

        let (status, source, code, expected) = super::native_failure_status(
            DiagnosticSessionFailure::CustomPidPending(EcuSource::Can29(0x18DAF110)),
        );
        assert_eq!(status, UiStatus::NativeCustomPidPending);
        assert_eq!(source, "CAN 18DAF110");
        assert!(code.is_empty() && expected.is_empty());

        let (status, source, code, expected) =
            super::native_failure_status(DiagnosticSessionFailure::NoData);
        assert_eq!(status, UiStatus::NativeFailureNoData);
        assert!(source.is_empty() && code.is_empty() && expected.is_empty());
        assert_eq!(
            session_error_status(DiagnosticSessionError::CapabilityProbeRequired),
            UiStatus::NativeCapabilityProbeRequired
        );
    }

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

    #[test]
    fn preference_errors_map_to_generic_localizable_statuses() {
        let cases = [
            (
                PreferencesError::TooLarge,
                UiStatus::PreferencesFileTooLarge,
            ),
            (PreferencesError::Read, UiStatus::PreferencesReadFailed),
            (PreferencesError::Malformed, UiStatus::PreferencesMalformed),
            (
                PreferencesError::UnsupportedVersion,
                UiStatus::PreferencesVersionUnsupported,
            ),
            (
                PreferencesError::InvalidValues,
                UiStatus::PreferencesValuesInvalid,
            ),
            (
                PreferencesError::CorruptSavedState,
                UiStatus::PreferencesSnapshotCorrupt,
            ),
            (
                PreferencesError::StorageUnavailable,
                UiStatus::PreferencesStorageUnavailable,
            ),
            (
                PreferencesError::BackupUnavailable,
                UiStatus::PreferencesBackupUnavailable,
            ),
            (PreferencesError::Write, UiStatus::PreferencesWriteFailed),
        ];
        for (error, expected) in cases {
            assert_eq!(preferences_error_status(error), expected);
        }
    }

    #[test]
    fn replay_errors_map_to_generic_localizable_statuses() {
        let cases = [
            (
                ReplayError::RecordingTooLarge,
                UiStatus::RecordingFileTooLarge,
            ),
            (
                ReplayError::RecordingIo(std::io::ErrorKind::PermissionDenied),
                UiStatus::RecordingReadFailed,
            ),
            (ReplayError::InvalidRecording, UiStatus::RecordingInvalid),
            (ReplayError::InvalidSchema, UiStatus::RecordingInvalid),
        ];
        for (error, expected) in cases {
            assert_eq!(recording_error_status(error), expected);
        }

        let replay_cases = [
            (
                ReplayError::RequestNotRecorded,
                UiStatus::RecordingReplayStreamMissing,
            ),
            (
                ReplayError::EndOfRequestStream,
                UiStatus::RecordingReplayStreamEnded,
            ),
            (
                ReplayError::InvalidResponse,
                UiStatus::RecordingReplayResponseInvalid,
            ),
            (
                ReplayError::AdapterFailure(AdapterFailureKind::BufferFull),
                UiStatus::RecordingReplayBufferFull,
            ),
            (
                ReplayError::AdapterFailure(AdapterFailureKind::Reset),
                UiStatus::RecordingReplayAdapterReset,
            ),
            (
                ReplayError::AdapterFailure(AdapterFailureKind::BusBusy),
                UiStatus::RecordingReplayBusBusy,
            ),
            (
                ReplayError::AdapterFailure(AdapterFailureKind::BusError),
                UiStatus::RecordingReplayBusError,
            ),
            (
                ReplayError::AdapterFailure(AdapterFailureKind::CanError),
                UiStatus::RecordingReplayCanError,
            ),
            (
                ReplayError::AdapterFailure(AdapterFailureKind::DataError),
                UiStatus::RecordingReplayDataError,
            ),
            (
                ReplayError::AdapterFailure(AdapterFailureKind::RxError),
                UiStatus::RecordingReplayRxError,
            ),
            (
                ReplayError::AdapterFailure(AdapterFailureKind::FeedbackError),
                UiStatus::RecordingReplayFeedbackError,
            ),
            (
                ReplayError::AdapterFailure(AdapterFailureKind::Stopped),
                UiStatus::RecordingReplayStopped,
            ),
            (
                ReplayError::ProtocolUnavailable,
                UiStatus::RecordingReplayProtocolUnavailable,
            ),
            (
                ReplayError::ReplayNotActive,
                UiStatus::RecordingReplayUnavailable,
            ),
        ];
        for (error, expected) in replay_cases {
            assert_eq!(replay_error_status(error), expected);
        }
    }

    #[test]
    fn replay_pid_selection_distinguishes_measurements_from_raw_only_pids() {
        assert_eq!(replay_live_pid(1), Some(LivePid::EngineLoad));
        assert_eq!(replay_live_pid(2), Some(LivePid::CoolantTemperature));
        assert_eq!(replay_live_pid(3), Some(LivePid::EngineSpeed));
        assert_eq!(replay_live_pid(4), Some(LivePid::VehicleSpeed));
        assert_eq!(replay_live_pid(5), Some(LivePid::IntakeAirTemperature));
        assert_eq!(replay_live_pid(6), Some(LivePid::ThrottlePosition));
        for (index, expected) in [
            (7, LivePid::ManifoldAbsolutePressure),
            (8, LivePid::MassAirFlow),
        ] {
            assert_eq!(replay_live_pid(index), Some(expected));
            assert!(expected.requires_verified_ecu_scale());
        }
        for index in 1..=6 {
            assert!(replay_live_pid(index).is_some_and(|pid| !pid.requires_verified_ecu_scale()));
        }
        for index in [-1, 0, 9, i32::MAX] {
            assert_eq!(replay_live_pid(index), None);
        }
    }

    #[test]
    fn saved_language_errors_do_not_expose_storage_details() {
        assert_eq!(
            language_load_status(PreferencesError::CorruptSavedState),
            UiStatus::LanguageSavedPreferenceInvalid
        );
        assert_eq!(
            language_load_status(PreferencesError::Read),
            UiStatus::LanguageSavedPreferenceUnavailable
        );
    }

    #[test]
    fn diagnostic_notices_and_errors_map_to_typed_ui_statuses() {
        let notices = [
            (DiagnosticSessionNotice::Idle, UiStatus::NativeDisconnected),
            (
                DiagnosticSessionNotice::Disconnected,
                UiStatus::NativeDisconnected,
            ),
            (
                DiagnosticSessionNotice::Connecting,
                UiStatus::NativeConnecting,
            ),
            (
                DiagnosticSessionNotice::ConnectedNeedsProbe,
                UiStatus::NativeConnectedNeedsProbe,
            ),
            (DiagnosticSessionNotice::Probing, UiStatus::NativeProbing),
            (
                DiagnosticSessionNotice::ProbeComplete,
                UiStatus::NativeProbeComplete,
            ),
            (
                DiagnosticSessionNotice::CollectingInventory,
                UiStatus::NativeInventoryReading,
            ),
            (
                DiagnosticSessionNotice::InventoryComplete,
                UiStatus::NativeInventoryComplete,
            ),
            (
                DiagnosticSessionNotice::ProtocolUnsupported,
                UiStatus::NativeProbeUnsupportedProtocol,
            ),
            (DiagnosticSessionNotice::Reading, UiStatus::NativeReading),
            (
                DiagnosticSessionNotice::AdapterIdentified,
                UiStatus::NativeAdapterIdentified,
            ),
            (
                DiagnosticSessionNotice::ReadComplete,
                UiStatus::NativeReadComplete,
            ),
            (
                DiagnosticSessionNotice::Disconnecting,
                UiStatus::NativeDisconnecting,
            ),
            (
                DiagnosticSessionNotice::CleaningUp,
                UiStatus::NativeDisconnecting,
            ),
            (
                DiagnosticSessionNotice::OperationFailed,
                UiStatus::NativeOperationFailed,
            ),
            (
                DiagnosticSessionNotice::Cancelling,
                UiStatus::NativeCancelling,
            ),
            (
                DiagnosticSessionNotice::WaitingForShutdown,
                UiStatus::NativeWaitingForShutdown,
            ),
            (
                DiagnosticSessionNotice::WorkerUnavailable,
                UiStatus::NativeWorkerUnavailable,
            ),
        ];
        for (notice, expected) in notices {
            assert_eq!(native_session_status(notice), expected);
        }

        for (kind, expected) in [
            (AdapterFailureKind::Reset, UiStatus::NativeAdapterReset),
            (
                AdapterFailureKind::BufferFull,
                UiStatus::NativeAdapterBufferFull,
            ),
            (AdapterFailureKind::BusBusy, UiStatus::NativeAdapterBusBusy),
            (
                AdapterFailureKind::BusError,
                UiStatus::NativeAdapterBusError,
            ),
            (
                AdapterFailureKind::CanError,
                UiStatus::NativeAdapterCanError,
            ),
            (
                AdapterFailureKind::DataError,
                UiStatus::NativeAdapterDataError,
            ),
            (AdapterFailureKind::RxError, UiStatus::NativeAdapterRxError),
            (
                AdapterFailureKind::FeedbackError,
                UiStatus::NativeAdapterFeedbackError,
            ),
            (AdapterFailureKind::Stopped, UiStatus::NativeAdapterStopped),
        ] {
            assert_eq!(
                native_session_status(DiagnosticSessionNotice::AdapterFailure(kind)),
                expected
            );
        }

        let errors = [
            (
                DiagnosticSessionError::InvalidState,
                UiStatus::NativeInvalidState,
            ),
            (DiagnosticSessionError::Busy, UiStatus::NativeBusy),
            (
                DiagnosticSessionError::WorkerUnavailable,
                UiStatus::NativeWorkerUnavailable,
            ),
            (
                DiagnosticSessionError::SequenceExhausted,
                UiStatus::NativeSequenceExhausted,
            ),
            (
                DiagnosticSessionError::MissingCapabilitySnapshot,
                UiStatus::NativeMissingCapabilitySnapshot,
            ),
            (
                DiagnosticSessionError::UnsupportedProtocol,
                UiStatus::NativeUnsupportedProtocol,
            ),
            (
                DiagnosticSessionError::UnsupportedMeasurement,
                UiStatus::NativeUnsupportedMeasurement,
            ),
            (
                DiagnosticSessionError::UnresolvedLiveScale,
                UiStatus::NativeUnresolvedLiveScale,
            ),
            (
                DiagnosticSessionError::UnsupportedReadiness,
                UiStatus::NativeUnsupportedReadiness,
            ),
        ];
        for (error, expected) in errors {
            assert_eq!(session_error_status(error), expected);
        }
    }
}

fn core_status(core: &OBD) -> UiStatus {
    if core.is_connected() {
        UiStatus::CoreUnexpectedConnected
    } else {
        UiStatus::CoreDisconnected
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

fn render_demo_reading(ui: &PreviewWindow, display: SampleDisplay, sequence: Option<u64>) {
    use session::Observation;
    let mut rpm = String::new();
    let kind = match display {
        SampleDisplay::Unavailable => DemoReading::Unavailable,
        SampleDisplay::Pending => DemoReading::Pending,
        SampleDisplay::Timeout => DemoReading::Timeout,
        SampleDisplay::InvalidClock => DemoReading::InvalidClock,
        SampleDisplay::Stale => DemoReading::Stale,
        SampleDisplay::Observed(sample) => match sample.validated() {
            Observation::Rpm(value) => {
                rpm = value.to_string();
                DemoReading::Rpm
            }
            Observation::NoData => DemoReading::NoData,
            Observation::Invalid => DemoReading::Invalid,
            Observation::SourceTimeout => DemoReading::SourceTimeout,
            Observation::SourceDisconnected => DemoReading::Disconnected,
            Observation::Unsupported => DemoReading::Unsupported,
            Observation::SourceFailure => DemoReading::Failed,
        },
    };
    ui.set_demo_rpm(rpm.into());
    let sequence = sequence.filter(|_| matches!(kind, DemoReading::Rpm));
    ui.set_sample_sequence(sequence.map(|n| n.to_string()).unwrap_or_default().into());
    ui.set_demo_reading(kind);
}

fn render_demo_preview(ui: &PreviewWindow, active: bool) {
    if active {
        let read = diagnostic_view::synthetic_diagnostic_preview();
        ui.set_demo_live_pid(diagnostic_view::live_pid_index(read.pid));
        ui.set_demo_live_rows(ModelRc::new(VecModel::from(slint_live_rows(
            &read,
            UnitPreferences::default(),
        ))));
    } else {
        ui.set_demo_live_pid(-1);
        ui.set_demo_live_rows(ModelRc::default());
    }
}

fn render_session(ui: &PreviewWindow, state: &PreviewSession) {
    ui.set_demo_active(state.is_active());
    if !state.is_active() {
        ui.set_sensor_index(-1);
        ui.set_sensor_pid_name(CapabilityPidName::None);
        ui.set_sensor_support_rows(ModelRc::new(VecModel::from(Vec::new())));
        set_synthetic_dtc_read(ui, None);
    }
    ui.set_sample_available(state.can_request());
    render_demo_reading(ui, state.sample_display(), state.observed_rpm_sequence());
    render_demo_preview(ui, state.is_active());
    let capability_rows = if state.is_active() {
        diagnostic_view::synthetic_capability_rows()
    } else {
        Vec::new()
    };
    ui.set_demo_capability_rows(ModelRc::new(VecModel::from(slint_capability_detail_rows(
        capability_rows,
    ))));
}

const RESPONSE_PENDING_NRC: u8 = 0x78;

fn response_source(source: obdium::pid_support::EcuSource) -> String {
    match source {
        obdium::pid_support::EcuSource::Legacy(id) => format!("ECU 0x{id:02X}"),
        _ => diagnostic_view::source_text(source),
    }
}

fn positive_sources(positives: &[obdium::pid_support::EcuSource]) -> String {
    positives
        .iter()
        .copied()
        .map(response_source)
        .collect::<Vec<_>>()
        .join(" / ")
}

fn refusal_list(replies: &[(obdium::pid_support::EcuSource, u8)]) -> String {
    replies
        .iter()
        .map(|(ecu, code)| format!("{} · NRC 0x{code:02X}", response_source(*ecu)))
        .collect::<Vec<_>>()
        .join(" / ")
}

fn native_failure_status(failure: DiagnosticSessionFailure) -> (UiStatus, String, String, String) {
    let mut source_text = String::new();
    let mut code_text = String::new();
    let mut expected_text = String::new();
    let status = match failure {
        DiagnosticSessionFailure::ConnectionFailed => UiStatus::NativeFailureConnection,
        DiagnosticSessionFailure::InvalidConnection => UiStatus::NativeFailureInvalidConnection,
        DiagnosticSessionFailure::AdapterUnavailable => UiStatus::NativeFailureAdapterUnavailable,
        DiagnosticSessionFailure::Disconnected => UiStatus::NativeFailureDisconnected,
        DiagnosticSessionFailure::ProbeRequired => UiStatus::NativeFailureProbeRequired,
        DiagnosticSessionFailure::UnsupportedProtocol => UiStatus::NativeFailureUnsupportedProtocol,
        DiagnosticSessionFailure::UnsupportedMeasurement => {
            UiStatus::NativeFailureUnsupportedMeasurement
        }
        DiagnosticSessionFailure::InvalidInventoryRange(base) => {
            code_text = format!("0x{base:02X}");
            UiStatus::NativeInventoryInvalidRange
        }
        DiagnosticSessionFailure::InventoryProtocolChanged => {
            UiStatus::NativeInventoryProtocolChanged
        }
        DiagnosticSessionFailure::UnresolvedLiveScale => UiStatus::NativeFailureUnresolvedScale,
        DiagnosticSessionFailure::NoData => UiStatus::NativeFailureNoData,
        DiagnosticSessionFailure::TransportFailure => UiStatus::NativeFailureTransport,
        DiagnosticSessionFailure::NegativeResponse { source, code } => {
            source_text = diagnostic_view::source_text(source);
            code_text = format!("0x{code:02X}");
            if code == RESPONSE_PENDING_NRC {
                UiStatus::NativeResponsePending
            } else {
                UiStatus::NativeFailureNegativeResponse
            }
        }
        DiagnosticSessionFailure::DtcNegativeResponse {
            source,
            service,
            code,
        } => {
            source_text = diagnostic_view::source_text(source);
            code_text = format!("0x{code:02X}");
            expected_text = format!("0x{service:02X}");
            if code == RESPONSE_PENDING_NRC {
                UiStatus::NativeDtcResponsePending
            } else {
                UiStatus::NativeDtcNegativeResponse
            }
        }
        DiagnosticSessionFailure::UnexpectedSource(source) => {
            source_text = diagnostic_view::source_text(source);
            UiStatus::NativeFailureUnexpectedSource
        }
        DiagnosticSessionFailure::UnexpectedService {
            source,
            expected,
            actual,
        } => {
            source_text = diagnostic_view::source_text(source);
            code_text = format!("0x{actual:02X}");
            expected_text = format!("0x{expected:02X}");
            UiStatus::NativeFailureUnexpectedService
        }
        DiagnosticSessionFailure::MultipleMode01Responses {
            pid,
            refusals,
            positives,
        } => {
            expected_text = format!("01{pid:02X}");
            code_text = refusal_list(&refusals);
            source_text = positive_sources(&positives);
            if refusals
                .iter()
                .any(|(_, code)| *code == RESPONSE_PENDING_NRC)
            {
                UiStatus::NativeReadPending
            } else {
                UiStatus::NativeReadRefusals
            }
        }
        DiagnosticSessionFailure::CustomPidPending(source) => {
            source_text = diagnostic_view::source_text(source);
            UiStatus::NativeCustomPidPending
        }
        DiagnosticSessionFailure::MultipleDtcResponses {
            service,
            refusals,
            positives,
        } => {
            expected_text = format!("0x{service:02X}");
            code_text = refusal_list(&refusals);
            source_text = positive_sources(&positives);
            if refusals
                .iter()
                .any(|(_, code)| *code == RESPONSE_PENDING_NRC)
            {
                UiStatus::NativeDtcMultiplePending
            } else {
                UiStatus::NativeDtcMultipleRefusals
            }
        }
        DiagnosticSessionFailure::VinRefusals {
            request,
            replies,
            positives,
        } => {
            expected_text = console::vin_code(request).to_owned();
            source_text = positive_sources(&positives);
            code_text = refusal_list(&replies);
            if replies
                .iter()
                .any(|(_, code)| *code == RESPONSE_PENDING_NRC)
            {
                UiStatus::NativeVinPending
            } else {
                UiStatus::NativeVinRefusals
            }
        }
        DiagnosticSessionFailure::DtcCountMismatch(source) => {
            source_text = diagnostic_view::source_text(source);
            UiStatus::NativeDtcCountMismatch
        }
        DiagnosticSessionFailure::InvalidPayload(source) => {
            source_text = diagnostic_view::source_text(source);
            UiStatus::NativeFailureInvalidPayload
        }
        DiagnosticSessionFailure::InvalidResponse => UiStatus::NativeFailureInvalidResponse,
        DiagnosticSessionFailure::ReplyPending => UiStatus::NativeFailureReplyPending,
        DiagnosticSessionFailure::NoPendingCommand => UiStatus::NativeFailureNoPendingCommand,
        DiagnosticSessionFailure::SerialSetupTimeout => UiStatus::NativeFailureSerialSetupTimeout,
        DiagnosticSessionFailure::CommandWriteTimeout => UiStatus::NativeFailureCommandWriteTimeout,
        DiagnosticSessionFailure::TimedOut => UiStatus::NativeFailureTimedOut,
        DiagnosticSessionFailure::WorkerUnavailable => UiStatus::NativeFailureWorkerUnavailable,
        DiagnosticSessionFailure::WorkerBusy => UiStatus::NativeFailureWorkerBusy,
        DiagnosticSessionFailure::RequestLimitReached => UiStatus::NativeFailureRequestLimit,
        DiagnosticSessionFailure::StaleResponse => UiStatus::NativeFailureStaleResponse,
    };
    (status, source_text, code_text, expected_text)
}

#[derive(Debug, PartialEq)]
struct NativePresentation {
    status: UiStatus,
    source: String,
    code: String,
    expected: String,
    cleanup: CleanupPhase,
}

impl NativePresentation {
    fn apply(self, ui: &PreviewWindow) {
        ui.set_native_status_source(self.source.into());
        ui.set_native_status_code(self.code.into());
        ui.set_native_status_expected(self.expected.into());
        ui.set_cleanup_phase(self.cleanup);
        ui.set_native_status_key(self.status);
    }
}

fn native_presentation(session: &DiagnosticSession) -> NativePresentation {
    // Only the correlated disconnect completion publishes the specific fault.
    // Its translated notice already includes the recovery or closure text.
    let confirmed_adapter_fault = session.phase() == DiagnosticSessionPhase::Disconnected
        && matches!(session.notice(), DiagnosticSessionNotice::AdapterFailure(_));
    let Some(failure) = session.failure().filter(|_| !confirmed_adapter_fault) else {
        return NativePresentation {
            status: if let Some((frame, _)) = session
                .frame_read()
                .filter(|_| session.notice() == DiagnosticSessionNotice::ReadComplete)
            {
                vehicle_frame::status(frame)
            } else if session.notice() == DiagnosticSessionNotice::ReadComplete
                && session
                    .vin_read()
                    .is_some_and(|read| read.status() != VinReadStatus::Observed)
            {
                UiStatus::NativeVinUnavailable
            } else {
                native_session_status(session.notice())
            },
            source: String::new(),
            code: String::new(),
            expected: String::new(),
            cleanup: CleanupPhase::None,
        };
    };
    let (status, source, code, expected) = native_failure_status(failure);
    let cleanup = match session.phase() {
        DiagnosticSessionPhase::Disconnecting => CleanupPhase::Disconnecting,
        DiagnosticSessionPhase::Stopping => CleanupPhase::Stopping,
        DiagnosticSessionPhase::Disconnected
            if session.is_closing()
                || session.notice() == DiagnosticSessionNotice::OperationFailed =>
        {
            CleanupPhase::Closed
        }
        _ => CleanupPhase::None,
    };
    NativePresentation {
        status,
        source,
        code,
        expected,
        cleanup,
    }
}

fn begin_native_shutdown(session: &mut DiagnosticSession) -> Option<NativePresentation> {
    session.begin_shutdown();
    (!session.close_ready()).then(|| native_presentation(session))
}

fn show_native_notice(ui: &PreviewWindow, status: UiStatus) {
    ui.set_cleanup_phase(CleanupPhase::None);
    ui.set_native_status_key(status);
}

fn native_session_status(notice: DiagnosticSessionNotice) -> UiStatus {
    match notice {
        DiagnosticSessionNotice::Idle | DiagnosticSessionNotice::Disconnected => {
            UiStatus::NativeDisconnected
        }
        DiagnosticSessionNotice::Connecting => UiStatus::NativeConnecting,
        DiagnosticSessionNotice::ConnectedNeedsProbe => UiStatus::NativeConnectedNeedsProbe,
        DiagnosticSessionNotice::Probing => UiStatus::NativeProbing,
        DiagnosticSessionNotice::ProbeComplete => UiStatus::NativeProbeComplete,
        DiagnosticSessionNotice::CollectingInventory => UiStatus::NativeInventoryReading,
        DiagnosticSessionNotice::InventoryComplete => UiStatus::NativeInventoryComplete,
        DiagnosticSessionNotice::ProtocolUnsupported => UiStatus::NativeProbeUnsupportedProtocol,
        DiagnosticSessionNotice::Reading => UiStatus::NativeReading,
        DiagnosticSessionNotice::ReadComplete => UiStatus::NativeReadComplete,
        DiagnosticSessionNotice::AdapterIdentified => UiStatus::NativeAdapterIdentified,
        DiagnosticSessionNotice::Disconnecting | DiagnosticSessionNotice::CleaningUp => {
            UiStatus::NativeDisconnecting
        }
        DiagnosticSessionNotice::OperationFailed => UiStatus::NativeOperationFailed,
        DiagnosticSessionNotice::AdapterFailure(kind) => match kind {
            AdapterFailureKind::Reset => UiStatus::NativeAdapterReset,
            AdapterFailureKind::BufferFull => UiStatus::NativeAdapterBufferFull,
            AdapterFailureKind::BusBusy => UiStatus::NativeAdapterBusBusy,
            AdapterFailureKind::BusError => UiStatus::NativeAdapterBusError,
            AdapterFailureKind::CanError => UiStatus::NativeAdapterCanError,
            AdapterFailureKind::DataError => UiStatus::NativeAdapterDataError,
            AdapterFailureKind::RxError => UiStatus::NativeAdapterRxError,
            AdapterFailureKind::FeedbackError => UiStatus::NativeAdapterFeedbackError,
            AdapterFailureKind::Stopped => UiStatus::NativeAdapterStopped,
        },
        DiagnosticSessionNotice::Cancelling => UiStatus::NativeCancelling,
        DiagnosticSessionNotice::WaitingForShutdown => UiStatus::NativeWaitingForShutdown,
        DiagnosticSessionNotice::WorkerUnavailable => UiStatus::NativeWorkerUnavailable,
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

fn session_error_status(error: DiagnosticSessionError) -> UiStatus {
    match error {
        DiagnosticSessionError::InvalidState => UiStatus::NativeInvalidState,
        DiagnosticSessionError::Busy => UiStatus::NativeBusy,
        DiagnosticSessionError::WorkerUnavailable => UiStatus::NativeWorkerUnavailable,
        DiagnosticSessionError::SequenceExhausted => UiStatus::NativeSequenceExhausted,
        DiagnosticSessionError::MissingCapabilitySnapshot => {
            UiStatus::NativeMissingCapabilitySnapshot
        }
        DiagnosticSessionError::CapabilityProbeRequired => UiStatus::NativeCapabilityProbeRequired,
        DiagnosticSessionError::UnsupportedProtocol => UiStatus::NativeUnsupportedProtocol,
        DiagnosticSessionError::UnsupportedMeasurement => UiStatus::NativeUnsupportedMeasurement,
        DiagnosticSessionError::UnresolvedLiveScale => UiStatus::NativeUnresolvedLiveScale,
        DiagnosticSessionError::UnsupportedReadiness => UiStatus::NativeUnsupportedReadiness,
        DiagnosticSessionError::UnsupportedCustomPid => UiStatus::NativeUnsupportedMeasurement,
    }
}

const CUSTOM_PID_UNITS: [&str; 29] = [
    "RPM",
    "°C",
    "°F",
    "km/h",
    "mph",
    "kPa",
    "Pa",
    "V",
    "%",
    "ratio",
    "s",
    "h",
    "mins",
    "km",
    "m",
    "mA",
    "L/h",
    "Nm",
    "Kg/s",
    "ppm",
    "mg/stroke",
    "PSI",
    "mi",
    "ft",
    "gal/h",
    "ft-lb",
    "g/s",
    "°",
    "count",
];

fn custom_pid_unit_at(index: i32) -> Option<&'static str> {
    let unit_index = usize::try_from(index).ok()?.checked_sub(1)?;
    CUSTOM_PID_UNITS.get(unit_index).copied()
}

fn custom_pid_definition(
    name: &str,
    mode_index: i32,
    identifier: &str,
    data_length: &str,
    equation: &str,
    unit_index: i32,
    source: &str,
) -> Result<CustomPidDefinition, CustomPidDefinitionError> {
    let mode = match mode_index {
        0 => CustomPidMode::Mode22,
        1 => CustomPidMode::Mode01,
        _ => return Err(CustomPidDefinitionError::Identifier),
    };
    let data_length = data_length
        .parse::<u8>()
        .map_err(|_| CustomPidDefinitionError::DataLength)?;
    let unit = custom_pid_unit_at(unit_index).ok_or(CustomPidDefinitionError::Unit)?;
    CustomPidDefinition::new_for_mode(mode, name, identifier, data_length, equation, unit, source)
}

fn custom_pid_input_status(error: CustomPidDefinitionError) -> CustomPidInputStatus {
    match error {
        CustomPidDefinitionError::Name => CustomPidInputStatus::Name,
        CustomPidDefinitionError::Did => CustomPidInputStatus::Identifier,
        CustomPidDefinitionError::Identifier => CustomPidInputStatus::Identifier,
        CustomPidDefinitionError::DataLength => CustomPidInputStatus::DataLength,
        CustomPidDefinitionError::Formula => CustomPidInputStatus::Formula,
        CustomPidDefinitionError::Unit => CustomPidInputStatus::Unit,
        CustomPidDefinitionError::Source => CustomPidInputStatus::Source,
    }
}

fn slint_custom_pid_result_row(row: &diagnostic_view::CustomPidDisplayRow) -> CustomPidResultRow {
    CustomPidResultRow {
        source: row.source.as_str().into(),
        equivalent_value: row.equivalent_value.as_str().into(),
        equivalent_unit: row.equivalent_unit.as_str().into(),
        value: row.value.as_str().into(),
        unit: row.unit.as_str().into(),
        payload: row.payload.as_str().into(),
        negative_response: row.negative_response.as_str().into(),
        kind: match row.kind {
            diagnostic_view::CustomPidDisplayKind::Value => CustomPidResultKind::Value,
            diagnostic_view::CustomPidDisplayKind::InvalidMeasurement => {
                CustomPidResultKind::InvalidMeasurement
            }
            diagnostic_view::CustomPidDisplayKind::NegativeResponse => {
                CustomPidResultKind::NegativeResponse
            }
            diagnostic_view::CustomPidDisplayKind::NoReply => CustomPidResultKind::NoReply,
        },
    }
}

const DTC_SERVICES: [DtcService; 3] = [
    DtcService::Confirmed,
    DtcService::Pending,
    DtcService::Permanent,
];

fn dtc_service_at(index: i32) -> Option<DtcService> {
    DTC_SERVICES.get(usize::try_from(index).ok()?).copied()
}

fn dtc_code_index(code: &str) -> i32 {
    DTC_SERVICES
        .iter()
        .position(|service| service.matches_read_code(code))
        .and_then(|index| i32::try_from(index + 1).ok())
        .unwrap_or_default()
}

fn apply_recorded_units(ui: &PreviewWindow, units: UnitPreferences) {
    ui.set_recorded_speed_unit(units.speed().as_str().into());
    ui.set_recorded_temperature_unit(units.temp().as_str().into());
}

fn render_preferences(
    ui: &PreviewWindow,
    store: Option<&PreferencesStore>,
    allow_import: bool,
    unit_preferences: &display_preferences::State,
) {
    ui.set_preferences_import_available(allow_import && store.is_some());
    ui.set_preferences_backup_available(
        store.is_some_and(|store| store.backup_available().unwrap_or(false)),
    );
    let snapshot = match store {
        Some(store) => store.load(),
        None => Err(PreferencesError::StorageUnavailable),
    };
    let (status, detail, inherited) = match snapshot {
        Ok(Some(preferences)) => (
            UiStatus::PreferencesSnapshotLoaded,
            preferences.summary(),
            preferences.native_unit_preferences(),
        ),
        Ok(None) => (
            UiStatus::PreferencesSnapshotMissing,
            PreferenceSummary::default(),
            UnitPreferences::default(),
        ),
        Err(error) => (
            preferences_error_status(error),
            PreferenceSummary::default(),
            UnitPreferences::default(),
        ),
    };
    ui.set_preferences_status_key(status);
    ui.set_preference_summary(detail);
    unit_preferences.load(ui, store, inherited);
}

fn preferences_error_status(error: PreferencesError) -> UiStatus {
    match error {
        PreferencesError::TooLarge => UiStatus::PreferencesFileTooLarge,
        PreferencesError::Read => UiStatus::PreferencesReadFailed,
        PreferencesError::Malformed => UiStatus::PreferencesMalformed,
        PreferencesError::UnsupportedVersion => UiStatus::PreferencesVersionUnsupported,
        PreferencesError::InvalidValues => UiStatus::PreferencesValuesInvalid,
        PreferencesError::CorruptSavedState => UiStatus::PreferencesSnapshotCorrupt,
        PreferencesError::StorageUnavailable => UiStatus::PreferencesStorageUnavailable,
        PreferencesError::BackupUnavailable => UiStatus::PreferencesBackupUnavailable,
        PreferencesError::Write => UiStatus::PreferencesWriteFailed,
    }
}

fn recording_error_status(error: ReplayError) -> UiStatus {
    match error {
        ReplayError::RecordingTooLarge => UiStatus::RecordingFileTooLarge,
        ReplayError::RecordingIo(_) => UiStatus::RecordingReadFailed,
        ReplayError::InvalidRecording | ReplayError::InvalidSchema => UiStatus::RecordingInvalid,
        _ => UiStatus::RecordingReadFailed,
    }
}

fn replay_error_status(error: ReplayError) -> UiStatus {
    match error {
        ReplayError::RequestNotRecorded | ReplayError::CommandTypeMismatch => {
            UiStatus::RecordingReplayStreamMissing
        }
        ReplayError::EndOfRequestStream => UiStatus::RecordingReplayStreamEnded,
        ReplayError::InvalidResponse => UiStatus::RecordingReplayResponseInvalid,
        ReplayError::AdapterFailure(AdapterFailureKind::BufferFull) => {
            UiStatus::RecordingReplayBufferFull
        }
        ReplayError::AdapterFailure(AdapterFailureKind::Reset) => {
            UiStatus::RecordingReplayAdapterReset
        }
        ReplayError::AdapterFailure(AdapterFailureKind::BusBusy) => {
            UiStatus::RecordingReplayBusBusy
        }
        ReplayError::AdapterFailure(AdapterFailureKind::BusError) => {
            UiStatus::RecordingReplayBusError
        }
        ReplayError::AdapterFailure(AdapterFailureKind::CanError) => {
            UiStatus::RecordingReplayCanError
        }
        ReplayError::AdapterFailure(AdapterFailureKind::DataError) => {
            UiStatus::RecordingReplayDataError
        }
        ReplayError::AdapterFailure(AdapterFailureKind::RxError) => {
            UiStatus::RecordingReplayRxError
        }
        ReplayError::AdapterFailure(AdapterFailureKind::FeedbackError) => {
            UiStatus::RecordingReplayFeedbackError
        }
        ReplayError::AdapterFailure(AdapterFailureKind::Stopped) => {
            UiStatus::RecordingReplayStopped
        }
        ReplayError::ProtocolUnavailable => UiStatus::RecordingReplayProtocolUnavailable,
        ReplayError::RecordingIo(_)
        | ReplayError::RecordingTooLarge
        | ReplayError::InvalidRecording
        | ReplayError::InvalidSchema
        | ReplayError::SessionBusy
        | ReplayError::ReplayNotActive => UiStatus::RecordingReplayUnavailable,
    }
}

/// Compare a completed scan with remembered capabilities, then remember it.
/// Only called after the user opted in. Errors never block the diagnosis.
fn remember_capabilities(
    scan: &VehicleScan,
    package: Option<&OemPackage>,
    path: &std::path::Path,
) -> Vec<OemRow> {
    let report = scan.report();
    let Some(vin) = report.vin() else {
        return vec![oem_profiles::row(OemRowKind::CacheNoIdentity, "", "")];
    };
    let Some(protocol) = report.protocol.filter(|_| !report.capabilities.is_empty()) else {
        return vec![oem_profiles::row(OemRowKind::CacheNoProbe, "", "")];
    };
    let Ok(elapsed) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) else {
        return vec![oem_profiles::row(OemRowKind::CacheClockInvalid, "", "")];
    };
    let mut cache = match CapabilityCache::load(path) {
        Ok(cache) => cache,
        Err(_) => return vec![oem_profiles::row(OemRowKind::CacheUnavailable, "", "")],
    };
    cache.set_profiles(package.map_or("", OemPackage::registry_hash));
    let results = cache.compare_and_store(vin, protocol, &report.capabilities, elapsed.as_secs());
    if results
        .iter()
        .any(|(_, comparison)| *comparison == CacheComparison::ClockRollback)
    {
        return vec![oem_profiles::row(OemRowKind::CacheClockInvalid, "", "")];
    }
    if cache.save(path).is_err() {
        return vec![oem_profiles::row(OemRowKind::CacheUnavailable, "", "")];
    }
    results
        .into_iter()
        .map(|(source, comparison)| {
            let kind = match comparison {
                CacheComparison::ClockRollback => OemRowKind::CacheClockInvalid,
                CacheComparison::New => OemRowKind::CacheNew,
                CacheComparison::Unchanged => OemRowKind::CacheUnchanged,
                CacheComparison::Changed => OemRowKind::CacheChanged,
                CacheComparison::Expired => OemRowKind::CacheExpired,
                CacheComparison::ProfilesChanged => OemRowKind::CacheProfilesChanged,
            };
            oem_profiles::row(kind, &diagnostic_view::source_text(source), "")
        })
        .collect()
}

/// Scan rows grouped per ECU, in probe order; rows without an ECU go first.
#[derive(Default)]
struct EcuGroups {
    general: Vec<OemRow>,
    groups: Vec<(String, Vec<OemRow>)>,
}

impl EcuGroups {
    fn add_live_read(&mut self, ui: &PreviewWindow, read: &LiveRead, preferences: UnitPreferences) {
        let name = localized_live_pid_name(ui, read.pid);
        for value in diagnostic_view::live_display_rows(read, preferences) {
            let label = scan_measurement_label(ui, &name, &value.source);
            let kind = scan_measurement_kind(value.kind);
            let mut row = oem_profiles::measurement_row(kind, &label, &value.value, &value.unit);
            row.payload = diagnostic_view::payload_text(value.payload).into();
            self.add(&value.source, row);
        }
    }

    fn add_response_statuses(&mut self, report: &ScanReport) {
        if report.vin_status == Some(VinReadStatus::NoData) {
            self.general
                .push(oem_profiles::row(OemRowKind::VinNoData, "", ""));
        }
        self.add_sources(&report.missing_vin_sources, OemRowKind::VinNoReply);
        self.add_sources(&report.missing_dtc_sources, OemRowKind::DtcNoReply);
        if let Some(read) = &report.readiness {
            if read.status == ReadinessReadStatus::NoData {
                self.general
                    .push(oem_profiles::row(OemRowKind::ReadinessNoData, "", ""));
            }
            self.add_sources(&read.missing_sources, OemRowKind::ReadinessNoReply);
            self.add_sources(&read.unsupported_sources, OemRowKind::ReadinessUnsupported);
        }
    }

    fn add(&mut self, ecu: &str, row: OemRow) {
        if ecu.is_empty() {
            return self.general.push(row);
        }
        match self.groups.iter_mut().find(|(key, _)| key == ecu) {
            Some((_, rows)) => rows.push(row),
            None => self.groups.push((ecu.to_owned(), vec![row])),
        }
    }

    fn add_sources(&mut self, sources: &[obdium::pid_support::EcuSource], kind: OemRowKind) {
        for &source in sources {
            let ecu = diagnostic_view::source_text(source);
            self.add(&ecu, oem_profiles::row(kind, &ecu, ""));
        }
    }

    fn into_rows(self) -> Vec<OemRow> {
        let mut rows = self.general;
        for (ecu, group) in self.groups {
            rows.push(oem_profiles::row(OemRowKind::EcuHeading, &ecu, ""));
            rows.extend(group);
        }
        rows
    }
}

fn scan_coverage(total: usize, matched: usize) -> ScanCoverage {
    ScanCoverage {
        total: total.to_string().into(),
        matched: matched.to_string().into(),
        generic: (total - matched).to_string().into(),
    }
}

fn clear_scan_display(ui: &PreviewWindow, status: VehicleScanStatus) {
    ui.set_scan_coverage(ScanCoverage::default());
    ui.set_vehicle_scan_rows(ModelRc::default());
    ui.set_vehicle_scan_age_present(false);
    ui.set_vehicle_scan_age_value("".into());
    ui.set_vehicle_scan_status_key(status);
}

fn scan_measurement_kind(kind: diagnostic_view::LiveDisplayKind) -> OemRowKind {
    use diagnostic_view::LiveDisplayKind;
    match kind {
        LiveDisplayKind::Value => OemRowKind::Value,
        LiveDisplayKind::NoReply => OemRowKind::NoReply,
        LiveDisplayKind::NoValidatedReadings => OemRowKind::NoValidatedReadings,
        LiveDisplayKind::InvalidMeasurement => OemRowKind::InvalidMeasurement,
        LiveDisplayKind::UnverifiedScale => OemRowKind::UnverifiedScale,
    }
}

fn scan_measurement_label(ui: &PreviewWindow, name: &str, source: &str) -> String {
    if source.is_empty() {
        name.to_owned()
    } else {
        format!("{name} | {}", ui.invoke_source_text(source.into()))
    }
}

fn render_vehicle_scan_rows(
    ui: &PreviewWindow,
    scan: &VehicleScan,
    package: Option<&OemPackage>,
    cache_rows: &[OemRow],
    preferences: UnitPreferences,
) {
    let report = scan.report();
    let mut rows = EcuGroups::default();
    for &source in &report.ecus {
        let ecu = diagnostic_view::source_text(source);
        rows.groups.push((ecu, Vec::new()));
    }
    for (source, vin) in &report.vins {
        let source = diagnostic_view::source_text(*source);
        rows.add(
            &source,
            oem_profiles::row(OemRowKind::Vin, &source, vin.as_str()),
        );
    }
    if report.has_conflicting_vins() {
        rows.add("", oem_profiles::row(OemRowKind::ConflictingVin, "", ""));
    }
    let mut matched = 0;
    let vin = report.vin();
    match (package, vin) {
        (Some(package), Some(vin)) => {
            for &source in &report.ecus {
                let profile = package.select(vin, source, None);
                matched += usize::from(profile.is_ok());
                let ecu = diagnostic_view::source_text(source);
                rows.add(&ecu, oem_profiles::profile_row(source, profile.as_deref()));
            }
        }
        (None, Some(_)) if !report.ecus.is_empty() => {
            rows.add(
                "",
                oem_profiles::row(OemRowKind::RegistryUnavailable, "", ""),
            );
        }
        (_, None)
            if !report.ecus.is_empty()
                && report.vins.len() <= 1
                && scan.state() != ScanState::Running =>
        {
            rows.add("", oem_profiles::row(OemRowKind::GenericNoVin, "", ""));
        }
        _ => {}
    }
    let coverage = if scan.state() == ScanState::Running || report.ecus.is_empty() {
        ScanCoverage::default()
    } else {
        scan_coverage(report.ecus.len(), matched)
    };
    ui.set_scan_coverage(coverage);
    for row in cache_rows {
        rows.add(&row.label, row.clone());
    }
    rows.add_response_statuses(report);
    for ecu in report.readiness.iter().flat_map(|read| &read.replies) {
        let kind = if ecu.mil_on {
            OemRowKind::WarningLampOn
        } else {
            OemRowKind::WarningLampOff
        };
        let source = diagnostic_view::source_text(ecu.source);
        let count = ecu.reported_dtc_count.to_string();
        rows.add(&source, oem_profiles::row(kind, &source, &count));
    }
    for (source, codes) in report.trouble_codes.iter().flatten() {
        let source = diagnostic_view::source_text(*source);
        let codes = codes.join(", ");
        rows.add(
            &source,
            oem_profiles::row(OemRowKind::TroubleCodes, &source, &codes),
        );
    }
    for read in &report.live {
        rows.add_live_read(ui, read, preferences);
    }
    ui.set_vehicle_scan_status_key(match scan.state() {
        ScanState::Idle => VehicleScanStatus::None,
        ScanState::Running => VehicleScanStatus::Running,
        ScanState::Complete if report.is_partial() => VehicleScanStatus::Partial,
        ScanState::Complete => VehicleScanStatus::Complete,
        ScanState::Interrupted => VehicleScanStatus::Interrupted,
        ScanState::TimedOut => VehicleScanStatus::TimedOut,
    });
    ui.set_vehicle_scan_rows(ModelRc::new(VecModel::from(rows.into_rows())));
}

fn render_oem_report(
    ui: &PreviewWindow,
    status: OemStatus,
    report: Option<&obdium::oem_offline::OfflineReport>,
) {
    // Count the original report, not the bounded list of visible rows.
    let coverage = report
        .map(|report| {
            let matched = report.ecus.iter().filter(|ecu| ecu.profile.is_ok()).count();
            OfflineCoverage {
                matched: matched.to_string().into(),
                unmatched: (report.ecus.len() - matched).to_string().into(),
                unreadable: report.unreadable.to_string().into(),
                empty: report.ecus.is_empty(),
            }
        })
        .unwrap_or_default();
    ui.set_offline_coverage(coverage);
    let rows = report.map(oem_profiles::rows).unwrap_or_default();
    ui.set_oem_status_key(status);
    ui.set_oem_rows(ModelRc::new(VecModel::from(rows)));
}

fn smoke_replay_read() -> obdium::replay::RecordedLiveRead {
    use obdium::replay::{
        RecordedLiveOutcome, RecordedLiveRead, RecordedLiveReply, RecordedLiveValue,
    };
    use obdium::scalar::{Scalar, Unit};
    RecordedLiveRead {
        entry: 1,
        pid: LivePid::EngineSpeed,
        outcome: RecordedLiveOutcome::Replies(vec![
            RecordedLiveReply {
                source: Some(obdium::isotp::CanId::Standard(0x7E8)),
                payload: vec![0x41, 0x0C, 0x1A, 0xF8],
                value: RecordedLiveValue::Measurement(Scalar {
                    value: 1726.0,
                    unit: Unit::RPM,
                }),
            },
            RecordedLiveReply {
                source: Some(obdium::isotp::CanId::Standard(0x7E9)),
                payload: vec![0x7F, 0x01, 0x22],
                value: RecordedLiveValue::Negative { code: 0x22 },
            },
            RecordedLiveReply {
                source: Some(obdium::isotp::CanId::Standard(0x7EA)),
                payload: vec![0x7F, 0x01, 0x78],
                value: RecordedLiveValue::Negative { code: 0x78 },
            },
        ]),
    }
}

fn render_recording_summary(
    ui: &PreviewWindow,
    summary: Option<RecordingSummary>,
    status: UiStatus,
) {
    ui.set_recorded_history(RecordedHistory::default());
    recorded_dtc::clear(ui);
    recorded_readiness::clear(ui);
    recorded_vin::clear(ui);
    monitor::clear(ui);
    ui.set_monitor_index_text(Default::default());
    ui.set_monitor_index_limited(false);
    ui.set_monitor_entry(Default::default());
    ui.set_monitor_mid(Default::default());
    ui.set_recorded_frames(ModelRc::default());
    ui.set_recorded_frames_limited(false);
    let incomplete = summary.is_some_and(|summary| summary.incomplete_final_entry);
    ui.set_recording_incomplete(incomplete);
    if let Some(summary) = summary {
        ui.set_recording_summary_present(true);
        ui.set_recording_entry_count(summary.entry_count.to_string().into());
        ui.set_recording_non_empty_response_count(
            summary.non_empty_response_count.to_string().into(),
        );
        ui.set_recording_empty_response_count(summary.empty_response_count.to_string().into());
    } else {
        ui.set_recording_summary_present(false);
        ui.set_recording_entry_count("0".into());
        ui.set_recording_non_empty_response_count("0".into());
        ui.set_recording_empty_response_count("0".into());
    }
    ui.set_recording_status_key(if incomplete {
        UiStatus::RecordingPartial
    } else {
        status
    });
}

fn clear_replay_selection(ui: &PreviewWindow) {
    ui.set_recorded_history(RecordedHistory::default());
    ui.set_recorded_dtc_code(Default::default());
    ui.set_recorded_dtc_selection(0);
    ui.set_recording_code(Default::default());
    ui.set_recording_replay_index(0);
}

fn submit_recorded_read(
    ui: &PreviewWindow,
    worker: &RefCell<Option<ReplayWorker>>,
    submit: fn(&mut ReplayWorker) -> Result<(), ReplaySubmitError>,
) -> bool {
    if !ui.get_recording_replay_available()
        || ui.get_recording_incomplete()
        || ui.get_recording_replay_pending()
    {
        return false;
    }
    let result = worker.borrow_mut().as_mut().map(submit);
    match result {
        Some(Ok(())) => {
            ui.set_recording_replay_pending(true);
            true
        }
        Some(Err(ReplaySubmitError::Busy)) => {
            ui.set_recording_replay_pending(true);
            false
        }
        Some(Err(ReplaySubmitError::Unavailable)) | None => {
            show_replay_unavailable(ui);
            false
        }
    }
}

fn show_replay_unavailable(ui: &PreviewWindow) {
    clear_replay_selection(ui);
    recorded_dtc::clear(ui);
    recorded_readiness::clear(ui);
    recorded_vin::clear(ui);
    monitor::clear(ui);
    ui.set_recording_replay_available(false);
    ui.set_recording_replay_pending(false);
    ui.set_recording_replay_rows(ModelRc::default());
    ui.set_recording_response_index(0);
    ui.set_recording_replay_status_key(UiStatus::RecordingReplayUnavailable);
}

fn verify_dtc_code_selection(ui: &PreviewWindow) -> io::Result<()> {
    let available = ui.get_dtc_read_available();
    ui.set_dtc_read_available(false);
    ui.invoke_select_dtc_code("03".into());
    if ui.get_dtc_selection() != 0 {
        return Err(io::Error::other("Disconnected service selected"));
    }
    ui.set_dtc_read_available(true);
    for (language, error) in [
        (
            UiLanguage::PortuguesePortugal,
            "Introduza 03, 07 ou 0A para selecionar uma categoria. A leitura ainda não começou.",
        ),
        (
            UiLanguage::English,
            "Enter 03, 07 or 0A to select a category. No read has started.",
        ),
    ] {
        apply_ui_language(ui, language).map_err(io::Error::other)?;
        if ui.get_dtc_code_error() != error {
            return Err(io::Error::other("DTC code translation failed"));
        }
        for (code, index) in [("03", 1), ("07", 2), ("04", 0), ("03 04", 0), ("0a", 3)] {
            ui.invoke_select_dtc_code(code.into());
            ui.invoke_select_recorded_dtc_code(code.into());
            if ui.get_dtc_selection() != index
                || ui.get_recorded_dtc_selection() != index
                || ui.get_recording_replay_pending()
                || !ui.get_recording_replay_available()
            {
                return Err(io::Error::other("DTC code selection failed"));
            }
        }
    }
    ui.set_legacy_protocol(true);
    for (language, sequence, missing) in [
        (UiLanguage::English,
         "03 first checks the count with 0101, then reads confirmed codes. No automatic retry.",
         "03 requires a probe reporting support for PID 01."),
        (UiLanguage::PortuguesePortugal,
         "03 consulta primeiro a contagem com 0101 e depois lê os códigos confirmados. Não há nova tentativa automática.",
         "03 requer uma sondagem que confirme o suporte do PID 01."),
    ] {
        apply_ui_language(ui, language).map_err(io::Error::other)?;
        ui.set_dtc_confirmed_available(true);
        ui.invoke_select_dtc_code("03".into());
        if !ui.get_selected_dtc_available() || ui.get_legacy_dtc_guidance() != sequence {
            return Err(io::Error::other("Missing legacy 03 sequence"));
        }
        ui.set_dtc_confirmed_available(false);
        if ui.get_selected_dtc_available() || ui.get_legacy_dtc_guidance() != missing {
            return Err(io::Error::other("Legacy 03 requires PID 01"));
        }
        for (code, allowed) in [("07", true), ("0A", false), ("04", false)] {
            ui.invoke_select_dtc_code(code.into());
            if ui.get_selected_dtc_available() != allowed {
                return Err(io::Error::other("Invalid legacy DTC service selection"));
            }
        }
    }
    ui.set_legacy_protocol(false);
    apply_ui_language(ui, UiLanguage::English).map_err(io::Error::other)?;
    ui.invoke_select_dtc_code("03".into());
    ui.set_recording_replay_pending(true);
    ui.invoke_select_recorded_dtc_code("07".into());
    if ui.get_dtc_selection() != 1 || ui.get_recorded_dtc_selection() != 3 {
        return Err(io::Error::other(
            "DTC selectors shared state or accepted a busy read",
        ));
    }
    ui.set_recording_replay_pending(false);
    ui.invoke_select_dtc_code("".into());
    ui.set_dtc_read_available(available);
    Ok(())
}

fn verify_recorded_scale_warning(ui: &PreviewWindow, language: UiLanguage) -> io::Result<()> {
    let (map, maf, expected) = match language {
        UiLanguage::PortuguesePortugal => (
            "Pressão absoluta do coletor de admissão · 010B · Só bytes originais",
            "Caudal mássico de ar · 0110 · Só bytes originais",
            "Registo 2 · CAN 7E8 · Escala da ECU por confirmar · Bytes originais 41 10 00 64",
        ),
        UiLanguage::English => (
            "Intake manifold absolute pressure · 010B · Raw bytes only",
            "Mass air flow · 0110 · Raw bytes only",
            "Entry 2 · CAN 7E8 · Unverified ECU scale · Raw bytes 41 10 00 64",
        ),
    };
    let names = ui.get_recording_replay_names();
    let row = ReplayRow {
        kind: ReplayKind::ScaleRequired,
        sample: RecordedFrame {
            entry: "2".into(),
            source: "CAN 7E8".into(),
            ..Default::default()
        },
        payload: "41 10 00 64".into(),
        ..Default::default()
    };
    if model_string_at(&names, 7).as_deref() != Some(map)
        || model_string_at(&names, 8).as_deref() != Some(maf)
        || ui.invoke_replay_row_text(row) != expected
    {
        return Err(io::Error::other(
            "Recorded sensor scale warning or raw bytes mismatch",
        ));
    }
    Ok(())
}

fn verify_recording_code_selection(ui: &PreviewWindow) -> io::Result<()> {
    let response = ui.get_recording_replay_response_pid();
    let live = ui.get_live_index();
    for (language, message) in [
        (
            UiLanguage::PortuguesePortugal,
            "Introduza um código suportado de quatro carateres. A posição na gravação não mudou.",
        ),
        (
            UiLanguage::English,
            "Enter a supported four-character code. The recording position has not changed.",
        ),
    ] {
        apply_ui_language(ui, language).map_err(io::Error::other)?;
        for (code, index) in [
            ("010c", 3),
            ("010C 04", 0),
            ("010b", 7),
            ("0110", 8),
            ("04", 0),
            ("ATI", 0),
            ("0101", 0),
            ("", 0),
            ("010D", 4),
        ] {
            ui.invoke_select_recording_code(code.into());
            let expected = if index == 0 && !code.is_empty() {
                message
            } else {
                ""
            };
            if ui.get_recording_replay_index() != index
                || ui.get_recording_code_error() != expected
                || ui.get_recording_replay_pending()
                || ui.get_live_index() != live
                || ui.get_recording_replay_response_pid() != response
                || !ui.get_recording_replay_available()
            {
                return Err(io::Error::other(
                    "Recorded PID selection changed the read state or the displayed response",
                ));
            }
        }
    }
    ui.set_recording_replay_pending(true);
    ui.invoke_select_recording_code("010C".into());
    if ui.get_recording_replay_index() != 4 || ui.get_recording_code() != "010D" {
        return Err(io::Error::other("Pending replay accepted a different PID"));
    }
    ui.set_recording_replay_pending(false);
    Ok(())
}

fn verify_recorded_frame_responses(ui: &PreviewWindow, language: UiLanguage) -> io::Result<()> {
    let entries: Vec<recording::RecordingEntry> = serde_json::from_str(r#"[
        {"request":"020c0a","request_type":"Arbitrary","response":"7E8 05 42 0C 0A 00 00\r7E9 03 7F 02 78"},
        {"request":"02020B","request_type":"Arbitrary","response":"18DAF110 03 7F 02 22\r18DAF111 05 42 02 0B 03 00"}
    ]"#).map_err(io::Error::other)?;
    let (frames, limited) = recording::recorded_frames(&entries);
    let expected = match language {
        UiLanguage::PortuguesePortugal => [
            "Registo 1 · Quadro 0x0A · CAN 7E8 · Bytes originais 42 0C 0A 00 00 · Rotação do motor: 0 RPM",
            "Registo 1 · Pedido do PID 0x0C, quadro 0x0A · CAN 7E9 · Bytes originais 7F 02 78 · Resposta pendente (NRC 0x78)",
            "Registo 2 · Pedido do PID 0x02, quadro 0x0B · CAN 18DAF110 · Bytes originais 7F 02 22 · Resposta negativa NRC 0x22",
            "Registo 2 · Quadro 0x0B · CAN 18DAF111 · Bytes originais 42 02 0B 03 00 · P0300",
        ],
        UiLanguage::English => [
            "Entry 1 · Frame 0x0A · CAN 7E8 · Raw bytes 42 0C 0A 00 00 · Engine speed: 0 RPM",
            "Entry 1 · Requested PID 0x0C, frame 0x0A · CAN 7E9 · Raw bytes 7F 02 78 · Response pending (NRC 0x78)",
            "Entry 2 · Requested PID 0x02, frame 0x0B · CAN 18DAF110 · Raw bytes 7F 02 22 · Negative response NRC 0x22",
            "Entry 2 · Frame 0x0B · CAN 18DAF111 · Raw bytes 42 02 0B 03 00 · P0300",
        ],
    };
    if limited || frames.len() != expected.len() {
        return Err(io::Error::other("Incomplete recorded frame response set"));
    }
    for (row, label) in frames.into_iter().zip(expected) {
        if ui.invoke_recorded_frame_text(row) != label {
            return Err(io::Error::other(
                "Recorded frame response or request context changed",
            ));
        }
    }
    Ok(())
}

fn verify_recorded_fault_translations(ui: &PreviewWindow) -> io::Result<()> {
    let entries: Vec<recording::RecordingEntry> = serde_json::from_str(
        r#"[
        {"request":"02020A","request_type":"Arbitrary","response":"02020A\r7E8 05 42 02 0A 03 00\rBUFFER FULL>"},
        {"request":"020C01","request_type":"Arbitrary","response":"UNABLE TO CONNECT\r>"},
        {"request":"020200","request_type":"Arbitrary","response":"LV RESET\r>"}
    ]"#,
    ).map_err(io::Error::other)?;
    let (frames, limited) = recording::recorded_frames(&entries);
    if limited || frames.len() != 3 {
        return Err(io::Error::other("Recorded fault rows missing"));
    }
    let cases = [
        (ReplayError::AdapterFailure(AdapterFailureKind::BusBusy), "BUS BUSY", "A gravação indica que o barramento do veículo estava ocupado (BUS BUSY)."),
        (ReplayError::AdapterFailure(AdapterFailureKind::BusError), "BUS ERROR", "A gravação indica uma falha no barramento do veículo (BUS ERROR)."),
        (ReplayError::AdapterFailure(AdapterFailureKind::CanError), "CAN ERROR", "A gravação indica uma falha de comunicação CAN (CAN ERROR)."),
        (ReplayError::AdapterFailure(AdapterFailureKind::DataError), "DATA ERROR", "A gravação contém dados inválidos (DATA ERROR)."),
        (ReplayError::AdapterFailure(AdapterFailureKind::RxError), "RX ERROR", "A gravação indica uma falha de receção CAN (RX ERROR)."),
        (ReplayError::AdapterFailure(AdapterFailureKind::FeedbackError), "FB ERROR", "A gravação indica uma falha no sinal de retorno elétrico (FB ERROR)."),
        (ReplayError::AdapterFailure(AdapterFailureKind::Stopped), "STOPPED", "A operação gravada foi interrompida (STOPPED)."),
        (ReplayError::ProtocolUnavailable, "UNABLE TO CONNECT", "O adaptador não conseguiu estabelecer um protocolo nesta gravação (UNABLE TO CONNECT)."),
    ];
    for language in [UiLanguage::PortuguesePortugal, UiLanguage::English] {
        apply_ui_language(ui, language).map_err(io::Error::other)?;
        let labels = match language {
            UiLanguage::PortuguesePortugal => [
                "Registo 1 · Quadro 0x0A · ",
                "Registo 2 · Quadro 0x01 · ",
                "Registo 3 · Quadro 0x00 · ",
            ],
            UiLanguage::English => [
                "Entry 1 · Frame 0x0A · ",
                "Entry 2 · Frame 0x01 · ",
                "Entry 3 · Frame 0x00 · ",
            ],
        };
        let faults = [
            UiStatus::RecordingReplayBufferFull,
            UiStatus::RecordingReplayProtocolUnavailable,
            UiStatus::RecordingReplayAdapterReset,
        ];
        for ((frame, label), fault) in frames.iter().zip(labels).zip(faults) {
            ui.set_recording_replay_status_key(fault);
            let expected = format!("{label}{}", ui.get_recording_replay_status());
            if ui.invoke_recorded_frame_text(frame.clone()) != expected.as_str() {
                return Err(io::Error::other(
                    "Recorded frame lost its adapter status or frame index",
                ));
            }
        }
        for (error, code, translated) in cases {
            ui.set_recording_replay_status_key(replay_error_status(error));
            let message = ui.get_recording_replay_status();
            if !message.contains(code)
                || (language == UiLanguage::PortuguesePortugal && message != translated)
                || (language == UiLanguage::English && message == translated)
            {
                return Err(io::Error::other(
                    "Recorded fault translation or code mismatch",
                ));
            }
        }
    }
    Ok(())
}

fn render_replay_event(
    ui: &PreviewWindow,
    event: ReplayEvent,
    imported_entries: &RefCell<Option<recording::Entries>>,
    history: &mut recorded_trends::History,
    preferences: UnitPreferences,
) {
    match event {
        ReplayEvent::Ready(Ok(replay_worker::LoadedReplay {
            summary,
            entries,
            monitors,
        })) => {
            render_recording_summary(ui, Some(summary), UiStatus::RecordingImported);
            ui.set_monitor_index_text(monitors.text.into());
            ui.set_monitor_index_limited(monitors.limited);
            if let Some(data) = entries.as_deref() {
                let (rows, limited) = recording::recorded_frames(data);
                ui.set_recorded_frames(ModelRc::new(VecModel::from(rows)));
                ui.set_recorded_frames_limited(limited);
            }
            *imported_entries.borrow_mut() = entries;
            ui.set_recording_replay_available(true);
            ui.set_recording_replay_pending(false);
            ui.set_recording_replay_status_key(UiStatus::RecordingReplayReady);
        }
        ReplayEvent::Ready(Err(error)) => {
            render_recording_summary(ui, None, recording_error_status(error));
            ui.set_recording_replay_available(false);
            ui.set_recording_replay_pending(false);
            ui.set_recording_replay_rows(ModelRc::default());
            ui.set_recording_response_index(0);
            ui.set_recording_replay_status_key(UiStatus::None);
        }
        ReplayEvent::Response { pid, result } => {
            ui.set_recording_replay_pending(false);
            ui.set_recording_response_index(replay_response_index(pid));
            let response = history.receive(pid, result);
            ui.set_recorded_history(history.display(pid, preferences));
            match response {
                Ok(rows) => {
                    ui.set_recording_replay_rows(ModelRc::new(VecModel::from(rows)));
                    ui.set_recording_replay_status_key(UiStatus::RecordingReplayResponse);
                }
                Err(error) => {
                    ui.set_recording_replay_rows(ModelRc::default());
                    ui.set_recording_replay_status_key(replay_error_status(error));
                }
            }
        }
        ReplayEvent::Vin(result) => {
            ui.set_recording_replay_pending(false);
            recorded_vin::render(ui, result);
        }
        ReplayEvent::Readiness(result) => {
            ui.set_recording_replay_pending(false);
            recorded_readiness::render(ui, result);
        }
        ReplayEvent::Dtcs(service, result) => {
            ui.set_recording_replay_pending(false);
            recorded_dtc::render(ui, service, result);
        }
        ReplayEvent::Monitor(query, result) => {
            ui.set_recording_replay_pending(false);
            monitor::render(ui, query, result);
        }
        ReplayEvent::Unavailable => {
            show_replay_unavailable(ui);
        }
    }
}

#[derive(Clone, Copy)]
struct NativeViewOptions {
    ports_available: bool,
    scan_pending: bool,
    scanning_enabled: bool,
}

fn bind_diagnostic_reads(
    ui: &PreviewWindow,
    session: Rc<RefCell<DiagnosticSession>>,
    render: impl Fn(&PreviewWindow, &DiagnosticSession) + 'static,
) {
    type Read = fn(&PreviewWindow, &mut DiagnosticSession) -> Result<(), UiStatus>;
    let weak = ui.as_weak();
    let dispatch = Rc::new(move |read: Read| {
        let Some(ui) = weak.upgrade() else { return };
        let mut session = session.borrow_mut();
        let result = read(&ui, &mut session);
        render(&ui, &session);
        if let Err(error) = result {
            show_native_notice(&ui, error);
        }
    });
    let readiness = Rc::clone(&dispatch);
    ui.on_read_readiness(move || {
        readiness(|_, session| session.read_readiness().map_err(session_error_status));
    });
    ui.on_read_frame(move || dispatch(vehicle_frame::request));
}

fn render_native_session(
    ui: &PreviewWindow,
    session: &DiagnosticSession,
    has_target: bool,
    demo_active: bool,
    options: NativeViewOptions,
    unit_preferences: UnitPreferences,
) {
    render_native_session_at(
        ui,
        session,
        has_target,
        demo_active,
        options,
        unit_preferences,
        Instant::now(),
    );
}

fn render_native_session_at(
    ui: &PreviewWindow,
    session: &DiagnosticSession,
    has_target: bool,
    demo_active: bool,
    options: NativeViewOptions,
    unit_preferences: UnitPreferences,
    now: Instant,
) {
    let NativeViewOptions {
        ports_available,
        scan_pending,
        scanning_enabled,
    } = options;
    let phase = session.phase();
    let active = phase != DiagnosticSessionPhase::Disconnected || session.is_closing();
    let supported = session
        .capabilities()
        .map(diagnostic_view::supported_live_pids)
        .unwrap_or_default();
    refresh_live_pid_names(ui, &supported);
    let selected_index = usize::try_from(ui.get_live_index()).ok();
    if session.capabilities().is_none()
        || selected_index.is_none_or(|index| index > supported.len())
    {
        ui.set_live_index(0);
        ui.set_live_code(Default::default());
    }
    ui.set_native_active(active);
    native_presentation(session).apply(ui);
    report_export::update(ui, session);
    session_recording::update(ui, session);
    let capability_rows = session
        .capabilities()
        .map(diagnostic_view::observed_capability_rows)
        .unwrap_or_default();
    ui.set_native_capability_rows(ModelRc::new(VecModel::from(slint_capability_detail_rows(
        capability_rows,
    ))));
    pid_inventory::render(ui, session);
    native_ages::refresh(ui, session, now);
    console::refresh(ui, session, now);
    let live_read = session.live_read();
    ui.set_live_result_present(live_read.is_some());
    if let Some(read) = live_read {
        ui.set_live_result_pid_index(diagnostic_view::live_pid_index(read.pid));
        ui.set_live_result_rows(ModelRc::new(VecModel::from(slint_live_rows(
            read,
            unit_preferences,
        ))));
    } else {
        ui.set_live_result_pid_index(-1);
        ui.set_live_result_rows(ModelRc::new(VecModel::from(Vec::new())));
    }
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
    ui.set_live_chart_instruction_key(match chart.instruction {
        diagnostic_view::LiveChartInstruction::SelectMeasurement => {
            LiveChartInstructionKind::SelectMeasurement
        }
        diagnostic_view::LiveChartInstruction::NoSuccessfulReads => {
            LiveChartInstructionKind::NoSuccessfulReads
        }
        diagnostic_view::LiveChartInstruction::TrendAvailable => {
            LiveChartInstructionKind::TrendAvailable
        }
    });
    ui.set_live_chart_capacity_reached(chart.capacity_reached);
    ui.set_live_chart_conversion_failed(chart.conversion_failed);
    ui.set_live_trends(native_ages::trends(chart.series));
    if let Some(read) = session.dtc_read() {
        ui.set_native_dtc_result_present(true);
        ui.set_native_dtc_service_index(diagnostic_view::dtc_service_index(read.service));
        ui.set_native_dtc_rows(ModelRc::new(VecModel::from(slint_dtc_rows(read))));
    } else {
        ui.set_native_dtc_result_present(false);
        ui.set_native_dtc_service_index(-1);
        ui.set_native_dtc_rows(ModelRc::new(VecModel::from(Vec::new())));
    }
    set_native_readiness_read(
        ui,
        session.readiness_read(),
        session.readiness_observed_at(),
        now,
    );
    vehicle_frame::show(ui, session.frame_read().map(|(frame, _)| frame));
    if !active {
        ui.set_native_frame_index(0);
    }
    let custom_pid_read = session.custom_pid_read();
    ui.set_custom_pid_result_present(custom_pid_read.is_some());
    if let Some(read) = custom_pid_read {
        ui.set_custom_pid_result_name(read.definition.name().into());
        ui.set_custom_pid_result_mode(match read.definition.mode() {
            CustomPidMode::Mode01 => 1,
            CustomPidMode::Mode22 => 22,
        });
        ui.set_custom_pid_result_identifier(
            match read.definition.mode() {
                CustomPidMode::Mode01 => format!("{:02X}", read.definition.identifier()),
                CustomPidMode::Mode22 => format!("0x{:04X}", read.definition.identifier()),
            }
            .into(),
        );
        ui.set_custom_pid_result_source(read.definition.source().into());
        ui.set_custom_pid_result_formula(read.definition.equation().into());
        ui.set_custom_pid_result_data_length(read.definition.data_length().to_string().into());
        ui.set_custom_pid_display_status_key(match read.status {
            obdium::custom_pid::CustomPidReadStatus::Observed => CustomPidDisplayStatus::Observed,
            obdium::custom_pid::CustomPidReadStatus::AdapterNoData => {
                CustomPidDisplayStatus::AdapterNoData
            }
            obdium::custom_pid::CustomPidReadStatus::NoEcuReply => {
                CustomPidDisplayStatus::NoEcuReply
            }
        });
        ui.set_custom_pid_result_rows(ModelRc::new(VecModel::from(
            diagnostic_view::custom_pid_display_rows(read, unit_preferences)
                .into_iter()
                .map(|row| slint_custom_pid_result_row(&row))
                .collect::<Vec<_>>(),
        )));
    } else {
        ui.set_custom_pid_display_status_key(CustomPidDisplayStatus::None);
        ui.set_custom_pid_result_mode(22);
        ui.set_custom_pid_result_name("".into());
        ui.set_custom_pid_result_identifier("".into());
        ui.set_custom_pid_result_source("".into());
        ui.set_custom_pid_result_formula("".into());
        ui.set_custom_pid_result_data_length("".into());
        ui.set_custom_pid_result_rows(ModelRc::new(VecModel::from(Vec::new())));
    }
    let vin_read = session.vin_read();
    ui.set_vin_result_present(vin_read.is_some());
    ui.set_vin_no_data(vin_read.is_some_and(|read| read.status() == VinReadStatus::NoData));
    ui.set_vin_incomplete(vin_read.is_some_and(|read| read.status() == VinReadStatus::Incomplete));
    ui.set_vin_unsupported(
        vin_read.is_some_and(|read| read.status() == VinReadStatus::Unsupported),
    );
    ui.set_vin_last_command(
        vin_read
            .map(|read| console::vin_code(read.last_request()))
            .unwrap_or_default()
            .into(),
    );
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
    let vin_sources = |sources: &[obdium::pid_support::EcuSource]| {
        ModelRc::new(VecModel::from(
            sources
                .iter()
                .copied()
                .map(|source| SharedString::from(diagnostic_view::source_text(source)))
                .collect::<Vec<_>>(),
        ))
    };
    ui.set_vin_missing_sources(vin_sources(
        vin_read.map_or(&[], |read| read.missing_sources()),
    ));
    ui.set_vin_unsupported_sources(vin_sources(
        vin_read.map_or(&[], |read| read.unsupported_sources()),
    ));
    ui.set_connection_ready(has_target && session.can_connect() && !demo_active);
    ui.set_probe_available(session.can_probe());
    ui.set_live_selection_available(
        supported
            .first()
            .is_some_and(|pid| session.can_read_live(*pid)),
    );
    ui.set_live_read_available(selected_pid.is_some_and(|pid| session.can_read_live(pid)));
    if session.capabilities().is_none() {
        ui.set_dtc_code(Default::default());
        ui.set_dtc_selection(0);
    }
    ui.set_dtc_read_available(session.can_read_dtc_service(DtcService::Pending));
    ui.set_dtc_confirmed_available(session.can_read_dtc_service(DtcService::Confirmed));
    ui.set_dtc_permanent_available(session.can_read_dtc_service(DtcService::Permanent));
    ui.set_legacy_protocol(
        session
            .capabilities()
            .is_some_and(|snapshot| snapshot.protocol.can_parameters().is_none()),
    );
    ui.set_readiness_read_available(session.can_read_readiness());
    ui.set_frame_read_available(!demo_active && session.can_read_frame(None));
    let custom_pid_mode = if ui.get_custom_pid_mode_index() == 1 {
        CustomPidMode::Mode01
    } else {
        CustomPidMode::Mode22
    };
    ui.set_custom_pid_read_available(session.can_read_custom_pid_mode(custom_pid_mode));
    ui.set_vin_read_available(session.can_read_vin());
    ui.set_disconnect_available(session.can_disconnect());
    ui.set_cancel_available(session.can_cancel());
    ui.set_selection_available(ports_available && session.can_connect());
    ui.set_port_scan_available(scanning_enabled && !scan_pending && session.can_connect());
}

fn slint_custom_pid_monitor_status(
    status: custom_pid_monitor::EntryStatus,
) -> CustomPidMonitorStatus {
    match status {
        custom_pid_monitor::EntryStatus::Waiting => CustomPidMonitorStatus::Waiting,
        custom_pid_monitor::EntryStatus::Reading => CustomPidMonitorStatus::Reading,
        custom_pid_monitor::EntryStatus::Observed => CustomPidMonitorStatus::Observed,
        custom_pid_monitor::EntryStatus::AdapterNoData => CustomPidMonitorStatus::AdapterNoData,
        custom_pid_monitor::EntryStatus::NoEcuReply => CustomPidMonitorStatus::NoEcuReply,
        custom_pid_monitor::EntryStatus::Failed => CustomPidMonitorStatus::Failed,
        custom_pid_monitor::EntryStatus::Disconnected => CustomPidMonitorStatus::Disconnected,
    }
}

fn render_custom_pid_monitor(
    ui: &PreviewWindow,
    monitor: &custom_pid_monitor::CustomPidMonitor,
    session_ready: bool,
    now: Instant,
) {
    ui.set_custom_pid_monitor_running(monitor.is_running());
    ui.set_custom_pid_monitor_pending(monitor.pending_id().is_some());
    ui.set_custom_pid_monitor_add_available(!monitor.is_full());
    ui.set_custom_pid_monitor_start_available(session_ready && !monitor.is_empty());
    let rows = monitor
        .entries()
        .iter()
        .map(|entry| {
            let age_seconds = entry
                .observed_at
                .map(|at| now.saturating_duration_since(at).as_secs());
            CustomPidMonitorEntry {
                name: entry.definition.name().into(),
                mode: match entry.definition.mode() {
                    CustomPidMode::Mode01 => 1,
                    CustomPidMode::Mode22 => 22,
                },
                identifier: match entry.definition.mode() {
                    CustomPidMode::Mode01 => format!("{:02X}", entry.definition.identifier()),
                    CustomPidMode::Mode22 => {
                        format!("0x{:04X}", entry.definition.identifier())
                    }
                }
                .into(),
                status: slint_custom_pid_monitor_status(entry.status),
                age_present: age_seconds.is_some(),
                age_value: age_seconds.unwrap_or_default().to_string().into(),
                age_singular: age_seconds == Some(1),
                can_remove: monitor.pending_id() != Some(entry.id),
                result_rows: ModelRc::new(VecModel::from(
                    entry
                        .rows
                        .iter()
                        .map(slint_custom_pid_result_row)
                        .collect::<Vec<_>>(),
                )),
            }
        })
        .collect::<Vec<_>>();
    ui.set_custom_pid_monitor_entries(ModelRc::new(VecModel::from(rows)));
}

fn custom_pid_monitor_ready(
    monitor: &custom_pid_monitor::CustomPidMonitor,
    session: &DiagnosticSession,
    export_busy: bool,
) -> bool {
    !export_busy
        && !monitor.is_empty()
        && monitor
            .entries()
            .iter()
            .all(|entry| session.can_read_custom_pid_definition(&entry.definition))
}

fn observe_custom_pid_monitor(
    monitor: &mut custom_pid_monitor::CustomPidMonitor,
    session: &DiagnosticSession,
    unit_preferences: UnitPreferences,
    now: Instant,
) -> bool {
    let Some(id) = monitor.pending_id() else {
        if session.phase() == DiagnosticSessionPhase::Disconnected
            && (monitor.is_running()
                || monitor.entries().iter().any(|entry| {
                    (entry.status != custom_pid_monitor::EntryStatus::Disconnected
                        && entry.status != custom_pid_monitor::EntryStatus::Waiting)
                        || entry.observed_at.is_some()
                        || !entry.rows.is_empty()
                }))
        {
            monitor.disconnect();
            return true;
        }
        return false;
    };

    match (session.phase(), session.notice()) {
        (DiagnosticSessionPhase::Connected, DiagnosticSessionNotice::ReadComplete) => {
            let Some(read) = session.custom_pid_read() else {
                return monitor.fail(id);
            };
            let definition_matches = monitor
                .entries()
                .iter()
                .find(|entry| entry.id == id)
                .is_some_and(|entry| entry.definition == read.definition);
            if !definition_matches {
                return monitor.fail(id);
            }
            let status = match read.status {
                CustomPidReadStatus::Observed => custom_pid_monitor::EntryStatus::Observed,
                CustomPidReadStatus::AdapterNoData => {
                    custom_pid_monitor::EntryStatus::AdapterNoData
                }
                CustomPidReadStatus::NoEcuReply => custom_pid_monitor::EntryStatus::NoEcuReply,
            };
            let rows = diagnostic_view::custom_pid_display_rows(read, unit_preferences);
            monitor.complete(
                id,
                status,
                rows,
                session.custom_pid_observed_at().unwrap_or(now),
            )
        }
        (DiagnosticSessionPhase::Connected, DiagnosticSessionNotice::OperationFailed) => {
            monitor.fail(id)
        }
        (DiagnosticSessionPhase::Disconnecting | DiagnosticSessionPhase::Stopping, _) => {
            monitor.fail(id)
        }
        (DiagnosticSessionPhase::Disconnected, _) => {
            monitor.disconnect();
            true
        }
        _ => false,
    }
}

// Refresh even if a rejected reply changed the visible request state.
fn accept_completion(state: &mut PreviewSession, reply: Completion, now: Instant) -> bool {
    let previous = state.sample_display();
    let expired = state.expire(now);
    let accepted = state.complete(reply.ticket, reply.sample, now);
    expired || accepted || state.sample_display() != previous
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

fn dispatch_feedback(dispatch: &Dispatch) -> Option<UiStatus> {
    match dispatch {
        Dispatch::Submitted => Some(UiStatus::DemoSampleRequested),
        Dispatch::NotReady => None,
        Dispatch::Busy => Some(UiStatus::DemoWorkerBusy),
        Dispatch::Disconnected => Some(UiStatus::DemoWorkerUnavailable),
        Dispatch::RequestFailed => Some(UiStatus::DemoSampleFailed),
    }
}

fn stopped_demo_feedback(worker_available: bool) -> UiStatus {
    if worker_available {
        UiStatus::DemoStopped
    } else {
        UiStatus::DemoWorkerUnavailable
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
        ui.set_demo_status_key(UiStatus::DemoWorkerUnavailable);
        return;
    };
    let dispatch = dispatch_sample(state, Instant::now(), |permit| worker.submit(permit));
    if dispatch == Dispatch::Disconnected {
        worker_slot.take();
        ui.set_demo_available(false);
    }
    if let Some(feedback) = dispatch_feedback(&dispatch) {
        ui.set_demo_status_key(feedback);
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
        && ui.get_demo_live_rows().row_count() == 0
        && !ui.get_frame_read_available()
        && ui.get_native_frame_rows().row_count() == 0
        && model_string_at(&ui.get_live_names(), 0).as_deref()
            == Some("Select a reported-supported measurement")
        && ui.get_sensor_index() == -1
        && ui.get_sensor_detail_heading().is_empty()
        && ui.get_sensor_support_row_count() == 0
        && ui.get_demo_capability_row_count() == 0
        && ui.get_dtc_service_index() == -1
        && ui.get_dtc_row_count() == 0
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
        && ui.get_demo_live_rows().row_data(0).is_some_and(|row| {
            ui.invoke_live_result_row_text(row).as_str() == "CAN 7E8: 0 km/h — raw: 41 0D 00"
        })
        && ui.get_demo_capability_row_count() == 20
        && ui.get_demo_capability_row_zero().as_str()
            == "SYNTHETIC — recorded PID 00 capabilities; example only"
        && ui.get_demo_capability_row_two().as_str() == "CAN 7E8: Readiness PID 01 — unsupported"
        && ui.get_demo_capability_row_five().as_str() == "CAN 7E8: Engine speed — supported"
        && ui.get_demo_capability_row_fourteen().as_str() == "CAN 7E9: Engine speed — unsupported"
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
        && ui.get_sensor_detail_heading().as_str() == "SYNTHETIC recorded Engine speed support"
        && ui.get_sensor_support_row_count() == 2
        && ui.get_sensor_support_row_zero().as_str() == "CAN 7E8: supported"
        && ui.get_sensor_support_row_one().as_str() == "CAN 7E9: unsupported";
    ui.invoke_inspect_sensor(-1);
    let invalid_sensor_clears = ui.get_sensor_index() == -1
        && ui.get_sensor_detail_heading().is_empty()
        && ui.get_sensor_support_row_count() == 0;
    ui.invoke_inspect_sensor(1);
    let speed_ok = ui.get_sensor_index() == 1
        && ui.get_sensor_detail_heading().as_str() == "SYNTHETIC recorded Vehicle speed support"
        && ui.get_sensor_support_row_count() == 2
        && ui.get_sensor_support_row_zero().as_str() == "CAN 7E8: supported"
        && ui.get_sensor_support_row_one().as_str() == "CAN 7E9: supported";

    ui.invoke_inspect_dtc(0);
    let confirmed_ok = ui.get_dtc_heading().as_str() == "Confirmed DTCs — observed responses"
        && ui.get_dtc_row_count() == 2
        && ui.get_dtc_row_zero().as_str() == "CAN 7E8: P143C"
        && ui.get_dtc_row_one().as_str() == "CAN 7E9: no reply";
    ui.invoke_inspect_dtc(1);
    let pending_ok = ui.get_dtc_heading().as_str() == "Pending DTCs — observed responses"
        && ui.get_dtc_row_count() == 2
        && ui.get_dtc_row_zero().as_str() == "CAN 7E8: Zero codes reported"
        && ui.get_dtc_row_one().as_str() == "CAN 7E9: P143C";
    ui.invoke_inspect_dtc(-1);
    let invalid_dtc_clears = ui.get_dtc_service_index() == -1
        && ui.get_dtc_row_count() == 0
        && ui.get_dtc_row_zero().is_empty();
    ui.invoke_inspect_dtc(2);
    let permanent_ok = ui.get_dtc_heading().as_str() == "Permanent DTCs — observed responses"
        && ui.get_dtc_row_count() == 2
        && ui.get_dtc_row_zero().as_str() == "CAN 7E9: Zero codes reported"
        && ui.get_dtc_row_one().as_str() == "CAN 7E8: no reply";

    let valid = rpm_ok
        && invalid_sensor_clears
        && speed_ok
        && confirmed_ok
        && pending_ok
        && invalid_dtc_clears
        && permanent_ok;
    if !valid {
        eprintln!(
            "Capability/DTC smoke flags: rpm={rpm_ok}, clear={invalid_sensor_clears}, speed={speed_ok}, confirmed={confirmed_ok}, pending={pending_ok}, invalid_dtc={invalid_dtc_clears}, permanent={permanent_ok}; selection={}, heading={:?}, support_rows={}, first={:?}, second={:?}",
            ui.get_sensor_index(),
            ui.get_sensor_detail_heading().as_str(),
            ui.get_sensor_support_row_count(),
            ui.get_sensor_support_row_zero().as_str(),
            ui.get_sensor_support_row_one().as_str(),
        );
    }
    valid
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
                if ui.get_sensor_detail_heading().is_empty()
                    && ui.get_sensor_support_row_count() == 0
                    && ui.get_dtc_service_index() == -1
                    && ui.get_dtc_row_count() == 0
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
    let mut args = std::env::args_os().skip(1);
    let mode = args.next();
    if mode.as_ref().is_some_and(|arg| arg == "--visual-evidence") {
        return visual_evidence::run(args);
    }
    if mode.as_ref().is_some_and(|arg| arg == "--chart-benchmark") {
        if args.next().is_some() {
            return Err(io::Error::other("unexpected chart benchmark argument").into());
        }
        return visual_evidence::benchmark();
    }
    let smoke = mode.is_some_and(|arg| arg == "--smoke-test");
    let verify_upgrade = smoke && args.next().is_some_and(|arg| arg == "--verify-upgrade");
    let runtime_paths = RuntimePaths::for_current_user(resolve_resource_data_dir()?)?;
    if !smoke {
        runtime_paths.ensure_app_data_dir()?;
    }
    let ui = PreviewWindow::new()?;
    imported_connection::configure(&ui);
    ui.on_dtc_code_index(|code| dtc_code_index(&code));
    configure_measurements(&ui);
    let catalogue = vin_view::configure(&ui, (!smoke).then(|| runtime_paths.clone()));
    if verify_upgrade {
        upgrade_profile::verify(&ui, &runtime_paths)
            .map_err(|_| io::Error::other("Synthetic upgrade profile verification failed"))?;
    }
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
                Some(UiStatus::LanguageSavedLocaleUnavailable),
            )
        }
        Err(error) => return Err(Box::new(error)),
    };
    let active_language = Rc::new(Cell::new(active_at_start));
    ui.set_language_status_key(startup_status.unwrap_or(UiStatus::None));
    let unit_preferences = Rc::new(display_preferences::State::default());
    display_preferences::configure(&ui, &preferences_store, &unit_preferences);
    render_preferences(
        &ui,
        preferences_store.as_ref().as_ref(),
        !smoke,
        &unit_preferences,
    );
    let core = OBD::new_with_runtime_paths(runtime_paths.clone());
    ui.set_core_status_key(core_status(&core));
    let dtc_lookup = dtc_lookup::configure(&ui, runtime_paths.clone());
    let state = Rc::new(RefCell::new(PreviewSession::default()));
    let (worker, thread) = DemoWorker::spawn()?;
    // Explicitly close both channels after the event loop, even if the UI
    // retains callback closures until component destruction.
    let worker = Rc::new(RefCell::new(Some(worker)));
    ui.set_demo_available(true);
    let vehicle_scan = Rc::new(RefCell::new(VehicleScan::default()));
    let scan_refresh = Rc::new(native_ages::ScanRefresh::default());
    let native_session = Rc::new(RefCell::new(DiagnosticSession::new_with_runtime_paths(
        runtime_paths.clone(),
    )));
    let custom_pid_monitor = Rc::new(RefCell::new(custom_pid_monitor::CustomPidMonitor::default()));
    render_custom_pid_monitor(
        &ui,
        &custom_pid_monitor.borrow(),
        custom_pid_monitor_ready(
            &custom_pid_monitor.borrow(),
            &native_session.borrow(),
            false,
        ),
        Instant::now(),
    );
    let report_export = report_export::attach(&ui, Rc::clone(&native_session));
    session_recording::attach(&ui, Rc::clone(&native_session), Rc::clone(&report_export));
    let close_export = Rc::clone(&report_export);
    let callback_session = Rc::clone(&native_session);
    let weak = ui.as_weak();
    ui.on_edit_console(move |code| {
        if let Some(ui) = weak.upgrade() {
            console::edit(&ui, &callback_session.borrow(), code);
        }
    });
    let replay_worker = Rc::new(RefCell::new(None::<ReplayWorker>));
    let choices = diagnostic_view::synthetic_sensor_choices();
    refresh_workspace_choices(&ui, &choices, &[]);
    let language_choices = choices.clone();
    let weak = ui.as_weak();
    let callback_active_language = Rc::clone(&active_language);
    let callback_preferences_store = Rc::clone(&preferences_store);
    let callback_session = Rc::clone(&native_session);
    let callback_scan_refresh = Rc::clone(&scan_refresh);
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
                if callback_active_language.replace(language) != language {
                    callback_scan_refresh.invalidate();
                }
                let supported = callback_session
                    .borrow()
                    .capabilities()
                    .map(diagnostic_view::supported_live_pids)
                    .unwrap_or_default();
                refresh_workspace_choices(&ui, &language_choices, &supported);
                let saved = callback_preferences_store
                    .as_ref()
                    .as_ref()
                    .is_some_and(|store| store.save_ui_language(language).is_ok());
                ui.set_language_status_key(if saved {
                    language.selected_status()
                } else {
                    language.temporary_status()
                });
            }
            Err(error) => {
                let active = callback_active_language.get();
                ui.set_language_index(active.index());
                ui.set_language_status_key(active.failed_status());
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
        for language in [UiLanguage::PortuguesePortugal, UiLanguage::English] {
            apply_ui_language(&ui, language).map_err(io::Error::other)?;
            dtc_lookup::verify_window(&ui, language, &dtc_lookup, &runtime_paths)?;
        }
        verify_manual_selection(&ui)?;
        verify_protocol_translations(&ui)?;
        vin_view::verify_window(&ui)?;
        vin_view::catalogue::synthetic::verify_window(&ui)?;
        verify_preference_translations(&ui)?;
        verify_demo_translations(&ui)?;
        verify_offline_coverage(&ui)?;
        verify_scan_coverage(&ui)?;
        verify_partial_scan_translations(&ui)?;
        verify_forget_status_translations(&ui)?;
        verify_no_data_messages(&ui)?;
        verify_bundled_status_translations(&ui)?;

        verify_bundled_dtc_translations(&ui)?;
        verify_bundled_live_translations(&ui)?;
        verify_bundled_readiness_translations(&ui)?;
        verify_bundled_capability_translations(&ui)?;
    }
    let weak = ui.as_weak();
    ui.on_inspect_sensor(move |index| {
        if let Some(ui) = weak.upgrade() {
            let choice = ui
                .get_demo_active()
                .then(|| usize::try_from(index).ok())
                .flatten()
                .and_then(|index| choices.get(index));
            if let Some(choice) = choice {
                ui.set_sensor_index(index);
                ui.set_sensor_pid_name(slint_capability_pid_name(choice.pid));
                ui.set_sensor_support_rows(ModelRc::new(VecModel::from(
                    slint_sensor_support_rows(&choice.support_rows),
                )));
            } else {
                ui.set_sensor_index(-1);
                ui.set_sensor_pid_name(CapabilityPidName::None);
                ui.set_sensor_support_rows(ModelRc::new(VecModel::from(Vec::new())));
            }
        }
    });
    let weak = ui.as_weak();
    ui.on_inspect_dtc(move |index| {
        if let Some(ui) = weak.upgrade() {
            let read = diagnostic_view::synthetic_dtc_read(ui.get_demo_active(), index);
            set_synthetic_dtc_read(&ui, read);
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
            ui.set_preferences_status_key(UiStatus::PreferencesStorageUnavailable);
            ui.set_preference_summary(PreferenceSummary::default());
            return;
        };
        let Some(path) = import_dialog::pick(&ui, ImportPicker::Preferences) else {
            return;
        };
        match store.import_file(&path) {
            Ok(_) => render_preferences(&ui, Some(store), true, &callback_unit_preferences),
            Err(error) => {
                ui.set_preferences_status_key(preferences_error_status(error));
                ui.set_preference_summary(PreferenceSummary::default());
            }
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
            ui.set_preferences_status_key(UiStatus::PreferencesStorageUnavailable);
            ui.set_preference_summary(PreferenceSummary::default());
            return;
        };
        if ui.get_empty_import() == ImportPicker::Preferences {
            ui.set_empty_import(ImportPicker::None);
        }
        match store.restore_backup() {
            Ok(_) => render_preferences(&ui, Some(store), true, &callback_unit_preferences),
            Err(error) => {
                render_preferences(&ui, Some(store), true, &callback_unit_preferences);
                ui.set_preferences_status_key(preferences_error_status(error));
            }
        }
    });

    let recording_entries = Rc::new(RefCell::new(None::<recording::Entries>));
    let clear_entries = Rc::clone(&recording_entries);
    let weak = ui.as_weak();
    let closing_replay = Rc::clone(&replay_worker);
    ui.on_close_recording(move || {
        closing_replay.borrow_mut().take();
        clear_entries.borrow_mut().take();
        if let Some(ui) = weak.upgrade() {
            import_dialog::clear_recording_notice(&ui);
            render_oem_report(&ui, OemStatus::None, None);
            ui.set_recording_replay_available(false);
            ui.set_recording_replay_pending(false);
            clear_replay_selection(&ui);
            ui.set_recording_replay_rows(ModelRc::default());
            ui.set_recording_response_index(0);
            ui.set_recording_replay_status_key(UiStatus::None);
            ui.set_recording_import_available(!smoke);
            render_recording_summary(&ui, None, UiStatus::RecordingNotImported);
        }
    });
    let weak = ui.as_weak();
    let imported_entries = Rc::clone(&recording_entries);
    let callback_replay_worker = Rc::clone(&replay_worker);
    ui.on_import_recording(move || {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        if !ui.get_recording_import_available()
            || callback_replay_worker
                .borrow()
                .as_ref()
                .is_some_and(|worker| !worker.can_replace())
        {
            return;
        }
        let Some(path) = import_dialog::pick(&ui, ImportPicker::Recording) else {
            return;
        };

        if callback_replay_worker
            .borrow()
            .as_ref()
            .is_some_and(|worker| !worker.can_replace())
        {
            return;
        }
        ui.invoke_close_recording();
        let mut replay_slot = callback_replay_worker.borrow_mut();
        ui.set_recording_import_available(false);
        clear_replay_selection(&ui);
        render_recording_summary(&ui, None, UiStatus::RecordingLoading);
        match ReplayWorker::spawn(path) {
            Ok(worker) => *replay_slot = Some(worker),
            Err(_) => {
                render_recording_summary(&ui, None, UiStatus::RecordingReadFailed);
                show_replay_unavailable(&ui);
                ui.set_recording_import_available(true);
            }
        }
    });

    let weak = ui.as_weak();
    let vin_worker = Rc::clone(&replay_worker);
    ui.on_read_recorded_vin(move || {
        let Some(ui) = weak.upgrade() else { return };
        if submit_recorded_read(&ui, &vin_worker, ReplayWorker::submit_vin) {
            recorded_vin::clear(&ui);
            ui.set_recorded_vin_status(UiStatus::RecordingReplayReading);
        }
    });

    let weak = ui.as_weak();
    let readiness_worker = Rc::clone(&replay_worker);
    ui.on_read_recorded_readiness(move || {
        let Some(ui) = weak.upgrade() else { return };
        if submit_recorded_read(&ui, &readiness_worker, ReplayWorker::submit_readiness) {
            recorded_readiness::clear(&ui);
            ui.set_recorded_readiness_status(UiStatus::RecordingReplayReading);
        }
    });

    let weak = ui.as_weak();
    let dtc_worker = Rc::clone(&replay_worker);
    ui.on_read_recorded_dtcs(move |index| {
        let Some(ui) = weak.upgrade() else { return };
        if !ui.get_recording_replay_available()
            || ui.get_recording_incomplete()
            || ui.get_recording_replay_pending()
        {
            return;
        }
        recorded_dtc::clear(&ui);
        let Some(service) = dtc_service_at(index) else {
            return;
        };
        match dtc_worker
            .borrow_mut()
            .as_mut()
            .map(|worker| worker.submit_dtcs(service))
        {
            Some(Ok(())) => {
                ui.set_recording_replay_pending(true);
                ui.set_recorded_dtc_status(UiStatus::RecordingReplayReading);
            }
            Some(Err(ReplaySubmitError::Busy)) => ui.set_recording_replay_pending(true),
            Some(Err(ReplaySubmitError::Unavailable)) | None => show_replay_unavailable(&ui),
        }
    });

    let weak = ui.as_weak();
    let monitor_worker = Rc::clone(&replay_worker);
    ui.on_inspect_monitor(move |entry, mid| {
        let Some(ui) = weak.upgrade() else { return };
        if !ui.get_recording_replay_available()
            || ui.get_recording_incomplete()
            || ui.get_recording_replay_pending()
        {
            return;
        }
        monitor::clear(&ui);
        let Some(query) = monitor::Query::parse(&entry, &mid) else {
            ui.set_monitor_status(MonitorStatus::Input);
            return;
        };
        match monitor_worker
            .borrow_mut()
            .as_mut()
            .map(|worker| worker.submit_monitor(query))
        {
            Some(Ok(())) => {
                ui.set_recording_replay_pending(true);
                ui.set_monitor_status(MonitorStatus::Pending);
            }
            Some(Err(ReplaySubmitError::Busy)) => ui.set_recording_replay_pending(true),
            Some(Err(ReplaySubmitError::Unavailable)) | None => show_replay_unavailable(&ui),
        }
    });

    let weak = ui.as_weak();
    let callback_replay_worker = Rc::clone(&replay_worker);
    ui.on_recording_code_index(|code| diagnostic_view::pid_code_index(&REPLAY_LIVE_PIDS, &code));
    ui.on_read_next_recorded_response(move |index| {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        if !ui.get_recording_replay_available() || ui.get_recording_replay_pending() {
            return;
        }
        let Some(pid) = replay_live_pid(index) else {
            ui.set_recording_replay_index(0);
            return;
        };

        ui.set_recording_replay_pending(true);
        ui.set_recorded_history(RecordedHistory::default());
        ui.set_recording_replay_rows(ModelRc::default());
        ui.set_recording_response_index(replay_response_index(pid));
        ui.set_recording_replay_status_key(UiStatus::RecordingReplayReading);
        let result = callback_replay_worker
            .borrow_mut()
            .as_mut()
            .map(|worker| worker.submit_next(pid));
        match result {
            Some(Ok(())) => {}
            Some(Err(ReplaySubmitError::Busy)) => {
                ui.set_recording_replay_status_key(UiStatus::RecordingReplayReading);
            }
            Some(Err(ReplaySubmitError::Unavailable)) | None => {
                show_replay_unavailable(&ui);
            }
        }
    });

    if smoke {
        verify_restore_confirmation(&ui)?;
        import_dialog::verify_window(&ui)?;
        let entries: Vec<recording::RecordingEntry> = serde_json::from_str(
            r#"[{"request":"020200","request_type":"Arbitrary","response":"7E8 05 42 02 00 03 00\r7E9 03 7F 02 78"},{"request":"0600","request_type":"Arbitrary","response":"NO DATA"}]"#,
        )?;
        let mut history = recorded_trends::History::default();
        let summary = RecordingSummary {
            entry_count: 2,
            non_empty_response_count: 2,
            ..Default::default()
        };
        render_replay_event(
            &ui,
            ReplayEvent::Ready(Ok(replay_worker::LoadedReplay::new(
                summary,
                Some(entries.into()),
            ))),
            &imported_entries,
            &mut history,
            UnitPreferences::default(),
        );
        if !ui.get_recording_replay_available()
            || ui.get_monitor_index_text() != "#2 0600"
            || imported_entries.borrow().is_none()
            || ui
                .get_recorded_frames()
                .row_data(0)
                .is_none_or(|row| row.code != "P0300")
            || ui.get_recorded_frames().row_count() != 2
            || ui.get_recorded_frames().row_data(1).is_none_or(|row| {
                row.entry != "1"
                    || row.source != "CAN 7E9"
                    || row.response != FrameResponse::Pending
                    || row.payload != "7F 02 78"
                    || !row.code.is_empty()
                    || !row.value.is_empty()
            })
        {
            return Err(io::Error::other("Replay and historical evidence diverged").into());
        }
        ui.set_oem_status_key(OemStatus::Evaluated);
        verify_recorded_fault_translations(&ui)?;
        monitor::verify_window(&ui)?;
        recorded_dtc::verify_window(&ui)?;
        report_export::verify_window(&ui, &native_session.borrow())?;
        recorded_readiness::verify_window(&ui)?;
        recorded_vin::verify_window(&ui)?;
        verify_recorded_pending(&ui)?;
        recorded_nrc::verify_window(&ui)?;
        ui.set_recording_replay_rows(ModelRc::new(VecModel::from(
            recording::replay_rows(LivePid::EngineSpeed, &smoke_replay_read())
                .map_err(io::Error::other)?,
        )));
        ui.set_recording_replay_pending(true);
        render_replay_event(
            &ui,
            ReplayEvent::Response {
                pid: LivePid::EngineSpeed,
                result: Err(ReplayError::AdapterFailure(AdapterFailureKind::BufferFull)),
            },
            &imported_entries,
            &mut history,
            UnitPreferences::default(),
        );
        for (language, message) in [
            (
                UiLanguage::PortuguesePortugal,
                "A gravação indica BUFFER FULL. A resposta incompleta foi descartada.",
            ),
            (
                UiLanguage::English,
                "The recording reports BUFFER FULL. The incomplete response was discarded.",
            ),
        ] {
            apply_ui_language(&ui, language).map_err(io::Error::other)?;
            if ui.get_recording_replay_pending()
                || !ui.get_recording_replay_available()
                || ui.get_recording_replay_rows().row_count() != 0
                || ui.get_recording_replay_status() != message
                || ui.get_recorded_frames().row_count() != 2
            {
                return Err(io::Error::other(
                    "Recorded overflow retained data or lost its warning",
                )
                .into());
            }
        }
        render_replay_event(
            &ui,
            ReplayEvent::Response {
                pid: LivePid::EngineSpeed,
                result: Ok(smoke_replay_read()),
            },
            &imported_entries,
            &mut history,
            UnitPreferences::default(),
        );
        recorded_trends::verify_window(&ui)?;
        verify_dtc_code_selection(&ui)?;
        verify_recording_code_selection(&ui)?;
        ui.set_recording_replay_pending(true);
        render_replay_event(
            &ui,
            ReplayEvent::Unavailable,
            &imported_entries,
            &mut history,
            UnitPreferences::default(),
        );
        if ui.get_recorded_dtc_selection() != 0
            || !ui.get_recorded_dtc_code().is_empty()
            || ui.get_recording_replay_index() != 0
            || !ui.get_recording_code().is_empty()
        {
            return Err(io::Error::other("Unavailable replay retained the selected PID").into());
        }
        if ui.get_recording_replay_available()
            || ui.get_recording_replay_pending()
            || ui.get_recording_replay_rows().row_count() != 0
            || ui.get_recorded_history().charts.row_count() != 0
            || ui.get_recorded_vin_rows().row_count() != 0
            || !ui.get_recorded_vin_message().is_empty()
            || ui.get_recorded_readiness_rows().row_count() != 0
            || !ui.get_recorded_readiness_message().is_empty()
            || !ui.get_recorded_dtc_message().is_empty()
            || ui.get_recorded_dtc_rows().row_count() != 0
            || !ui.get_recording_replay_response_pid().is_empty()
            || ui.get_recording_replay_status().as_str() != "Offline replay worker is unavailable"
            || ui.get_recorded_frames().row_count() != 2
        {
            return Err(io::Error::other(
                "Unavailable replay retained a stale response or lost historical data",
            )
            .into());
        }
        ui.set_recording_replay_rows(ModelRc::new(VecModel::from(
            recording::replay_rows(LivePid::EngineSpeed, &smoke_replay_read())
                .map_err(io::Error::other)?,
        )));
        ui.set_monitor_entry("1".into());
        ui.set_monitor_mid("21".into());
        ui.set_monitor_limited(true);
        ui.set_recorded_frames_limited(true);
        ui.set_recording_code("010C".into());
        ui.set_recording_replay_index(3);
        recorded_vin::verify_window(&ui)?;
        ui.invoke_close_recording();
        if ui.get_recording_replay_index() != 0
            || !ui.get_recording_code().is_empty()
            || ui.get_recording_summary_present()
            || ui.get_recording_replay_available()
            || ui.get_recording_replay_rows().row_count() != 0
            || imported_entries.borrow().is_some()
            || ui.get_recorded_frames().row_count() != 0
            || ui.get_recorded_vin_rows().row_count() != 0
            || !ui.get_recorded_vin_message().is_empty()
            || ui.get_recorded_readiness_rows().row_count() != 0
            || !ui.get_recorded_readiness_message().is_empty()
            || !ui.get_recorded_dtc_message().is_empty()
            || ui.get_recorded_dtc_rows().row_count() != 0
            || !ui.get_monitor_index_text().is_empty()
            || ui.get_monitor_index_limited()
            || !ui.get_monitor_entry().is_empty()
            || !ui.get_monitor_mid().is_empty()
            || ui.get_monitor_limited()
            || ui.get_monitor_status() != MonitorStatus::Idle
            || ui.get_recorded_frames_limited()
            || ui.get_oem_status_key() != OemStatus::None
            || ui.get_recording_status_key() != UiStatus::RecordingNotImported
        {
            return Err(
                io::Error::other("Closing the recording left stale offline results").into(),
            );
        }
    }

    let oem_package = Rc::new(RefCell::new(None::<OemPackage>));
    let callback_package = Rc::clone(&oem_package);
    let weak = ui.as_weak();
    let callback_scan_refresh = Rc::clone(&scan_refresh);
    ui.on_apply_oem_profiles(move || {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        let Some(entries) = recording_entries.borrow().clone() else {
            return;
        };
        let Some(folder) = import_dialog::pick(&ui, ImportPicker::Profiles) else {
            return;
        };
        // The native folder picker can run a nested event loop.
        if !recording_entries
            .borrow()
            .as_ref()
            .is_some_and(|active| std::sync::Arc::ptr_eq(active, &entries))
        {
            return;
        }
        let package = match oem_profiles::load(&folder) {
            Ok(package) => package,
            Err(status) => return render_oem_report(&ui, status, None),
        };
        let report = oem_profiles::evaluate(&package, &entries);
        // The same profiles identify the ECUs of a connected vehicle.
        *callback_package.borrow_mut() = Some(package);
        callback_scan_refresh.invalidate();
        match report {
            Ok(report) => {
                render_oem_report(&ui, OemStatus::Evaluated, Some(&report));
            }
            Err(status) => render_oem_report(&ui, status, None),
        }
    });

    let port_scan = Rc::new(RefCell::new(None::<PortScan>));
    let port_inventory = Rc::new(RefCell::new(None::<SerialPortInventory>));
    let prepared_target = Rc::new(RefCell::new(None::<ConnectionTarget>));
    // Automated window smoke must not access host hardware discovery.
    ui.set_port_scan_available(!smoke);
    ui.set_recording_import_available(!smoke);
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
        ui.set_selection_status_key(UiStatus::SelectionNone);
        ui.set_selection_host("".into());
        ui.set_port_count(0);
        ui.set_port_detail("".into());
        match PortScan::start() {
            Ok(scan) => {
                *pending = Some(scan);
                ui.set_port_scan_available(false);
                ui.set_port_status_key(UiStatus::PortScanning);
            }
            Err(_) => {
                ui.set_port_status_key(UiStatus::PortStartFailed);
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
            ui.set_selection_status_key(UiStatus::SelectionDisconnectBeforeSelect);
            ui.set_selection_host("".into());
            return;
        }
        let inventory = callback_inventory.borrow();
        let target = inventory
            .as_ref()
            .and_then(|inventory| prepare_target(inventory, port, baud, protocol));
        match target {
            Some(target) => {
                ui.set_selection_status_key(UiStatus::SelectionValidated);
                ui.set_selection_protocol(selection_number(target.protocol()));
                ui.set_selection_host(
                    format!("{} · {} Bd", target.port(), target.baud_rate()).into(),
                );
                *callback_prepared.borrow_mut() = Some(target);
                ui.set_connection_ready(!ui.get_demo_active());
            }
            None => {
                ui.set_selection_status_key(UiStatus::SelectionInvalid);
                ui.set_selection_host("".into());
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
            ui.set_selection_host("".into());
        }
    });

    if smoke {
        imported_connection::verify_window(&ui)?;
    }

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
                ui.set_selection_status_key(UiStatus::SelectionStopDemoFirst);
                ui.set_connection_ready(false);
                return;
            }
            None => {
                ui.set_selection_status_key(UiStatus::SelectionValidateBeforeConnect);
                ui.set_connection_ready(false);
                return;
            }
        };
        if outcome.is_ok() {
            ui.set_selection_status_key(UiStatus::SelectionConnectionRequested);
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
            show_native_notice(&ui, error);
        }
    });

    let weak = ui.as_weak();
    let callback_session = Rc::clone(&native_session);
    let callback_prepared = Rc::clone(&prepared_target);
    let callback_inventory = Rc::clone(&port_inventory);
    let callback_scan = Rc::clone(&port_scan);
    let callback_unit_preferences = Rc::clone(&unit_preferences);
    let code_session = Rc::clone(&native_session);
    ui.on_live_code_index(move |code| {
        diagnostic_view::live_code_index(code_session.borrow().capabilities(), &code)
    });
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
    enum ExplicitRead {
        Probe,
        Console,
        Inventory,
    }
    let callback_vehicle = Rc::clone(&vehicle_scan);
    let run_read = move |action: ExplicitRead| {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        let mut session = callback_session.borrow_mut();
        let outcome = match action {
            ExplicitRead::Probe => session.probe(),
            ExplicitRead::Inventory => {
                if ui.get_demo_active() || callback_vehicle.borrow().state() == ScanState::Running {
                    return;
                }
                session.collect_pid_inventory()
            }
            ExplicitRead::Console => {
                if !ui.get_console_available() || ui.get_demo_active() {
                    return;
                }
                let result = console::submit(&mut session, &ui.get_console_code());
                if !matches!(result, Ok(false)) {
                    ui.set_console_code(Default::default());
                    ui.set_console_gate(ConsoleGate::Idle);
                }
                result.map(|_| ())
            }
        };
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
            show_native_notice(&ui, error);
        }
    };
    let probe = run_read.clone();
    let collect = run_read.clone();
    ui.on_probe_adapter(move || probe(ExplicitRead::Probe));
    ui.on_collect_pid_inventory(move || collect(ExplicitRead::Inventory));
    ui.on_submit_console(move || run_read(ExplicitRead::Console));
    pid_inventory::configure(&ui, &native_session);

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
            show_native_notice(&ui, error);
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
            show_native_notice(&ui, error);
        }
    });

    let callback_prepared = Rc::clone(&prepared_target);
    let callback_inventory = Rc::clone(&port_inventory);
    let callback_scan = Rc::clone(&port_scan);
    let callback_unit_preferences = Rc::clone(&unit_preferences);
    bind_diagnostic_reads(&ui, Rc::clone(&native_session), move |ui, session| {
        render_native_session(
            ui,
            session,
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
            show_native_notice(&ui, error);
        }
    });

    let weak = ui.as_weak();
    let callback_session = Rc::clone(&native_session);
    let callback_prepared = Rc::clone(&prepared_target);
    let callback_inventory = Rc::clone(&port_inventory);
    let callback_scan = Rc::clone(&port_scan);
    let callback_unit_preferences = Rc::clone(&unit_preferences);
    ui.on_read_custom_pid(
        move |name, mode_index, identifier, data_length, equation, unit_index, source| {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            let definition = custom_pid_definition(
                name.as_str(),
                mode_index,
                identifier.as_str(),
                data_length.as_str(),
                equation.as_str(),
                unit_index,
                source.as_str(),
            );

            let mut session = callback_session.borrow_mut();
            let error = match definition {
                Ok(definition) => match session.read_custom_pid(definition) {
                    Ok(()) => {
                        ui.set_custom_pid_input_status_key(CustomPidInputStatus::None);
                        None
                    }
                    Err(DiagnosticSessionError::UnsupportedCustomPid) => {
                        ui.set_custom_pid_input_status_key(CustomPidInputStatus::Unsupported);
                        None
                    }
                    Err(error) => Some(session_error_status(error)),
                },
                Err(error) => {
                    ui.set_custom_pid_input_status_key(custom_pid_input_status(error));
                    None
                }
            };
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
                ui.set_native_status_key(error);
            }
        },
    );

    let weak = ui.as_weak();
    let callback_monitor = Rc::clone(&custom_pid_monitor);
    let callback_session = Rc::clone(&native_session);
    let callback_export = Rc::clone(&report_export);
    ui.on_add_custom_pid_to_monitor(
        move |name, mode_index, identifier, data_length, equation, unit_index, source| {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            let definition = custom_pid_definition(
                name.as_str(),
                mode_index,
                identifier.as_str(),
                data_length.as_str(),
                equation.as_str(),
                unit_index,
                source.as_str(),
            );
            match definition {
                Ok(definition) => match callback_monitor.borrow_mut().add(definition) {
                    Ok(_) => ui.set_custom_pid_input_status_key(CustomPidInputStatus::None),
                    Err(custom_pid_monitor::AddError::DuplicateName) => {
                        ui.set_custom_pid_input_status_key(CustomPidInputStatus::DuplicateName)
                    }
                    Err(custom_pid_monitor::AddError::Full) => {
                        ui.set_custom_pid_input_status_key(CustomPidInputStatus::MonitorFull)
                    }
                },
                Err(error) => ui.set_custom_pid_input_status_key(custom_pid_input_status(error)),
            }
            render_custom_pid_monitor(
                &ui,
                &callback_monitor.borrow(),
                custom_pid_monitor_ready(
                    &callback_monitor.borrow(),
                    &callback_session.borrow(),
                    callback_export.borrow().busy(),
                ),
                Instant::now(),
            );
        },
    );

    let weak = ui.as_weak();
    let callback_monitor = Rc::clone(&custom_pid_monitor);
    let callback_session = Rc::clone(&native_session);
    let callback_export = Rc::clone(&report_export);
    ui.on_start_custom_pid_monitor(move || {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        let now = Instant::now();
        let session_available = callback_session
            .borrow()
            .can_read_custom_pid_mode(CustomPidMode::Mode01)
            || callback_session
                .borrow()
                .can_read_custom_pid_mode(CustomPidMode::Mode22);
        let export_busy = callback_export.borrow().busy();
        let session_ready = custom_pid_monitor_ready(
            &callback_monitor.borrow(),
            &callback_session.borrow(),
            export_busy,
        );
        if session_ready {
            callback_monitor.borrow_mut().start(now);
        } else if session_available && !export_busy && !callback_monitor.borrow().is_empty() {
            ui.set_custom_pid_input_status_key(CustomPidInputStatus::Unsupported);
        } else {
            ui.set_native_status_key(UiStatus::NativeBusy);
        }
        render_custom_pid_monitor(&ui, &callback_monitor.borrow(), session_ready, now);
    });

    let weak = ui.as_weak();
    let callback_monitor = Rc::clone(&custom_pid_monitor);
    let callback_session = Rc::clone(&native_session);
    let callback_export = Rc::clone(&report_export);
    ui.on_stop_custom_pid_monitor(move || {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        callback_monitor.borrow_mut().stop();
        render_custom_pid_monitor(
            &ui,
            &callback_monitor.borrow(),
            custom_pid_monitor_ready(
                &callback_monitor.borrow(),
                &callback_session.borrow(),
                callback_export.borrow().busy(),
            ),
            Instant::now(),
        );
    });

    let weak = ui.as_weak();
    let callback_monitor = Rc::clone(&custom_pid_monitor);
    let callback_session = Rc::clone(&native_session);
    let callback_export = Rc::clone(&report_export);
    ui.on_remove_custom_pid_from_monitor(move |name| {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        let mut monitor = callback_monitor.borrow_mut();
        if let Some(id) = monitor
            .entries()
            .iter()
            .find(|entry| entry.definition.name() == name.as_str())
            .map(|entry| entry.id)
        {
            let _ = monitor.remove(id);
        }
        drop(monitor);
        render_custom_pid_monitor(
            &ui,
            &callback_monitor.borrow(),
            custom_pid_monitor_ready(
                &callback_monitor.borrow(),
                &callback_session.borrow(),
                callback_export.borrow().busy(),
            ),
            Instant::now(),
        );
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
            show_native_notice(&ui, error);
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
            show_native_notice(&ui, error);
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
                ui.set_demo_status_key(stopped_demo_feedback(worker_slot.is_some()));
            } else if !callback_session.borrow().can_connect() {
                ui.set_demo_status_key(UiStatus::DemoDisconnectFirst);
            } else if worker_slot.is_some() {
                if state.start() {
                    request_demo_sample(&ui, &mut state, &mut worker_slot);
                } else {
                    ui.set_demo_status_key(UiStatus::DemoStartFailed);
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

    let cache_rows = Rc::new(RefCell::new(Vec::<OemRow>::new()));
    let cache_path = runtime_paths.app_data_dir().join("capability-cache.json");
    let weak = ui.as_weak();
    let callback_cache_path = cache_path.clone();
    let callback_cache_rows = Rc::clone(&cache_rows);
    let callback_scan_refresh = Rc::clone(&scan_refresh);
    ui.on_forget_capabilities(move || {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        let status = match CapabilityCache::default().save(&callback_cache_path) {
            Ok(()) => {
                callback_cache_rows.borrow_mut().clear();
                callback_scan_refresh.invalidate();
                ForgetStatus::Forgotten
            }
            Err(_) => ForgetStatus::Failed,
        };
        ui.set_forget_status(status);
    });
    // Profile names need no definition files; reads stay disabled either way.
    let built_in_package = OemPackage::new(BUILT_IN_REGISTRY, Vec::new()).ok();
    let weak = ui.as_weak();
    let callback_session = Rc::clone(&native_session);
    let callback_vehicle_scan = Rc::clone(&vehicle_scan);
    let callback_cache_rows = Rc::clone(&cache_rows);
    ui.on_scan_vehicle(move || {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        let mut scan = callback_vehicle_scan.borrow_mut();
        let result = scan.start(&mut callback_session.borrow_mut(), Instant::now());
        match result {
            Ok(()) => {
                // Never show the memory comparison of a previous vehicle.
                callback_cache_rows.borrow_mut().clear();
                ui.set_forget_status(ForgetStatus::None);
                clear_scan_display(&ui, VehicleScanStatus::Running);
            }
            Err(error) => ui.set_native_status_key(session_error_status(error)),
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
    let timer_custom_pid_monitor = Rc::clone(&custom_pid_monitor);
    let timer_report_export = Rc::clone(&report_export);
    let timer_unit_preferences = Rc::clone(&unit_preferences);
    let timer_replay = Rc::clone(&replay_worker);
    let polling_catalogue = catalogue.clone();
    let mut last_age_refresh = Instant::now();
    let mut last_custom_pid_monitor_refresh = Instant::now();
    timer.start(TimerMode::Repeated, Duration::from_millis(50), move || {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        polling_catalogue.refresh(&ui);
        dtc_lookup.borrow_mut().refresh(&ui, Instant::now());
        let mut scan_changed = false;
        {
            let mut pending = timer_scan.borrow_mut();
            if let Some(scan) = pending.as_ref() {
                if let ScanPoll::Finished(result) = scan.poll() {
                    pending.take();
                    scan_changed = true;
                    match result {
                        Ok(inventory) => {
                            let port_count = inventory.names().len();
                            let port_count = i32::try_from(port_count).unwrap_or(i32::MAX);
                            let names: Vec<SharedString> = inventory
                                .names()
                                .iter()
                                .map(|name| SharedString::from(name.as_str()))
                                .collect();
                            ui.set_selection_available(!names.is_empty() && !smoke);
                            ui.set_port_names(ModelRc::new(VecModel::from(names)));
                            ui.set_port_index(-1);
                            ui.set_port_count(port_count);
                            ui.set_port_detail(format_names(inventory.names()).into());
                            ui.set_port_status_key(if port_count == 0 {
                                UiStatus::PortNoResults
                            } else {
                                UiStatus::PortScanComplete
                            });
                            *timer_inventory.borrow_mut() = Some(inventory);
                        }
                        Err(error) => {
                            ui.set_selection_available(false);
                            ui.set_port_status_key(match error {
                                PortScanError::EnumerationFailed => UiStatus::PortEnumerationFailed,
                                PortScanError::WorkerUnavailable => UiStatus::PortWorkerUnavailable,
                            });
                        }
                    }
                    ui.set_port_scan_available(!smoke);
                }
            }
        }
        {
            let mut replay_slot = timer_replay.borrow_mut();
            if let Some(replay) = replay_slot.as_mut() {
                if let Some(event) = replay.poll() {
                    render_replay_event(
                        &ui,
                        event,
                        &imported_entries,
                        &mut replay.trends,
                        timer_unit_preferences.get(),
                    );
                }
                ui.set_recording_import_available(!smoke && replay.can_replace());
            } else {
                ui.set_recording_import_available(!smoke);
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
                    ui.set_demo_status_key(UiStatus::DemoWorkerUnavailable);
                    changed = true;
                }
            }
        }
        if changed {
            if worker_slot.is_some() {
                ui.set_demo_status_key(UiStatus::None);
            }
            render_session(&ui, &state);
        }
        drop(worker_slot);
        drop(state);

        let now = Instant::now();
        let native_changed = timer_native.borrow_mut().poll();
        let mut custom_pid_monitor_changed = {
            let session = timer_native.borrow();
            observe_custom_pid_monitor(
                &mut timer_custom_pid_monitor.borrow_mut(),
                &session,
                timer_unit_preferences.get(),
                now,
            )
        };
        if let Some(outcome) = report_export.borrow_mut().poll() {
            session_recording::finish(&ui, &mut timer_native.borrow_mut(), outcome);
        }
        // F23.01: the connection itself can start the identification. The
        // notice is only set when a connection completes, so this runs once.
        let just_connected = native_changed
            && timer_native.borrow().notice() == DiagnosticSessionNotice::ConnectedNeedsProbe;
        if just_connected && vehicle_scan.borrow().state() != ScanState::Running {
            *vehicle_scan.borrow_mut() = VehicleScan::default();
            cache_rows.borrow_mut().clear();
            ui.set_forget_status(ForgetStatus::None);
            clear_scan_display(&ui, VehicleScanStatus::None);
        }
        if just_connected
            && ui.get_identify_after_connect()
            && vehicle_scan.borrow().state() != ScanState::Running
        {
            let started = vehicle_scan
                .borrow_mut()
                .start(&mut timer_native.borrow_mut(), now);
            if started.is_ok() {
                cache_rows.borrow_mut().clear();
                ui.set_forget_status(ForgetStatus::None);
                clear_scan_display(&ui, VehicleScanStatus::Running);
            }
        }
        let scan_advanced = vehicle_scan
            .borrow_mut()
            .advance(&mut timer_native.borrow_mut(), now);
        {
            let mut session = timer_native.borrow_mut();
            let mut monitor = timer_custom_pid_monitor.borrow_mut();
            let monitor_ready =
                custom_pid_monitor_ready(&monitor, &session, timer_report_export.borrow().busy());
            let dispatch_at = Instant::now();
            if let Some((id, definition)) = monitor.begin_due_request(dispatch_at, monitor_ready) {
                custom_pid_monitor_changed = true;
                if session.read_custom_pid_monitor(definition).is_err() {
                    monitor.fail(id);
                }
            }
        }
        if scan_advanced
            && vehicle_scan.borrow().state() == ScanState::Complete
            && ui.get_remember_capabilities()
        {
            let package = oem_package.borrow();
            let package = package.as_ref().or(built_in_package.as_ref());
            ui.set_forget_status(ForgetStatus::None);
            *cache_rows.borrow_mut() =
                remember_capabilities(&vehicle_scan.borrow(), package, &cache_path);
        }
        let units_changed = timer_unit_preferences.take_changed();
        if units_changed
            && ui.get_recording_replay_available()
            && ui.get_recording_replay_status_key() != UiStatus::RecordingReplayReading
        {
            if let (Some(replay), Some(pid)) = (
                timer_replay.borrow().as_ref(),
                replay_live_pid(ui.get_recording_response_index()),
            ) {
                ui.set_recorded_history(replay.trends.display(pid, timer_unit_preferences.get()));
            }
        }
        if units_changed {
            scan_refresh.invalidate();
        }
        {
            let scan = vehicle_scan.borrow();
            scan_refresh.tick(&ui, scan.report().updated_at, now, scan_advanced, || {
                render_vehicle_scan_rows(
                    &ui,
                    &scan,
                    oem_package.borrow().as_ref().or(built_in_package.as_ref()),
                    &cache_rows.borrow(),
                    timer_unit_preferences.get(),
                );
            });
        }
        let session = timer_native.borrow();
        native_ages::tick(
            &ui,
            &session,
            now,
            &mut last_age_refresh,
            native_changed
                || scan_advanced
                || scan_changed
                || units_changed
                || custom_pid_monitor_changed,
            |at| {
                let inventory = timer_inventory.borrow();
                render_native_session_at(
                    &ui,
                    &session,
                    timer_prepared.borrow().is_some(),
                    ui.get_demo_active(),
                    native_view_options(&inventory, timer_scan.borrow().is_some(), !smoke),
                    timer_unit_preferences.get(),
                    at,
                );
            },
        );
        if custom_pid_monitor_changed
            || native_changed
            || scan_advanced
            || now.saturating_duration_since(last_custom_pid_monitor_refresh)
                >= Duration::from_secs(1)
        {
            render_custom_pid_monitor(
                &ui,
                &timer_custom_pid_monitor.borrow(),
                custom_pid_monitor_ready(
                    &timer_custom_pid_monitor.borrow(),
                    &session,
                    timer_report_export.borrow().busy(),
                ),
                now,
            );
            last_custom_pid_monitor_refresh = now;
        }
        if session.close_ready() && slint::quit_event_loop().is_err() {
            show_native_notice(&ui, UiStatus::NativeShutdownRetrying);
        }
    });

    let close_session = Rc::clone(&native_session);
    let close_replay = Rc::clone(&replay_worker);
    let closing_catalogue = catalogue.clone();
    let close_weak = ui.as_weak();
    ui.window().on_close_requested(move || {
        if let Some(ui) = close_weak.upgrade() {
            if session_recording::hold_close(
                &ui,
                &mut close_session.borrow_mut(),
                &close_export.borrow(),
            ) {
                return slint::CloseRequestResponse::KeepWindowShown;
            }
        }
        closing_catalogue.cancel();
        close_replay.borrow_mut().take();
        let mut session = close_session.borrow_mut();
        if let Some(status) = begin_native_shutdown(&mut session) {
            if let Some(ui) = close_weak.upgrade() {
                status.apply(&ui);
            }
            slint::CloseRequestResponse::KeepWindowShown
        } else {
            slint::CloseRequestResponse::HideWindow
        }
    });

    let smoke_timer = Timer::default();
    let smoke_passed = Rc::new(Cell::new(false));
    if smoke {
        ui.invoke_select_live_code("010C".into());
        if ui.get_live_index() != 0 || ui.get_live_read_available() {
            return Err(io::Error::other("Disconnected manual selection accepted").into());
        }
        ui.invoke_prepare_visual_evidence(2, 0, true, true, false);
        ui.invoke_read_frame();
        if ui.get_native_status_key() != UiStatus::NativeInvalidState
            || ui.get_frame_read_available()
            || ui.get_native_frame_rows().row_count() != 0
            || native_session.borrow().phase() != DiagnosticSessionPhase::Disconnected
        {
            return Err(io::Error::other("Disconnected historical read accepted").into());
        }
        native_presentation(&native_session.borrow()).apply(&ui);
        ui.invoke_prepare_visual_evidence(1, 0, true, true, false);
        start_window_smoke(&ui, &smoke_timer, Rc::clone(&smoke_passed), runtime_paths)?;
    }
    let result = ui.run();
    smoke_timer.stop();
    timer.stop();
    port_scan.borrow_mut().take();
    catalogue.shutdown();
    state.borrow_mut().stop();
    replay_worker.borrow_mut().take();
    drop(worker.borrow_mut().take());
    thread
        .join()
        .map_err(|_| std::io::Error::other("synthetic demo worker panicked"))?;
    result?;
    if smoke {
        if !smoke_passed.get() {
            return Err(std::io::Error::other("Native window smoke check failed").into());
        }
        if verify_upgrade {
            println!("Synthetic upgrade profile verified");
        }
        println!(
            "Native window smoke passed: disconnected probe/live/DTC/VIN guards, startup, repeat, cancellation, restart, staleness and shutdown"
        );
    }
    Ok(())
}

#[cfg(all(test, feature = "test-support"))]
mod core_boundary_tests {
    mod ages;
    mod session_recording;
    mod vehicle_frame;
    mod window;
    pub(super) use window::headless_window;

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
        last_request: Option<DiagnosticRequest>,
        recorded: Option<(u64, obdium::replay::RecordedRead)>,
        completions: VecDeque<DiagnosticCompletion>,
        shutdown_requested: bool,
        shutdown_complete: bool,
    }

    struct FailureSessionWorker(Rc<RefCell<FailureSessionWorkerState>>);

    impl DiagnosticSessionTestWorker for FailureSessionWorker {
        fn submit(&mut self, request: DiagnosticRequest) -> Result<u64, SubmitError> {
            let mut state = self.0.borrow_mut();
            state.sequence = state
                .sequence
                .checked_add(1)
                .ok_or(SubmitError::Exhausted)?;
            state.submitted_requests += 1;
            state.last_request = Some(request);
            Ok(state.sequence)
        }

        fn poll(&mut self) -> Result<Option<DiagnosticCompletion>, SubmitError> {
            Ok(self.0.borrow_mut().completions.pop_front())
        }

        fn take_recording(&mut self, sequence: u64) -> Option<obdium::replay::RecordedRead> {
            let (owner, group) = self.0.borrow_mut().recorded.take()?;
            assert_eq!(owner, sequence);
            Some(group)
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

    fn new_failure_session() -> (
        DiagnosticSession,
        Rc<RefCell<FailureSessionWorkerState>>,
        ConnectionTarget,
    ) {
        let state = Rc::new(RefCell::new(FailureSessionWorkerState::default()));
        let factory_state = Rc::clone(&state);
        let session = DiagnosticSession::with_test_worker_factory(move || {
            Ok(Box::new(FailureSessionWorker(Rc::clone(&factory_state))))
        });
        let target = ConnectionTarget::test_fixture().expect("synthetic connection target");

        (session, state, target)
    }

    #[test]
    fn report_export_checks_the_actual_session_after_the_picker_and_publishes_once() {
        use obdium::diagnostic_session::report::ReportKind;
        use obdium::dtc_transaction::decode_elm_dtc_transaction;
        use std::{fs, sync::mpsc::sync_channel};
        let root =
            std::env::temp_dir().join(format!("obdium-export-picker-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let target_path = root.join("leitura.json");
        let (mut session, state, target) = new_failure_session();
        let mut export = report_export::Export::default();
        let kind = ReportKind::Dtcs;
        assert_eq!(
            export.start(&session, kind, |_| panic!("unexpected picker")),
            ReportStatus::Expired
        );
        session.connect(target).unwrap();
        queue_session_result(&state, DiagnosticResult::Connect(Ok(())));
        assert!(session.poll());
        session.probe().unwrap();
        let capabilities =
            CapabilitySnapshot::from_offline_automatic_probe("A6", "7E8 06 41 00 80 00 00 00")
                .unwrap();
        queue_session_result(&state, DiagnosticResult::Probe(Ok(capabilities)));
        assert!(session.poll());
        let service = DtcService::Confirmed;
        session.read_dtcs(service).unwrap();
        let replies = decode_elm_dtc_transaction("7E8 04 43 01 03 00", service).unwrap();
        queue_session_result(
            &state,
            DiagnosticResult::Dtcs(Ok(DtcRead::from_can(service, replies, vec![]))),
        );
        assert!(session.poll());
        assert_eq!(
            export.start(&session, kind, |_| None),
            ReportStatus::Choosing
        );
        assert_eq!(export.finish_for_test(), ReportStatus::Cancelled);
        assert!(!target_path.exists());
        let target = target_path.clone();
        assert_eq!(
            export.start(&session, kind, move |_| Some(target)),
            ReportStatus::Choosing
        );
        assert_eq!(export.finish_for_test(), ReportStatus::Saved);
        let data: serde_json::Value =
            serde_json::from_slice(&fs::read(&target_path).unwrap()).unwrap();
        assert_eq!(data["observation"]["service"], "03");
        assert_eq!(
            data["observation"]["replies"][0]["codes"],
            serde_json::json!(["P0300"])
        );
        fs::remove_file(&target_path).unwrap();
        let target = target_path.clone();
        let (send, recv) = sync_channel(1);
        assert_eq!(
            export.start(&session, kind, move |_| {
                recv.recv_timeout(std::time::Duration::from_secs(10))
                    .unwrap();
                Some(target)
            }),
            ReportStatus::Choosing
        );
        assert_eq!(
            export.start(&session, kind, |_| panic!("duplicate picker")),
            ReportStatus::Choosing
        );
        assert!(export.poll().is_none());
        assert_eq!(state.borrow().submitted_requests, 3);
        session.disconnect().unwrap();
        send.send(()).unwrap();
        assert_eq!(export.finish_for_test(), ReportStatus::Expired);
        assert!(!target_path.exists());
        fs::remove_dir(root).unwrap();
    }

    #[test]
    fn console_recognizes_only_the_exact_adapter_identification_code() {
        let (mut session, state, target) = new_failure_session();
        for code in ["ATI", "ati", "aTi"] {
            assert_eq!(
                console::route(&session, code),
                Err(ConsoleGate::Disconnected)
            );
        }
        session.connect(target).unwrap();
        queue_session_result(&state, DiagnosticResult::Connect(Ok(())));
        assert!(session.poll());
        for code in [
            "ATI ", " ATI", "AT I", "ATI\r", "ATZ", "ATD", "ATI\0", "ＡTI", "ATI\n04",
        ] {
            assert!(!console::submit(&mut session, code).unwrap());
        }
        assert_eq!(state.borrow().submitted_requests, 1);
        assert!(console::submit(&mut session, "aTi").unwrap());
        assert!(!console::submit(&mut session, "ATI").unwrap());
        assert_eq!(state.borrow().submitted_requests, 2);
        assert!(matches!(
            state.borrow().last_request,
            Some(DiagnosticRequest::ReadAdapterIdentity)
        ));
        queue_session_result(
            &state,
            DiagnosticResult::AdapterIdentity(Ok(obdium::AdapterIdentity::from_ati_reply(
                "ATI\rELM327 v1.5",
            )
            .unwrap())),
        );
        assert!(session.poll());
        assert_eq!(console::response_code(&session), "ATI");
        assert_eq!(
            console::route(&session, "03"),
            Err(ConsoleGate::ProbeRequired)
        );
        assert!(!console::submit(&mut session, "03").unwrap());
        assert!(console::submit(&mut session, "0100").unwrap());
        assert_eq!(console::response_code(&session), "");
        assert!(session.adapter_identity().is_none());
        assert_eq!(state.borrow().submitted_requests, 3);
    }

    #[test]
    fn legacy_vin_console_uses_one_action_and_retains_refused_step_after_disconnect() {
        use obdium::adapter_connection::NativeReadError;
        use obdium::pid_support::EcuSource;
        use obdium::vin_transaction::{VinRequest, VinTransactionError};
        let (mut session, state, _) = new_failure_session();
        let target =
            ConnectionTarget::test_fixture_for(obdium::protocol::ProtocolSelection::Automatic)
                .unwrap();
        session.connect(target).unwrap();
        queue_session_result(&state, DiagnosticResult::Connect(Ok(())));
        assert!(session.poll());
        assert!(!console::submit(&mut session, "0902").unwrap());
        assert!(console::submit(&mut session, "0100").unwrap());
        let inventory =
            CapabilitySnapshot::from_offline_automatic_probe("A3", "48 6B 10 41 00 80 00 00 00 84")
                .unwrap();
        queue_session_result(&state, DiagnosticResult::Probe(Ok(inventory)));
        assert!(session.poll());
        for code in ["0900", "0901", "0902 0902", "0903", "09"] {
            assert!(!console::submit(&mut session, code).unwrap());
        }
        assert_eq!(state.borrow().submitted_requests, 2);
        assert!(console::submit(&mut session, "0902").unwrap());
        assert!(!console::submit(&mut session, "0902").unwrap());
        assert!(matches!(
            state.borrow().last_request,
            Some(DiagnosticRequest::ReadVin)
        ));
        let failure = VinTransactionError::Refusals {
            request: VinRequest::Count,
            replies: vec![(EcuSource::Legacy(0x10), 0x78)],
            positives: Vec::new(),
        };
        queue_session_result(
            &state,
            DiagnosticResult::Vin(Err(NativeReadError::Vin(failure))),
        );
        assert!(session.poll());
        assert!(matches!(
            state.borrow().last_request,
            Some(DiagnosticRequest::Disconnect)
        ));
        queue_session_result(&state, DiagnosticResult::Disconnected);
        assert!(session.poll());
        assert_eq!(state.borrow().submitted_requests, 4);
        assert!(session.vin_read().is_none());
        assert_eq!(console::response_code(&session), "");
        let (status, _, code, request) = native_failure_status(session.failure().unwrap());
        assert_eq!(status, UiStatus::NativeVinPending);
        assert_eq!(code, "ECU 0x10 · NRC 0x78");
        assert_eq!(request, "0901");
    }

    #[test]
    fn legacy_dtcs_multiple_nrcs_remain_distinct_in_the_native_status() {
        use obdium::pid_support::EcuSource;
        let failure = DiagnosticSessionFailure::MultipleDtcResponses {
            service: 7,
            positives: [EcuSource::Legacy(0x12)].into(),
            refusals: [
                (EcuSource::Legacy(0x10), 0x78),
                (EcuSource::Legacy(0x11), 0x11),
            ]
            .into(),
        };
        let (status, sources, codes, service) = native_failure_status(failure);
        assert_eq!(status, UiStatus::NativeDtcMultiplePending);
        assert_eq!(sources, "ECU 0x12");
        assert_eq!(codes, "ECU 0x10 · NRC 0x78 / ECU 0x11 · NRC 0x11");
        assert_eq!(service, "0x07");
    }

    #[test]
    fn legacy_dtcs_gate_the_selected_console_service_and_preserve_count_failure() {
        use obdium::adapter_connection::NativeReadError;
        use obdium::diagnostics::DtcPayloadError;
        use obdium::dtc_transaction::DtcTransactionError;
        use obdium::pid_support::EcuSource;

        let (mut session, state, _) = new_failure_session();
        let target =
            ConnectionTarget::test_fixture_for(obdium::protocol::ProtocolSelection::Automatic)
                .unwrap();
        session.connect(target).unwrap();
        queue_session_result(&state, DiagnosticResult::Connect(Ok(())));
        assert!(session.poll());
        assert!(console::submit(&mut session, "0100").unwrap());
        let inventory =
            CapabilitySnapshot::from_offline_automatic_probe("A3", "48 6B 10 41 00 80 00 00 00 84")
                .unwrap();
        queue_session_result(&state, DiagnosticResult::Probe(Ok(inventory)));
        assert!(session.poll());
        for code in ["0A", "04", "03 07", "0900", "0901"] {
            assert!(!console::submit(&mut session, code).unwrap());
        }
        assert!(session.can_read_dtc_service(DtcService::Confirmed));
        assert!(session.can_read_dtc_service(DtcService::Pending));
        assert!(!session.can_read_dtc_service(DtcService::Permanent));
        assert_eq!(state.borrow().submitted_requests, 2);
        assert!(console::submit(&mut session, "03").unwrap());
        assert!(matches!(
            state.borrow().last_request,
            Some(DiagnosticRequest::ReadDtcs(DtcService::Confirmed))
        ));
        let source = EcuSource::Legacy(0x10);
        let error = NativeReadError::LegacyDtc(DtcTransactionError::Payload {
            ecu: source,
            source: DtcPayloadError::CountMismatch,
        });
        queue_session_result(&state, DiagnosticResult::Dtcs(Err(error)));
        assert!(session.poll());
        assert!(session.dtc_read().is_none());
        assert!(!console::submit(&mut session, "03").unwrap());
        assert!(matches!(
            state.borrow().last_request,
            Some(DiagnosticRequest::Disconnect)
        ));
        queue_session_result(&state, DiagnosticResult::Disconnected);
        assert!(session.poll());
        assert_eq!(state.borrow().submitted_requests, 4);
        let failure = session.failure().unwrap();
        assert_eq!(failure, DiagnosticSessionFailure::DtcCountMismatch(source));
        let (status, ecu, _, _) = native_failure_status(failure);
        assert_eq!(status, UiStatus::NativeDtcCountMismatch);
        assert_eq!(ecu, "Legacy 10");
    }

    #[test]
    fn legacy_readiness_console_only_dispatches_after_explicit_support() {
        let (mut session, state, _) = new_failure_session();
        let target =
            ConnectionTarget::test_fixture_for(obdium::protocol::ProtocolSelection::Automatic)
                .unwrap();
        session.connect(target).unwrap();
        queue_session_result(&state, DiagnosticResult::Connect(Ok(())));
        assert!(session.poll());
        assert!(!console::submit(&mut session, "0101").unwrap());
        assert!(console::submit(&mut session, "0100").unwrap());
        let inventory =
            CapabilitySnapshot::from_offline_automatic_probe("A3", "48 6B 10 41 00 80 00 00 00 84")
                .unwrap();
        queue_session_result(&state, DiagnosticResult::Probe(Ok(inventory)));
        assert!(session.poll());
        assert!(session.can_read_readiness());
        assert_eq!(state.borrow().submitted_requests, 2);
        assert!(console::submit(&mut session, "0101").unwrap());
        assert!(matches!(
            state.borrow().last_request,
            Some(DiagnosticRequest::ReadReadiness)
        ));
        let read = ReadinessRead {
            status: ReadinessReadStatus::NoData,
            replies: Vec::new(),
            missing_sources: vec![obdium::pid_support::EcuSource::Legacy(0x10)],
            unsupported_sources: Vec::new(),
        };
        queue_session_result(&state, DiagnosticResult::Readiness(Ok(read)));
        assert!(session.poll());
        assert_eq!(console::response_code(&session), "0101");
        assert_eq!(
            console::route(&session, "0101"),
            Err(ConsoleGate::ProbeRequired)
        );
        assert!(!console::submit(&mut session, "0101").unwrap());
        assert_eq!(state.borrow().submitted_requests, 3);
    }

    #[test]
    fn legacy_live_console_and_selector_follow_the_same_explicit_probe() {
        let (mut session, state, _) = new_failure_session();
        let target =
            ConnectionTarget::test_fixture_for(obdium::protocol::ProtocolSelection::Automatic)
                .unwrap();
        session.connect(target).unwrap();
        queue_session_result(&state, DiagnosticResult::Connect(Ok(())));
        assert!(session.poll());
        assert!(console::submit(&mut session, "0100").unwrap());
        let inventory =
            CapabilitySnapshot::from_offline_automatic_probe("A3", "48 6B 10 41 00 00 18 00 00 1C")
                .unwrap();
        queue_session_result(&state, DiagnosticResult::Probe(Ok(inventory)));
        assert!(session.poll());
        let snapshot = session.capabilities().unwrap();
        assert_eq!(
            diagnostic_view::supported_live_pids(snapshot),
            [LivePid::EngineSpeed, LivePid::VehicleSpeed]
        );
        assert_eq!(diagnostic_view::live_code_index(Some(snapshot), "010D"), 2);
        assert_eq!(diagnostic_view::live_code_index(Some(snapshot), "010B"), 0);
        assert_eq!(
            console::route(&session, "0104"),
            Err(ConsoleGate::Unsupported)
        );
        assert_eq!(
            console::route(&session, "0101"),
            Err(ConsoleGate::Unsupported)
        );
        assert!(!console::submit(&mut session, "0101").unwrap());
        assert_eq!(
            console::route(&session, "03"),
            Err(ConsoleGate::Unsupported)
        );
        assert!(!console::submit(&mut session, "03").unwrap());
        assert!(console::route(&session, "07").is_ok());
        assert!(console::route(&session, "0902").is_ok());
        assert_eq!(console::route(&session, "0A"), Err(ConsoleGate::Protocol));
        assert!(!console::submit(&mut session, "0A").unwrap());
        assert_eq!(state.borrow().submitted_requests, 2);
        assert!(console::submit(&mut session, "010D").unwrap());
        assert!(matches!(
            state.borrow().last_request,
            Some(DiagnosticRequest::ReadLive(LivePid::VehicleSpeed))
        ));
        let mut read = diagnostic_view::synthetic_diagnostic_preview();
        read.readings.truncate(1);
        read.readings[0].source = obdium::pid_support::EcuSource::Legacy(0x10);
        read.missing_sources.clear();
        queue_session_result(&state, DiagnosticResult::Live(Ok(read)));
        assert!(session.poll());
        assert_eq!(console::response_code(&session), "010D");
        assert_eq!(
            console::route(&session, "010D"),
            Err(ConsoleGate::ProbeRequired)
        );
        assert!(!console::submit(&mut session, "010D").unwrap());
        assert_eq!(state.borrow().submitted_requests, 3);
    }

    #[test]
    fn console_checks_session_again_at_dispatch_and_never_repeats() {
        let (mut session, state, target) = new_failure_session();
        assert_eq!(
            console::route(&session, "0100"),
            Err(ConsoleGate::Disconnected)
        );
        assert!(!console::submit(&mut session, "0100").unwrap());
        assert_eq!(state.borrow().submitted_requests, 0);
        session.connect(target).unwrap();
        queue_session_result(&state, DiagnosticResult::Connect(Ok(())));
        assert!(session.poll());
        assert_eq!(
            console::route(&session, "010D"),
            Err(ConsoleGate::ProbeRequired)
        );
        assert!(!console::submit(&mut session, "010D").unwrap());
        assert!(console::submit(&mut session, "0100").unwrap());
        assert!(matches!(
            state.borrow().last_request,
            Some(DiagnosticRequest::Probe)
        ));
        assert_eq!(console::route(&session, "0100"), Err(ConsoleGate::Busy));
        assert!(!console::submit(&mut session, "0100").unwrap());
        let inventory =
            CapabilitySnapshot::from_offline_automatic_probe("A6", "7E8 06 41 00 00 18 00 00")
                .unwrap();
        queue_session_result(&state, DiagnosticResult::Probe(Ok(inventory)));
        assert!(session.poll());
        assert_eq!(console::response_code(&session), "0100");
        assert_eq!(
            console::route(&session, "0104"),
            Err(ConsoleGate::Unsupported)
        );
        assert_eq!(
            console::route(&session, "0101"),
            Err(ConsoleGate::Unsupported)
        );
        for code in [
            "0104", "0101", "010B", "0110", "04", "08", "22F40D", "ATZ", "010D\r04", "010D ", "",
        ] {
            assert!(!console::submit(&mut session, code).unwrap(), "{code:?}");
        }
        assert_eq!(state.borrow().submitted_requests, 2);
        assert!(console::submit(&mut session, "010d").unwrap());
        assert!(matches!(
            state.borrow().last_request,
            Some(DiagnosticRequest::ReadLive(LivePid::VehicleSpeed))
        ));
        assert_eq!(console::response_code(&session), "");
        assert!(!console::submit(&mut session, "010D").unwrap());
        queue_session_result(
            &state,
            DiagnosticResult::Live(Ok(diagnostic_view::synthetic_diagnostic_preview())),
        );
        assert!(session.poll());
        assert_eq!(console::response_code(&session), "010D");
        assert!(!console::submit(&mut session, "03").unwrap());
        assert_eq!(
            console::route(&session, "010D"),
            Err(ConsoleGate::ProbeRequired)
        );
        assert_eq!(state.borrow().submitted_requests, 3);
        session.disconnect().unwrap();
        assert_eq!(console::response_code(&session), "");
        assert!(!console::submit(&mut session, "0100").unwrap());
        assert_eq!(state.borrow().submitted_requests, 4);
    }

    #[test]
    fn console_dispatches_only_the_selected_typed_read() {
        for code in [
            "0101", "0902", "03", "07", "0a", "0104", "0105", "010C", "010D", "010F", "0111",
        ] {
            let (mut session, state, target) = new_failure_session();
            session.connect(target).unwrap();
            queue_session_result(&state, DiagnosticResult::Connect(Ok(())));
            assert!(session.poll());
            session.probe().unwrap();
            let inventory =
                CapabilitySnapshot::from_offline_automatic_probe("A6", "7E8 06 41 00 98 1A 80 00")
                    .unwrap();
            queue_session_result(&state, DiagnosticResult::Probe(Ok(inventory)));
            assert!(session.poll());
            assert!(console::submit(&mut session, code).unwrap(), "{code}");
            assert!(
                matches!(
                    (code, state.borrow().last_request.as_ref().unwrap()),
                    ("0101", DiagnosticRequest::ReadReadiness)
                        | ("0902", DiagnosticRequest::ReadVin)
                        | ("03", DiagnosticRequest::ReadDtcs(DtcService::Confirmed))
                        | ("07", DiagnosticRequest::ReadDtcs(DtcService::Pending))
                        | ("0a", DiagnosticRequest::ReadDtcs(DtcService::Permanent))
                        | ("0104", DiagnosticRequest::ReadLive(LivePid::EngineLoad))
                        | (
                            "0105",
                            DiagnosticRequest::ReadLive(LivePid::CoolantTemperature)
                        )
                        | ("010C", DiagnosticRequest::ReadLive(LivePid::EngineSpeed))
                        | ("010D", DiagnosticRequest::ReadLive(LivePid::VehicleSpeed))
                        | (
                            "010F",
                            DiagnosticRequest::ReadLive(LivePid::IntakeAirTemperature)
                        )
                        | (
                            "0111",
                            DiagnosticRequest::ReadLive(LivePid::ThrottlePosition)
                        )
                ),
                "{code}"
            );
            assert_eq!(state.borrow().submitted_requests, 3);
            if let Some(index) = ["03", "07", "0a"].iter().position(|&id| id == code) {
                let read = diagnostic_view::synthetic_dtc_read(true, index as i32).unwrap();
                queue_session_result(&state, DiagnosticResult::Dtcs(Ok(read)));
                assert!(session.poll());
                assert_eq!(console::response_code(&session), code.to_ascii_uppercase());
                assert!(!console::submit(&mut session, code).unwrap());
                assert_eq!(state.borrow().submitted_requests, 3);
            }
        }
    }

    #[test]
    fn live_response_bytes_stay_with_their_own_valid_measurement() {
        use obdium::pid_support::EcuSource;
        let mut read = diagnostic_view::synthetic_diagnostic_preview();
        let mut other = read.readings[0].clone();
        other.source = EcuSource::Can11(0x7EA);
        other.value = Scalar::new(100.0, Unit::KilometersPerHour, None);
        other.payload = vec![0x41, 0x0D, 0x64];
        read.readings.push(other);
        let rows = slint_live_rows(&read, UnitPreferences::default());
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].payload.as_str(), "41 0D 00");
        assert_eq!(rows[1].source.as_str(), "CAN 7EA");
        assert_eq!(rows[1].payload.as_str(), "41 0D 64");
        assert_eq!(rows[2].kind, LiveResultKind::NoReply);
        assert!(rows[2].payload.is_empty());

        read.readings[0].payload.clear();
        read.readings[1].value.value = f32::NAN;
        let rows = slint_live_rows(&read, UnitPreferences::default());
        assert_eq!(rows[1].kind, LiveResultKind::InvalidMeasurement);
        assert!(rows.iter().all(|row| row.payload.is_empty()));
    }

    #[test]
    fn initialization_fault_survives_generic_connection_failure() {
        let (mut session, state, target) = new_failure_session();
        session.connect(target).expect("connect request");
        let fault = obdium::adapter_connection::AdapterConnectionError::Initialization(
            obdium::obd::Error::AdapterBufferFull,
        );
        queue_session_result(&state, DiagnosticResult::Connect(Err(fault)));
        assert!(session.poll());
        let closing = native_presentation(&session);
        assert_eq!(closing.status, UiStatus::NativeFailureConnection);
        assert_eq!(closing.cleanup, CleanupPhase::Disconnecting);
        queue_session_result(&state, DiagnosticResult::Disconnected);
        assert!(session.poll());
        let closed = native_presentation(&session);
        assert_eq!(closed.status, UiStatus::NativeAdapterBufferFull);
        assert_eq!(closed.cleanup, CleanupPhase::None);
        assert_eq!(state.borrow().submitted_requests, 2);
    }

    #[test]
    fn custom_unit_indices_preserve_identifiers_through_definition() {
        let expected = [
            "RPM",
            "°C",
            "°F",
            "km/h",
            "mph",
            "kPa",
            "Pa",
            "V",
            "%",
            "ratio",
            "s",
            "h",
            "mins",
            "km",
            "m",
            "mA",
            "L/h",
            "Nm",
            "Kg/s",
            "ppm",
            "mg/stroke",
            "PSI",
            "mi",
            "ft",
            "gal/h",
            "ft-lb",
            "g/s",
            "°",
            "count",
        ];
        for (index, label) in (1..).zip(expected) {
            let unit = super::custom_pid_unit_at(index).expect("missing selector unit");
            let definition =
                super::CustomPidDefinition::new("test", "F40D", 1, "A", unit, "fixture")
                    .expect("selector unit rejected by core");
            assert_eq!(definition.unit_label(), label);
        }
        for index in [-1, 0, 30, i32::MAX] {
            assert!(super::custom_pid_unit_at(index).is_none());
        }
    }

    #[test]
    fn custom_pid_form_selects_mode_and_validates_identifier_width() {
        let mode01 = super::custom_pid_definition(
            "Engine speed",
            1,
            "0c",
            "2",
            "(A * 256 + B) / 4",
            1,
            "SAE J1979",
        )
        .expect("valid Mode 01 definition");
        assert_eq!(mode01.mode(), super::CustomPidMode::Mode01);
        assert_eq!(mode01.identifier(), 0x0C);

        let mode22 = super::custom_pid_definition(
            "Oil temperature",
            0,
            "F40D",
            "1",
            "A - 40",
            2,
            "workshop manual",
        )
        .expect("valid Mode 22 definition");
        assert_eq!(mode22.mode(), super::CustomPidMode::Mode22);
        assert_eq!(mode22.identifier(), 0xF40D);

        assert!(matches!(
            super::custom_pid_definition("Engine speed", 1, "010C", "2", "A + B", 1, "SAE J1979",),
            Err(super::CustomPidDefinitionError::Identifier)
        ));
    }

    #[test]
    fn probe_status_survives_disconnect_without_retry() {
        use obdium::obd::Error;
        for (error, status) in [
            (Error::NoConnection, UiStatus::NativeFailureDisconnected),
            (Error::NoData, UiStatus::NativeFailureNoData),
            (
                Error::InvalidResponse,
                UiStatus::NativeFailureInvalidResponse,
            ),
            (Error::ReplyPending, UiStatus::NativeFailureReplyPending),
            (
                Error::NoPendingCommand,
                UiStatus::NativeFailureNoPendingCommand,
            ),
            (
                Error::SerialSetupTimeout,
                UiStatus::NativeFailureSerialSetupTimeout,
            ),
            (
                Error::CommandWriteTimeout,
                UiStatus::NativeFailureCommandWriteTimeout,
            ),
            (Error::ReplyIdleTimeout, UiStatus::NativeFailureTimedOut),
            (
                Error::ReplyDeadlineExceeded,
                UiStatus::NativeFailureTimedOut,
            ),
        ] {
            let (mut session, state, target) = new_failure_session();
            session.connect(target).expect("connect request");
            queue_session_result(&state, DiagnosticResult::Connect(Ok(())));
            assert!(session.poll());
            session.probe().expect("probe");
            queue_session_result(
                &state,
                DiagnosticResult::Probe(Err(NativeReadError::Transport(error))),
            );
            assert!(session.poll());
            let closing = native_presentation(&session);
            assert_eq!(closing.status, status);
            assert_eq!(closing.cleanup, CleanupPhase::Disconnecting);
            queue_session_result(&state, DiagnosticResult::Disconnected);
            assert!(session.poll());
            let closed = native_presentation(&session);
            assert_eq!(closed.status, status);
            assert_eq!(closed.cleanup, CleanupPhase::Closed);
            assert!(session.capabilities().is_none());
            assert_eq!(state.borrow().submitted_requests, 3);
        }
    }

    #[test]
    fn adapter_fault_replaces_generic_error_only_after_disconnect() {
        let (mut session, state, target) = new_failure_session();
        session.connect(target).expect("connect request");
        queue_session_result(&state, DiagnosticResult::Connect(Ok(())));
        assert!(session.poll());
        session.probe().expect("probe");
        queue_session_result(
            &state,
            DiagnosticResult::Probe(Err(NativeReadError::Transport(
                obdium::obd::Error::AdapterCanError,
            ))),
        );
        assert!(session.poll());
        let closing = native_presentation(&session);
        assert_eq!(closing.status, UiStatus::NativeFailureTransport);
        assert_eq!(closing.cleanup, CleanupPhase::Disconnecting);
        queue_session_result(&state, DiagnosticResult::Disconnected);
        assert!(session.poll());
        let closed = native_presentation(&session);
        assert_eq!(closed.status, UiStatus::NativeAdapterCanError);
        assert_eq!(closed.cleanup, CleanupPhase::None);
        assert_eq!(state.borrow().submitted_requests, 3);
    }

    fn failure_session_waiting_for_disconnect() -> (
        DiagnosticSession,
        Rc<RefCell<FailureSessionWorkerState>>,
        ConnectionTarget,
    ) {
        let (mut session, state, target) = new_failure_session();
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
        for (failure, key) in [
            (
                DiagnosticSessionFailure::TransportFailure,
                UiStatus::NativeFailureTransport,
            ),
            (
                DiagnosticSessionFailure::TimedOut,
                UiStatus::NativeFailureTimedOut,
            ),
            (
                DiagnosticSessionFailure::WorkerBusy,
                UiStatus::NativeFailureWorkerBusy,
            ),
            (
                DiagnosticSessionFailure::StaleResponse,
                UiStatus::NativeFailureStaleResponse,
            ),
        ] {
            let (cause, source, code, expected) = native_failure_status(failure);
            assert_eq!(cause, key);
            assert!(source.is_empty() && code.is_empty() && expected.is_empty());
        }
    }

    fn assert_negative_response(value: &NativePresentation, phase: CleanupPhase) {
        assert_eq!(value.status, UiStatus::NativeFailureNegativeResponse);
        assert_eq!(value.source, "CAN 7E8");
        assert_eq!(value.code, "0x12");
        assert!(value.expected.is_empty());
        assert_eq!(value.cleanup, phase);
    }

    #[test]
    fn native_failure_presentation_tracks_disconnect_completion_and_reconnect_gate() {
        let (mut session, state, target) = failure_session_waiting_for_disconnect();
        let closing = native_presentation(&session);
        assert_negative_response(&closing, CleanupPhase::Disconnecting);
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
        let closed = native_presentation(&session);
        assert_negative_response(&closed, CleanupPhase::Closed);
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
        assert_negative_response(&closing, CleanupPhase::Stopping);
        assert!(!session.poll());
        assert_eq!(native_presentation(&session), closing);
        assert!(!session.close_ready());

        state.borrow_mut().shutdown_complete = true;
        assert!(session.poll());
        assert_eq!(session.phase(), DiagnosticSessionPhase::Disconnected);
        assert!(session.close_ready());
        assert!(!session.can_connect());
        let closed = native_presentation(&session);
        assert_negative_response(&closed, CleanupPhase::Closed);
    }

    #[test]
    fn demo_feedback_does_not_claim_connection_or_sample_success() {
        assert_eq!(
            dispatch_feedback(&Dispatch::Submitted),
            Some(UiStatus::DemoSampleRequested)
        );
        assert_eq!(dispatch_feedback(&Dispatch::NotReady), None);
        assert_eq!(
            dispatch_feedback(&Dispatch::Busy),
            Some(UiStatus::DemoWorkerBusy)
        );
        assert_eq!(
            dispatch_feedback(&Dispatch::Disconnected),
            Some(UiStatus::DemoWorkerUnavailable)
        );
        assert_eq!(
            dispatch_feedback(&Dispatch::RequestFailed),
            Some(UiStatus::DemoSampleFailed)
        );
        assert_eq!(stopped_demo_feedback(true), UiStatus::DemoStopped);
        let unavailable = stopped_demo_feedback(false);
        assert_eq!(unavailable, UiStatus::DemoWorkerUnavailable);
    }

    #[test]
    fn linked_core_constructor_stays_disconnected() {
        let core = OBD::new();
        assert_eq!(core_status(&core), UiStatus::CoreDisconnected);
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
