//! Validate the selected recording entry before projecting any individual value.
use std::ops::RangeInclusive;

use crate::{
    isotp::{parse_elm_classic_can_reply, CanId},
    live_data::{LivePayload, LivePid},
    response::{is_explicit_no_data, parse_hex_byte, strip_searching_status_lines, Response},
    scalar::Scalar,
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
    Negative { code: u8 },
    ScaleRequired,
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
        let frames =
            parse_elm_classic_can_reply(response).map_err(|_| ReplayError::InvalidResponse)?;
        frames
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
