//! Offline views share the same immutable snapshot as ordered replay.
pub(crate) use obdium::{replay::ReplayEntry as RecordingEntry, ReplaySummary as RecordingSummary};
pub(crate) type Entries = std::sync::Arc<[RecordingEntry]>;

pub(crate) fn start_replay(
    core: &mut obdium::OBD,
    path: &std::path::Path,
) -> Result<RecordingSummary, obdium::ReplayError> {
    let file = crate::oem_profiles::open_regular_file(path)
        .map_err(|error| obdium::ReplayError::RecordingIo(error.kind()))?;
    core.start_ordered_replay_file(file)
}

pub(crate) const MAX_FRAME_ROWS: usize = 32;

pub(crate) fn recorded_number(value: f32, unit: obdium::scalar::Unit) -> String {
    use obdium::scalar::Unit;
    match unit {
        Unit::MilesPerHour => format!("{value:.2}"),
        Unit::Fahrenheit => format!("{value:.1}"),
        _ => value.to_string(),
    }
}

pub(super) fn recorded_measurement(
    value: &obdium::scalar::Scalar,
    pid: obdium::live_data::LivePid,
    row: &crate::RecordedFrame,
) -> crate::RecordedFrame {
    use obdium::scalar::Unit;
    let mut result = crate::RecordedFrame {
        pid: crate::slint_capability_pid_name(pid),
        value: recorded_number(value.value, value.unit).into(),
        unit: value.unit.as_str().into(),
        ..row.clone()
    };
    // Derive both displays from the original sample, never from a rounded value.
    let target = match value.unit {
        Unit::KilometersPerHour => Unit::MilesPerHour,
        Unit::Celsius => Unit::Fahrenheit,
        _ => return result,
    };
    if let Some(converted) = value.convert(target) {
        result.alternate_value = recorded_number(converted.value, converted.unit).into();
        result.alternate_unit = converted.unit.as_str().into();
    }
    result
}

pub(crate) fn replay_rows(
    pid: obdium::live_data::LivePid,
    read: &obdium::replay::RecordedLiveRead,
) -> Result<Vec<crate::ReplayRow>, obdium::ReplayError> {
    use crate::{
        diagnostic_view::{can_source, source_text},
        ReplayKind, ReplayRow,
    };
    use obdium::{
        replay::{RecordedLiveOutcome as Outcome, RecordedLiveValue as Value},
        ReplayError,
    };
    if read.pid != pid || read.entry == 0 {
        return Err(ReplayError::InvalidResponse);
    }
    let sample = crate::RecordedFrame {
        entry: read.entry.to_string().into(),
        ..Default::default()
    };
    let replies = match &read.outcome {
        Outcome::Replies(replies) if (1..=MAX_FRAME_ROWS).contains(&replies.len()) => replies,
        Outcome::Replies(_) => return Err(ReplayError::InvalidResponse),
        other => {
            return Ok(vec![ReplayRow {
                sample,
                kind: if matches!(other, Outcome::Empty) {
                    ReplayKind::Empty
                } else {
                    ReplayKind::NoData
                },
                ..Default::default()
            }])
        }
    };
    replies
        .iter()
        .map(|reply| {
            if !(3..=4).contains(&reply.payload.len()) {
                return Err(ReplayError::InvalidResponse);
            }
            let mut row = ReplayRow {
                sample: sample.clone(),
                payload: crate::diagnostic_view::payload_text(&reply.payload).into(),
                ..Default::default()
            };
            if let Some(id) = reply.source {
                row.sample.source = source_text(can_source(id)).into();
            }
            row.kind = match &reply.value {
                Value::Measurement(_) if pid.requires_verified_ecu_scale() => {
                    return Err(ReplayError::InvalidResponse);
                }
                Value::Measurement(value) => {
                    row.sample = recorded_measurement(value, pid, &row.sample);
                    ReplayKind::Measurement
                }
                Value::ConfiguredMeasurement {
                    value,
                    configuration_pid,
                    evidence,
                } => {
                    let expected_configuration_pid = match pid {
                        obdium::live_data::LivePid::ManifoldAbsolutePressure => 0x4F,
                        obdium::live_data::LivePid::MassAirFlow => 0x50,
                        _ => return Err(ReplayError::InvalidResponse),
                    };
                    if *configuration_pid != expected_configuration_pid {
                        return Err(ReplayError::InvalidResponse);
                    }
                    row.sample = recorded_measurement(value, pid, &row.sample);
                    match evidence {
                        obdium::live_data::LiveScaleEvidenceKind::ExplicitConfiguration(_) => {
                            ReplayKind::ConfiguredMeasurement
                        }
                        obdium::live_data::LiveScaleEvidenceKind::ReportedUnsupported => {
                            ReplayKind::ReportedStandardMeasurement
                        }
                    }
                }
                Value::Negative { code } => {
                    row.nrc = format!("{code:02X}").into();
                    if *code == crate::RESPONSE_PENDING_NRC {
                        ReplayKind::ResponsePending
                    } else {
                        ReplayKind::Negative
                    }
                }
                Value::ScaleRequired => ReplayKind::ScaleRequired,
            };
            Ok(row)
        })
        .collect()
}

