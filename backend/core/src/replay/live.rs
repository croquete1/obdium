//! Validate the selected recording entry before projecting any individual value.
use std::ops::RangeInclusive;

use crate::{
    isotp::CanId,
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

pub(super) fn single_mode01_response(
    pid: u8,
    data_lengths: RangeInclusive<usize>,
    body: &str,
    raw: &str,
) -> Result<Response, ReplayError> {
    let stripped = strip_searching_status_lines(body);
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
    Response::from_pid_payload(source, payload, raw.to_owned()).ok_or(ReplayError::InvalidResponse)
}
