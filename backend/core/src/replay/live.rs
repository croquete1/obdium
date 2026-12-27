//! Validate the selected recording entry before projecting any individual value.
use std::ops::RangeInclusive;

use crate::{
    cmd::CommandType,
    isotp::CanId,
    live_data::{LivePayload, LivePid, LiveScaleEvidenceKind},
    pid::scaling::{decode_map_maf_with_inventory, ConfiguredValue, ScaleEvidence},
    pid_support::{CanPidInventory, Pid00Inventory, PidInventory, PidSupport},
    response::{is_explicit_no_data, parse_hex_byte, strip_searching_status_lines, Response},
    scalar::{Scalar, Unit},
    ReplayError,
};

#[derive(Debug)]
pub struct RecordedLiveRead {
    /// One-based position in the immutable recording, including unrelated requests.
    pub entry: usize,
    pub pid: LivePid,
    pub outcome: RecordedLiveOutcome,
}

#[derive(Debug)]
pub enum RecordedLiveOutcome {
    Empty,
    NoData,
    Replies(Vec<RecordedLiveReply>),
}

#[derive(Debug)]
pub struct RecordedLiveReply {
    /// Unavailable only for one unframed application payload without a header.
    pub source: Option<CanId>,
    pub payload: Vec<u8>,
    pub value: RecordedLiveValue,
}

#[derive(Debug)]
pub enum RecordedLiveValue {
    Measurement(Scalar),
    ConfiguredMeasurement {
        value: Scalar,
        configuration_pid: u8,
        evidence: LiveScaleEvidenceKind,
    },
    Negative {
        code: u8,
    },
    ScaleRequired,
}

fn checked_body(entry: &super::ReplayEntry) -> Result<&str, ReplayError> {
    super::check_recorded_adapter(&entry.response)?;
    entry.elm_body().ok_or(ReplayError::InvalidResponse)
}

fn take_transaction_entry<'a>(
    entries: &'a [(usize, super::ReplayEntry)],
    cursor: &mut usize,
    request: &str,
    request_type: CommandType,
) -> Result<(usize, &'a super::ReplayEntry), ReplayError> {
    let (index, entry) = entries.get(*cursor).ok_or(ReplayError::InvalidResponse)?;
    if entry.request != request {
        return Err(ReplayError::InvalidResponse);
    }
    if entry.request_type != Some(request_type) {
        return Err(ReplayError::CommandTypeMismatch);
    }
    *cursor += 1;
    Ok((*index, entry))
}