pub(super) fn negative_frame(bytes: [u8; 3], row: crate::RecordedFrame) -> crate::RecordedFrame {
    let [_, _, code] = bytes;
    crate::RecordedFrame {
        response: if code == crate::RESPONSE_PENDING_NRC {
            crate::FrameResponse::Pending
        } else {
            crate::FrameResponse::Negative
        },
        nrc: format!("{code:02X}").into(),
        payload: crate::diagnostic_view::payload_text(&bytes).into(),
        ..row
    }
}

fn decode_frame_rows(
    response: &str,
    frame: u8,
    pid: Option<obdium::live_data::LivePid>,
    row: &crate::RecordedFrame,
) -> Result<Vec<crate::RecordedFrame>, obdium::diagnostics::FreezeFrameError> {
    use crate::diagnostic_view::{can_source, payload_text, source_text};
    use obdium::diagnostics::{decode_recorded_frame_replies, RecordedFrameReply};

    let with_source = |ecu, bytes: &[u8]| crate::RecordedFrame {
        source: source_text(can_source(ecu)).into(),
        payload: payload_text(bytes).into(),
        ..row.clone()
    };
    Ok(decode_recorded_frame_replies(response, pid, frame)?
        .into_iter()
        .map(|reply| match reply {
            RecordedFrameReply::Identity(identity) => crate::RecordedFrame {
                code: identity.code.unwrap_or_default().into(),
                ..with_source(identity.ecu, &identity.payload)
            },
            RecordedFrameReply::Measurement { pid, sample } => recorded_measurement(
                &sample.value,
                pid,
                &with_source(sample.ecu, &sample.payload),
            ),
            RecordedFrameReply::Negative { ecu, payload } => negative_frame(
                payload,
                crate::RecordedFrame {
                    source: source_text(can_source(ecu)).into(),
                    ..row.clone()
                },
            ),
        })
        .collect())
}

