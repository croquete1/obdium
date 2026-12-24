//! Diagnostic presentation independent of serial access and Slint widgets.
//! The preview only renders explicitly labelled synthetic fixtures.

use crate::ports::protocol_label;
use obdium::adapter_connection::DtcRead;
use obdium::diagnostic_worker::CapabilitySnapshot;
use obdium::dtc_transaction::{decode_elm_dtc_transaction, DtcService};
use obdium::isotp::CanId;
use obdium::live_data::{EcuLiveReading, LivePid, LiveRead};
use obdium::live_history::{LiveHistory, LiveHistorySample};
use obdium::pid_support::{EcuSource, PidSupport};
use obdium::readiness::{
    MonitorAvailability, MonitorCompleteness, ReadinessRead, ReadinessReadStatus,
};
use obdium::scalar::{Scalar, Unit, UnitPreferences};

pub(crate) fn source_text(source: EcuSource) -> String {
    match source {
        EcuSource::Can11(id) => format!("CAN {id:03X}"),
        EcuSource::Can29(id) => format!("CAN {id:08X}"),
        EcuSource::Legacy(id) => format!("Legacy {id:02X}"),
    }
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
    pub omitted: String,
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
            omitted: String::new(),
            kind: DtcDisplayKind::NoValidatedReplies,
        });
    }
    for reply in &read.replies {
        let source = match reply.ecu {
            CanId::Standard(id) => EcuSource::Can11(id),
            CanId::Extended(id) => EcuSource::Can29(id),
        };
        if reply.codes.is_empty() {
            rows.push(DtcDisplayRow {
                source: source_text(source),
                codes: String::new(),
                omitted: String::new(),
                kind: DtcDisplayKind::ZeroCodes,
            });
            continue;
        }
        let displayed_codes: Vec<_> = reply
            .codes
            .iter()
            .take(4)
            .map(|code| code.code.as_str())
            .collect();
        let omitted = reply.codes.len() - displayed_codes.len();
        rows.push(DtcDisplayRow {
            source: source_text(source),
            codes: displayed_codes.join(", "),
            omitted: if omitted > 0 {
                omitted.to_string()
            } else {
                String::new()
            },
            kind: DtcDisplayKind::Codes,
        });
    }
    rows.extend(read.missing_sources.iter().map(|&source| DtcDisplayRow {
        source: source_text(source),
        codes: String::new(),
        omitted: String::new(),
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
            DtcDisplayKind::Codes if row.omitted.is_empty() => {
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

fn canonical_live_unit(pid: LivePid) -> Unit {
    match pid {
        LivePid::EngineLoad => Unit::Percent,
        LivePid::CoolantTemperature => Unit::Celsius,
        LivePid::ManifoldAbsolutePressure => Unit::KiloPascal,
        LivePid::EngineSpeed => Unit::RPM,
        LivePid::VehicleSpeed => Unit::KilometersPerHour,
        LivePid::IntakeAirTemperature => Unit::Celsius,
        LivePid::MassAirFlow => Unit::GramsPerSecond,
        LivePid::ThrottlePosition => Unit::Percent,
    }
}

fn preferred_live_unit(pid: LivePid, preferences: UnitPreferences) -> Unit {
    match pid {
        LivePid::CoolantTemperature | LivePid::IntakeAirTemperature => *preferences.temp(),
        LivePid::VehicleSpeed => *preferences.speed(),
        _ => canonical_live_unit(pid),
    }
}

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
    let canonical_unit = canonical_live_unit(read.pid);
    let unit = preferred_live_unit(read.pid, preferences);
    let mut lines = vec![format!("{label} — observed responses")];
    if read.readings.is_empty() {
        lines.push("No validated ECU readings".into());
    }
    for reading in &read.readings {
        let source = source_text(reading.source);
        if reading.value.unit != canonical_unit {
            lines.push(format!("{source}: invalid measurement"));
            continue;
        }
        let value = Scalar::new(reading.value.value, reading.value.unit, Some(preferences));
        if value.unit == unit && value.value.is_finite() {
            lines.push(format!("{source}: {} {}", value.value, unit.as_str()));
        } else {
            lines.push(format!("{source}: invalid measurement"));
        }
    }
    for &source in &read.missing_sources {
        lines.push(format!("{}: no reply", source_text(source)));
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
    if snapshot.protocol.can_parameters().is_none() {
        return Vec::new();
    }
    SENSOR_OPTIONS
        .into_iter()
        .filter(|&(_, pid)| !pid.requires_verified_ecu_scale())
        .filter_map(|(_, pid)| {
            snapshot
                .sources()
                .any(|source| {
                    snapshot.reported_support(source, pid) == PidSupport::ReportedSupported
                })
                .then_some(pid)
        })
        .collect()
}

pub(crate) fn live_pid_at(snapshot: &CapabilitySnapshot, index: i32) -> Option<LivePid> {
    usize::try_from(index)
        .ok()
        .and_then(|index| supported_live_pids(snapshot).get(index).copied())
}

pub(crate) fn live_pid_label(pid: LivePid) -> &'static str {
    SENSOR_OPTIONS
        .iter()
        .find_map(|(label, candidate)| (*candidate == pid).then_some(*label))
        .unwrap_or("Unsupported measurement")
}

pub(crate) fn observed_capability_detail(snapshot: &CapabilitySnapshot) -> String {
    format_capabilities(snapshot, "Observed PID 00 capability responses")
}

pub(crate) fn observed_live_detail(read: &LiveRead, preferences: UnitPreferences) -> String {
    format!(
        "OBSERVED RESPONSE — not a liveness guarantee\n{}",
        format_live_read(read, preferences)
    )
}

fn chart_number(value: f32) -> String {
    format!("{value:.1}")
}

fn chart_path(samples: &[LiveHistorySample]) -> String {
    let Some(first) = samples.first() else {
        return String::new();
    };
    let (minimum, maximum) = samples.iter().fold(
        (f64::from(first.value), f64::from(first.value)),
        |(minimum, maximum), sample| {
            (
                minimum.min(f64::from(sample.value)),
                maximum.max(f64::from(sample.value)),
            )
        },
    );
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
    let point = |index: usize, value: f32| {
        let x = if samples.len() == 1 {
            50.0
        } else {
            plot_left + (index as f64 / (samples.len() - 1) as f64) * plot_width
        };
        let y = plot_bottom - ((f64::from(value) - lower) / range) * plot_height;
        (x, y)
    };

    if samples.len() == 1 {
        let (x, y) = point(0, first.value);
        return format!(
            "M {:.2} {:.2} L {:.2} {:.2} M {:.2} {:.2} L {:.2} {:.2}",
            x - 1.5,
            y,
            x + 1.5,
            y,
            x,
            y - 1.5,
            x,
            y + 1.5
        );
    }

    let mut commands = String::new();
    for (index, sample) in samples.iter().enumerate() {
        let (x, y) = point(index, sample.value);
        if index == 0 {
            commands.push_str(&format!("M {x:.2} {y:.2}"));
        } else {
            commands.push_str(&format!(" L {x:.2} {y:.2}"));
        }
    }
    commands
}

pub(crate) struct LiveChartSeries {
    pub source: String,
    pub summary: String,
    pub commands: String,
}

pub(crate) struct LiveChartView {
    pub instruction: String,
    pub series: Vec<LiveChartSeries>,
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
            instruction: "Select a reported-supported measurement to view its read history.".into(),
            series: Vec::new(),
        };
    };

    let mut chart_series = Vec::new();
    let mut conversion_failed = false;
    for series in history.series_for(pid) {
        let mut samples = Vec::new();
        for sample in series.samples() {
            if sample.unit != canonical_live_unit(pid) {
                conversion_failed = true;
                samples.clear();
                break;
            }
            let value = Scalar::new(sample.value, sample.unit, Some(preferences));
            if !value.value.is_finite() {
                conversion_failed = true;
                samples.clear();
                break;
            }
            samples.push(LiveHistorySample {
                observed_at: sample.observed_at,
                value: value.value,
                unit: value.unit,
            });
        }
        let Some(latest) = samples.last() else {
            continue;
        };
        let (minimum, maximum) = samples.iter().fold(
            (latest.value, latest.value),
            |(minimum, maximum), sample| (minimum.min(sample.value), maximum.max(sample.value)),
        );
        let age = now.saturating_duration_since(latest.observed_at).as_secs();
        let unit = latest.unit.as_str();
        let count = samples.len();
        let sample_label = if count == 1 { "sample" } else { "samples" };
        chart_series.push(LiveChartSeries {
            source: source_text(series.source),
            summary: format!(
                "{count} {sample_label}; min {} {unit}; max {} {unit}; latest {} {unit} ({age}s ago)",
                chart_number(minimum),
                chart_number(maximum),
                chart_number(latest.value),
            ),
            commands: chart_path(&samples),
        });
    }
    let mut instruction = if chart_series.is_empty() {
        "No successful reads yet. Request the same value again to build a trend.".into()
    } else {
        String::from(
            "Trend from explicit one-shot reads. Each ECU has its own vertical scale; points run oldest to newest.",
        )
    };
    if history.capacity_reached() {
        instruction.push_str(" History capacity reached; some ECU/PID series may be omitted.");
    }
    if conversion_failed {
        instruction.push_str(
            " A trend was omitted because its stored unit or converted value was invalid.",
        );
    }
    LiveChartView {
        instruction,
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

fn availability_text(availability: MonitorAvailability) -> &'static str {
    match availability {
        MonitorAvailability::Supported => "supported",
        MonitorAvailability::Unsupported => "unsupported",
        MonitorAvailability::Unknown => "unknown",
    }
}

fn completeness_text(completeness: MonitorCompleteness) -> &'static str {
    match completeness {
        MonitorCompleteness::Complete => "complete",
        MonitorCompleteness::Incomplete => "incomplete",
        MonitorCompleteness::NotApplicable => "not applicable",
        MonitorCompleteness::Unknown => "unknown",
    }
}

pub(crate) fn observed_readiness_detail(read: &ReadinessRead) -> String {
    let title = match read.status {
        ReadinessReadStatus::Observed => {
            "OBSERVED MODE 01 PID 01 — per-ECU readiness, not a vehicle-wide guarantee"
        }
        ReadinessReadStatus::NoData => "NO DATA — the adapter returned no readiness response",
        ReadinessReadStatus::Unsupported => {
            "UNSUPPORTED — no probed ECU advertised PID 01; no request was sent"
        }
    };
    let mut lines = vec![title.to_owned()];
    if read.replies.is_empty() && read.status == ReadinessReadStatus::Observed {
        lines.push("No validated ECU readiness replies".into());
    }
    for reply in &read.replies {
        let mil = if reply.mil_on { "ON" } else { "OFF" };
        lines.push(format!(
            "{}: MIL {mil}; reported DTC count {}",
            source_text(reply.source),
            reply.reported_dtc_count
        ));
        for monitor in reply.monitors {
            lines.push(format!(
                "  {}: {}, {}",
                monitor.name,
                availability_text(monitor.availability),
                completeness_text(monitor.completeness)
            ));
        }
    }
    for &source in &read.missing_sources {
        lines.push(format!("{}: no reply", source_text(source)));
    }
    for &source in &read.unsupported_sources {
        lines.push(format!("{}: PID 01 unsupported", source_text(source)));
    }
    lines.join("\n")
}

pub(crate) struct SensorChoice {
    pub label: &'static str,
    detail: String,
}

fn sensor_choices(snapshot: &CapabilitySnapshot) -> Vec<SensorChoice> {
    if snapshot.protocol.can_parameters().is_none() {
        return Vec::new();
    }
    SENSOR_OPTIONS
        .into_iter()
        .filter(|&(_, pid)| {
            !pid.requires_verified_ecu_scale()
                && snapshot.sources().any(|source| {
                    snapshot.reported_support(source, pid) == PidSupport::ReportedSupported
                })
        })
        .map(|(label, pid)| {
            let sources: Vec<_> = snapshot
                .sources()
                .map(|source| {
                    let status = match snapshot.reported_support(source, pid) {
                        PidSupport::ReportedSupported => "yes",
                        PidSupport::ReportedUnsupported => "no",
                        PidSupport::Unknown => "unknown",
                    };
                    format!("{}={status}", source_text(source))
                })
                .collect();
            SensorChoice {
                label,
                detail: format!("SYNTHETIC recorded {label} support: {}", sources.join(", ")),
            }
        })
        .collect()
}

pub(crate) fn synthetic_sensor_choices() -> Vec<SensorChoice> {
    synthetic_capability_snapshot()
        .map(|snapshot| sensor_choices(&snapshot))
        .unwrap_or_default()
}

pub(crate) fn sensor_detail(choices: &[SensorChoice], active: bool, index: i32) -> &str {
    if !active {
        return "";
    }
    usize::try_from(index)
        .ok()
        .and_then(|index| choices.get(index))
        .map_or("", |choice| choice.detail.as_str())
}

fn format_capabilities(snapshot: &CapabilitySnapshot, label: &str) -> String {
    let mut lines = vec![format!(
        "{label} — protocol {}: {}",
        snapshot.protocol as u8,
        protocol_label(snapshot.protocol)
    )];
    if snapshot.protocol.can_parameters().is_none() {
        lines.push("Native live reads not implemented for this protocol".into());
    }
    for source in snapshot.sources() {
        let readiness = match snapshot.reported_pid_support(source, 0x01) {
            PidSupport::ReportedSupported => "yes",
            PidSupport::ReportedUnsupported => "no",
            PidSupport::Unknown => "unknown",
        };
        let mut fields = Vec::new();
        for (label, pid) in SENSOR_OPTIONS {
            let status = match snapshot.reported_support(source, pid) {
                PidSupport::ReportedSupported if pid.requires_verified_ecu_scale() => {
                    "yes (scale unresolved; unavailable)"
                }
                PidSupport::ReportedSupported => "yes",
                PidSupport::ReportedUnsupported => "no",
                PidSupport::Unknown => "unknown",
            };
            fields.push(format!("{label}={status}"));
        }
        lines.push(format!(
            "{}: {}, Readiness PID 01={readiness}",
            source_text(source),
            fields.join(", ")
        ));
    }
    lines.join("\n")
}

fn synthetic_capability_snapshot() -> Result<CapabilitySnapshot, obdium::protocol::ProtocolError> {
    let raw = "7E8 06 41 00 00 3B 80 00\r7E9 06 41 00 00 08 00 00";
    CapabilitySnapshot::from_offline_automatic_probe("A6", raw)
}

fn synthetic_capability_preview() -> String {
    match synthetic_capability_snapshot() {
        Ok(snapshot) => format_capabilities(&snapshot, "Recorded PID 00 capabilities"),
        Err(_) => "Synthetic capability fixture rejected".into(),
    }
}

pub(crate) fn synthetic_diagnostic_preview() -> String {
    // Static fixture, not a sample from the demo worker or a physical ECU.
    let read = LiveRead {
        pid: LivePid::VehicleSpeed,
        readings: vec![EcuLiveReading {
            source: EcuSource::Can11(0x7E8),
            value: Scalar::new(0.0, Unit::KilometersPerHour, None),
            payload: vec![0x41, 0x0D, 0],
        }],
        missing_sources: vec![EcuSource::Can11(0x7E9)],
    };
    format!(
        "SYNTHETIC EXAMPLES — not vehicle data\n{}\n{}",
        format_live_read(&read, UnitPreferences::default()),
        synthetic_capability_preview()
    )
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
    Some(DtcRead {
        service,
        replies,
        missing_sources,
    })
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
    use obdium::diagnostics::decode_can_dtc_payload;
    use obdium::dtc_transaction::EcuDtcReply;

    #[test]
    fn synthetic_preview_preserves_zero_and_missing_sources() {
        let text = synthetic_diagnostic_preview();
        assert!(text.starts_with("SYNTHETIC EXAMPLE"));
        assert!(text.contains("Vehicle speed"));
        assert!(text.contains("CAN 7E8: 0 km/h"));
        assert!(text.contains("CAN 7E9: no reply"));
    }

    #[test]
    fn synthetic_capabilities_distinguish_ecus_without_claiming_liveness() {
        let text = synthetic_capability_preview();
        assert!(text.contains("protocol 6: ISO 15765-4 CAN (11-bit ID, 500 kbit/s)"));
        assert!(text.contains("CAN 7E8: Load=no, Coolant=no, RPM=yes, Speed=yes"));
        assert!(text.contains("CAN 7E9: Load=no, Coolant=no, RPM=no, Speed=yes"));
        assert!(!text.contains("CAN 7EA"));
        assert!(synthetic_diagnostic_preview().contains(&text));
    }

    #[test]
    fn selector_lists_only_reported_supported_native_measurements() {
        let choices = synthetic_sensor_choices();
        let labels: Vec<_> = choices.iter().map(|choice| choice.label).collect();
        assert_eq!(
            labels,
            [
                "RPM",
                "Speed",
                "Intake air temperature",
                "Throttle position"
            ]
        );
        assert_eq!(
            sensor_detail(&choices, true, 0),
            "SYNTHETIC recorded RPM support: CAN 7E8=yes, CAN 7E9=no"
        );
        assert_eq!(
            sensor_detail(&choices, true, 1),
            "SYNTHETIC recorded Speed support: CAN 7E8=yes, CAN 7E9=yes"
        );
        assert_eq!(
            sensor_detail(&choices, true, 2),
            "SYNTHETIC recorded Intake air temperature support: CAN 7E8=yes, CAN 7E9=no"
        );
        for index in [-1, 4, i32::MAX] {
            assert!(sensor_detail(&choices, true, index).is_empty());
        }
        assert!(sensor_detail(&choices, false, 0).is_empty());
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
                LivePid::ThrottlePosition,
            ]
        );
        assert_eq!(live_pid_at(&snapshot, 0), Some(LivePid::EngineSpeed));
        assert_eq!(live_pid_at(&snapshot, 1), Some(LivePid::VehicleSpeed));
        assert_eq!(
            live_pid_at(&snapshot, 2),
            Some(LivePid::IntakeAirTemperature)
        );
        for index in [-1, 4, i32::MAX] {
            assert_eq!(live_pid_at(&snapshot, index), None);
        }
        assert_eq!(live_pid_label(LivePid::EngineSpeed), "RPM");
    }

    #[test]
    fn native_selector_requires_reported_support_for_each_added_pid() {
        let snapshot =
            CapabilitySnapshot::from_offline_automatic_probe("A6", "7E8 06 41 00 00 23 80 00")
                .unwrap();
        assert_eq!(
            supported_live_pids(&snapshot),
            [LivePid::IntakeAirTemperature, LivePid::ThrottlePosition,]
        );
    }

    #[test]
    fn native_selector_hides_measurements_with_unresolved_ecu_scale() {
        let snapshot =
            CapabilitySnapshot::from_offline_automatic_probe("A6", "7E8 06 41 00 00 23 80 00")
                .unwrap();

        let choices = supported_live_pids(&snapshot);
        assert!(!choices.contains(&LivePid::ManifoldAbsolutePressure));
        assert!(!choices.contains(&LivePid::MassAirFlow));
        assert!(choices.contains(&LivePid::IntakeAirTemperature));
        assert!(choices.contains(&LivePid::ThrottlePosition));
        let synthetic = sensor_choices(&snapshot);
        let labels: Vec<_> = synthetic.iter().map(|choice| choice.label).collect();
        assert_eq!(labels, ["Intake air temperature", "Throttle position"]);
        let detail = observed_capability_detail(&snapshot);
        assert!(detail
            .contains("Intake manifold absolute pressure=yes (scale unresolved; unavailable)"));
        assert!(detail.contains("Mass air flow=yes (scale unresolved; unavailable)"));
    }

    #[test]
    fn native_results_are_marked_as_observations_and_keep_missing_ecus() {
        let snapshot = synthetic_capability_snapshot().unwrap();
        let capabilities = observed_capability_detail(&snapshot);
        assert!(capabilities.starts_with("Observed PID 00 capability responses"));
        assert!(capabilities.contains("CAN 7E8: Load=no, Coolant=no, RPM=yes, Speed=yes"));

        let live = LiveRead {
            pid: LivePid::VehicleSpeed,
            readings: vec![EcuLiveReading {
                source: EcuSource::Can11(0x7E8),
                value: Scalar::new(0.0, Unit::KilometersPerHour, None),
                payload: vec![0x41, 0x0D, 0],
            }],
            missing_sources: vec![EcuSource::Can11(0x7E9)],
        };
        let live_detail = observed_live_detail(&live, UnitPreferences::default());
        assert!(live_detail.starts_with("OBSERVED RESPONSE"));
        assert!(live_detail.contains("CAN 7E8: 0 km/h"));
        assert!(live_detail.contains("CAN 7E9: no reply"));

        let service = DtcService::Permanent;
        let dtcs = DtcRead {
            service,
            replies: decode_elm_dtc_transaction("7E9 02 4A 00", service).unwrap(),
            missing_sources: vec![EcuSource::Can11(0x7E8)],
        };
        let dtc_detail = observed_dtc_detail(&dtcs);
        assert!(dtc_detail.starts_with("OBSERVED RESPONSE"));
        assert!(dtc_detail.contains("CAN 7E9: Zero codes reported"));
        assert!(dtc_detail.contains("CAN 7E8: no reply"));
    }

    #[test]
    fn readiness_detail_keeps_zero_mil_and_monitor_states_per_ecu() {
        let read = ReadinessRead {
            status: ReadinessReadStatus::Observed,
            replies: obdium::readiness::decode_can_readiness_transaction(
                "7E8 06 41 01 00 01 01 00",
            )
            .unwrap(),
            missing_sources: vec![EcuSource::Can11(0x7E9)],
            unsupported_sources: vec![EcuSource::Can11(0x7EA)],
        };
        let text = observed_readiness_detail(&read);
        assert!(text.starts_with("OBSERVED MODE 01 PID 01"));
        assert!(text.contains("CAN 7E8: MIL OFF; reported DTC count 0"));
        assert!(text.contains("Misfire: supported, complete"));
        assert!(text.contains("CAN 7E9: no reply"));
        assert!(text.contains("CAN 7EA: PID 01 unsupported"));
        assert!(!text.contains("MIL ON"));
    }

    #[test]
    fn readiness_no_data_never_displays_zero_or_complete_state() {
        let read = ReadinessRead {
            status: ReadinessReadStatus::NoData,
            replies: Vec::new(),
            missing_sources: vec![EcuSource::Can11(0x7E8)],
            unsupported_sources: Vec::new(),
        };
        let text = observed_readiness_detail(&read);
        assert!(text.starts_with("NO DATA"));
        assert!(text.contains("CAN 7E8: no reply"));
        assert!(!text.contains("reported DTC count 0"));
        assert!(!text.contains("complete"));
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
            assert!(format_live_read(&read, UnitPreferences::default())
                .contains(&format!("CAN 18DAF110: {expected}")));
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
        let speed_detail = format_live_read(&speed_read, preferences);
        assert!(speed_detail.contains("CAN 7E8: 62."));
        assert!(speed_detail.contains("mph"));
        assert!(!speed_detail.contains("km/h"));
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
        let temperature_detail = format_live_read(&temperature_read, preferences);
        assert!(temperature_detail.contains("CAN 7E8: 32 °F"));
        assert!(!temperature_detail.contains("°C"));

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
        assert!(speed_chart.series[0]
            .summary
            .contains("min 0.0 mph; max 62.1 mph; latest 62.1 mph"));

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
        assert!(temperature_chart.series[0]
            .summary
            .contains("min 32.0 °F; max 212.0 °F; latest 212.0 °F"));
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

        let detail = format_live_read(&iat_read, preferences);
        assert!(detail.contains("CAN 7E8: 68 °F"));
        assert!(detail.contains("CAN 7E9: no reply"));
        assert!(!detail.contains("68 °C"));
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
        let wrong_unit_detail = format_live_read(&wrong_unit_read, preferences);
        assert!(wrong_unit_detail.contains("CAN 7E8: invalid measurement"));
        assert!(!wrong_unit_detail.contains("CAN 7E8: 32 °F"));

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
        assert!(chart.series[0]
            .summary
            .contains("min 32.0 °F; max 68.0 °F; latest 68.0 °F"));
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

            let detail = format_live_read(&read, preferences);

            assert!(detail.contains("CAN 7E8: invalid measurement"));
            assert!(!detail.contains("CAN 7E8: 32 °F"));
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
            let detail = format_live_read(&read, preferences);
            assert!(detail.contains("unavailable: per-ECU scale has not been verified"));
            assert!(!detail.contains("100 kPa"));
            assert!(!detail.contains("50 g/s"));
        }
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
        assert!(chart
            .instruction
            .contains("Each ECU has its own vertical scale"));
        assert_eq!(chart.series.len(), 2);
        assert_eq!(chart.series[0].source, "CAN 7E8");
        assert!(chart.series[0].summary.contains("2 samples"));
        assert!(chart.series[0]
            .summary
            .contains("min 0.0 RPM; max 1000.0 RPM; latest 1000.0 RPM (8s ago)"));
        assert!(chart.series[0].commands.starts_with("M "));
        assert_eq!(chart.series[0].commands.matches("M ").count(), 1);
        assert_eq!(chart.series[1].source, "CAN 7E9");
        assert!(chart.series[1].summary.contains("1 sample"));
        assert!(chart.series[1].commands.contains("M "));
        assert_eq!(chart.series[1].commands.matches("M ").count(), 2);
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
        assert!(empty.instruction.contains("No successful reads yet"));
        assert!(empty.series.is_empty());
        assert!(observed_live_chart(
            &history,
            None,
            std::time::Instant::now(),
            UnitPreferences::default(),
        )
        .instruction
        .contains("Select a reported-supported measurement"));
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
        assert!(chart.instruction.contains("No successful reads yet"));
        assert!(chart.instruction.contains("History capacity reached"));
    }

    #[test]
    fn empty_or_invalid_live_read_is_not_displayed_as_zero() {
        let mut read = LiveRead {
            pid: LivePid::EngineSpeed,
            readings: Vec::new(),
            missing_sources: vec![EcuSource::Can11(0x7E9)],
        };
        let text = format_live_read(&read, UnitPreferences::default());
        assert!(text.contains("No validated ECU readings"));
        assert!(text.contains("CAN 7E9: no reply"));
        assert!(!text.contains("0 RPM"));
        for value in [
            Scalar::new(0.0, Unit::NoData, None),
            Scalar::new(f32::NAN, Unit::RPM, None),
        ] {
            read.readings = vec![EcuLiveReading {
                source: EcuSource::Can11(0x7E8),
                value,
                payload: Vec::new(),
            }];
            let text = format_live_read(&read, UnitPreferences::default());
            assert!(text.contains("CAN 7E8: invalid measurement"));
            assert!(!text.contains("0 RPM"));
        }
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
                ecu: CanId::Standard(0x7E8),
                codes: decode_can_dtc_payload(&payload).unwrap(),
                payload: payload.into(),
            }],
            missing_sources: vec![EcuSource::Can11(0x7E9)],
        };

        let rows = dtc_display_rows(&read);
        assert_eq!(dtc_service_index(read.service), 0);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].kind, DtcDisplayKind::Codes);
        assert_eq!(rows[0].source, "CAN 7E8");
        assert_eq!(rows[0].codes, "P143C, P0001, P0002, P0003");
        assert_eq!(rows[0].omitted, "1");
        assert_eq!(rows[1].kind, DtcDisplayKind::NoReply);
        assert_eq!(rows[1].source, "CAN 7E9");
        assert!(rows[1].codes.is_empty());
    }

    #[test]
    fn dtc_display_rows_distinguish_zero_codes_from_no_validated_replies() {
        let zero_codes = DtcRead {
            service: DtcService::Pending,
            replies: decode_elm_dtc_transaction("7E8 02 47 00", DtcService::Pending).unwrap(),
            missing_sources: Vec::new(),
        };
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
        let read = DtcRead {
            service,
            replies: decode_elm_dtc_transaction("7E8 02 47 00", service).unwrap(),
            missing_sources: vec![EcuSource::Can11(0x7E9)],
        };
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
