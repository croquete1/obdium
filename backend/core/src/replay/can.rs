//! Replay only complete recordings. No adapter or discovery state is consulted.
use crate::{
    cmd::Command,
    isotp::CanId,
    readiness::{decode_can_readiness_transaction, EcuReadiness, ReadinessDecodeError},
    response::{is_explicit_no_data, strip_searching_status_lines},
    ReplayError, OBD,
};

#[derive(Debug)]
pub enum RecordedCanOutcome<T> {
    Empty,
    NoData,
    Negative { ecu: CanId, code: u8 },
    Replies(Vec<T>),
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
                match decode_can_readiness_transaction(body) {
                    Ok(replies) => Ok(RecordedCanOutcome::Replies(replies)),
                    Err(ReadinessDecodeError::NegativeResponse { ecu, code }) => {
                        Ok(RecordedCanOutcome::Negative { ecu, code })
                    }
                    _ => Err(ReplayError::InvalidResponse),
                }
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