/// Only indexed Mode 02 requests in complete recordings. Never associate
/// different transactions by frame number or infer an index from the reply.
pub(crate) fn recorded_frames(entries: &[RecordingEntry]) -> (Vec<crate::RecordedFrame>, bool) {
    use obdium::replay::RecordedFrameBody;
    let mut rows = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        let Some(("02", rest)) = entry.request.split_at_checked(2) else {
            continue;
        };
        let Some((number, suffix)) = rest.split_at_checked(2) else {
            continue;
        };
        let pid = if number == "02" {
            None
        } else {
            if !number.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                continue;
            }
            let Some(pid) = u8::from_str_radix(number, 16)
                .ok()
                .and_then(obdium::diagnostics::recorded_measurement_pid)
            else {
                continue;
            };
            Some(pid)
        };
        if rows.len() == MAX_FRAME_ROWS {
            return (rows, true);
        }
        let mut row = crate::RecordedFrame {
            entry: (index + 1).to_string().into(),
            ..Default::default()
        };
        if !entry.is_arbitrary()
            || suffix.len() != 2
            || !suffix.bytes().all(|b| b.is_ascii_hexdigit())
        {
            rows.push(row);
            continue;
        }
        let Ok(frame) = u8::from_str_radix(suffix, 16) else {
            rows.push(row);
            continue;
        };
        row.requested_pid = number.to_ascii_uppercase().into();
        row.frame = format!("{frame:02X}").into();
        let replies = match entry.recorded_frame_body() {
            Ok(RecordedFrameBody::Payload(body)) => decode_frame_rows(&body, frame, pid, &row),
            Ok(RecordedFrameBody::Empty) => {
                row.empty_response = true;
                rows.push(row);
                continue;
            }
            Ok(RecordedFrameBody::NoData) => {
                row.no_data = true;
                rows.push(row);
                continue;
            }
            Err(
                error @ (obdium::ReplayError::AdapterFailure(_)
                | obdium::ReplayError::ProtocolUnavailable),
            ) => {
                row.fault = crate::replay_error_status(error);
                rows.push(row);
                continue;
            }
            Err(_) => {
                rows.push(row);
                continue;
            }
        };
        let Ok(replies) = replies else {
            rows.push(row);
            continue;
        };
        if replies.is_empty() {
            rows.push(row);
            continue;
        }
        if replies.len() > MAX_FRAME_ROWS - rows.len() {
            return (rows, true);
        }
        rows.extend(replies);
    }
    (rows, false)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::RecordingSummary;
    use obdium::{ReplayError, OBD};
    #[test]
    fn replay_rejects_numeric_values_without_verified_ecu_scaling() {
        use obdium::{
            live_data::LivePid,
            replay::{RecordedLiveOutcome, RecordedLiveRead, RecordedLiveReply, RecordedLiveValue},
            scalar::{Scalar, Unit},
        };
        for (pid, payload, unit) in [
            (
                LivePid::ManifoldAbsolutePressure,
                vec![0x41, 0x0B, 0x64],
                Unit::KiloPascal,
            ),
            (
                LivePid::MassAirFlow,
                vec![0x41, 0x10, 0x00, 0x64],
                Unit::GramsPerSecond,
            ),
        ] {
            let read = RecordedLiveRead {
                pid,
                entry: 1,
                outcome: RecordedLiveOutcome::Replies(vec![RecordedLiveReply {
                    source: Some(obdium::isotp::CanId::Standard(0x7E8)),
                    payload,
                    value: RecordedLiveValue::Measurement(Scalar { value: 1.0, unit }),
                }]),
            };
            assert!(matches!(
                super::replay_rows(pid, &read),
                Err(ReplayError::InvalidResponse)
            ));
        }
    }

    #[test]
    fn replay_scale_label_follows_recorded_configuration_evidence() {
        use obdium::{
            isotp::CanId,
            live_data::{LivePid, LiveScaleEvidenceKind},
            replay::{RecordedLiveOutcome, RecordedLiveRead, RecordedLiveReply, RecordedLiveValue},
            scalar::{Scalar, Unit},
        };

        for (evidence, expected_kind) in [
            (
                LiveScaleEvidenceKind::ExplicitConfiguration([10, 0, 0, 0]),
                crate::ReplayKind::ConfiguredMeasurement,
            ),
            (
                LiveScaleEvidenceKind::ReportedUnsupported,
                crate::ReplayKind::ReportedStandardMeasurement,
            ),
        ] {
            let read = RecordedLiveRead {
                pid: LivePid::MassAirFlow,
                entry: 7,
                outcome: RecordedLiveOutcome::Replies(vec![RecordedLiveReply {
                    source: Some(CanId::Standard(0x7E8)),
                    payload: vec![0x41, 0x10, 0x19, 0x9A],
                    value: RecordedLiveValue::ConfiguredMeasurement {
                        value: Scalar {
                            value: 10.0,
                            unit: Unit::GramsPerSecond,
                        },
                        configuration_pid: 0x50,
                        evidence,
                    },
                }]),
            };
            let rows = super::replay_rows(LivePid::MassAirFlow, &read).unwrap();
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].kind, expected_kind);
            assert_eq!(rows[0].sample.value.as_str(), "10");
        }
    }

    struct ImportedRecording {
        summary: RecordingSummary,
        entries: Option<super::Entries>,
    }
    fn summarize_bytes(contents: &[u8]) -> Result<RecordingSummary, RecordingImportError> {
        import_recording(&TemporaryRecording::new(contents).0).map(|i| i.summary)
    }
    use std::path::Path;

    const MAX_RECORDING_BYTES: u64 = 16 * 1024 * 1024;
    const MAX_RECORDING_ENTRIES: usize = 100_000;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) enum RecordingImportError {
        TooLarge,
        Read,
        Invalid,
    }

    fn import_recording(path: &Path) -> Result<ImportedRecording, RecordingImportError> {
        let mut core = OBD::new();
        super::start_replay(&mut core, path)
            .map(|summary| ImportedRecording {
                summary,
                entries: core.complete_ordered_entries(),
            })
            .map_err(|err| match err {
                ReplayError::RecordingTooLarge => RecordingImportError::TooLarge,
                ReplayError::RecordingIo(_) => RecordingImportError::Read,
                ReplayError::InvalidRecording | ReplayError::InvalidSchema => {
                    RecordingImportError::Invalid
                }
                other => panic!("unexpected replay error: {other:?}"),
            })
    }

    use std::fs::{self, OpenOptions};
    use std::io::Write;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    #[test]
    fn indexed_mode_two_import_uses_the_exporters_six_character_command_type() {
        let data =
            r#"{"request":"02020A","request_type":"Arbitrary","response":"7E8 05 42 02 0A 03 00"}"#;
        for contents in [format!("[{data}]"), format!("{data}\n")] {
            let path = TemporaryRecording::new(contents.as_bytes());
            let imported = import_recording(&path.0).expect("recorded transaction");
            let entries = imported.entries.expect("complete recording");
            let (rows, limited) = super::recorded_frames(&entries);
            assert!(!limited);
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].frame.as_str(), "0A");
            assert_eq!(rows[0].code.as_str(), "P0300");
        }
    }

    fn frame_entry(request: &str, response: &str) -> super::RecordingEntry {
        serde_json::from_value(
            serde_json::json!({"request":request,"response":response,"request_type":"Arbitrary"}),
        )
        .expect("fixture")
    }

    #[test]
    fn mixed_frame_replies_keep_zero_and_negative_sources_without_crossing_entries() {
        let entries = [
            frame_entry("020C0A", "7E8 05 42 0C 0A 00 00\r7E9 03 7F 02 78"),
            frame_entry("02020B", "18DAF110 03 7F 02 22\r18DAF111 05 42 02 0B 03 00"),
        ];
        let (rows, limited) = super::recorded_frames(&entries);
        assert!(!limited);
        assert_eq!(rows.len(), 4);
        for (row, (entry, frame, source, payload)) in rows.iter().zip([
            ("1", "0A", "CAN 7E8", "42 0C 0A 00 00"),
            ("1", "0A", "CAN 7E9", "7F 02 78"),
            ("2", "0B", "CAN 18DAF110", "7F 02 22"),
            ("2", "0B", "CAN 18DAF111", "42 02 0B 03 00"),
        ]) {
            assert_eq!(row.entry, entry);
            assert_eq!(row.frame, frame);
            assert_eq!(row.source, source);
            assert_eq!(row.payload, payload);
        }
        assert_eq!(rows[0].response, crate::FrameResponse::Positive);
        assert_eq!(rows[0].value, "0");
        assert_eq!(rows[1].response, crate::FrameResponse::Pending);
        assert_eq!(rows[1].nrc, "78");
        assert_eq!(rows[1].requested_pid, "0C");
        assert_eq!(rows[2].response, crate::FrameResponse::Negative);
        assert_eq!(rows[2].nrc, "22");
        assert_eq!(rows[2].requested_pid, "02");
        assert_eq!(rows[3].code, "P0300");
        for row in &rows[1..3] {
            assert!(row.value.is_empty() && row.code.is_empty() && row.unit.is_empty());
            assert!(!row.empty_response && !row.no_data);
        }
    }

    #[test]
    fn frame_faults_keep_context_and_discard_partial_measurements() {
        use crate::UiStatus;
        let cases = [
            ("BUFFER FULL", UiStatus::RecordingReplayBufferFull),
            ("BUS BUSY", UiStatus::RecordingReplayBusBusy),
            ("BUS ERROR", UiStatus::RecordingReplayBusError),
            ("CAN ERROR", UiStatus::RecordingReplayCanError),
            ("DATA ERROR", UiStatus::RecordingReplayDataError),
            ("<RX ERROR", UiStatus::RecordingReplayRxError),
            ("FB ERROR", UiStatus::RecordingReplayFeedbackError),
            ("STOPPED", UiStatus::RecordingReplayStopped),
            (
                "UNABLE TO CONNECT",
                UiStatus::RecordingReplayProtocolUnavailable,
            ),
            (
                "BUFFER FULL\rLV RESET",
                UiStatus::RecordingReplayAdapterReset,
            ),
        ];
        for (marker, status) in cases {
            let entries = [
                frame_entry(
                    "020C0A",
                    &format!("020C0A\r7E8 05 42 0C 0A 1A F9\r{marker}>"),
                ),
                frame_entry("020C0A", "7E8 05 42 0C 0A 00 00"),
            ];
            let (rows, limited) = super::recorded_frames(&entries);
            assert!(!limited);
            assert_eq!(rows.len(), 2);
            let first = &rows[0];
            assert_eq!(first.fault, status, "{marker}");
            assert_eq!(first.frame, "0A");
            assert_eq!(first.entry, "1");
            assert!(!first.no_data && !first.empty_response);
            assert!(first.payload.is_empty() && first.value.is_empty() && first.source.is_empty());
            assert_eq!(rows[1].fault, UiStatus::None);
            assert_eq!(rows[1].value, "0");
        }
    }

    #[test]
    fn frame_no_data_never_implies_an_empty_reply_or_absent_code() {
        let entries = [
            frame_entry("020200", "NO DATA"),
            frame_entry("020C0A", "020C0A\rSEARCHING...\rNODATA\r>"),
            frame_entry("020200", ""),
            frame_entry("020200", "020201\rNO DATA>"),
            frame_entry("020200", "7E8 05 42 02 00 00 00"),
        ];
        let (rows, limited) = super::recorded_frames(&entries);
        assert!(!limited);
        assert_eq!(rows.len(), 5);
        assert_eq!(rows[1].frame, "0A");
        assert_eq!(rows[1].entry, "2");
        for (index, row) in rows.iter().enumerate() {
            assert_eq!(row.no_data, index < 2);
            assert_eq!(row.empty_response, index == 2);
            assert_eq!(row.source.is_empty(), index != 4);
        }
        assert!(rows[4].code.is_empty());
        assert_eq!(rows[4].payload, "42 02 00 00 00");
    }

    #[test]
    fn recorded_frames_validate_echo_before_decoding_each_transaction() {
        let entries = [
            frame_entry("020200", "020200\r7E8 05 42 02 00 03 00\r>"),
            frame_entry("020C0A", "020c0a\r7E9 05 42 0C 0A 1A F9\r>"),
            frame_entry("020200", "020201\r7E8 05 42 02 00 03 00\r>"),
            frame_entry("020C0A", "7E9 05 42 0C 0A 1A F9>>"),
            frame_entry("020C0A", "020C0A\r>"),
            frame_entry("020C0A", "NO DATA\r7E9 05 42 0C 0A 1A F9"),
        ];
        let (rows, limited) = super::recorded_frames(&entries);
        assert!(!limited);
        assert_eq!(rows.len(), entries.len());
        assert_eq!(rows[0].code, "P0300");
        assert_eq!(rows[1].source, "CAN 7E9");
        assert_eq!(rows[1].value, "1726.25");
        assert!(rows[2..]
            .iter()
            .all(|row| row.source.is_empty() && row.payload.is_empty() && !row.empty_response));
    }

    #[test]
    fn recorded_frames_keep_ecu_code_absence_and_request_identity_separate() {
        let reply = "7E8 05 42 02 00 43 4A\r7E9 05 42 02 00 00 00";
        let entries = [
            frame_entry("0102", reply),
            frame_entry("020200", reply),
            frame_entry("020201", reply),
            frame_entry("020200", "7E8 04 42 02 00 03"),
            frame_entry("0202+0", reply),
            frame_entry("020200", ""),
            serde_json::from_value(
                serde_json::json!({"request":"020200","response":reply,"request_type":"ATCommand"}),
            )
            .expect("fixture"),
        ];
        let (rows, limited) = super::recorded_frames(&entries);
        assert!(!limited);
        assert_eq!(rows.len(), 7);
        assert_eq!(rows[0].payload.as_str(), "42 02 00 43 4A");
        assert_eq!(rows[1].payload.as_str(), "42 02 00 00 00");
        assert!(rows[2..].iter().all(|row| row.payload.is_empty()));
        assert!(rows[5].empty_response);
        assert!(!rows[2].empty_response);
        assert_eq!(rows[0].entry.as_str(), "2");
        assert_eq!(rows[0].frame.as_str(), "00");
        assert_eq!(rows[0].source.as_str(), "CAN 7E8");
        assert_eq!(rows[0].code.as_str(), "C034A");
        assert_eq!(rows[1].source.as_str(), "CAN 7E9");
        assert!(rows[1].code.is_empty());
        assert!(rows[2..]
            .iter()
            .all(|row| row.source.is_empty() && row.code.is_empty()));
    }

    #[test]
    fn historical_percentages_keep_source_and_zero_without_live_fallback() {
        use crate::CapabilityPidName;
        let entries = [
            frame_entry("02040A", "7E8 04 42 04 0A 00\r7E9 04 42 04 0A FF"),
            frame_entry("02110a", "7E9 04 42 11 0A 33"),
            frame_entry("02110A", "7E9 04 42 04 0A 33"),
            frame_entry("0104", "7E8 03 41 04 FF"),
            frame_entry("02+400", "7E8 04 42 04 00 FF"),
        ];
        let (rows, limited) = super::recorded_frames(&entries);
        assert!(!limited);
        assert_eq!(rows.len(), 4);
        for (row, (pid, source, value, bytes)) in rows.iter().zip([
            (CapabilityPidName::EngineLoad, "CAN 7E8", "0", "42 04 0A 00"),
            (
                CapabilityPidName::EngineLoad,
                "CAN 7E9",
                "100",
                "42 04 0A FF",
            ),
            (
                CapabilityPidName::ThrottlePosition,
                "CAN 7E9",
                "20",
                "42 11 0A 33",
            ),
        ]) {
            assert_eq!(row.pid, pid);
            assert_eq!(row.source.as_str(), source);
            assert_eq!(row.value.as_str(), value);
            assert_eq!(row.unit.as_str(), "%");
            assert_eq!(row.payload.as_str(), bytes);
            assert_eq!(row.frame.as_str(), "0A");
            assert!(row.alternate_value.is_empty());
        }
        assert!(rows[3].value.is_empty() && rows[3].payload.is_empty());
    }

    #[test]
    fn historical_values_keep_transaction_source_zero_and_units() {
        use crate::CapabilityPidName;
        let entries = [
            frame_entry("020C0A", "7E8 05 42 0C 0A 1A F9\r7E9 05 42 0C 0A 00 00"),
            frame_entry("020d0a", "7E8 04 42 0D 0A 64"),
            frame_entry("02050A", "7E8 04 42 05 0A 00"),
            frame_entry("020F0A", "7E8 04 42 0F 0A 28"),
            frame_entry("020C00", "7E8 05 42 0C 0A 1A F9"),
            frame_entry("010C", "7E8 04 41 0C 1A F9"),
        ];
        let (rows, limited) = super::recorded_frames(&entries);
        assert!(!limited);
        assert_eq!(rows.len(), 6);
        assert_eq!(rows[0].payload.as_str(), "42 0C 0A 1A F9");
        assert_eq!(rows[1].payload.as_str(), "42 0C 0A 00 00");
        assert!(rows[5].payload.is_empty());
        for (row, (entry, source, pid, value, unit)) in rows.iter().zip([
            (
                "1",
                "CAN 7E8",
                CapabilityPidName::EngineSpeed,
                "1726.25",
                "RPM",
            ),
            ("1", "CAN 7E9", CapabilityPidName::EngineSpeed, "0", "RPM"),
            (
                "2",
                "CAN 7E8",
                CapabilityPidName::VehicleSpeed,
                "100",
                "km/h",
            ),
            (
                "3",
                "CAN 7E8",
                CapabilityPidName::CoolantTemperature,
                "-40",
                "°C",
            ),
            (
                "4",
                "CAN 7E8",
                CapabilityPidName::IntakeAirTemperature,
                "0",
                "°C",
            ),
        ]) {
            assert_eq!(row.entry.as_str(), entry);
            assert_eq!(row.source.as_str(), source);
            assert_eq!(row.pid, pid);
            assert_eq!(row.value.as_str(), value);
            assert_eq!(row.unit.as_str(), unit);
            assert!(row.code.is_empty());
        }
        assert!(rows[0].alternate_unit.is_empty());
        assert_eq!(rows[2].alternate_value.as_str(), "62.14");
        assert_eq!(rows[2].alternate_unit.as_str(), "mph");
        assert_eq!(rows[3].alternate_value.as_str(), "-40.0");
        assert_eq!(rows[4].alternate_value.as_str(), "32.0");
        assert_eq!(rows[4].alternate_unit.as_str(), "°F");
        assert!(rows[5].value.is_empty() && rows[5].source.is_empty());
        assert!(rows[5].alternate_value.is_empty() && rows[5].alternate_unit.is_empty());
    }

    #[test]
    fn recorded_frames_never_split_an_entry_at_the_display_limit() {
        let mut entries: Vec<_> = (0..31)
            .map(|_| frame_entry("020200", "7E8 05 42 02 00 03 00"))
            .collect();
        entries.push(frame_entry(
            "020200",
            "7E8 05 42 02 00 43 4A\r7E9 05 42 02 00 00 00",
        ));
        let (rows, limited) = super::recorded_frames(&entries);
        assert!(limited);
        assert_eq!(rows.len(), 31);
        entries[31] = frame_entry("020200", "7E8 05 42 02 00 03 00\r7E9 03 7F 02 78");
        let (rows, limited) = super::recorded_frames(&entries);
        assert!(limited);
        assert_eq!(rows.len(), 31);
        entries[31] = frame_entry("020200", "7E8 05 42 02 00 03 00");
        let (rows, limited) = super::recorded_frames(&entries);
        assert!(!limited);
        assert_eq!(rows.len(), 32);
    }

    static NEXT_TEST_FILE: AtomicU64 = AtomicU64::new(0);

    const ENTRY_WITH_RESPONSE: &str =
        r#"{"request":"0902","request_type":"ServiceQuery","response":"VIN-SYNTHETIC-123"}"#;
    const ENTRY_WITHOUT_RESPONSE: &str =
        r#"{"request":"010C","request_type":"PIDCommand","response":""}"#;

    #[test]
    fn summary_contains_counts_but_never_recorded_values() {
        let contents = format!("[{ENTRY_WITH_RESPONSE},{ENTRY_WITHOUT_RESPONSE}]");
        let summary = summarize_bytes(contents.as_bytes()).expect("valid synthetic recording");

        assert_eq!(
            summary,
            RecordingSummary {
                entry_count: 2,
                non_empty_response_count: 1,
                empty_response_count: 1,
                incomplete_final_entry: false,
            }
        );
        let visible_summary = format!("{summary:?}");
        assert!(!visible_summary.contains("0902"));
        assert!(!visible_summary.contains("010C"));
        assert!(!visible_summary.contains("VIN-SYNTHETIC-123"));
    }

    #[test]
    fn importer_accepts_every_recorded_command_type() {
        let entries = ["ATCommand", "Arbitrary", "Default"]
            .map(|request_type| {
                format!(
                    r#"{{"request":"synthetic","request_type":"{request_type}","response":""}}"#
                )
            })
            .join(",");
        let contents = format!("[{entries}]");

        assert_eq!(
            summarize_bytes(contents.as_bytes()),
            Ok(RecordingSummary {
                entry_count: 3,
                non_empty_response_count: 0,
                empty_response_count: 3,
                incomplete_final_entry: false,
            })
        );
    }

    #[test]
    fn file_import_is_read_only_and_returns_only_the_bounded_summary() {
        let mut contents = Vec::new();
        append_writer_entry(&mut contents, "0902", "ServiceQuery", "VIN-SYNTHETIC-123");
        append_writer_entry(&mut contents, "010C", "PIDCommand", "");
        let path = TemporaryRecording::new(&contents);

        let summary = import_recording(&path.0)
            .expect("synthetic recording can be read")
            .summary;

        assert_eq!(summary.entry_count, 2);
        assert_eq!(summary.non_empty_response_count, 1);
        assert_eq!(summary.empty_response_count, 1);
        assert!(!summary.incomplete_final_entry);
        assert_eq!(
            fs::read(&path.0).expect("recording remains readable"),
            contents
        );
    }

    #[cfg(unix)]
    #[test]
    fn file_import_rejects_indirect_recordings() {
        let recording = TemporaryRecording::new(b"[]");
        let link_path = recording.0.with_extension("link");
        std::os::unix::fs::symlink(&recording.0, &link_path).expect("link synthetic recording");
        let link = TemporaryRecording(link_path);
        assert_eq!(
            import_recording(&link.0).map(|recording| recording.summary),
            Err(RecordingImportError::Read)
        );
        assert_eq!(
            import_recording(&recording.0).map(|recording| recording.summary),
            Ok(RecordingSummary::default())
        );
    }

    #[test]
    fn file_import_rejects_files_over_the_limit() {
        let path = TemporaryRecording::new(&vec![b' '; MAX_RECORDING_BYTES as usize + 1]);

        assert_eq!(
            import_recording(&path.0).map(|i| i.summary),
            Err(RecordingImportError::TooLarge)
        );
    }

    #[test]
    fn empty_recording_formats_produce_an_empty_summary() {
        for contents in [b"[]".as_slice(), b"  \n\t".as_slice()] {
            assert_eq!(summarize_bytes(contents), Ok(RecordingSummary::default()));
        }
    }

    #[test]
    fn malformed_schema_and_unknown_fields_are_rejected() {
        for contents in [
            b"not json".as_slice(),
            br#"[{"request":"010C","request_type":"PIDCommand","response":"","vin":"unexpected"}]"#
                .as_slice(),
            br#"[{"request":"010C","request_type":"Unknown","response":""}]"#.as_slice(),
            br#"[{"request":"010C","request_type":"PIDCommand","response":""}] []"#.as_slice(),
        ] {
            assert_eq!(
                summarize_bytes(contents),
                Err(RecordingImportError::Invalid)
            );
        }
    }

    #[test]
    fn legacy_entries_without_request_type_remain_supported() {
        let contents = br#"[{"request":"010C","response":""}]"#;
        let summary = summarize_bytes(contents).expect("legacy entry omits request type");

        assert_eq!(summary.entry_count, 1);
        assert_eq!(summary.empty_response_count, 1);
        assert!(!summary.incomplete_final_entry);
    }

    #[test]
    fn entry_count_is_bounded() {
        let entry = r#"{"request":"X","request_type":"Default","response":""}"#;
        let contents = format!(
            "[{}]",
            std::iter::repeat_n(entry, MAX_RECORDING_ENTRIES + 1)
                .collect::<Vec<_>>()
                .join(",")
        );

        assert_eq!(
            summarize_bytes(contents.as_bytes()),
            Err(RecordingImportError::Invalid)
        );
    }

    #[test]
    fn byte_limit_is_enforced_before_parsing() {
        let contents = vec![b' '; MAX_RECORDING_BYTES as usize + 1];

        assert_eq!(
            summarize_bytes(&contents),
            Err(RecordingImportError::TooLarge)
        );
    }

    pub(crate) struct TemporaryRecording(pub(crate) PathBuf);

    fn append_writer_entry(
        contents: &mut Vec<u8>,
        request: &str,
        request_type: &str,
        response: &str,
    ) {
        let mut line = serde_json::to_vec(&serde_json::json!({
            "request": request,
            "request_type": request_type,
            "response": response,
        }))
        .expect("serialize production writer shape");
        line.push(b'\n');
        contents.extend(line);
    }

    impl TemporaryRecording {
        pub(crate) fn new(contents: &[u8]) -> Self {
            loop {
                let id = NEXT_TEST_FILE.fetch_add(1, Ordering::Relaxed);
                let path = std::env::temp_dir().join(format!(
                    "obdium-recording-test-{}-{id}.json",
                    std::process::id()
                ));
                match OpenOptions::new().write(true).create_new(true).open(&path) {
                    Ok(mut file) => {
                        file.write_all(contents).expect("write synthetic recording");
                        return Self(path);
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                    Err(error) => panic!("create synthetic recording: {error}"),
                }
            }
        }
    }

    impl Drop for TemporaryRecording {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    #[test]
    fn offline_analysis_uses_the_imported_recording_even_after_replacement() {
        let path = TemporaryRecording::new(ENTRY_WITH_RESPONSE.as_bytes());
        let imported = import_recording(&path.0).unwrap();
        let summary = imported.summary;
        assert_eq!(summary.non_empty_response_count, 1);
        fs::write(&path.0, ENTRY_WITHOUT_RESPONSE).unwrap();
        let entries = imported.entries.unwrap();
        assert_eq!(entries[0].request, "0902");
        assert_eq!(entries[0].response, "VIN-SYNTHETIC-123");
    }

    #[test]
    fn offline_entries_accept_both_formats_and_reject_partial_data() {
        for data in [
            format!("[{ENTRY_WITH_RESPONSE},{ENTRY_WITHOUT_RESPONSE}]"),
            format!("{ENTRY_WITH_RESPONSE}\r\n\n{ENTRY_WITHOUT_RESPONSE}"),
        ] {
            let path = TemporaryRecording::new(data.as_bytes());
            let entries = import_recording(&path.0)
                .unwrap()
                .entries
                .expect("complete recording");
            assert_eq!(entries.len(), 2);
            assert_eq!(entries[0].request, "0902");
            assert_eq!(entries[0].response, "VIN-SYNTHETIC-123");
            assert_eq!(entries[1].request, "010C");
            assert!(entries[1].response.is_empty());
            assert_eq!(fs::read(&path.0).unwrap(), data.as_bytes());
        }
        let partial = TemporaryRecording::new(format!("{ENTRY_WITH_RESPONSE}\n{{").as_bytes());
        let imported = import_recording(&partial.0).unwrap();
        assert!(imported.summary.incomplete_final_entry);
        assert!(imported.entries.is_none());
    }

    #[test]
    fn json_lines_recordings_are_summarized_like_arrays() {
        let lines = format!("{ENTRY_WITH_RESPONSE}\n{ENTRY_WITHOUT_RESPONSE}\n");
        let array = format!("[{ENTRY_WITH_RESPONSE},{ENTRY_WITHOUT_RESPONSE}]");
        assert_eq!(
            summarize_bytes(lines.as_bytes()),
            summarize_bytes(array.as_bytes())
        );
        assert_eq!(summarize_bytes(lines.as_bytes()).unwrap().entry_count, 2);
    }

    #[test]
    fn json_lines_ignore_only_a_torn_final_line() {
        let torn = format!("{ENTRY_WITH_RESPONSE}\n{{\"request\":\"01");
        let summary = summarize_bytes(torn.as_bytes()).expect("only the EOF tail is skipped");
        assert_eq!(summary.entry_count, 1);
        assert!(summary.incomplete_final_entry);
        let corrupt_middle = format!("{ENTRY_WITH_RESPONSE}\nnot json\n{ENTRY_WITH_RESPONSE}\n");
        assert_eq!(
            summarize_bytes(corrupt_middle.as_bytes()),
            Err(RecordingImportError::Invalid)
        );
    }

    #[test]
    fn final_valid_non_object_and_arbitrary_syntax_error_are_rejected() {
        let valid_non_object = format!("{ENTRY_WITH_RESPONSE}\n42");
        assert_eq!(
            summarize_bytes(valid_non_object.as_bytes()),
            Err(RecordingImportError::Invalid)
        );

        let syntax_error = format!("{ENTRY_WITH_RESPONSE}\n{{\"request\": }}");
        assert_eq!(
            summarize_bytes(syntax_error.as_bytes()),
            Err(RecordingImportError::Invalid)
        );
    }

    #[test]
    fn json_lines_keep_schema_and_count_limits() {
        let unknown =
            "{\"request\":\"ATZ\",\"request_type\":\"ATCommand\",\"response\":\"\",\"extra\":1}\n";
        assert_eq!(
            summarize_bytes(unknown.as_bytes()),
            Err(RecordingImportError::Invalid)
        );
        let too_many = format!("{ENTRY_WITH_RESPONSE}\n").repeat(MAX_RECORDING_ENTRIES + 1);
        assert_eq!(
            summarize_bytes(too_many.as_bytes()),
            Err(RecordingImportError::Invalid)
        );
    }
}
