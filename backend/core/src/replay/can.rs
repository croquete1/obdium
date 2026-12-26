//! Replay only complete recordings. No adapter or discovery state is consulted.
use crate::{
    cmd::Command,
    isotp::{parse_elm_classic_can_reply, CanId, CanReply},
    protocol::recorded_can_sources_valid,
    readiness::{decode_pid01, EcuReadiness, ReadinessDecodeError},
    response::{is_explicit_no_data, strip_searching_status_lines},
    ReplayError, OBD,
};

#[derive(Debug)]
pub enum RecordedCanOutcome<T> {
    Empty,
    NoData,
    Negative {
        ecu: CanId,
        code: u8,
    },
    Replies(Vec<T>),
    /// Multiple diagnostic sources, at least one with a negative response.
    /// No positive reply is implied when every source returned an NRC.
    Mixed {
        replies: Vec<T>,
        negatives: Vec<RecordedNrc>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordedNrc {
    pub ecu: CanId,
    pub code: u8,
}

/// Only compact response addresses are unambiguous without a session probe.
pub(super) fn recorded_can_frames(body: &str) -> Result<Vec<CanReply>, ReplayError> {
    let frames = parse_elm_classic_can_reply(body).map_err(|_| ReplayError::InvalidResponse)?;
    if !recorded_can_sources_valid(&frames) {
        return Err(ReplayError::InvalidResponse);
    }
    Ok(frames)
}

impl<T> RecordedCanOutcome<T> {
    /// A valid NRC is evidence from one ECU. It must not short-circuit validation
    /// of any other payload in the same recorded transaction.
    pub(super) fn diagnostics<E>(
        body: &str,
        decode: impl Fn(CanReply) -> Result<T, E>,
        nrc: impl Fn(E) -> Option<u8>,
    ) -> Result<Self, ReplayError> {
        let frames = recorded_can_frames(body)?;
        let mut replies = Vec::with_capacity(frames.len());
        let mut negatives = Vec::new();
        for frame in frames {
            let ecu = frame.ecu;
            match decode(frame) {
                Ok(reply) => replies.push(reply),
                Err(error) => negatives.push(RecordedNrc {
                    ecu,
                    code: nrc(error).ok_or(ReplayError::InvalidResponse)?,
                }),
            }
        }
        Ok(match negatives.as_slice() {
            [] => Self::Replies(replies),
            &[RecordedNrc { ecu, code }] if replies.is_empty() => Self::Negative { ecu, code },
            _ => Self::Mixed { replies, negatives },
        })
    }
}

#[derive(Debug)]
pub struct RecordedReadinessRead {
    pub entry: usize,
    pub outcome: RecordedCanOutcome<EcuReadiness>,
}

impl OBD {
    pub fn next_ordered_readiness_read(&mut self) -> Result<RecordedReadinessRead, ReplayError> {
        let (entry, outcome) =
            self.next_complete_can_response(&Command::new_pid(b"0101"), |body| {
                RecordedCanOutcome::diagnostics(
                    body,
                    |reply| decode_pid01(reply.ecu, &reply.payload),
                    |error| match error {
                        ReadinessDecodeError::NegativeResponse { code, .. } => Some(code),
                        _ => None,
                    },
                )
            })?;
        Ok(RecordedReadinessRead { entry, outcome })
    }

    pub(super) fn next_complete_can_response<T>(
        &mut self,
        request: &Command,
        decode: impl FnOnce(&str) -> Result<RecordedCanOutcome<T>, ReplayError>,
    ) -> Result<(usize, RecordedCanOutcome<T>), ReplayError> {
        self.require_ordered_replay()?;
        if self.complete_ordered_entries().is_none() {
            return Err(ReplayError::InvalidRecording);
        }
        let (index, entries) = self.select_recorded_entry(request)?;
        let entry = &entries[index];
        if entry.request_type != Some(*request.command_type()) {
            return Err(ReplayError::CommandTypeMismatch);
        }
        let raw = entry.elm_body().ok_or(ReplayError::InvalidResponse)?;
        let body = strip_searching_status_lines(raw);
        let outcome = if raw.is_empty() {
            RecordedCanOutcome::Empty
        } else if is_explicit_no_data(&body) {
            RecordedCanOutcome::NoData
        } else {
            decode(&body)?
        };
        if matches!(&outcome, RecordedCanOutcome::Replies(rows) if rows.is_empty()) {
            return Err(ReplayError::InvalidResponse);
        }
        Ok((index + 1, outcome))
    }
}
