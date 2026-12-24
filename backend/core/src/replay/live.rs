//! Validate the selected recording entry before projecting any individual value.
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

fn unframed(raw: &str) -> Result<Vec<u8>, ReplayError> {
    if raw.contains(['\r', '\n']) {
        return Err(ReplayError::InvalidResponse);
    }
    let bytes = raw
        .split_ascii_whitespace()
        .take(5)
        .map(|token| parse_hex_byte(token.as_bytes()).ok_or(ReplayError::InvalidResponse))
        .collect::<Result<Vec<_>, _>>()?;
    if !(3..=4).contains(&bytes.len()) {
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
    if !response.is_ascii() {
        return Err(ReplayError::InvalidResponse);
    }
    let header = response
        .split_ascii_whitespace()
        .next()
        .ok_or(ReplayError::InvalidResponse)?;
    let replies = if header.len() == 2 {
        vec![reply(pid, None, unframed(response)?)?]
    } else {
        let frames =
            parse_elm_classic_can_reply(response).map_err(|_| ReplayError::InvalidResponse)?;
        frames
            .into_iter()
            .map(|frame| reply(pid, Some(frame.ecu), frame.payload))
            .collect::<Result<Vec<_>, _>>()?
    };
    Ok(RecordedLiveOutcome::Replies(replies))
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
        let text = reply
            .payload
            .iter()
            .map(|byte| format!("{byte:02X}"))
            .collect::<Vec<_>>()
            .join(" ");
        let mut response = Response::new(text.clone(), raw.to_owned());
        response.payload = Some(text);
        response.payload_size = reply.payload.len();
        response.service = match reply.value {
            RecordedLiveValue::Negative { .. } => *b"7F",
            _ => *b"41",
        };
        if let Some(source) = reply.source {
            response.responding_ecus.push(match source {
                CanId::Standard(id) => format!("{id:03X}"),
                CanId::Extended(id) => format!("{id:08X}"),
            });
        }
        Ok(response)
    }
}
