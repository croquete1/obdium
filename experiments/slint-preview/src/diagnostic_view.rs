//! Diagnostic presentation independent of serial access and Slint widgets.
//! The preview only renders explicitly labelled synthetic fixtures.

use obdium::adapter_connection::DtcRead;
use obdium::custom_pid::{CustomPidEcuStatus, CustomPidMeasurement, CustomPidRead};
use obdium::diagnostic_worker::CapabilitySnapshot;
use obdium::dtc_transaction::{decode_elm_dtc_transaction, DtcService};
use obdium::isotp::CanId;
use obdium::live_data::{
    ConfiguredLiveRead, EcuLiveReading, LivePid, LiveRead, LiveScaleEvidenceKind,
};
use obdium::live_history::{LiveHistory, LiveHistorySample, LiveHistorySeries};
use obdium::pid_support::{EcuSource, PidSupport};
use obdium::readiness::{
    MonitorAvailability, MonitorCompleteness, ReadinessRead, ReadinessReadStatus,
};
use obdium::scalar::{Scalar, Unit, UnitPreferences};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CapabilityDetailKind {
    ObservedHeading,
    SyntheticHeading,
    Protocol,
    UnsupportedProtocol,
    EcuSupport,
    SyntheticFixtureError,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CapabilityPidName {
    Readiness,
    EngineLoad,
    CoolantTemperature,
    EngineSpeed,
    VehicleSpeed,
    IntakeAirTemperature,
    ManifoldAbsolutePressure,
    MassAirFlow,
    ThrottlePosition,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CapabilitySupportStatus {
    Supported,
    Unsupported,
    Unknown,
    ScaleUnverified,
}

#[derive(Clone)]
pub(crate) struct CapabilityDetailRow {
    pub kind: CapabilityDetailKind,
    pub source: String,
    pub protocol_number: i32,
    pub pid: CapabilityPidName,
    pub status: CapabilitySupportStatus,
}

#[derive(Clone)]
pub(crate) struct CapabilitySupportRow {
    pub source: String,
    pub status: CapabilitySupportStatus,
}

pub(crate) fn can_source(id: CanId) -> EcuSource {
    match id {
        CanId::Standard(id) => EcuSource::Can11(id),
        CanId::Extended(id) => EcuSource::Can29(id),
    }
}

pub(crate) const LEGACY_PREFIX: &str = "Legacy ";

pub(crate) fn source_text(source: EcuSource) -> String {
    match source {
        EcuSource::Can11(id) => format!("CAN {id:03X}"),
        EcuSource::Can29(id) => format!("CAN {id:08X}"),
        EcuSource::Legacy(id) => format!("{LEGACY_PREFIX}{id:02X}"),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CustomPidDisplayKind {
    Value,
    InvalidMeasurement,
    NegativeResponse,
    NoReply,
}

pub(crate) struct CustomPidDisplayRow {
    measurement: Option<CustomPidMeasurement>,
    pub source: String,
    pub equivalent_value: String,
    pub equivalent_unit: String,
    pub value: String,
    pub unit: String,
    pub payload: String,
    pub negative_response: String,
    pub kind: CustomPidDisplayKind,
}

pub(crate) fn payload_text(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|byte| format!("{byte:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

// Keep the defined value intact. Only the supplementary display is rounded,
// with scientific notation outside the ordinary range to avoid false zeroes.
fn equivalent_text(value: f64) -> String {
    if value == 0.0 {
        return "0".into();
    }
    if !(0.001..1e9).contains(&value.abs()) {
        return format!("{value:.6e}");
    }
    let text = format!("{value:.6}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

pub(crate) fn valid_custom_measurement(
    read: &CustomPidRead,
    measurement: &CustomPidMeasurement,
) -> bool {
    measurement.value.is_finite() && measurement.unit == read.definition.unit()
}

pub(crate) fn custom_equivalent(
    measurement: CustomPidMeasurement,
    preferences: UnitPreferences,
) -> (String, String) {
    let target = preferences.preferred_unit(measurement.unit);
    if target == measurement.unit {
        return (String::new(), String::new());
    }
    let text = measurement
        .unit
        .convert_value(measurement.value, target)
        .filter(|value| value.is_finite())
        .map(equivalent_text)
        .unwrap_or_default();
    (text, target.as_str().to_owned())
}

impl CustomPidDisplayRow {
    pub(crate) fn set_preferences(&mut self, preferences: UnitPreferences) {
        if let Some(measurement) = self.measurement {
            (self.equivalent_value, self.equivalent_unit) =
                custom_equivalent(measurement, preferences);
        }
    }
}

pub(crate) fn custom_pid_display_rows(
    read: &CustomPidRead,
    preferences: UnitPreferences,
) -> Vec<CustomPidDisplayRow> {
    let mut rows = Vec::with_capacity(read.replies.len() + read.missing_sources.len());
    for reply in &read.replies {
        let payload = payload_text(&reply.payload);
        let mut row = CustomPidDisplayRow {
            measurement: None,
            source: source_text(reply.source),
            value: String::new(),
            unit: String::new(),
            equivalent_value: String::new(),
            equivalent_unit: String::new(),
            payload,
            negative_response: String::new(),
            kind: CustomPidDisplayKind::Value,
        };
        match &reply.status {
            CustomPidEcuStatus::Value(value) if !valid_custom_measurement(read, value) => {
                row.kind = CustomPidDisplayKind::InvalidMeasurement;
            }
            CustomPidEcuStatus::Value(value) => {
                row.value = value.value.to_string();
                row.unit = read.definition.unit_label().to_owned();
                row.measurement = Some(*value);
                row.set_preferences(preferences);
            }
            CustomPidEcuStatus::NegativeResponse { code } => {
                row.kind = CustomPidDisplayKind::NegativeResponse;
                row.negative_response = format!("{code:02X}");
            }
        }
        rows.push(row);
    }
    rows.extend(
        read.missing_sources
            .iter()
            .copied()
            .map(|source| CustomPidDisplayRow {
                measurement: None,
                source: source_text(source),
                value: String::new(),
                unit: String::new(),
                equivalent_value: String::new(),
                equivalent_unit: String::new(),
                payload: String::new(),
                negative_response: String::new(),
                kind: CustomPidDisplayKind::NoReply,
            }),
    );
    rows
}

#[cfg(test)]
fn service_text(service: DtcService) -> &'static str {
    match service {
        DtcService::Confirmed => "Confirmed",
        DtcService::Pending => "Pending",
        DtcService::Permanent => "Permanent",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DtcDisplayKind {
    NoValidatedReplies,
    ZeroCodes,
    Codes,
    NoReply,
}

pub(crate) struct DtcDisplayRow {
    pub source: String,
    pub codes: String,
    pub omitted: usize,
    pub kind: DtcDisplayKind,
}

pub(crate) fn dtc_service_index(service: DtcService) -> i32 {
    match service {
        DtcService::Confirmed => 0,
        DtcService::Pending => 1,
        DtcService::Permanent => 2,
    }
}

pub(crate) fn dtc_display_rows(read: &DtcRead) -> Vec<DtcDisplayRow> {
    let mut rows = Vec::new();
    if read.replies.is_empty() {
        rows.push(DtcDisplayRow {
            source: String::new(),
            codes: String::new(),
            omitted: 0,
            kind: DtcDisplayKind::NoValidatedReplies,
        });
    }
    for reply in &read.replies {
        let source = reply.ecu;
        if reply.codes.is_empty() {
            rows.push(DtcDisplayRow {
                source: source_text(source),
                codes: String::new(),
                omitted: 0,
                kind: DtcDisplayKind::ZeroCodes,
            });
            continue;
        }
        const CODES_PER_ROW: usize = 4;
        let mut remaining = reply.codes.len();
        for group in reply.codes.chunks(CODES_PER_ROW) {
            remaining -= group.len();
            rows.push(DtcDisplayRow {
                source: source_text(source),
                codes: group
                    .iter()
                    .map(|code| code.code.as_str())
                    .collect::<Vec<_>>()
                    .join(", "),
                // The localized suffix counts codes continued on subsequent rows of this ECU.
                omitted: remaining,
                kind: DtcDisplayKind::Codes,
            });
        }
    }
    rows.extend(read.missing_sources.iter().map(|&source| DtcDisplayRow {
        source: source_text(source),
        codes: String::new(),
        omitted: 0,
        kind: DtcDisplayKind::NoReply,
    }));
    rows
}

#[cfg(test)]
fn format_dtc_read(read: &DtcRead) -> String {
    let mut lines = vec![format!(
        "{} DTCs — observed responses",
        service_text(read.service)
    )];
    for row in dtc_display_rows(read) {
        match row.kind {
            DtcDisplayKind::NoValidatedReplies => lines.push("No validated ECU replies".into()),
            DtcDisplayKind::ZeroCodes => {
                lines.push(format!("{}: Zero codes reported", row.source));
            }
            DtcDisplayKind::Codes if row.omitted == 0 => {
                lines.push(format!("{}: {}", row.source, row.codes));
            }
            DtcDisplayKind::Codes => lines.push(format!(
                "{}: {} (+{} more)",
                row.source, row.codes, row.omitted
            )),
            DtcDisplayKind::NoReply => lines.push(format!("{}: no reply", row.source)),
        }
    }
    lines.join("\n")
}

pub(crate) fn preferred_live_unit(pid: LivePid, preferences: UnitPreferences) -> Unit {
    match pid {
        LivePid::CoolantTemperature | LivePid::IntakeAirTemperature => *preferences.temp(),
        LivePid::VehicleSpeed => *preferences.speed(),
        _ => pid.canonical_unit(),
    }
}

// A chart must not silently mix canonical and requested units if conversion fails.
pub(super) fn live_display_sample_with_scale(
    pid: LivePid,
    value: f32,
    unit: Unit,
    target: Unit,
    scale_verified: bool,
) -> Option<Scalar> {
    if (pid.requires_verified_ecu_scale() && !scale_verified)
        || unit != pid.canonical_unit()
        || !value.is_finite()
    {
        return None;
    }
    let raw = Scalar { value, unit };
    if unit == target {
        Some(raw)
    } else {
        raw.convert(target)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LiveDisplayKind {
    NoValidatedReadings,
    Value,
    ConfiguredValue,
    ReportedStandardValue,
    InvalidMeasurement,
    NoReply,
    UnverifiedScale,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LiveDisplayRow<'a> {
    pub payload: &'a [u8],
    pub source: String,
    pub value: String,
    pub unit: String,
    pub kind: LiveDisplayKind,
}

pub(crate) fn live_pid_index(pid: LivePid) -> i32 {
    match pid {
        LivePid::EngineLoad => 0,
        LivePid::CoolantTemperature => 1,
        LivePid::EngineSpeed => 2,
        LivePid::VehicleSpeed => 3,
        LivePid::IntakeAirTemperature => 4,
        LivePid::ManifoldAbsolutePressure => 5,
        LivePid::MassAirFlow => 6,
        LivePid::ThrottlePosition => 7,
    }
}

pub(crate) fn live_display_rows(
    read: &LiveRead,
    preferences: UnitPreferences,
) -> Vec<LiveDisplayRow<'_>> {
    live_display_rows_with_evidence(read, preferences, None)
}

pub(crate) fn configured_live_display_rows(
    configured: &ConfiguredLiveRead,
    preferences: UnitPreferences,
) -> Vec<LiveDisplayRow<'_>> {
    configured_live_display_rows_with_evidence(
        configured.read(),
        configured.evidence(),
        preferences,
    )
}

fn configured_live_display_rows_with_evidence<'a>(
    read: &'a LiveRead,
    evidence: &[obdium::live_data::LiveScaleEvidence],
    preferences: UnitPreferences,
) -> Vec<LiveDisplayRow<'a>> {
    live_display_rows_with_evidence(read, preferences, Some(evidence))
}

fn live_display_rows_with_evidence<'a>(
    read: &'a LiveRead,
    preferences: UnitPreferences,
    evidence: Option<&[obdium::live_data::LiveScaleEvidence]>,
) -> Vec<LiveDisplayRow<'a>> {
    let expected_configuration_pid = match read.pid {
        LivePid::ManifoldAbsolutePressure => Some(0x4F),
        LivePid::MassAirFlow => Some(0x50),
        _ => None,
    };
    let scale_verified = expected_configuration_pid.is_some_and(|configuration_pid| {
        let Some(evidence) = evidence else {
            return false;
        };
        evidence.len() == read.readings.len()
            && read.readings.iter().all(|reading| {
                evidence
                    .iter()
                    .filter(|item| item.source == reading.source)
                    .count()
                    == 1
            })
            && evidence.iter().all(|item| {
                item.configuration_pid == configuration_pid
                    && read
                        .readings
                        .iter()
                        .any(|reading| reading.source == item.source)
            })
    });
    if read.pid.requires_verified_ecu_scale() && !scale_verified {
        return vec![LiveDisplayRow {
            source: String::new(),
            value: String::new(),
            unit: String::new(),
            payload: &[],
            kind: LiveDisplayKind::UnverifiedScale,
        }];
    }
    let unit = preferred_live_unit(read.pid, preferences);
    let mut rows = Vec::new();
    if read.readings.is_empty() {
        rows.push(LiveDisplayRow {
            source: String::new(),
            value: String::new(),
            unit: String::new(),
            payload: &[],
            kind: LiveDisplayKind::NoValidatedReadings,
        });
    }
    for reading in &read.readings {
        let source = source_text(reading.source);
        if let Some(value) = live_display_sample_with_scale(
            read.pid,
            reading.value.value,
            reading.value.unit,
            unit,
            scale_verified,
        ) {
            let kind = if read.pid.requires_verified_ecu_scale() {
                match evidence
                    .and_then(|items| items.iter().find(|item| item.source == reading.source))
                    .map(|item| item.evidence)
                {
                    Some(LiveScaleEvidenceKind::ExplicitConfiguration(_)) => {
                        LiveDisplayKind::ConfiguredValue
                    }
                    Some(LiveScaleEvidenceKind::ReportedUnsupported) => {
                        LiveDisplayKind::ReportedStandardValue
                    }
                    None => LiveDisplayKind::UnverifiedScale,
                }
            } else {
                LiveDisplayKind::Value
            };
            rows.push(LiveDisplayRow {
                source,
                value: value.value.to_string(),
                unit: unit.as_str().to_string(),
                payload: &reading.payload,
                kind,
            });
        } else {
            rows.push(LiveDisplayRow {
                source,
                value: String::new(),
                unit: String::new(),
                payload: &[],
                kind: LiveDisplayKind::InvalidMeasurement,
            });
        }
    }
    for &source in &read.missing_sources {
        rows.push(LiveDisplayRow {
            source: source_text(source),
            value: String::new(),
            unit: String::new(),
            payload: &[],
            kind: LiveDisplayKind::NoReply,
        });
    }
    rows
}

#[cfg(test)]
fn format_live_read(read: &LiveRead, preferences: UnitPreferences) -> String {
    let label = match read.pid {
        LivePid::EngineLoad => "Engine load",
        LivePid::CoolantTemperature => "Coolant temperature",
        LivePid::ManifoldAbsolutePressure => "Intake manifold absolute pressure",
        LivePid::EngineSpeed => "Engine speed",
        LivePid::VehicleSpeed => "Vehicle speed",
        LivePid::IntakeAirTemperature => "Intake air temperature",
        LivePid::MassAirFlow => "Mass air flow",
        LivePid::ThrottlePosition => "Throttle position",
    };
    if read.pid.requires_verified_ecu_scale() {
        return format!("{label} — unavailable: per-ECU scale has not been verified");
    }
    let mut lines = vec![format!("{label} — observed responses")];
    for row in live_display_rows(read, preferences) {
        match row.kind {
            LiveDisplayKind::NoValidatedReadings => {
                lines.push("No validated ECU readings".into());
            }
            LiveDisplayKind::Value => {
                lines.push(format!("{}: {} {}", row.source, row.value, row.unit));
            }
            LiveDisplayKind::ConfiguredValue => {
                lines.push(format!(
                    "{}: {} {} (verified ECU-specific scale)",
                    row.source, row.value, row.unit
                ));
            }
            LiveDisplayKind::ReportedStandardValue => {
                lines.push(format!(
                    "{}: {} {} (configuration PID reported unsupported; standard scale used)",
                    row.source, row.value, row.unit
                ));
            }
            LiveDisplayKind::InvalidMeasurement => {
                lines.push(format!("{}: invalid measurement", row.source));
            }
            LiveDisplayKind::NoReply => lines.push(format!("{}: no reply", row.source)),
            LiveDisplayKind::UnverifiedScale => {
                lines.push(
                    "Measurement unavailable until its ECU-specific scale is verified".into(),
                );
            }
        }
    }
    lines.join("\n")
}

const SENSOR_OPTIONS: [(&str, LivePid); 8] = [
    ("Load", LivePid::EngineLoad),
    ("Coolant", LivePid::CoolantTemperature),
    ("RPM", LivePid::EngineSpeed),
    ("Speed", LivePid::VehicleSpeed),
    ("Intake air temperature", LivePid::IntakeAirTemperature),
    (
        "Intake manifold absolute pressure",
        LivePid::ManifoldAbsolutePressure,
    ),
    ("Mass air flow", LivePid::MassAirFlow),
    ("Throttle position", LivePid::ThrottlePosition),
];

pub(crate) fn supported_live_pids(snapshot: &CapabilitySnapshot) -> Vec<LivePid> {
    SENSOR_OPTIONS
        .into_iter()
        .map(|(_, pid)| pid)
        .filter(|&pid| snapshot.supports_live(pid) || snapshot.supports_configured_live(pid))
        .collect()
}

/// One-based selector index. Zero keeps the read button disabled.
pub(crate) fn live_code_index(snapshot: Option<&CapabilitySnapshot>, code: &str) -> i32 {
    if code.len() != 4 {
        return 0;
    }
    snapshot.map_or(0, |snapshot| {
        pid_code_index(&supported_live_pids(snapshot), code)
    })
}

pub(crate) fn pid_code_index(pids: &[LivePid], code: &str) -> i32 {
    pids.iter()
        .position(|pid| pid.matches_read_code(code))
        .and_then(|index| i32::try_from(index + 1).ok())
        .unwrap_or_default()
}

pub(crate) fn live_pid_at(snapshot: &CapabilitySnapshot, index: i32) -> Option<LivePid> {
    usize::try_from(index)
        .ok()
        .and_then(|index| supported_live_pids(snapshot).get(index).copied())
}

pub(crate) fn observed_capability_rows(snapshot: &CapabilitySnapshot) -> Vec<CapabilityDetailRow> {
    capability_detail_rows(snapshot, false)
}

pub(super) fn chart_number(value: f32, unit: Unit) -> String {
    // Keep the precision of fractional PID readings shown in the live row.
    // In particular, a small configured flow must not become a genuine zero.
    if value.fract() != 0.0 && matches!(unit, Unit::RPM | Unit::GramsPerSecond | Unit::KiloPascal) {
        return value.to_string();
    }
    format!("{value:.1}")
}

pub(crate) struct ChartPlot {
    pub commands: String,
    pub ticks: [String; 3],
    pub heights: Vec<Option<f32>>,
}

// Keep the familiar three decimals for ordinary measurements. For a very
// small interval, neighbouring limits still need distinct, ordered labels.
pub(crate) fn chart_label(value: f64, step: f64) -> String {
    if value == 0. {
        return "0".into();
    }
    if (step > 0. && step < 1e-8) || value.abs() >= 1e7 || value.abs() < 0.001 {
        let digits = if step > 0. && step < value.abs() * 0.001 {
            9
        } else {
            3
        };
        return format!("{value:.digits$e}");
    }
    let digits = if step == 0. {
        3
    } else {
        (-step.log10().floor()).clamp(3., 8.) as usize
    };
    let text = format!("{value:.digits$}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

fn chart_plot(samples: &[Option<LiveHistorySample>]) -> Option<ChartPlot> {
    chart_slots(samples.iter().map(|sample| sample.map(|item| item.value)))
}

/// Each position is a measurement or an explicit gap. A gap must
/// start a new subpath, and a point without neighbours still needs a mark.
pub(crate) fn chart_slots(
    values: impl ExactSizeIterator<Item = Option<f32>> + Clone,
) -> Option<ChartPlot> {
    use std::fmt::Write;

    let count = values.len();
    let mut measured = values.clone().flatten();
    let first = f64::from(measured.next()?);
    if !first.is_finite() {
        return None;
    }
    let (minimum, maximum) = measured.try_fold((first, first), |(low, high), sample| {
        let value = f64::from(sample);
        value
            .is_finite()
            .then_some((low.min(value), high.max(value)))
    })?;
    let span = maximum - minimum;
    let padding = if span == 0.0 {
        (minimum.abs() * 0.05).max(0.1)
    } else {
        span * 0.05
    };
    let lower = minimum - padding;
    let range = (maximum + padding) - lower;
    let plot_width = 96.0;
    let plot_height = 92.0;
    let plot_left = 2.0;
    let plot_bottom = 96.0;
    // The line retains its original padding. Place the outer guides at
    // the observed extrema. A constant trace stays on the middle guide.
    let (low, high) = if span == 0. {
        (minimum - padding, maximum + padding)
    } else {
        (minimum, maximum)
    };
    let ticks = [high, (high + low) / 2., low].map(|value| chart_label(value, (high - low) / 2.));
    let point = |index: usize, value: f32| {
        let x = if count == 1 {
            50.0
        } else {
            plot_left + (index as f64 / (count - 1) as f64) * plot_width
        };
        let y = plot_bottom - ((f64::from(value) - lower) / range) * plot_height;
        (x, y)
    };

    let mut commands = String::new();
    let mut heights = Vec::with_capacity(count);
    let mut connected = false;
    let mut positions = values.enumerate().peekable();
    while let Some((index, value)) = positions.next() {
        let Some(value) = value else {
            heights.push(None);
            connected = false;
            continue;
        };
        let (x, y) = point(index, value);
        heights.push(Some(y as f32));
        if !commands.is_empty() {
            commands.push(' ');
        }
        if connected {
            write!(commands, "L {x:.2} {y:.2}").ok()?;
        } else if positions.peek().is_some_and(|(_, next)| next.is_some()) {
            write!(commands, "M {x:.2} {y:.2}").ok()?;
        } else {
            // Neighbouring isolated marks must not touch in a dense series.
            let half_width = (0.5 * plot_width / count as f64).min(1.5);
            write!(
                commands,
                "M {:.2} {:.2} L {:.2} {:.2} M {:.2} {:.2} L {:.2} {:.2}",
                x - half_width,
                y,
                x + half_width,
                y,
                x,
                y - 1.5,
                x,
                y + 1.5,
            )
            .ok()?;
        }
        connected = true;
    }
    Some(ChartPlot {
        commands,
        ticks,
        heights,
    })
}

pub(crate) struct LiveChartSeries {
    pub observed_at: std::time::Instant,
    pub source: String,
    pub sample_count: String,
    pub elapsed_span_value: String,
    pub elapsed_span_unit: String,
    pub sample_singular: bool,
    pub gap_count: usize,
    pub ends_in_gap: bool,
    pub minimum: String,
    pub maximum: String,
    pub latest: String,
    pub unit: String,
    pub age_seconds: String,
    pub age_singular: bool,
    pub commands: String,
    pub heights: Vec<Option<f32>>,
    pub samples: Vec<Option<LiveHistorySample>>,
    pub ticks: [String; 3],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LiveChartInstruction {
    SelectMeasurement,
    NoSuccessfulReads,
    TrendAvailable,
}

pub(crate) struct LiveChartView {
    pub instruction: LiveChartInstruction,
    pub capacity_reached: bool,
    pub conversion_failed: bool,
    pub series: Vec<LiveChartSeries>,
}

/// LiveHistory's private positions only admit scale-sensitive samples
/// through record_configured, after matching evidence for each ECU. A raw
/// scalar or a replay row must not enter this path.
pub(super) fn history_samples(
    series: &LiveHistorySeries,
    preferences: UnitPreferences,
) -> Option<Vec<Option<LiveHistorySample>>> {
    let pid = series.pid;
    let target = preferred_live_unit(pid, preferences);
    series
        .positions()
        .map(|position| {
            let Some(sample) = position else {
                return Some(None);
            };
            let value = live_display_sample_with_scale(
                pid,
                sample.value,
                sample.unit,
                target,
                pid.requires_verified_ecu_scale(),
            )?;
            Some(Some(LiveHistorySample {
                observed_at: sample.observed_at,
                value: value.value,
                unit: value.unit,
            }))
        })
        .collect()
}

/// Builds independent, truthful line plots and accessible text for explicit reads.
pub(crate) fn observed_live_chart(
    history: &LiveHistory,
    pid: Option<LivePid>,
    now: std::time::Instant,
    preferences: UnitPreferences,
) -> LiveChartView {
    let Some(pid) = pid else {
        return LiveChartView {
            instruction: LiveChartInstruction::SelectMeasurement,
            capacity_reached: false,
            conversion_failed: false,
            series: Vec::new(),
        };
    };

    let mut chart_series = Vec::new();
    let mut conversion_failed = false;
    for series in history.series_for(pid) {
        let Some(samples) = history_samples(series, preferences) else {
            conversion_failed = true;
            continue;
        };
        let Some(latest) = samples.iter().rev().flatten().next() else {
            continue;
        };
        let Some(first) = samples.iter().flatten().next() else {
            continue;
        };
        let elapsed_span = latest
            .observed_at
            .saturating_duration_since(first.observed_at);
        let (elapsed_span_value, elapsed_span_unit) =
            if elapsed_span >= std::time::Duration::from_secs(1) {
                (format!("{:.3}", elapsed_span.as_secs_f64()), "s")
            } else {
                (format!("{:.3}", elapsed_span.as_secs_f64() * 1_000.0), "ms")
            };
        let (minimum, maximum, count) = samples.iter().flatten().fold(
            (latest.value, latest.value, 0usize),
            |(minimum, maximum, count), sample| {
                (
                    minimum.min(sample.value),
                    maximum.max(sample.value),
                    count + 1,
                )
            },
        );
        let age = now.saturating_duration_since(latest.observed_at).as_secs();
        let unit = latest.unit.as_str();
        let Some(plot) = chart_plot(&samples) else {
            continue;
        };
        chart_series.push(LiveChartSeries {
            observed_at: latest.observed_at,
            source: source_text(series.source),
            sample_count: count.to_string(),
            elapsed_span_value,
            elapsed_span_unit: elapsed_span_unit.to_owned(),
            sample_singular: count == 1,
            gap_count: samples.len() - count,
            ends_in_gap: matches!(samples.last(), Some(None)),
            minimum: chart_number(minimum, latest.unit),
            maximum: chart_number(maximum, latest.unit),
            latest: chart_number(latest.value, latest.unit),
            unit: unit.to_string(),
            age_seconds: age.to_string(),
            age_singular: age == 1,
            commands: plot.commands,
            heights: plot.heights,
            samples,
            ticks: plot.ticks,
        });
    }
    let instruction = if chart_series.is_empty() {
        LiveChartInstruction::NoSuccessfulReads
    } else {
        LiveChartInstruction::TrendAvailable
    };
    LiveChartView {
        instruction,
        capacity_reached: history.capacity_reached(),
        conversion_failed,
        series: chart_series,
    }
}

#[cfg(test)]
pub(crate) fn observed_dtc_detail(read: &DtcRead) -> String {
    format!(
        "OBSERVED RESPONSE — not a complete vehicle health report\n{}",
        format_dtc_read(read)
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReadinessDisplayStatus {
    Observed,
    NoData,
    Unsupported,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReadinessDisplayKind {
    NoValidatedReplies,
    EcuSummary,
    Monitor,
    NoReply,
    PidUnsupported,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReadinessMonitorName {
    Components,
    FuelSystem,
    Misfire,
    EgrVvtSystem,
    OxygenSensorHeater,
    OxygenSensor,
    GasolineParticulateFilter,
    SecondaryAirSystem,
    EvaporativeSystem,
    HeatedCatalyst,
    Catalyst,
    ParticulateMatterFilter,
    ExhaustGasSensor,
    Reserved,
    BoostPressure,
    NoxScrMonitor,
    NmhcCatalyst,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ReadinessDisplayRow {
    pub payload: String,
    pub source: String,
    pub dtc_count: String,
    pub mil_on: bool,
    pub monitor: ReadinessMonitorName,
    pub availability: MonitorAvailability,
    pub completeness: MonitorCompleteness,
    pub kind: ReadinessDisplayKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ReadinessDisplay {
    pub status: ReadinessDisplayStatus,
    pub rows: Vec<ReadinessDisplayRow>,
}

fn readiness_monitor_name(name: &str) -> ReadinessMonitorName {
    match name {
        "Components" => ReadinessMonitorName::Components,
        "Fuel System" => ReadinessMonitorName::FuelSystem,
        "Misfire" => ReadinessMonitorName::Misfire,
        "EGR and/or VVT System" => ReadinessMonitorName::EgrVvtSystem,
        "Oxygen Sensor Heater" => ReadinessMonitorName::OxygenSensorHeater,
        "Oxygen Sensor" => ReadinessMonitorName::OxygenSensor,
        "Gasoline Particulate Filter" => ReadinessMonitorName::GasolineParticulateFilter,
        "Secondary Air System" => ReadinessMonitorName::SecondaryAirSystem,
        "Evaporative System" => ReadinessMonitorName::EvaporativeSystem,
        "Heated Catalyst" => ReadinessMonitorName::HeatedCatalyst,
        "Catalyst" => ReadinessMonitorName::Catalyst,
        "PM filter monitoring" => ReadinessMonitorName::ParticulateMatterFilter,
        "Exhaust Gas Sensor" => ReadinessMonitorName::ExhaustGasSensor,
        "Reserved" => ReadinessMonitorName::Reserved,
        "Boost Pressure" => ReadinessMonitorName::BoostPressure,
        "NOx/SCR Monitor" => ReadinessMonitorName::NoxScrMonitor,
        "NMHC Catalyst" => ReadinessMonitorName::NmhcCatalyst,
        _ => ReadinessMonitorName::Unknown,
    }
}

pub(crate) fn readiness_display(read: &ReadinessRead) -> ReadinessDisplay {
    let status = match read.status {
        ReadinessReadStatus::Observed => ReadinessDisplayStatus::Observed,
        ReadinessReadStatus::NoData => ReadinessDisplayStatus::NoData,
        ReadinessReadStatus::Unsupported => ReadinessDisplayStatus::Unsupported,
    };
    let mut rows = Vec::new();
    if read.replies.is_empty() && read.status == ReadinessReadStatus::Observed {
        rows.push(ReadinessDisplayRow {
            source: String::new(),
            dtc_count: String::new(),
            mil_on: false,
            monitor: ReadinessMonitorName::Unknown,
            availability: MonitorAvailability::Unknown,
            completeness: MonitorCompleteness::Unknown,
            payload: String::new(),
            kind: ReadinessDisplayKind::NoValidatedReplies,
        });
    }
    for reply in &read.replies {
        rows.push(ReadinessDisplayRow {
            source: source_text(reply.source),
            dtc_count: reply.reported_dtc_count.to_string(),
            mil_on: reply.mil_on,
            monitor: ReadinessMonitorName::Unknown,
            availability: MonitorAvailability::Unknown,
            completeness: MonitorCompleteness::Unknown,
            payload: payload_text(&reply.raw_payload),
            kind: ReadinessDisplayKind::EcuSummary,
        });
        rows.extend(reply.monitors.iter().map(|monitor| ReadinessDisplayRow {
            source: source_text(reply.source),
            dtc_count: String::new(),
            mil_on: false,
            monitor: readiness_monitor_name(monitor.name),
            availability: monitor.availability,
            completeness: monitor.completeness,
            payload: String::new(),
            kind: ReadinessDisplayKind::Monitor,
        }));
    }
    rows.extend(
        read.missing_sources
            .iter()
            .map(|&source| ReadinessDisplayRow {
                source: source_text(source),
                dtc_count: String::new(),
                mil_on: false,
                monitor: ReadinessMonitorName::Unknown,
                availability: MonitorAvailability::Unknown,
                completeness: MonitorCompleteness::Unknown,
                payload: String::new(),
                kind: ReadinessDisplayKind::NoReply,
            }),
    );
    rows.extend(
        read.unsupported_sources
            .iter()
            .map(|&source| ReadinessDisplayRow {
                source: source_text(source),
                dtc_count: String::new(),
                mil_on: false,
                monitor: ReadinessMonitorName::Unknown,
                availability: MonitorAvailability::Unknown,
                completeness: MonitorCompleteness::Unknown,
                payload: String::new(),
                kind: ReadinessDisplayKind::PidUnsupported,
            }),
    );
    ReadinessDisplay { status, rows }
}

#[derive(Clone)]
pub(crate) struct SensorChoice {
    pub pid: LivePid,
    pub support_rows: Vec<CapabilitySupportRow>,
}

fn sensor_choices(snapshot: &CapabilitySnapshot) -> Vec<SensorChoice> {
    supported_live_pids(snapshot)
        .into_iter()
        .map(|pid| {
            let support_rows = snapshot
                .sources()
                .map(|source| CapabilitySupportRow {
                    source: source_text(source),
                    status: support_status(snapshot.reported_support(source, pid)),
                })
                .collect();
            SensorChoice { pid, support_rows }
        })
        .collect()
}

pub(crate) fn synthetic_sensor_choices() -> Vec<SensorChoice> {
    synthetic_capability_snapshot()
        .map(|snapshot| sensor_choices(&snapshot))
        .unwrap_or_default()
}

fn capability_detail_rows(
    snapshot: &CapabilitySnapshot,
    synthetic: bool,
) -> Vec<CapabilityDetailRow> {
    let heading = if synthetic {
        CapabilityDetailKind::SyntheticHeading
    } else {
        CapabilityDetailKind::ObservedHeading
    };
    let mut rows = vec![CapabilityDetailRow {
        kind: heading,
        source: String::new(),
        protocol_number: -1,
        pid: CapabilityPidName::Readiness,
        status: CapabilitySupportStatus::Unknown,
    }];
    rows.push(CapabilityDetailRow {
        kind: CapabilityDetailKind::Protocol,
        source: String::new(),
        protocol_number: i32::from(snapshot.protocol as u8),
        pid: CapabilityPidName::Readiness,
        status: CapabilitySupportStatus::Unknown,
    });
    if snapshot.protocol.can_parameters().is_none() {
        rows.push(CapabilityDetailRow {
            kind: CapabilityDetailKind::UnsupportedProtocol,
            source: String::new(),
            protocol_number: -1,
            pid: CapabilityPidName::Readiness,
            status: CapabilitySupportStatus::Unknown,
        });
    }
    for source in snapshot.sources() {
        rows.push(CapabilityDetailRow {
            kind: CapabilityDetailKind::EcuSupport,
            source: source_text(source),
            protocol_number: -1,
            pid: CapabilityPidName::Readiness,
            status: support_status(snapshot.reported_pid_support(source, 0x01)),
        });
        for (_, pid) in SENSOR_OPTIONS {
            rows.push(CapabilityDetailRow {
                kind: CapabilityDetailKind::EcuSupport,
                source: source_text(source),
                protocol_number: -1,
                pid: capability_pid_name(pid),
                status: support_status_for_pid(pid, snapshot.reported_support(source, pid)),
            });
        }
    }
    rows
}

fn capability_pid_name(pid: LivePid) -> CapabilityPidName {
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

fn support_status(status: PidSupport) -> CapabilitySupportStatus {
    match status {
        PidSupport::ReportedSupported => CapabilitySupportStatus::Supported,
        PidSupport::ReportedUnsupported => CapabilitySupportStatus::Unsupported,
        PidSupport::Unknown => CapabilitySupportStatus::Unknown,
    }
}

fn support_status_for_pid(pid: LivePid, status: PidSupport) -> CapabilitySupportStatus {
    match (pid.requires_verified_ecu_scale(), status) {
        (true, PidSupport::ReportedSupported) => CapabilitySupportStatus::ScaleUnverified,
        (_, status) => support_status(status),
    }
}

pub(crate) fn synthetic_capability_rows() -> Vec<CapabilityDetailRow> {
    match synthetic_capability_snapshot() {
        Ok(snapshot) => capability_detail_rows(&snapshot, true),
        Err(_) => vec![CapabilityDetailRow {
            kind: CapabilityDetailKind::SyntheticFixtureError,
            source: String::new(),
            protocol_number: -1,
            pid: CapabilityPidName::Readiness,
            status: CapabilitySupportStatus::Unknown,
        }],
    }
}

fn synthetic_capability_snapshot() -> Result<CapabilitySnapshot, obdium::protocol::ProtocolError> {
    let raw = "7E8 06 41 00 00 3B 80 00\r7E9 06 41 00 00 08 00 00";
    CapabilitySnapshot::from_offline_automatic_probe("A6", raw)
}

pub(crate) fn synthetic_diagnostic_preview() -> LiveRead {
    // Static fixture, not a sample from the demo worker or a physical ECU.
    LiveRead {
        pid: LivePid::VehicleSpeed,
        readings: vec![EcuLiveReading {
            source: EcuSource::Can11(0x7E8),
            value: Scalar::new(0.0, Unit::KilometersPerHour, None),
            payload: vec![0x41, 0x0D, 0],
        }],
        missing_sources: vec![EcuSource::Can11(0x7E9)],
    }
}

/// Explicit, static fixtures only. Selecting a category never dispatches a request.
pub(crate) fn synthetic_dtc_read(active: bool, index: i32) -> Option<DtcRead> {
    if !active {
        return None;
    }
    let (service, raw, missing_sources) = match index {
        0 => (
            DtcService::Confirmed,
            "7E8 04 43 01 14 3C",
            vec![EcuSource::Can11(0x7E9)],
        ),
        1 => (
            DtcService::Pending,
            "7E8 02 47 00\r7E9 04 47 01 14 3C",
            Vec::new(),
        ),
        2 => (
            DtcService::Permanent,
            "7E9 02 4A 00",
            vec![EcuSource::Can11(0x7E8)],
        ),
        _ => return None,
    };
    let replies = decode_elm_dtc_transaction(raw, service).ok()?;
    Some(DtcRead::from_can(service, replies, missing_sources))
}

#[cfg(test)]
pub(crate) fn synthetic_dtc_detail(active: bool, index: i32) -> String {
    let Some(read) = synthetic_dtc_read(active, index) else {
        return String::new();
    };
    format!(
        "SYNTHETIC EXAMPLE — not vehicle data\n{}",
        format_dtc_read(&read),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use obdium::custom_pid::{CustomPidDefinition, CustomPidEcuReply, CustomPidReadStatus};
    use obdium::diagnostics::decode_can_dtc_payload;
    use obdium::dtc_transaction::EcuDtcReply;

    #[test]
    fn custom_pid_rows_preserve_values_negative_responses_and_missing_ecus() {
        let definition = CustomPidDefinition::new(
            "Oil temperature",
            "F40D",
            1,
            "A - 40",
            "°C",
            "Workshop manual p. 12",
        )
        .expect("valid custom PID definition");
        let read = CustomPidRead {
            definition,
            status: CustomPidReadStatus::Observed,
            replies: vec![
                CustomPidEcuReply {
                    source: EcuSource::Can11(0x7E8),
                    status: CustomPidEcuStatus::Value(obdium::custom_pid::CustomPidMeasurement {
                        value: 0.0,
                        unit: Unit::Celsius,
                    }),
                    payload: vec![0x62, 0xF4, 0x0D, 0x28],
                },
                CustomPidEcuReply {
                    source: EcuSource::Can11(0x7E9),
                    status: CustomPidEcuStatus::NegativeResponse { code: 0x31 },
                    payload: vec![0x7F, 0x22, 0x31],
                },
            ],
            missing_sources: vec![EcuSource::Can11(0x7EA)],
        };

        let rows = custom_pid_display_rows(&read, UnitPreferences::default());
        assert!(rows[0].equivalent_value.is_empty() && rows[0].equivalent_unit.is_empty());
        let mut preferred = UnitPreferences::default();
        preferred.set_temp(Unit::Fahrenheit);
        let converted = custom_pid_display_rows(&read, preferred);
        assert_eq!(converted[0].equivalent_value, "32");
        assert_eq!(converted[0].equivalent_unit, "°F");
        assert_eq!(converted[0].value, "0");
        assert_eq!(converted[0].unit, "°C");
        assert_eq!(converted[0].payload, "62 F4 0D 28");
        assert!(converted[1..]
            .iter()
            .all(|row| row.equivalent_unit.is_empty() && row.equivalent_value.is_empty()));
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].source, "CAN 7E8");
        assert_eq!(rows[0].value, "0");
        assert_eq!(rows[0].unit, "°C");
        assert_eq!(rows[0].payload, "62 F4 0D 28");
        assert_eq!(rows[0].kind, CustomPidDisplayKind::Value);
        assert_eq!(rows[1].source, "CAN 7E9");
        assert_eq!(rows[1].negative_response, "31");
        assert_eq!(rows[1].payload, "7F 22 31");
        assert_eq!(rows[1].kind, CustomPidDisplayKind::NegativeResponse);
        assert_eq!(rows[2].source, "CAN 7EA");
        assert_eq!(rows[2].kind, CustomPidDisplayKind::NoReply);
        assert!(rows[2].value.is_empty());
    }

    #[test]
    fn custom_display_keeps_extreme_values_and_reports_unavailable_equivalents() {
        let definition =
            CustomPidDefinition::new("Gauge", "F40D", 1, "A", "PSI", "Synthetic").unwrap();
        let mut preferred = UnitPreferences::default();
        preferred.set_pressure(Unit::Pascal);
        for (original, equivalent) in [
            (1.0, "6894.757293"),
            (1e-50, "6.894757e-47"),
            (1e90, "6.894757e93"),
            (f64::MAX, ""),
        ] {
            let read = CustomPidRead {
                definition: definition.clone(),
                status: CustomPidReadStatus::Observed,
                replies: vec![CustomPidEcuReply {
                    source: EcuSource::Can11(0x7E8),
                    status: CustomPidEcuStatus::Value(obdium::custom_pid::CustomPidMeasurement {
                        value: original,
                        unit: Unit::PSI,
                    }),
                    payload: vec![0x62, 0xF4, 0x0D, 1],
                }],
                missing_sources: vec![],
            };
            let rows = custom_pid_display_rows(&read, preferred);
            assert_eq!(rows[0].value, original.to_string());
            assert_eq!(rows[0].unit, "PSI");
            assert_eq!(rows[0].equivalent_unit, "Pa");
            assert_eq!(rows[0].equivalent_value, equivalent);
        }
    }

    #[test]
    fn inconsistent_custom_results_never_borrow_the_unit_of_a_different_definition() {
        let read = CustomPidRead {
            definition: CustomPidDefinition::new("Pressure", "F40D", 1, "A", "kPa", "Synthetic")
                .unwrap(),
            status: CustomPidReadStatus::Observed,
            replies: [
                (0x7E8, 1.0, Unit::Celsius),
                (0x7E9, f64::INFINITY, Unit::KiloPascal),
            ]
            .into_iter()
            .map(|(id, value, unit)| CustomPidEcuReply {
                source: EcuSource::Can11(id),
                status: CustomPidEcuStatus::Value(obdium::custom_pid::CustomPidMeasurement {
                    value,
                    unit,
                }),
                payload: vec![0x62, 0xF4, 0x0D, 1],
            })
            .collect(),
            missing_sources: vec![],
        };
        let rows = custom_pid_display_rows(&read, UnitPreferences::default());
        assert_eq!(rows.len(), 2);
        for row in rows {
            assert_eq!(row.kind, CustomPidDisplayKind::InvalidMeasurement);
            assert!(row.value.is_empty() && row.unit.is_empty());
            assert!(row.equivalent_value.is_empty() && row.equivalent_unit.is_empty());
        }
    }

    #[test]
    fn synthetic_preview_preserves_zero_and_missing_sources() {
        let text = format_live_read(&synthetic_diagnostic_preview(), UnitPreferences::default());
        assert!(text.contains("Vehicle speed"));
        assert!(text.contains("CAN 7E8: 0 km/h"));
        assert!(text.contains("CAN 7E9: no reply"));
    }

    #[test]
    fn synthetic_capabilities_distinguish_ecus_without_claiming_liveness() {
        let rows = synthetic_capability_rows();
        assert_eq!(rows.len(), 20);
        assert_eq!(rows[0].kind, CapabilityDetailKind::SyntheticHeading);
        assert_eq!(rows[1].kind, CapabilityDetailKind::Protocol);
        assert_eq!(rows[1].protocol_number, 6);
        assert!(rows.iter().any(|row| {
            row.kind == CapabilityDetailKind::EcuSupport
                && row.source == "CAN 7E8"
                && row.pid == CapabilityPidName::EngineSpeed
                && row.status == CapabilitySupportStatus::Supported
        }));
        assert!(rows.iter().any(|row| {
            row.kind == CapabilityDetailKind::EcuSupport
                && row.source == "CAN 7E8"
                && row.pid == CapabilityPidName::EngineLoad
                && row.status == CapabilitySupportStatus::Unsupported
        }));
        assert!(rows.iter().any(|row| {
            row.kind == CapabilityDetailKind::EcuSupport
                && row.source == "CAN 7E8"
                && row.pid == CapabilityPidName::CoolantTemperature
                && row.status == CapabilitySupportStatus::Unsupported
        }));
        assert!(rows.iter().any(|row| {
            row.kind == CapabilityDetailKind::EcuSupport
                && row.source == "CAN 7E9"
                && row.pid == CapabilityPidName::EngineSpeed
                && row.status == CapabilitySupportStatus::Unsupported
        }));
        assert!(rows.iter().any(|row| {
            row.kind == CapabilityDetailKind::EcuSupport
                && row.source == "CAN 7E9"
                && row.pid == CapabilityPidName::VehicleSpeed
                && row.status == CapabilitySupportStatus::Supported
        }));
        let scale_probe =
            CapabilitySnapshot::from_offline_automatic_probe("A6", "7E8 06 41 00 00 23 80 00")
                .unwrap();
        let scale_rows = observed_capability_rows(&scale_probe);
        for pid in [
            CapabilityPidName::ManifoldAbsolutePressure,
            CapabilityPidName::MassAirFlow,
        ] {
            assert!(scale_rows.iter().any(|row| {
                row.kind == CapabilityDetailKind::EcuSupport
                    && row.source == "CAN 7E8"
                    && row.pid == pid
                    && row.status == CapabilitySupportStatus::ScaleUnverified
            }));
        }
        assert!(!rows.iter().any(|row| row.source == "CAN 7EA"));
    }

    #[test]
    fn unknown_capability_evidence_stays_unknown() {
        assert_eq!(
            support_status(PidSupport::Unknown),
            CapabilitySupportStatus::Unknown
        );
    }

    #[test]
    fn selector_lists_only_reported_supported_native_measurements() {
        let choices = synthetic_sensor_choices();
        let pids: Vec<_> = choices.iter().map(|choice| choice.pid).collect();
        assert_eq!(
            pids,
            [
                LivePid::EngineSpeed,
                LivePid::VehicleSpeed,
                LivePid::IntakeAirTemperature,
                LivePid::ManifoldAbsolutePressure,
                LivePid::MassAirFlow,
                LivePid::ThrottlePosition,
            ]
        );
        assert_eq!(choices[0].support_rows.len(), 2);
        assert_eq!(choices[0].support_rows[0].source, "CAN 7E8");
        assert_eq!(
            choices[0].support_rows[0].status,
            CapabilitySupportStatus::Supported
        );
        assert_eq!(choices[0].support_rows[1].source, "CAN 7E9");
        assert_eq!(
            choices[0].support_rows[1].status,
            CapabilitySupportStatus::Unsupported
        );
        assert_eq!(
            choices[1].support_rows[1].status,
            CapabilitySupportStatus::Supported
        );
        let snapshot = synthetic_capability_snapshot().unwrap();
        assert_eq!(
            live_pid_at(&snapshot, 2),
            Some(LivePid::IntakeAirTemperature)
        );
    }

    #[test]
    fn manual_live_code_selects_only_current_supported_reads() {
        let first = synthetic_capability_snapshot().unwrap();
        let other =
            CapabilitySnapshot::from_offline_automatic_probe("A6", "7E8 06 41 00 00 23 80 00")
                .unwrap();
        assert_eq!(live_code_index(None, "010C"), 0);
        assert_eq!(live_code_index(Some(&first), "010c"), 1);
        assert_eq!(live_code_index(Some(&first), "010F"), 3);
        assert_eq!(live_code_index(Some(&other), "010F"), 1);
        assert_eq!(live_code_index(Some(&other), "010B"), 2);
        assert_eq!(live_code_index(Some(&other), "0110"), 3);
        for code in [
            "", "010C", "010D", "010F ", " 010F", "01 0F", "010F\r", "010F\n04", "０10F", "ATI",
            "04", "0800", "020F", "220F",
        ] {
            assert_eq!(live_code_index(Some(&other), code), 0, "{code:?}");
        }
    }

    #[test]
    fn native_selector_maps_only_reported_supported_can_measurements() {
        let snapshot = synthetic_capability_snapshot().unwrap();
        assert_eq!(
            supported_live_pids(&snapshot),
            [
                LivePid::EngineSpeed,
                LivePid::VehicleSpeed,
                LivePid::IntakeAirTemperature,
                LivePid::ManifoldAbsolutePressure,
                LivePid::MassAirFlow,
                LivePid::ThrottlePosition,
            ]
        );
        assert_eq!(live_pid_at(&snapshot, 0), Some(LivePid::EngineSpeed));
        assert_eq!(live_pid_at(&snapshot, 1), Some(LivePid::VehicleSpeed));
        assert_eq!(
            live_pid_at(&snapshot, 2),
            Some(LivePid::IntakeAirTemperature)
        );
        assert_eq!(
            live_pid_at(&snapshot, 3),
            Some(LivePid::ManifoldAbsolutePressure)
        );
        assert_eq!(live_pid_at(&snapshot, 4), Some(LivePid::MassAirFlow));
        assert_eq!(live_pid_at(&snapshot, 5), Some(LivePid::ThrottlePosition));
        for index in [-1, 6, i32::MAX] {
            assert_eq!(live_pid_at(&snapshot, index), None);
        }
        assert_eq!(
            capability_pid_name(LivePid::EngineSpeed),
            CapabilityPidName::EngineSpeed
        );
    }

    #[test]
    fn native_selector_requires_reported_support_for_each_scale_sensitive_pid() {
        let map_only =
            CapabilitySnapshot::from_offline_automatic_probe("A6", "7E8 06 41 00 00 20 00 00")
                .unwrap();
        assert_eq!(
            supported_live_pids(&map_only),
            [LivePid::ManifoldAbsolutePressure]
        );
        assert!(!supported_live_pids(&map_only).contains(&LivePid::MassAirFlow));

        let maf_only =
            CapabilitySnapshot::from_offline_automatic_probe("A6", "7E8 06 41 00 00 01 00 00")
                .unwrap();
        assert_eq!(supported_live_pids(&maf_only), [LivePid::MassAirFlow]);
        assert!(!supported_live_pids(&maf_only).contains(&LivePid::ManifoldAbsolutePressure));

        let unreported =
            CapabilitySnapshot::from_offline_automatic_probe("A6", "7E8 06 41 00 00 00 00 00")
                .unwrap();
        assert!(supported_live_pids(&unreported).is_empty());
    }

    #[test]
    fn native_selector_offers_reported_scale_sensitive_pids_without_showing_unverified_values() {
        let snapshot =
            CapabilitySnapshot::from_offline_automatic_probe("A6", "7E8 06 41 00 00 23 80 00")
                .unwrap();
        let choices = supported_live_pids(&snapshot);
        assert!(choices.contains(&LivePid::ManifoldAbsolutePressure));
        assert!(choices.contains(&LivePid::MassAirFlow));
        let synthetic = sensor_choices(&snapshot);
        assert_eq!(
            synthetic
                .iter()
                .map(|choice| choice.pid)
                .collect::<Vec<_>>(),
            [
                LivePid::IntakeAirTemperature,
                LivePid::ManifoldAbsolutePressure,
                LivePid::MassAirFlow,
                LivePid::ThrottlePosition,
            ]
        );
        let detail_rows = observed_capability_rows(&snapshot);
        for pid in [LivePid::ManifoldAbsolutePressure, LivePid::MassAirFlow] {
            assert!(detail_rows.iter().any(|row| {
                row.kind == CapabilityDetailKind::EcuSupport
                    && row.source == "CAN 7E8"
                    && row.pid == capability_pid_name(pid)
                    && row.status == CapabilitySupportStatus::ScaleUnverified
            }));

            let unit = pid.canonical_unit();
            let read = LiveRead {
                pid,
                readings: vec![EcuLiveReading {
                    source: EcuSource::Can11(0x7E8),
                    value: Scalar::new(42.0, unit, None),
                    payload: vec![0x41, pid.number(), 42],
                }],
                missing_sources: Vec::new(),
            };
            let display_rows = live_display_rows(&read, UnitPreferences::default());
            assert_eq!(display_rows.len(), 1);
            assert_eq!(display_rows[0].kind, LiveDisplayKind::UnverifiedScale);
            assert!(display_rows[0].value.is_empty() && display_rows[0].unit.is_empty());
        }
    }

    #[test]
    fn native_results_are_marked_as_observations_and_keep_missing_ecus() {
        let snapshot = synthetic_capability_snapshot().unwrap();
        let capabilities = observed_capability_rows(&snapshot);
        assert_eq!(capabilities[0].kind, CapabilityDetailKind::ObservedHeading);
        assert!(capabilities.iter().any(|row| {
            row.kind == CapabilityDetailKind::EcuSupport
                && row.source == "CAN 7E8"
                && row.pid == CapabilityPidName::EngineSpeed
                && row.status == CapabilitySupportStatus::Supported
        }));

        let live = LiveRead {
            pid: LivePid::VehicleSpeed,
            readings: vec![EcuLiveReading {
                source: EcuSource::Can11(0x7E8),
                value: Scalar::new(0.0, Unit::KilometersPerHour, None),
                payload: vec![0x41, 0x0D, 0],
            }],
            missing_sources: vec![EcuSource::Can11(0x7E9)],
        };
        let live_rows = live_display_rows(&live, UnitPreferences::default());
        assert_eq!(live_pid_index(live.pid), 3);
        assert_eq!(live_rows.len(), 2);
        assert_eq!(live_rows[0].kind, LiveDisplayKind::Value);
        assert_eq!(live_rows[0].source, "CAN 7E8");
        assert_eq!(live_rows[0].value, "0");
        assert_eq!(live_rows[0].unit, "km/h");
        assert_eq!(live_rows[1].kind, LiveDisplayKind::NoReply);
        assert_eq!(live_rows[1].source, "CAN 7E9");

        let service = DtcService::Permanent;
        let dtcs = DtcRead::from_can(
            service,
            decode_elm_dtc_transaction("7E9 02 4A 00", service).unwrap(),
            vec![EcuSource::Can11(0x7E8)],
        );
        let dtc_detail = observed_dtc_detail(&dtcs);
        assert!(dtc_detail.starts_with("OBSERVED RESPONSE"));
        assert!(dtc_detail.contains("CAN 7E9: Zero codes reported"));
        assert!(dtc_detail.contains("CAN 7E8: no reply"));
    }

    #[test]
    fn readiness_display_keeps_mil_dtc_and_monitor_states_per_ecu() {
        let read = ReadinessRead {
            status: ReadinessReadStatus::Observed,
            replies: obdium::readiness::decode_can_readiness_transaction(
                "7E8 06 41 01 00 01 01 00",
            )
            .unwrap(),
            missing_sources: vec![EcuSource::Can11(0x7E9)],
            unsupported_sources: vec![EcuSource::Can11(0x7EA)],
        };
        let display = readiness_display(&read);
        assert_eq!(display.status, ReadinessDisplayStatus::Observed);
        assert_eq!(display.rows.len(), 14);
        assert_eq!(display.rows[0].kind, ReadinessDisplayKind::EcuSummary);
        assert_eq!(display.rows[0].source, "CAN 7E8");
        assert_eq!(display.rows[0].dtc_count, "0");
        assert!(!display.rows[0].mil_on);
        assert_eq!(display.rows[3].kind, ReadinessDisplayKind::Monitor);
        assert_eq!(display.rows[3].monitor, ReadinessMonitorName::Misfire);
        assert_eq!(display.rows[3].availability, MonitorAvailability::Supported);
        assert_eq!(display.rows[3].completeness, MonitorCompleteness::Complete);
        assert_eq!(display.rows[12].kind, ReadinessDisplayKind::NoReply);
        assert_eq!(display.rows[12].source, "CAN 7E9");
        assert_eq!(display.rows[13].kind, ReadinessDisplayKind::PidUnsupported);
        assert_eq!(display.rows[13].source, "CAN 7EA");
    }

    #[test]
    fn readiness_evidence_is_exclusive_to_the_responding_ecu_summary() {
        let read = ReadinessRead {
            status: ReadinessReadStatus::Observed,
            replies: obdium::readiness::decode_can_readiness_transaction(
                "7E8 06 41 01 82 01 01 00\r7E9 06 41 01 00 11 00 00",
            )
            .unwrap(),
            missing_sources: vec![EcuSource::Can11(0x7EA)],
            unsupported_sources: vec![EcuSource::Can11(0x7EB)],
        };
        let display = readiness_display(&read);
        assert_eq!(display.rows.len(), 26);
        for (start, source, payload) in [
            (0, "CAN 7E8", "41 01 82 01 01 00"),
            (12, "CAN 7E9", "41 01 00 11 00 00"),
        ] {
            assert_eq!(display.rows[start].payload, payload);
            assert!(display.rows[start..start + 12]
                .iter()
                .all(|row| row.source == source));
        }
        assert!(display
            .rows
            .iter()
            .filter(|row| row.kind != ReadinessDisplayKind::EcuSummary)
            .all(|row| row.payload.is_empty()));
    }

    #[test]
    fn readiness_no_data_has_no_ecu_summary_or_monitor_states() {
        let read = ReadinessRead {
            status: ReadinessReadStatus::NoData,
            replies: Vec::new(),
            missing_sources: vec![EcuSource::Can11(0x7E8)],
            unsupported_sources: Vec::new(),
        };
        let display = readiness_display(&read);
        assert_eq!(display.status, ReadinessDisplayStatus::NoData);
        assert_eq!(display.rows.len(), 1);
        assert_eq!(display.rows[0].kind, ReadinessDisplayKind::NoReply);
        assert_eq!(display.rows[0].source, "CAN 7E8");
        assert_eq!(display.rows[0].dtc_count, "");
        assert!(!display.rows[0].mil_on);
        assert_eq!(display.rows[0].availability, MonitorAvailability::Unknown);
        assert_eq!(display.rows[0].completeness, MonitorCompleteness::Unknown);
    }

    #[test]
    fn readiness_monitor_names_map_to_localizable_variants() {
        for (name, expected) in [
            ("Components", ReadinessMonitorName::Components),
            ("Fuel System", ReadinessMonitorName::FuelSystem),
            ("Misfire", ReadinessMonitorName::Misfire),
            ("EGR and/or VVT System", ReadinessMonitorName::EgrVvtSystem),
            (
                "Oxygen Sensor Heater",
                ReadinessMonitorName::OxygenSensorHeater,
            ),
            ("Oxygen Sensor", ReadinessMonitorName::OxygenSensor),
            (
                "Gasoline Particulate Filter",
                ReadinessMonitorName::GasolineParticulateFilter,
            ),
            (
                "Secondary Air System",
                ReadinessMonitorName::SecondaryAirSystem,
            ),
            (
                "Evaporative System",
                ReadinessMonitorName::EvaporativeSystem,
            ),
            ("Heated Catalyst", ReadinessMonitorName::HeatedCatalyst),
            ("Catalyst", ReadinessMonitorName::Catalyst),
            (
                "PM filter monitoring",
                ReadinessMonitorName::ParticulateMatterFilter,
            ),
            ("Exhaust Gas Sensor", ReadinessMonitorName::ExhaustGasSensor),
            ("Reserved", ReadinessMonitorName::Reserved),
            ("Boost Pressure", ReadinessMonitorName::BoostPressure),
            ("NOx/SCR Monitor", ReadinessMonitorName::NoxScrMonitor),
            ("NMHC Catalyst", ReadinessMonitorName::NmhcCatalyst),
            ("Future monitor", ReadinessMonitorName::Unknown),
        ] {
            assert_eq!(readiness_monitor_name(name), expected, "{name}");
        }
    }

    #[test]
    fn zero_bitmap_offers_no_sensor_choices() {
        let snapshot =
            CapabilitySnapshot::from_offline_automatic_probe("A6", "7E8 06 41 00 00 00 00 00")
                .unwrap();
        assert!(sensor_choices(&snapshot).is_empty());
    }

    #[test]
    fn malformed_offline_probe_cannot_create_capability_evidence() {
        let raw = "7E8 06 41 00 00 18 00 00";
        assert!(CapabilitySnapshot::from_offline_automatic_probe("A0", raw).is_err());
        assert!(CapabilitySnapshot::from_offline_automatic_probe("A7", raw).is_err());
        assert!(CapabilitySnapshot::from_offline_automatic_probe("A6", "").is_err());
    }

    #[test]
    fn live_read_preserves_units_and_ecu_identity() {
        for (pid, unit, value, expected) in [
            (LivePid::EngineLoad, Unit::Percent, 50.0, "50 %"),
            (LivePid::CoolantTemperature, Unit::Celsius, -40.0, "-40 °C"),
            (LivePid::EngineSpeed, Unit::RPM, 1726.0, "1726 RPM"),
            (
                LivePid::VehicleSpeed,
                Unit::KilometersPerHour,
                0.0,
                "0 km/h",
            ),
            (LivePid::IntakeAirTemperature, Unit::Celsius, 24.0, "24 °C"),
            (LivePid::ThrottlePosition, Unit::Percent, 50.0, "50 %"),
        ] {
            let read = LiveRead {
                pid,
                readings: vec![EcuLiveReading {
                    source: EcuSource::Can29(0x18DAF110),
                    value: Scalar::new(value, unit, None),
                    payload: Vec::new(),
                }],
                missing_sources: Vec::new(),
            };
            let rows = live_display_rows(&read, UnitPreferences::default());
            let (expected_value, expected_unit) = expected.split_once(' ').unwrap();
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].kind, LiveDisplayKind::Value);
            assert_eq!(rows[0].source, "CAN 18DAF110");
            assert_eq!(rows[0].value, expected_value);
            assert_eq!(rows[0].unit, expected_unit);
        }
    }

    #[test]
    fn imported_units_apply_to_live_values_and_chart_history() {
        let mut preferences = UnitPreferences::default();
        preferences.set_speed(Unit::MilesPerHour);
        preferences.set_temp(Unit::Fahrenheit);

        let speed_read = LiveRead {
            pid: LivePid::VehicleSpeed,
            readings: vec![EcuLiveReading {
                source: EcuSource::Can11(0x7E8),
                value: Scalar::new(100.0, Unit::KilometersPerHour, None),
                payload: Vec::new(),
            }],
            missing_sources: Vec::new(),
        };
        let speed_rows = live_display_rows(&speed_read, preferences);
        assert!(speed_rows[0].value.starts_with("62."));
        assert_eq!(speed_rows[0].unit, "mph");
        assert_eq!(speed_read.readings[0].value.unit, Unit::KilometersPerHour);

        let temperature_read = LiveRead {
            pid: LivePid::CoolantTemperature,
            readings: vec![EcuLiveReading {
                source: EcuSource::Can11(0x7E8),
                value: Scalar::new(0.0, Unit::Celsius, None),
                payload: Vec::new(),
            }],
            missing_sources: Vec::new(),
        };
        let temperature_rows = live_display_rows(&temperature_read, preferences);
        assert_eq!(temperature_rows[0].value, "32");
        assert_eq!(temperature_rows[0].unit, "°F");

        let start = std::time::Instant::now();
        let mut history = LiveHistory::default();
        let speed_sample = |value| LiveRead {
            pid: LivePid::VehicleSpeed,
            readings: vec![EcuLiveReading {
                source: EcuSource::Can11(0x7E8),
                value: Scalar::new(value, Unit::KilometersPerHour, None),
                payload: Vec::new(),
            }],
            missing_sources: Vec::new(),
        };
        history.record(&speed_sample(0.0), start);
        history.record(
            &speed_sample(100.0),
            start + std::time::Duration::from_secs(1),
        );

        let speed_chart = observed_live_chart(
            &history,
            Some(LivePid::VehicleSpeed),
            start + std::time::Duration::from_secs(2),
            preferences,
        );
        assert_eq!(speed_chart.series[0].minimum, "0.0");
        assert_eq!(speed_chart.series[0].maximum, "62.1");
        assert_eq!(speed_chart.series[0].latest, "62.1");
        assert_eq!(speed_chart.series[0].unit, "mph");

        let temperature_sample = |value| LiveRead {
            pid: LivePid::CoolantTemperature,
            readings: vec![EcuLiveReading {
                source: EcuSource::Can11(0x7E8),
                value: Scalar::new(value, Unit::Celsius, None),
                payload: Vec::new(),
            }],
            missing_sources: Vec::new(),
        };
        history.record(
            &temperature_sample(0.0),
            start + std::time::Duration::from_secs(2),
        );
        history.record(
            &temperature_sample(100.0),
            start + std::time::Duration::from_secs(3),
        );

        let temperature_chart = observed_live_chart(
            &history,
            Some(LivePid::CoolantTemperature),
            start + std::time::Duration::from_secs(4),
            preferences,
        );
        assert_eq!(temperature_chart.series[0].minimum, "32.0");
        assert_eq!(temperature_chart.series[0].maximum, "212.0");
        assert_eq!(temperature_chart.series[0].latest, "212.0");
        assert_eq!(temperature_chart.series[0].unit, "°F");
    }

    #[test]
    fn intake_air_temperature_honors_fahrenheit_rows_and_chart() {
        let mut preferences = UnitPreferences::default();
        preferences.set_temp(Unit::Fahrenheit);
        let intake_air_sample = |value| LiveRead {
            pid: LivePid::IntakeAirTemperature,
            readings: vec![EcuLiveReading {
                source: EcuSource::Can11(0x7E8),
                value: Scalar::new(value, Unit::Celsius, None),
                payload: Vec::new(),
            }],
            missing_sources: vec![EcuSource::Can11(0x7E9)],
        };

        let twenty_celsius = intake_air_sample(20.0);
        let twenty_rows = live_display_rows(&twenty_celsius, preferences);
        assert_eq!(twenty_rows.len(), 2);
        assert_eq!(twenty_rows[0].kind, LiveDisplayKind::Value);
        assert_eq!(twenty_rows[0].source, "CAN 7E8");
        assert_eq!(twenty_rows[0].value, "68");
        assert_eq!(twenty_rows[0].unit, "°F");
        assert_eq!(twenty_rows[1].kind, LiveDisplayKind::NoReply);
        assert_eq!(twenty_rows[1].source, "CAN 7E9");
        assert_eq!(twenty_celsius.readings[0].value.value, 20.0);
        assert_eq!(twenty_celsius.readings[0].value.unit, Unit::Celsius);

        let zero_celsius = intake_air_sample(0.0);
        let zero_rows = live_display_rows(&zero_celsius, preferences);
        assert_eq!(zero_rows[0].kind, LiveDisplayKind::Value);
        assert_eq!(zero_rows[0].value, "32");
        assert_eq!(zero_rows[0].unit, "°F");

        let start = std::time::Instant::now();
        let mut history = LiveHistory::default();
        history.record(&zero_celsius, start);
        history.record(&twenty_celsius, start + std::time::Duration::from_secs(1));

        let samples: Vec<_> = history
            .series_for(LivePid::IntakeAirTemperature)
            .next()
            .expect("IAT history exists")
            .samples()
            .map(|sample| (sample.value, sample.unit))
            .collect();
        assert_eq!(samples, [(0.0, Unit::Celsius), (20.0, Unit::Celsius)]);

        let chart = observed_live_chart(
            &history,
            Some(LivePid::IntakeAirTemperature),
            start + std::time::Duration::from_secs(2),
            preferences,
        );
        assert_eq!(chart.instruction, LiveChartInstruction::TrendAvailable);
        assert!(!chart.conversion_failed);
        assert_eq!(chart.series.len(), 1);
        assert_eq!(chart.series[0].minimum, "32.0");
        assert_eq!(chart.series[0].maximum, "68.0");
        assert_eq!(chart.series[0].latest, "68.0");
        assert_eq!(chart.series[0].unit, "°F");
    }

    #[test]
    fn imported_temperature_units_apply_to_iat_and_chart_history_without_rewriting_samples() {
        let mut preferences = UnitPreferences::default();
        preferences.set_temp(Unit::Fahrenheit);
        let source = EcuSource::Can11(0x7E8);
        let missing_source = EcuSource::Can11(0x7E9);
        let iat_read = LiveRead {
            pid: LivePid::IntakeAirTemperature,
            readings: vec![EcuLiveReading {
                source,
                value: Scalar::new(20.0, Unit::Celsius, None),
                payload: Vec::new(),
            }],
            missing_sources: vec![missing_source],
        };

        let rows = live_display_rows(&iat_read, preferences);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].kind, LiveDisplayKind::Value);
        assert_eq!(rows[0].source, "CAN 7E8");
        assert_eq!(rows[0].value, "68");
        assert_eq!(rows[0].unit, "°F");
        assert_eq!(rows[1].source, "CAN 7E9");
        assert_eq!(rows[1].kind, LiveDisplayKind::NoReply);
        assert!(rows[1].value.is_empty());
        assert_eq!(iat_read.readings[0].value.unit, Unit::Celsius);

        let wrong_unit_read = LiveRead {
            pid: LivePid::IntakeAirTemperature,
            readings: vec![EcuLiveReading {
                source,
                value: Scalar::new(32.0, Unit::Fahrenheit, None),
                payload: Vec::new(),
            }],
            missing_sources: Vec::new(),
        };
        let rows = live_display_rows(&wrong_unit_read, preferences);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].kind, LiveDisplayKind::InvalidMeasurement);
        assert_eq!(rows[0].source, "CAN 7E8");
        assert!(rows[0].value.is_empty());

        let start = std::time::Instant::now();
        let iat_sample = |value| LiveRead {
            pid: LivePid::IntakeAirTemperature,
            readings: vec![EcuLiveReading {
                source,
                value: Scalar::new(value, Unit::Celsius, None),
                payload: Vec::new(),
            }],
            missing_sources: Vec::new(),
        };
        let mut history = LiveHistory::default();
        history.record(&iat_sample(0.0), start);
        history.record(&iat_sample(20.0), start + std::time::Duration::from_secs(1));

        let samples: Vec<_> = history
            .series_for(LivePid::IntakeAirTemperature)
            .next()
            .expect("IAT history series")
            .samples()
            .copied()
            .collect();
        assert_eq!(samples.len(), 2);
        assert_eq!(samples[0].value, 0.0);
        assert_eq!(samples[0].unit, Unit::Celsius);
        assert_eq!(samples[1].value, 20.0);
        assert_eq!(samples[1].unit, Unit::Celsius);

        let chart = observed_live_chart(
            &history,
            Some(LivePid::IntakeAirTemperature),
            start + std::time::Duration::from_secs(2),
            preferences,
        );
        assert_eq!(chart.series.len(), 1);
        assert_eq!(chart.series[0].minimum, "32.0");
        assert_eq!(chart.series[0].maximum, "68.0");
        assert_eq!(chart.series[0].latest, "68.0");
        assert_eq!(chart.series[0].unit, "°F");
    }

    #[test]
    fn imported_units_do_not_mask_wrong_canonical_measurement_units() {
        let mut preferences = UnitPreferences::default();
        preferences.set_speed(Unit::MilesPerHour);
        preferences.set_temp(Unit::Fahrenheit);
        for pid in [LivePid::CoolantTemperature, LivePid::IntakeAirTemperature] {
            let read = LiveRead {
                pid,
                readings: vec![EcuLiveReading {
                    source: EcuSource::Can11(0x7E8),
                    value: Scalar::new(32.0, Unit::Fahrenheit, None),
                    payload: Vec::new(),
                }],
                missing_sources: Vec::new(),
            };

            let rows = live_display_rows(&read, preferences);
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].kind, LiveDisplayKind::InvalidMeasurement);
            assert_eq!(rows[0].source, "CAN 7E8");
            assert!(rows[0].value.is_empty());
            assert!(rows[0].unit.is_empty());
        }
    }

    #[cfg(feature = "test-support")]
    #[test]
    fn verified_map_and_maf_remain_visible_only_in_their_configured_history() {
        let now = std::time::Instant::now();
        for (pid, value, unit) in [
            (LivePid::ManifoldAbsolutePressure, "100.0", "kPa"),
            (LivePid::MassAirFlow, "10.0", "g/s"),
        ] {
            let configured = ConfiguredLiveRead::test_fixture(pid).unwrap();
            let mut history = LiveHistory::default();
            history.record(configured.read(), now);
            let display =
                || observed_live_chart(&history, Some(pid), now, UnitPreferences::default());
            assert!(display().series.is_empty());
            history.record_configured(&configured, now);
            let chart = observed_live_chart(&history, Some(pid), now, UnitPreferences::default());
            assert!(!chart.conversion_failed);
            assert_eq!(chart.series.len(), 1);
            let row = &chart.series[0];
            assert_eq!(row.source, "CAN 7E8");
            assert_eq!(row.latest, value);
            assert_eq!(row.unit, unit);
        }
    }

    #[test]
    fn live_reads_with_unverified_ecu_scale_never_publish_numeric_values() {
        let mut preferences = UnitPreferences::default();
        preferences.set_speed(Unit::MilesPerHour);
        preferences.set_temp(Unit::Fahrenheit);
        for (pid, value, unit) in [
            (LivePid::ManifoldAbsolutePressure, 100.0, Unit::KiloPascal),
            (LivePid::MassAirFlow, 50.0, Unit::GramsPerSecond),
        ] {
            let read = LiveRead {
                pid,
                readings: vec![EcuLiveReading {
                    source: EcuSource::Can11(0x7E8),
                    value: Scalar::new(value, unit, None),
                    payload: Vec::new(),
                }],
                missing_sources: Vec::new(),
            };
            let rows = live_display_rows(&read, preferences);
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].kind, LiveDisplayKind::UnverifiedScale);
            assert!(rows[0].source.is_empty());
            assert!(rows[0].value.is_empty());
            assert!(rows[0].unit.is_empty());
            let detail = format_live_read(&read, preferences);
            assert!(detail.contains("unavailable: per-ECU scale has not been verified"));
            assert!(!detail.contains("100 kPa"));
            assert!(!detail.contains("50 g/s"));
        }
    }

    #[test]
    fn configured_scale_rows_distinguish_ecu_configuration_from_reported_standard_scale() {
        let source = EcuSource::Can11(0x7E8);
        let read = LiveRead {
            pid: LivePid::MassAirFlow,
            readings: vec![EcuLiveReading {
                source,
                value: Scalar::new(10.0, Unit::GramsPerSecond, None),
                payload: vec![0x41, 0x10, 0x19, 0x9A],
            }],
            missing_sources: Vec::new(),
        };
        for (evidence, expected_kind) in [
            (
                LiveScaleEvidenceKind::ExplicitConfiguration([10, 0, 0, 0]),
                LiveDisplayKind::ConfiguredValue,
            ),
            (
                LiveScaleEvidenceKind::ReportedUnsupported,
                LiveDisplayKind::ReportedStandardValue,
            ),
        ] {
            let rows = configured_live_display_rows_with_evidence(
                &read,
                &[obdium::live_data::LiveScaleEvidence {
                    source,
                    configuration_pid: 0x50,
                    evidence,
                }],
                UnitPreferences::default(),
            );
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].kind, expected_kind);
            assert_eq!(rows[0].value, "10");
            assert_eq!(rows[0].unit, "g/s");
        }

        let mismatched_source = configured_live_display_rows_with_evidence(
            &read,
            &[obdium::live_data::LiveScaleEvidence {
                source: EcuSource::Can11(0x7E9),
                configuration_pid: 0x50,
                evidence: LiveScaleEvidenceKind::ExplicitConfiguration([10, 0, 0, 0]),
            }],
            UnitPreferences::default(),
        );
        assert_eq!(mismatched_source[0].kind, LiveDisplayKind::UnverifiedScale);
        assert!(mismatched_source[0].value.is_empty());
    }

    #[test]
    fn live_pid_indices_match_all_native_heading_translations() {
        for (index, pid) in [
            LivePid::EngineLoad,
            LivePid::CoolantTemperature,
            LivePid::EngineSpeed,
            LivePid::VehicleSpeed,
            LivePid::IntakeAirTemperature,
            LivePid::ManifoldAbsolutePressure,
            LivePid::MassAirFlow,
            LivePid::ThrottlePosition,
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(live_pid_index(pid), index as i32);
        }
    }

    #[test]
    fn live_chart_preserves_quarter_rpm_in_range_and_latest() {
        let start = std::time::Instant::now();
        let mut history = LiveHistory::default();
        for (offset, low_byte, rpm) in [(0, 1, 960.25), (1, 3, 960.75), (2, 2, 960.5)] {
            let read = LiveRead {
                pid: LivePid::EngineSpeed,
                readings: vec![EcuLiveReading {
                    source: EcuSource::Can11(0x7E8),
                    value: Scalar::new(rpm, Unit::RPM, None),
                    payload: vec![0x41, 0x0C, 0x0F, low_byte],
                }],
                missing_sources: Vec::new(),
            };
            let now = start + std::time::Duration::from_secs(offset);
            history.record(&read, now);
            let preferences = UnitPreferences::default();
            let chart = observed_live_chart(&history, Some(read.pid), now, preferences);
            let series = &chart.series[0];
            assert_eq!(
                series.latest,
                live_display_rows(&read, preferences)[0].value
            );
            assert_eq!(series.minimum, "960.25");
            assert_eq!(
                series.maximum,
                if offset == 0 { "960.25" } else { "960.75" }
            );
        }
    }

    #[test]
    fn trend_labels_preserve_air_flow_hundredths_and_low_configured_values() {
        let flow = Unit::GramsPerSecond;
        for (value, label) in [(0.01, "0.01"), (0.04, "0.04"), (5.27, "5.27")] {
            assert_eq!(chart_number(value, flow), label);
        }
        assert_eq!(chart_number(0.0, flow), "0.0");
        assert_eq!(chart_number(0.0039, Unit::KiloPascal), "0.0039");
        assert_eq!(chart_number(750.25, Unit::RPM), "750.25");
    }

    #[test]
    fn live_chart_matches_the_shared_legacy_parity_trace() {
        use std::time::Duration;

        const TRACE: &str =
            include_str!("../../../scripts/benchmarks/fixtures/live-chart-parity.csv");
        let start = std::time::Instant::now();
        let mut history = LiveHistory::default();
        for (index, line) in TRACE.lines().skip(1).enumerate() {
            let fields: Vec<_> = line.split(',').collect();
            assert_eq!(fields.len(), 6);
            assert_eq!(
                fields[0].parse::<usize>().expect("valid sequence"),
                index + 1
            );
            let elapsed_ms = fields[1].parse::<u64>().expect("valid elapsed time");
            let source = match fields[2] {
                "7E8" => EcuSource::Can11(0x7E8),
                other => panic!("unsupported synthetic ECU {other}"),
            };
            let now = start + Duration::from_millis(elapsed_ms);
            let read = match fields[3] {
                "observed" => {
                    assert_eq!(fields[5], "RPM");
                    LiveRead {
                        pid: LivePid::EngineSpeed,
                        readings: vec![EcuLiveReading {
                            source,
                            value: Scalar::new(
                                fields[4].parse::<f32>().expect("valid RPM sample"),
                                Unit::RPM,
                                None,
                            ),
                            payload: Vec::new(),
                        }],
                        missing_sources: Vec::new(),
                    }
                }
                "no-data" => {
                    assert_eq!(fields[4], "");
                    assert_eq!(fields[5], "NO DATA");
                    LiveRead {
                        pid: LivePid::EngineSpeed,
                        readings: Vec::new(),
                        missing_sources: vec![source],
                    }
                }
                other => panic!("unsupported synthetic result {other}"),
            };
            history.record(&read, now);
        }

        let chart = observed_live_chart(
            &history,
            Some(LivePid::EngineSpeed),
            start + Duration::from_secs(9),
            UnitPreferences::default(),
        );
        let [series] = chart.series.as_slice() else {
            panic!("expected one series from the shared trace");
        };
        assert_eq!(series.source, "CAN 7E8");
        assert_eq!(series.sample_count, "7");
        assert_eq!(series.gap_count, 2);
        assert!(!series.ends_in_gap);
        assert_eq!(series.minimum, "0.0");
        assert_eq!(series.maximum, "1500.0");
        assert_eq!(series.latest, "1000.0");
        assert_eq!(series.unit, "RPM");
        assert_eq!(series.elapsed_span_value, "8.000");
        assert_eq!(series.elapsed_span_unit, "s");
        assert_eq!(series.commands.matches("M ").count(), 3);
    }

    #[test]
    fn live_chart_keeps_ecus_separate_and_labels_zero_and_age() {
        let start = std::time::Instant::now();
        let mut history = LiveHistory::default();
        let make_read = |source, value| LiveRead {
            pid: LivePid::EngineSpeed,
            readings: vec![EcuLiveReading {
                source,
                value: Scalar::new(value, Unit::RPM, None),
                payload: Vec::new(),
            }],
            missing_sources: Vec::new(),
        };
        history.record(&make_read(EcuSource::Can11(0x7E8), 0.0), start);
        history.record(
            &make_read(EcuSource::Can11(0x7E8), 1000.0),
            start + std::time::Duration::from_secs(2),
        );
        history.record(
            &make_read(EcuSource::Can11(0x7E9), 600.0),
            start + std::time::Duration::from_secs(3),
        );

        let chart = observed_live_chart(
            &history,
            Some(LivePid::EngineSpeed),
            start + std::time::Duration::from_secs(10),
            UnitPreferences::default(),
        );
        assert_eq!(chart.instruction, LiveChartInstruction::TrendAvailable);
        assert_eq!(chart.series.len(), 2);
        assert_eq!(chart.series[0].source, "CAN 7E8");
        assert_eq!(chart.series[0].sample_count, "2");
        assert!(!chart.series[0].sample_singular);
        assert_eq!(chart.series[0].minimum, "0.0");
        assert_eq!(chart.series[0].maximum, "1000.0");
        assert_eq!(chart.series[0].latest, "1000.0");
        assert_eq!(chart.series[0].unit, "RPM");
        assert_eq!(chart.series[0].elapsed_span_value, "2.000");
        assert_eq!(chart.series[0].elapsed_span_unit, "s");
        assert_eq!(chart.series[0].ticks, ["1000", "500", "0"]);
        assert_eq!(chart.series[0].age_seconds, "8");
        assert!(!chart.series[0].age_singular);
        assert!(chart.series[0].commands.starts_with("M "));
        assert_eq!(chart.series[0].commands.matches("M ").count(), 1);
        assert_eq!(chart.series[1].source, "CAN 7E9");
        assert_eq!(chart.series[1].sample_count, "1");
        assert!(chart.series[1].sample_singular);
        assert_eq!(chart.series[1].elapsed_span_value, "0.000");
        assert_eq!(chart.series[1].elapsed_span_unit, "ms");
        assert_eq!(chart.series[1].ticks, ["630", "600", "570"]);
        assert_eq!(chart.series[1].age_seconds, "7");
        assert!(chart.series[1].commands.contains("M "));
        assert_eq!(chart.series[1].commands.matches("M ").count(), 2);
    }

    #[test]
    fn live_chart_elapsed_span_keeps_subsecond_observations_nonzero() {
        let start = std::time::Instant::now();
        let source = EcuSource::Can11(0x7E8);
        let make_read = |value| LiveRead {
            pid: LivePid::EngineSpeed,
            readings: vec![EcuLiveReading {
                source,
                value: Scalar::new(value, Unit::RPM, None),
                payload: Vec::new(),
            }],
            missing_sources: Vec::new(),
        };
        let mut history = LiveHistory::default();
        history.record(&make_read(800.0), start);
        history.record(
            &make_read(900.0),
            start + std::time::Duration::from_millis(250),
        );

        let chart = observed_live_chart(
            &history,
            Some(LivePid::EngineSpeed),
            start + std::time::Duration::from_millis(250),
            UnitPreferences::default(),
        );
        let [series] = chart.series.as_slice() else {
            panic!("expected one series from the subsecond trace");
        };
        assert_eq!(series.elapsed_span_value, "250.000");
        assert_eq!(series.elapsed_span_unit, "ms");
    }

    #[test]
    fn chart_rulers_put_the_numeric_limits_on_the_actual_extrema() {
        let plot = chart_slots([Some(810.25), None, Some(2770.25)].into_iter()).unwrap();
        assert_eq!(plot.ticks, ["2770.25", "1790.25", "810.25"]);
        let flat = chart_slots([Some(55.)].into_iter()).unwrap();
        assert_eq!(flat.ticks, ["57.75", "55", "52.25"]);
        let tiny = chart_slots([Some(10.), Some(10.000_03)].into_iter()).unwrap();
        let labels = tiny.ticks.map(|s| s.parse::<f64>().unwrap());
        assert!(labels[0] > labels[1] && labels[1] > labels[2]);
    }

    #[test]
    fn chart_ticks_use_the_padded_plot_transform() {
        let now = std::time::Instant::now();
        let sample = |value| {
            Some(LiveHistorySample {
                observed_at: now,
                value,
                unit: Unit::RPM,
            })
        };
        assert!(chart_plot(&[]).is_none());
        let ordinary = chart_plot(&[sample(0.0), sample(1000.0)]).expect("two samples");
        assert_eq!(ordinary.ticks, ["1000", "500", "0"]);
        assert_eq!(ordinary.commands, "M 2.00 91.82 L 98.00 8.18");
        let zero = chart_plot(&[sample(0.0)]).expect("observed zero");
        assert_eq!(zero.ticks, ["0.1", "0", "-0.1"]);
        assert_eq!(zero.commands.matches("M ").count(), 2);
        let negative = chart_plot(&[sample(-40.0), sample(-20.0)]).expect("negative range");
        assert_eq!(negative.ticks, ["-20", "-30", "-40"]);
        for values in [
            [f32::MAX, f32::MAX],
            [f32::MIN, f32::MAX],
            [f32::MAX / 2.0, f32::MAX / 2.0 + f32::MAX * f32::EPSILON],
            [0.0, f32::MIN_POSITIVE],
        ] {
            let plot = chart_plot(&values.map(sample)).expect("finite samples");
            let ticks = plot
                .ticks
                .map(|label| label.parse::<f64>().expect("numeric tick"));
            assert!(ticks.iter().all(|value| value.is_finite()));
            assert!(ticks[0] > ticks[1] && ticks[1] > ticks[2]);
        }
    }

    #[test]
    fn live_chart_leaves_a_break_when_one_ecu_skips_requests() {
        use std::time::{Duration, Instant};
        let start = Instant::now();
        let mut history = LiveHistory::default();
        for (index, second) in [Some(0_u8), None, None, Some(100)].into_iter().enumerate() {
            let mut read = synthetic_diagnostic_preview();
            let speed = 10 * (index as u8 + 1);
            read.readings[0].value.value = f32::from(speed);
            read.readings[0].payload[2] = speed;
            if let Some(value) = second {
                let mut other = read.readings[0].clone();
                other.source = read.missing_sources.remove(0);
                other.value.value = f32::from(value);
                other.payload[2] = value;
                read.readings.push(other);
            }
            history.record(&read, start + Duration::from_secs(index as u64));
        }
        let chart = observed_live_chart(
            &history,
            Some(LivePid::VehicleSpeed),
            start + Duration::from_secs(8),
            UnitPreferences::default(),
        );
        assert_eq!(chart.series.len(), 2);
        let primary = &chart.series[0];
        assert_eq!(primary.source, "CAN 7E8");
        assert_eq!(primary.sample_count, "4");
        assert_eq!(primary.commands.matches("M ").count(), 1);
        let secondary = &chart.series[1];
        assert_eq!(secondary.source, "CAN 7E9");
        assert_eq!(secondary.sample_count, "2");
        assert_eq!(secondary.minimum, "0.0");
        assert_eq!(secondary.latest, "100.0");
        assert_eq!(secondary.age_seconds, "5");
        assert_eq!(primary.gap_count, 0);
        assert_eq!(secondary.gap_count, 1);
        assert!(!secondary.ends_in_gap);
        assert_eq!(secondary.commands, "M 0.50 91.82 L 3.50 91.82 M 2.00 90.32 L 2.00 93.32 M 96.50 8.18 L 99.50 8.18 M 98.00 6.68 L 98.00 9.68");
        assert_eq!(
            secondary.commands.matches("M ").count(),
            4,
            "must not connect the two isolated points"
        );
    }

    #[test]
    fn dense_gap_markers_leave_visible_breaks_at_the_history_limit() {
        let n = 2 * obdium::live_history::MAX_LIVE_HISTORY_SAMPLES_PER_SERIES;
        let plot = chart_slots((0..n).map(|pos| (pos % 2 == 0).then_some(0.0))).unwrap();
        let coords: Vec<_> = plot.commands.split_whitespace().collect();
        assert_eq!(coords.len(), n / 2 * 12);
        let mut previous_end = 0.0;
        let (markers, remainder) = coords.as_chunks::<12>();
        assert!(remainder.is_empty());
        for point in markers {
            assert_eq!(point[0], "M");
            assert_eq!(point[3], "L");
            let left = point[1].parse::<f32>().unwrap();
            let right = point[4].parse::<f32>().unwrap();
            assert!(left > previous_end && right > left);
            previous_end = right;
        }
    }

    #[test]
    fn live_chart_does_not_invent_zero_when_empty_or_unselected() {
        let history = LiveHistory::default();
        let empty = observed_live_chart(
            &history,
            Some(LivePid::EngineSpeed),
            std::time::Instant::now(),
            UnitPreferences::default(),
        );
        assert_eq!(empty.instruction, LiveChartInstruction::NoSuccessfulReads);
        assert!(empty.series.is_empty());
        assert_eq!(
            observed_live_chart(
                &history,
                None,
                std::time::Instant::now(),
                UnitPreferences::default(),
            )
            .instruction,
            LiveChartInstruction::SelectMeasurement
        );
    }

    #[test]
    fn live_chart_path_is_bounded_and_finite_for_constant_and_extreme_values() {
        let start = std::time::Instant::now();
        let make_read = |value| LiveRead {
            pid: LivePid::EngineSpeed,
            readings: vec![EcuLiveReading {
                source: EcuSource::Can11(0x7E8),
                value: Scalar::new(value, Unit::RPM, None),
                payload: Vec::new(),
            }],
            missing_sources: Vec::new(),
        };
        let mut history = LiveHistory::default();
        history.record(&make_read(f32::MAX), start);
        history.record(
            &make_read(f32::MAX),
            start + std::time::Duration::from_secs(1),
        );
        let chart = observed_live_chart(
            &history,
            Some(LivePid::EngineSpeed),
            start + std::time::Duration::from_secs(2),
            UnitPreferences::default(),
        );
        let commands = &chart.series[0].commands;
        assert!(commands.len() < 128);
        assert!(!commands.contains("NaN"));
        assert!(!commands.contains("inf"));
        assert!(commands.starts_with("M "));
        assert!(commands.contains(" L "));
    }

    #[test]
    fn live_chart_reports_capacity_when_the_selected_pid_has_no_series() {
        let start = std::time::Instant::now();
        let mut history = LiveHistory::default();
        for id in 0x700..0x780 {
            let read = LiveRead {
                pid: LivePid::EngineSpeed,
                readings: vec![EcuLiveReading {
                    source: EcuSource::Can11(id),
                    value: Scalar::new(1000.0, Unit::RPM, None),
                    payload: Vec::new(),
                }],
                missing_sources: Vec::new(),
            };
            history.record(&read, start);
        }
        let overflow = LiveRead {
            pid: LivePid::EngineLoad,
            readings: vec![EcuLiveReading {
                source: EcuSource::Can11(0x780),
                value: Scalar::new(50.0, Unit::Percent, None),
                payload: Vec::new(),
            }],
            missing_sources: Vec::new(),
        };
        history.record(&overflow, start + std::time::Duration::from_secs(1));

        let chart = observed_live_chart(
            &history,
            Some(LivePid::EngineLoad),
            start + std::time::Duration::from_secs(2),
            UnitPreferences::default(),
        );
        assert!(chart.series.is_empty());
        assert_eq!(chart.instruction, LiveChartInstruction::NoSuccessfulReads);
        assert!(chart.capacity_reached);
        assert!(!chart.conversion_failed);
    }

    #[test]
    fn empty_or_invalid_live_read_is_not_displayed_as_zero() {
        let mut read = LiveRead {
            pid: LivePid::EngineSpeed,
            readings: Vec::new(),
            missing_sources: vec![EcuSource::Can11(0x7E9)],
        };
        let rows = live_display_rows(&read, UnitPreferences::default());
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].kind, LiveDisplayKind::NoValidatedReadings);
        assert_eq!(rows[1].kind, LiveDisplayKind::NoReply);
        assert_eq!(rows[1].source, "CAN 7E9");
        for value in [
            Scalar::new(0.0, Unit::NoData, None),
            Scalar::new(f32::NAN, Unit::RPM, None),
        ] {
            read.readings = vec![EcuLiveReading {
                source: EcuSource::Can11(0x7E8),
                value,
                payload: Vec::new(),
            }];
            let rows = live_display_rows(&read, UnitPreferences::default());
            assert_eq!(rows.len(), 2);
            assert_eq!(rows[0].kind, LiveDisplayKind::InvalidMeasurement);
            assert_eq!(rows[0].source, "CAN 7E8");
            assert!(rows[0].value.is_empty());
            assert_eq!(rows[1].kind, LiveDisplayKind::NoReply);
            assert_eq!(rows[1].source, "CAN 7E9");
        }
    }

    #[test]
    fn failed_conversion_isolated_to_the_affected_series_and_current_row() {
        let now = std::time::Instant::now();
        let mut history = LiveHistory::default();
        let mut preferences = UnitPreferences::default();
        preferences.set_temp(Unit::Fahrenheit);
        let mut read = LiveRead {
            pid: LivePid::CoolantTemperature,
            readings: [(0x7E8, 0.0), (0x7E9, -40.0)]
                .into_iter()
                .map(|(id, number)| EcuLiveReading {
                    source: EcuSource::Can11(id),
                    value: Scalar::new(number, Unit::Celsius, None),
                    payload: vec![],
                })
                .collect(),
            missing_sources: vec![],
        };
        history.record(&read, now);
        read.readings[0].value.value = f32::MAX;
        let next = now + std::time::Duration::from_secs(1);
        history.record(&read, next);
        let rows = live_display_rows(&read, preferences);
        assert_eq!(rows[0].kind, LiveDisplayKind::InvalidMeasurement);
        assert!(rows[0].value.is_empty() && rows[0].unit.is_empty());
        assert_eq!(rows[1].value, "-40");
        assert_eq!(rows[1].unit, "°F");
        let chart = observed_live_chart(&history, Some(read.pid), next, preferences);
        assert!(chart.conversion_failed);
        assert_eq!(chart.series.len(), 1);
        assert_eq!(chart.series[0].source, "CAN 7E9");
        assert_eq!(chart.series[0].unit, "°F");
        let canonical =
            observed_live_chart(&history, Some(read.pid), next, UnitPreferences::default());
        assert!(!canonical.conversion_failed);
        assert_eq!(canonical.series.len(), 2);
    }

    #[test]
    fn live_chart_reports_failed_display_unit_conversion_without_values() {
        let start = std::time::Instant::now();
        let mut history = LiveHistory::default();
        let read = LiveRead {
            pid: LivePid::CoolantTemperature,
            readings: vec![EcuLiveReading {
                source: EcuSource::Can11(0x7E8),
                value: Scalar::new(f32::MAX, Unit::Celsius, None),
                payload: Vec::new(),
            }],
            missing_sources: Vec::new(),
        };
        history.record(&read, start);
        let mut preferences = UnitPreferences::default();
        preferences.set_temp(Unit::Fahrenheit);

        let chart = observed_live_chart(
            &history,
            Some(LivePid::CoolantTemperature),
            start + std::time::Duration::from_secs(1),
            preferences,
        );

        assert!(chart.series.is_empty());
        assert!(chart.conversion_failed);
        assert_eq!(chart.instruction, LiveChartInstruction::NoSuccessfulReads);
    }

    #[test]
    fn synthetic_preview_keeps_code_and_missing_ecu_separate() {
        let text = synthetic_dtc_detail(true, 0);
        assert!(text.starts_with("SYNTHETIC EXAMPLE"));
        assert!(text.contains("CAN 7E8: P143C"));
        assert!(text.contains("CAN 7E9: no reply"));
    }

    #[test]
    fn dtc_category_selection_preserves_service_and_source_evidence() {
        let pending = synthetic_dtc_detail(true, 1);
        assert!(pending.starts_with("SYNTHETIC EXAMPLE"));
        assert!(pending.contains("Pending DTCs"));
        assert!(pending.contains("CAN 7E8: Zero codes reported"));
        assert!(pending.contains("CAN 7E9: P143C"));
        assert!(!pending.contains("no reply"));

        let permanent = synthetic_dtc_detail(true, 2);
        assert!(permanent.starts_with("SYNTHETIC EXAMPLE"));
        assert!(permanent.contains("Permanent DTCs"));
        assert!(permanent.contains("CAN 7E9: Zero codes reported"));
        assert!(permanent.contains("CAN 7E8: no reply"));
        assert!(!permanent.contains("P143C"));
    }

    #[test]
    fn dtc_detail_is_empty_outside_demo_or_for_invalid_selection() {
        for index in [-1, 0, 1, 2, 3, i32::MAX] {
            assert!(synthetic_dtc_detail(false, index).is_empty());
        }
        for index in [-1, 3, i32::MAX] {
            assert!(synthetic_dtc_detail(true, index).is_empty());
        }
    }

    #[test]
    fn dtc_display_rows_preserve_source_codes_omitted_count_and_missing_reply() {
        let payload = [
            0x43, 0x05, 0x14, 0x3C, 0x00, 0x01, 0x00, 0x02, 0x00, 0x03, 0x00, 0x04,
        ];
        let read = DtcRead {
            service: DtcService::Confirmed,
            replies: vec![EcuDtcReply {
                ecu: EcuSource::Can11(0x7E8),
                codes: decode_can_dtc_payload(&payload).unwrap(),
                payload: payload.into(),
            }],
            missing_sources: vec![EcuSource::Can11(0x7E9)],
        };

        let rows = dtc_display_rows(&read);
        assert_eq!(dtc_service_index(read.service), 0);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].kind, DtcDisplayKind::Codes);
        assert_eq!(rows[0].source, "CAN 7E8");
        assert_eq!(rows[0].codes, "P143C, P0001, P0002, P0003");
        assert_eq!(rows[0].omitted, 1);
        assert_eq!(rows[1].source, "CAN 7E8");
        assert_eq!(rows[1].codes, "P0004");
        assert_eq!(rows[1].omitted, 0);
        assert_eq!(rows[2].kind, DtcDisplayKind::NoReply);
        assert_eq!(rows[2].source, "CAN 7E9");
        assert!(rows[2].codes.is_empty());
    }

    #[test]
    fn dtc_detail_preserves_every_code_from_multiframe_reply() {
        let service = DtcService::Confirmed;
        let raw = "7E8 10 0C 43 05 14 3C 03 00\r7E8 21 43 4A 03 01 03 02";
        let read = DtcRead::from_can(
            service,
            decode_elm_dtc_transaction(raw, service).unwrap(),
            vec![EcuSource::Can11(0x7E9)],
        );
        assert_eq!(
            format_dtc_read(&read),
            "Confirmed DTCs — observed responses\nCAN 7E8: P143C, P0300, C034A, P0301 (+1 more)\nCAN 7E8: P0302\nCAN 7E9: no reply"
        );
    }

    #[test]
    fn dtc_display_rows_distinguish_zero_codes_from_no_validated_replies() {
        let zero_codes = DtcRead::from_can(
            DtcService::Pending,
            decode_elm_dtc_transaction("7E8 02 47 00", DtcService::Pending).unwrap(),
            Vec::new(),
        );
        let zero_rows = dtc_display_rows(&zero_codes);
        assert_eq!(zero_rows.len(), 1);
        assert_eq!(zero_rows[0].kind, DtcDisplayKind::ZeroCodes);
        assert_eq!(zero_rows[0].source, "CAN 7E8");

        let no_replies = DtcRead {
            service: DtcService::Permanent,
            replies: Vec::new(),
            missing_sources: vec![EcuSource::Can11(0x7E8)],
        };
        let missing_rows = dtc_display_rows(&no_replies);
        assert_eq!(missing_rows.len(), 2);
        assert_eq!(missing_rows[0].kind, DtcDisplayKind::NoValidatedReplies);
        assert_eq!(missing_rows[1].kind, DtcDisplayKind::NoReply);
        assert_eq!(missing_rows[1].source, "CAN 7E8");
    }

    #[test]
    fn zero_codes_does_not_imply_silent_ecu_is_clear() {
        let service = DtcService::Pending;
        let read = DtcRead::from_can(
            service,
            decode_elm_dtc_transaction("7E8 02 47 00", service).unwrap(),
            vec![EcuSource::Can11(0x7E9)],
        );
        let text = format_dtc_read(&read);
        assert!(text.contains("Pending DTCs"));
        assert!(text.contains("CAN 7E8: Zero codes reported"));
        assert!(text.contains("CAN 7E9: no reply"));
    }

    #[test]
    fn missing_all_replies_never_displays_zero_codes() {
        let read = DtcRead {
            service: DtcService::Permanent,
            replies: Vec::new(),
            missing_sources: vec![EcuSource::Can29(0x18DAF110)],
        };
        let text = format_dtc_read(&read);
        assert!(text.contains("Permanent DTCs"));
        assert!(text.contains("No validated ECU replies"));
        assert!(text.contains("CAN 18DAF110: no reply"));
        assert!(!text.contains("Zero codes"));
    }
}