/// Decode one complete, explicitly captured inventory/configuration/read group.
/// Every raw response must share the same operation identity and request order.
pub(super) fn decode_configured(
    measurement_index: usize,
    pid: LivePid,
    transaction_id: u64,
    entries: &[(usize, super::ReplayEntry)],
) -> Result<RecordedLiveRead, ReplayError> {
    if !pid.requires_verified_ecu_scale()
        || entries.is_empty()
        || entries
            .iter()
            .any(|(_, entry)| entry.transaction_id != Some(transaction_id))
    {
        return Err(ReplayError::InvalidResponse);
    }
    let mut cursor = 0;
    let (_, initial_entry) =
        take_transaction_entry(entries, &mut cursor, "0100", CommandType::PIDCommand)?;
    let (_, protocol_entry) =
        take_transaction_entry(entries, &mut cursor, "AT DPN", CommandType::ATCommand)?;
    let initial_reply = checked_body(initial_entry)?;
    let protocol_reply = checked_body(protocol_entry)?;
    let initial = Pid00Inventory::from_offline_probe(protocol_reply, initial_reply)
        .map_err(|_| ReplayError::InvalidResponse)?;
    let mut inventory = PidInventory::new(initial);
    let mut requested_continuation = false;
    while let Some(base) = inventory.next_base() {
        let command = format!("01{base:02X}");
        let (_, entry) =
            take_transaction_entry(entries, &mut cursor, &command, CommandType::PIDCommand)?;
        inventory
            .append_reply(checked_body(entry)?)
            .map_err(|_| ReplayError::InvalidResponse)?;
        requested_continuation = true;
    }
    if requested_continuation {
        let (_, final_protocol) =
            take_transaction_entry(entries, &mut cursor, "AT DPN", CommandType::ATCommand)?;
        if checked_body(final_protocol)?.trim_ascii() != protocol_reply.trim_ascii() {
            return Err(ReplayError::InvalidResponse);
        }
    }
    let inventory = CanPidInventory::from_complete_inventory(inventory)
        .map_err(|_| ReplayError::InvalidResponse)?;
    let configuration_pid = match pid.number() {
        0x0B => 0x4F,
        0x10 => 0x50,
        _ => return Err(ReplayError::InvalidResponse),
    };
    let expected = inventory.reported_can_sources(pid.number());
    if expected.is_empty() {
        return Err(ReplayError::InvalidResponse);
    }
    let mut configuration_required = false;
    for source in expected {
        match inventory.support(source.into(), configuration_pid) {
            PidSupport::ReportedSupported => configuration_required = true,
            PidSupport::ReportedUnsupported => {}
            PidSupport::Unknown => return Err(ReplayError::InvalidResponse),
        }
    }
    let configuration_raw = if configuration_required {
        let command = if configuration_pid == 0x4F {
            "014F"
        } else {
            "0150"
        };
        let (_, entry) =
            take_transaction_entry(entries, &mut cursor, command, CommandType::PIDCommand)?;
        Some(checked_body(entry)?.to_owned())
    } else {
        None
    };
    let (actual_measurement_index, measurement_entry) = take_transaction_entry(
        entries,
        &mut cursor,
        pid.read_code().ok_or(ReplayError::InvalidResponse)?,
        CommandType::PIDCommand,
    )?;
    if actual_measurement_index != measurement_index || cursor != entries.len() {
        return Err(ReplayError::InvalidResponse);
    }
    let measurements = decode_map_maf_with_inventory(
        &inventory,
        pid.number(),
        checked_body(measurement_entry)?,
        configuration_raw.as_deref(),
    )
    .map_err(|_| ReplayError::InvalidResponse)?;
    let replies = measurements
        .into_iter()
        .map(|measurement| {
            let (value, unit) = match (pid.number(), measurement.value) {
                (0x0B, ConfiguredValue::MapKpa(value)) => (value, Unit::KiloPascal),
                (0x10, ConfiguredValue::MafGramsPerSecond(value)) => (value, Unit::GramsPerSecond),
                _ => return Err(ReplayError::InvalidResponse),
            };
            let narrowed = value as f32;
            if !value.is_finite() || !narrowed.is_finite() || (value != 0.0 && narrowed == 0.0) {
                return Err(ReplayError::InvalidResponse);
            }
            let evidence = match measurement.evidence {
                ScaleEvidence::ReportedUnsupported => LiveScaleEvidenceKind::ReportedUnsupported,
                ScaleEvidence::ExplicitConfiguration(raw) => {
                    LiveScaleEvidenceKind::ExplicitConfiguration(raw)
                }
            };
            let mut payload = Vec::with_capacity(measurement.raw.len() + 2);
            payload.extend_from_slice(&[0x41, pid.number()]);
            payload.extend_from_slice(&measurement.raw);
            Ok(RecordedLiveReply {
                source: Some(measurement.ecu),
                payload,
                value: RecordedLiveValue::ConfiguredMeasurement {
                    value: Scalar::new(narrowed, unit, None),
                    configuration_pid: measurement.configuration_pid,
                    evidence,
                },
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(RecordedLiveRead {
        entry: measurement_index + 1,
        pid,
        outcome: RecordedLiveOutcome::Replies(replies),
    })
}

#[cfg(test)]
mod configured_tests {
    use super::*;

    fn entry(
        request: &str,
        request_type: CommandType,
        response: &str,
    ) -> super::super::ReplayEntry {
        super::super::ReplayEntry {
            request: request.into(),
            request_type: Some(request_type),
            response: response.into(),
            transaction_id: Some(19),
        }
    }

    fn map_group() -> Vec<(usize, super::super::ReplayEntry)> {
        [
            (
                "0100",
                CommandType::PIDCommand,
                "7E8 06 41 00 00 21 00 01\r>",
            ),
            ("AT DPN", CommandType::ATCommand, "6\r>"),
            (
                "0120",
                CommandType::PIDCommand,
                "7E8 06 41 20 00 00 00 01\r>",
            ),
            (
                "0140",
                CommandType::PIDCommand,
                "7E8 06 41 40 00 03 00 00\r>",
            ),
            ("AT DPN", CommandType::ATCommand, "6\r>"),
            (
                "014F",
                CommandType::PIDCommand,
                "7E8 06 41 4F 00 00 00 64\r>",
            ),
            ("010B", CommandType::PIDCommand, "7E8 03 41 0B FF\r>"),
        ]
        .into_iter()
        .enumerate()
        .map(|(index, (request, request_type, response))| {
            (index, entry(request, request_type, response))
        })
        .collect()
    }

    #[test]
    fn configured_replay_uses_only_complete_manual_protocol_operation_group() {
        let group = map_group();
        let read = decode_configured(6, LivePid::ManifoldAbsolutePressure, 19, &group)
            .expect("complete recorded scale transaction");
        assert_eq!(read.entry, 7);
        let RecordedLiveOutcome::Replies(replies) = read.outcome else {
            panic!("expected a validated measurement");
        };
        assert_eq!(replies.len(), 1);
        assert_eq!(replies[0].source, Some(CanId::Standard(0x7E8)));
        assert_eq!(replies[0].payload, [0x41, 0x0B, 0xFF]);
        assert!(matches!(
            replies[0].value,
            RecordedLiveValue::ConfiguredMeasurement {
                value: Scalar {
                    value: 1000.0,
                    unit: Unit::KiloPascal
                },
                configuration_pid: 0x4F,
                evidence: LiveScaleEvidenceKind::ExplicitConfiguration([0, 0, 0, 100]),
            }
        ));
    }

    #[test]
    fn mixed_or_interleaved_transaction_ids_never_supply_scale_evidence() {
        let mut group = map_group();
        group[5].1.transaction_id = Some(20);
        assert_eq!(
            decode_configured(6, LivePid::ManifoldAbsolutePressure, 19, &group).err(),
            Some(ReplayError::InvalidResponse)
        );

        let mut group = map_group();
        group.insert(
            2,
            (
                50,
                entry("010D", CommandType::PIDCommand, "7E8 03 41 0D 00>"),
            ),
        );
        assert_eq!(
            decode_configured(7, LivePid::ManifoldAbsolutePressure, 19, &group).err(),
            Some(ReplayError::InvalidResponse)
        );
    }
}

fn reply(
    pid: LivePid,
    source: Option<CanId>,
    payload: Vec<u8>,
) -> Result<RecordedLiveReply, ReplayError> {
    let value = match pid
        .decode_reply(&payload)
        .ok_or(ReplayError::InvalidResponse)?
    {
        LivePayload::Negative(code) => RecordedLiveValue::Negative { code },
        LivePayload::Value(_) if pid.requires_verified_ecu_scale() => {
            RecordedLiveValue::ScaleRequired
        }
        LivePayload::Value(value) => RecordedLiveValue::Measurement(value),
    };
    Ok(RecordedLiveReply {
        source,
        payload,
        value,
    })
}

fn unframed(raw: &str, max_bytes: usize) -> Result<Vec<u8>, ReplayError> {
    if raw.contains(['\r', '\n']) {
        return Err(ReplayError::InvalidResponse);
    }
    let bytes = raw
        .split_ascii_whitespace()
        .take(max_bytes + 1)
        .map(|token| parse_hex_byte(token.as_bytes()).ok_or(ReplayError::InvalidResponse))
        .collect::<Result<Vec<_>, _>>()?;
    if !(3..=max_bytes).contains(&bytes.len()) {
        return Err(ReplayError::InvalidResponse);
    }
    Ok(bytes)
}

fn decode_outcome(raw: &str, pid: LivePid) -> Result<RecordedLiveOutcome, ReplayError> {
    if raw.is_empty() {
        return Ok(RecordedLiveOutcome::Empty);
    }
    let stripped = strip_searching_status_lines(raw);
    let response = stripped.trim_ascii();
    if is_explicit_no_data(response) {
        return Ok(RecordedLiveOutcome::NoData);
    }
    let replies = decode_payloads(response, 4, |source, payload| reply(pid, source, payload))?;
    Ok(RecordedLiveOutcome::Replies(replies))
}

fn decode_payloads<T>(
    response: &str,
    max_bytes: usize,
    decode: impl Fn(Option<CanId>, Vec<u8>) -> Result<T, ReplayError>,
) -> Result<Vec<T>, ReplayError> {
    if !response.is_ascii() {
        return Err(ReplayError::InvalidResponse);
    }
    let header = response
        .split_ascii_whitespace()
        .next()
        .ok_or(ReplayError::InvalidResponse)?;
    if header.len() == 2 {
        Ok(vec![decode(None, unframed(response, max_bytes)?)?])
    } else {
        super::can::recorded_can_frames(response)?
            .into_iter()
            .map(|frame| decode(Some(frame.ecu), frame.payload))
            .collect()
    }
}

pub(super) fn decode(
    index: usize,
    pid: LivePid,
    raw: &str,
) -> Result<RecordedLiveRead, ReplayError> {
    Ok(RecordedLiveRead {
        entry: index + 1,
        pid,
        outcome: decode_outcome(raw, pid)?,
    })
}

impl RecordedLiveRead {
    // The old response type cannot represent several source-specific outcomes.
    pub(super) fn single_response(self, raw: &str) -> Result<Response, ReplayError> {
        let replies = match self.outcome {
            RecordedLiveOutcome::NoData => return Ok(Response::no_data()),
            RecordedLiveOutcome::Empty => return Err(ReplayError::InvalidResponse),
            RecordedLiveOutcome::Replies(replies) => replies,
        };
        let [reply] = replies.as_slice() else {
            return Err(ReplayError::InvalidResponse);
        };
        response_from_payload(reply.source, &reply.payload, raw)
    }
}

pub(super) fn recorded_pid_layout(command: &[u8]) -> Option<(u8, RangeInclusive<usize>)> {
    let pid = parse_hex_byte(command.strip_prefix(b"01")?)?;
    let lengths = crate::pid::engine::torque_data_len(pid)
        .map(|len| len..=len)
        .or_else(|| crate::pid::fuel::fuel_data_lengths(pid))?;
    Some((pid, lengths))
}

pub(super) fn single_mode01_response(
    pid: u8,
    data_lengths: RangeInclusive<usize>,
    raw: &str,
) -> Result<Response, ReplayError> {
    let stripped = strip_searching_status_lines(raw);
    let response = stripped.trim_ascii();
    if is_explicit_no_data(response) {
        return Ok(Response::no_data());
    }
    let replies = decode_payloads(response, 2 + data_lengths.end(), |source, payload| {
        Ok((source, payload))
    })?;
    let [(source, payload)] = replies.as_slice() else {
        return Err(ReplayError::InvalidResponse);
    };
    match payload.as_slice() {
        [0x41, echo, data @ ..] if *echo == pid && data_lengths.contains(&data.len()) => {}
        [0x7F, 0x01, _] => {}
        _ => return Err(ReplayError::InvalidResponse),
    }
    response_from_payload(*source, payload, raw)
}

fn response_from_payload(
    source: Option<CanId>,
    payload: &[u8],
    raw: &str,
) -> Result<Response, ReplayError> {
    let service = match payload.first() {
        Some(0x41) => *b"41",
        Some(0x7F) => *b"7F",
        _ => return Err(ReplayError::InvalidResponse),
    };
    let text = payload
        .iter()
        .map(|byte| format!("{byte:02X}"))
        .collect::<Vec<_>>()
        .join(" ");
    let mut response = Response::new(text.clone(), raw.to_owned());
    response.payload = Some(text);
    response.payload_size = payload.len();
    response.service = service;
    if let Some(source) = source {
        response.responding_ecus.push(match source {
            CanId::Standard(id) => format!("{id:03X}"),
            CanId::Extended(id) => format!("{id:08X}"),
        });
    }
    Ok(response)
}
