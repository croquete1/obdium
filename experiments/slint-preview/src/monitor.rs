use crate::{
    diagnostic_view::{can_source, source_text},
    MonitorKind, MonitorRow, MonitorStatus, MonitorSupport, PreviewWindow,
};
use obdium::mid::{
    Mode06ParseError, MonitorDiscoveryError, MonitorObservation, MonitorReadEvidence,
    MonitorSupportEvidence, RecordedMonitorError,
};
use slint::{ModelRc, VecModel};

pub(crate) type Results = Result<Vec<MonitorObservation>, RecordedMonitorError>;
const MAX_ROWS: usize = 32;

/// Positions only. Discovery, adjacency and response validation remain in the core.
#[derive(Default)]
pub(crate) struct RequestIndex {
    pub(crate) text: String,
    pub(crate) limited: bool,
}

impl RequestIndex {
    pub(crate) fn from_entries(entries: &[crate::recording::RecordingEntry]) -> Self {
        let mut labels = Vec::new();
        for (index, entry) in entries.iter().enumerate() {
            if !entry.is_arbitrary() || entry.request.len() != 4 {
                continue;
            }
            let Some(mid) = entry.request.strip_prefix("06") else {
                continue;
            };
            if !mid.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                continue;
            }
            if labels.len() == MAX_ROWS {
                return Self {
                    text: labels.join(" · "),
                    limited: true,
                };
            }
            labels.push(format!("#{} 06{}", index + 1, mid.to_ascii_uppercase()));
        }
        Self {
            text: labels.join(" · "),
            limited: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Query {
    entry: usize,
    mid: u8,
}

impl Query {
    pub(crate) fn parse(entry: &str, mid: &str) -> Option<Self> {
        if entry.is_empty()
            || entry.len() > 10
            || !entry.bytes().all(|b| b.is_ascii_digit())
            || mid.len() != 2
            || !mid.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return None;
        }
        let entry = entry.parse::<usize>().ok()?;
        let mid = u8::from_str_radix(mid, 16).ok()?;
        (entry > 0 && mid & 0x1f != 0).then_some(Self { entry, mid })
    }

    pub(crate) fn read(self, core: &obdium::OBD) -> Results {
        core.recorded_mode06_monitor(self.entry, self.mid)
    }
}

fn add_scaled_values(row: &mut MonitorRow, record: obdium::mid::RawMonitorResult) {
    use obdium::mid::{MonitorLimitRelation, MonitorUnit};
    let Some(scaled) = record.scale() else { return };
    let (unit, precision) = match scaled.unit {
        MonitorUnit::Count => (crate::MonitorDisplayUnit::Count, 0),
        MonitorUnit::Millivolt => (crate::MonitorDisplayUnit::Millivolt, 3),
        MonitorUnit::Volt => (crate::MonitorDisplayUnit::Volt, 2),
        MonitorUnit::Millisecond => (crate::MonitorDisplayUnit::Millisecond, 0),
        MonitorUnit::Celsius => (crate::MonitorDisplayUnit::Celsius, 1),
    };
    row.unit = unit;
    row.value = format!("{:.*}", precision, scaled.value).into();
    row.minimum = format!("{:.*}", precision, scaled.min).into();
    row.maximum = format!("{:.*}", precision, scaled.max).into();
    row.inverted = scaled.numerical_relation == MonitorLimitRelation::InvertedLimits;
    row.relation = match scaled.numerical_relation {
        MonitorLimitRelation::Below => crate::LimitPosition::Below,
        MonitorLimitRelation::Within => crate::LimitPosition::Within,
        MonitorLimitRelation::Above => crate::LimitPosition::Above,
        MonitorLimitRelation::InvertedLimits => return,
    };
    // Extend the displayed domain to include an outlying observation.
    // Equal limits still identify a single position, never a full band.
    let low = scaled.min.min(scaled.value);
    let span = scaled.max.max(scaled.value) - low;
    let position = |value: f64| {
        if span > 0. {
            ((value - low) / span) as f32
        } else {
            0.5
        }
    };
    row.low_x = position(scaled.min);
    row.high_x = position(scaled.max);
    row.value_x = position(scaled.value);
}

pub(crate) fn display_rows(observations: &[MonitorObservation]) -> (Vec<MonitorRow>, bool) {
    let mut rows = Vec::new();
    for observation in observations {
        let count = match &observation.read {
            MonitorReadEvidence::Reported(records) => records.len(),
            _ => 1,
        };
        // Do not truncate a single ECU's set of repeated TIDs.
        if count > MAX_ROWS - rows.len() {
            return (rows, true);
        }
        let base = MonitorRow {
            source: source_text(can_source(observation.ecu)).into(),
            support: match observation.support {
                MonitorSupportEvidence::Advertised => MonitorSupport::Advertised,
                MonitorSupportEvidence::NotAdvertised => MonitorSupport::NotAdvertised,
                MonitorSupportEvidence::PageNotObserved => MonitorSupport::PageMissing,
                MonitorSupportEvidence::EcuNotInventoried => MonitorSupport::UnknownEcu,
            },
            ..Default::default()
        };
        match &observation.read {
            MonitorReadEvidence::NotObserved => rows.push(MonitorRow {
                kind: MonitorKind::Missing,
                ..base
            }),
            MonitorReadEvidence::AdapterNoData => rows.push(MonitorRow {
                kind: MonitorKind::NoData,
                ..base
            }),
            MonitorReadEvidence::Reported(records) => {
                for record in records {
                    let mut row = MonitorRow {
                        kind: MonitorKind::Raw,
                        tid: format!("{:02X}", record.tid).into(),
                        scaling: format!("{:02X}", record.scaling_id).into(),
                        words: format!(
                            "{:04X} / {:04X} / {:04X}",
                            record.value_raw, record.min_raw, record.max_raw
                        )
                        .into(),
                        ..base.clone()
                    };
                    add_scaled_values(&mut row, *record);
                    rows.push(row);
                }
            }
        }
    }
    (rows, false)
}

pub(crate) fn clear(ui: &PreviewWindow) {
    ui.set_monitor_rows(ModelRc::default());
    ui.set_monitor_status(MonitorStatus::Idle);
    ui.set_monitor_identity(Default::default());
    ui.set_monitor_limited(false);
}

fn error_status(error: RecordedMonitorError) -> MonitorStatus {
    use RecordedMonitorError as Error;
    match error {
        Error::EmptyResponse => MonitorStatus::Empty,
        Error::NotAdvertised => MonitorStatus::Unsupported,
        Error::NoRecording | Error::MissingEntry | Error::UnexpectedRequest => {
            MonitorStatus::Sequence
        }
        Error::Discovery(MonitorDiscoveryError::Parse(Mode06ParseError::NoData))
        | Error::Result(Mode06ParseError::NoData) => MonitorStatus::NoData,
        Error::Discovery(MonitorDiscoveryError::Parse(Mode06ParseError::NegativeResponse {
            code,
            ..
        }))
        | Error::Result(Mode06ParseError::NegativeResponse { code, .. }) => {
            if code == crate::RESPONSE_PENDING_NRC {
                MonitorStatus::ResponsePending
            } else {
                MonitorStatus::Negative
            }
        }
        _ => MonitorStatus::Invalid,
    }
}

pub(crate) fn render(ui: &PreviewWindow, query: Query, result: Results) {
    clear(ui);
    ui.set_monitor_identity(format!("#{} · MID {:02X}", query.entry, query.mid).into());
    let status = match result {
        Ok(observations) if !observations.is_empty() => {
            let (rows, limited) = display_rows(&observations);
            ui.set_monitor_rows(ModelRc::new(VecModel::from(rows)));
            ui.set_monitor_limited(limited);
            MonitorStatus::Observed
        }
        Ok(_) => MonitorStatus::Empty,
        Err(error) => {
            if let RecordedMonitorError::Discovery(MonitorDiscoveryError::Parse(
                Mode06ParseError::NegativeResponse { ecu, code },
            ))
            | RecordedMonitorError::Result(Mode06ParseError::NegativeResponse { ecu, code }) =
                error
            {
                let source = source_text(can_source(ecu));
                ui.set_monitor_identity(
                    format!(
                        "{} · {source} · NRC 0x{code:02X}",
                        ui.get_monitor_identity()
                    )
                    .into(),
                );
            }
            error_status(error)
        }
    };
    ui.set_monitor_status(status);
}

pub(crate) fn verify_window(ui: &PreviewWindow) -> std::io::Result<()> {
    use crate::{apply_ui_language, UiLanguage};
    use obdium::{isotp::CanId, mid::RawMonitorResult};
    use slint::Model;
    use std::io::Error;

    let query = Query { entry: 1, mid: 1 };
    let ecu = CanId::Standard(0x7E8);
    let sample = RawMonitorResult {
        ecu,
        mid: 1,
        tid: 2,
        scaling_id: 0xFE,
        value_raw: 0,
        min_raw: 0,
        max_raw: 1,
    };
    render(
        ui,
        query,
        Ok(vec![MonitorObservation {
            ecu,
            mid: 1,
            support: MonitorSupportEvidence::Advertised,
            read: MonitorReadEvidence::Reported(vec![
                sample,
                RawMonitorResult {
                    scaling_id: 0x0A,
                    value_raw: 1,
                    max_raw: 2,
                    ..sample
                },
            ]),
        }]),
    );
    let row = ui
        .get_monitor_rows()
        .row_data(0)
        .ok_or_else(|| Error::other("Missing recorded monitor"))?;
    let scaled = ui
        .get_monitor_rows()
        .row_data(1)
        .ok_or_else(|| Error::other("Missing scaled monitor"))?;
    for (language, expected, converted) in [
        (UiLanguage::PortuguesePortugal, "CAN 7E8 · Suporte para o MID indicado · TID 02 · UASID FE · Valor / mínimo / máximo (hex) 0000 / 0000 / 0001 · Escala não suportada", "0001 / 0000 / 0002 · Valor / mínimo / máximo (mV) 0,122 / 0,000 / 0,244"),
        (UiLanguage::English, "CAN 7E8 · MID advertised · TID 02 · UASID FE · Value / minimum / maximum (hex) 0000 / 0000 / 0001 · Unsupported scale", "0001 / 0000 / 0002 · Value / minimum / maximum (mV) 0.122 / 0.000 / 0.244"),
    ] {
        apply_ui_language(ui, language).map_err(Error::other)?;
        if ui.invoke_monitor_row_text(row.clone()) != expected || ui.get_monitor_identity() != "#1 · MID 01"
            || !ui.invoke_monitor_row_text(scaled.clone()).ends_with(converted) {
            return Err(Error::other("Recorded monitor language, scaling or identity mismatch"));
        }
    }
    render(
        ui,
        query,
        Err(RecordedMonitorError::Result(
            Mode06ParseError::NegativeResponse { ecu, code: 0x22 },
        )),
    );
    if ui.get_monitor_identity() != "#1 · MID 01 · CAN 7E8 · NRC 0x22"
        || ui.get_monitor_status() != MonitorStatus::Negative
        || ui.get_monitor_rows().row_count() != 0
    {
        return Err(Error::other("Negative monitor reply masked by stale data"));
    }
    ui.invoke_inspect_monitor("0".into(), "20".into());
    if ui.get_monitor_status() != MonitorStatus::Input
        || !ui.get_monitor_identity().is_empty()
        || ui.get_recording_replay_pending()
    {
        return Err(Error::other("Invalid recorded monitor accepted"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use obdium::{isotp::CanId, mid::RawMonitorResult};

    #[test]
    fn scaled_values_keep_signed_limits_precision_and_unknown_scales_separate() {
        use crate::MonitorDisplayUnit as Unit;
        let sample = RawMonitorResult {
            ecu: CanId::Standard(0x7E8),
            mid: 1,
            tid: 2,
            scaling_id: 0x90,
            value_raw: 0xFFFF,
            min_raw: 0x8000,
            max_raw: 0x7FFF,
        };
        for (scaling_id, unit, value) in [
            (0x0A, Unit::Millivolt, "7995.270"),
            (0x0C, Unit::Volt, "655.35"),
            (0x10, Unit::Millisecond, "65535"),
            (0x16, Unit::Celsius, "6513.5"),
            (0x24, Unit::Count, "65535"),
            (0x90, Unit::Millisecond, "-1"),
            (0xFE, Unit::Unknown, ""),
        ] {
            let mut row = MonitorRow::default();
            add_scaled_values(
                &mut row,
                RawMonitorResult {
                    scaling_id,
                    ..sample
                },
            );
            assert_eq!(row.unit, unit);
            assert_eq!(row.value, value);
            match unit {
                Unit::Unknown => assert!(row.minimum.is_empty() && row.maximum.is_empty()),
                _ if scaling_id == 0x90 => {
                    assert_eq!(row.minimum, "-32768");
                    assert_eq!(row.maximum, "32767");
                    assert!(!row.inverted);
                }
                _ => assert!(row.inverted),
            }
        }
    }

    #[test]
    fn numeric_bands_include_outliers_and_keep_unusable_limits_off_the_scale() {
        use crate::LimitPosition::{Above, Below, Unavailable, Within};
        let project = |value_raw, min_raw, max_raw, scaling_id| {
            let mut row = MonitorRow::default();
            add_scaled_values(
                &mut row,
                RawMonitorResult {
                    ecu: CanId::Standard(0x7E8),
                    mid: 1,
                    tid: 2,
                    scaling_id,
                    value_raw,
                    min_raw,
                    max_raw,
                },
            );
            (row.relation, row.low_x, row.value_x, row.high_x)
        };
        assert_eq!(project(0, 10, 20, 0x24), (Below, 0.5, 0., 1.));
        assert_eq!(project(20, 0, 10, 0x24), (Above, 0., 1., 0.5));
        assert_eq!(project(0, 0xfff6, 10, 0x90), (Within, 0., 0.5, 1.));
        assert_eq!(project(0, 0, 0, 0x24), (Within, 0.5, 0.5, 0.5));
        assert_eq!(project(5, 10, 0, 0x24).0, Unavailable);
        assert_eq!(project(5, 0, 10, 0xfe).0, Unavailable);
    }

    #[test]
    fn index_preserves_entry_numbers_without_echoing_untrusted_commands() {
        let entries: Vec<crate::recording::RecordingEntry> = serde_json::from_str(
            r#"[
            {"request":"0600","request_type":"Arbitrary","response":""},
            {"request":"0601","response":""},
            {"request":"06+1","request_type":"Arbitrary","response":""},
            {"request":"0601\r04","request_type":"Arbitrary","response":""},
            {"request":"06af","request_type":"Arbitrary","response":""}
        ]"#,
        )
        .unwrap();
        let index = RequestIndex::from_entries(&entries);
        assert_eq!(index.text, "#1 0600 · #5 06AF");
        assert!(!index.limited);
        let repeated = vec![entries[0].clone(); MAX_ROWS + 1];
        assert!(!RequestIndex::from_entries(&repeated[..MAX_ROWS]).limited);
        let index = RequestIndex::from_entries(&repeated);
        assert!(index.limited);
        assert!(index.text.ends_with("#32 0600"));
    }

    #[test]
    fn only_positive_entries_and_single_monitor_ids_are_accepted() {
        for entry in ["", "0", " 1", "+1", "1.0", "12345678901"] {
            assert!(Query::parse(entry, "01").is_none());
        }
        for mid in ["", "0", "00", "20", "E0", "01 04", "+1", "٠", "zz"] {
            assert!(Query::parse("1", mid).is_none());
        }
        assert_eq!(
            Query::parse("2", "af"),
            Some(Query {
                entry: 2,
                mid: 0xAF
            })
        );
    }

    #[test]
    fn repeated_tests_are_kept_together_and_no_data_is_not_zero() {
        let ecu = CanId::Standard(0x7E8);
        let mut observation = MonitorObservation {
            ecu,
            mid: 1,
            support: MonitorSupportEvidence::Advertised,
            read: MonitorReadEvidence::AdapterNoData,
        };
        let row = display_rows(std::slice::from_ref(&observation)).0.remove(0);
        assert_eq!(row.kind, MonitorKind::NoData);
        assert!(row.words.is_empty());
        let record = RawMonitorResult {
            ecu,
            mid: 1,
            tid: 2,
            scaling_id: 0xFE,
            value_raw: 0,
            min_raw: 0,
            max_raw: 1,
        };
        observation.read = MonitorReadEvidence::Reported(vec![record; MAX_ROWS]);
        let (rows, limited) = display_rows(std::slice::from_ref(&observation));
        assert_eq!(rows.len(), MAX_ROWS);
        assert!(!limited);
        assert_eq!(rows[0].words, "0000 / 0000 / 0001");
        observation.read = MonitorReadEvidence::Reported(vec![record; MAX_ROWS + 1]);
        let (rows, limited) = display_rows(&[observation]);
        assert!(rows.is_empty() && limited);
    }
}
