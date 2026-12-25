//! One recorded read-only service at a time. Never access a live adapter.
use crate::{
    cmd::{Command, CommandType},
    dtc_transaction::{decode_elm_dtc_transaction, DtcService, DtcTransactionError, EcuDtcReply},
    isotp::CanId,
    response::{is_explicit_no_data, strip_searching_status_lines},
    ReplayError, OBD,
};

#[derive(Debug)]
pub struct RecordedDtcRead {
    pub entry: usize,
    pub service: DtcService,
    pub outcome: RecordedDtcOutcome,
}

#[derive(Debug)]
pub enum RecordedDtcOutcome {
    Empty,
    NoData,
    Negative { ecu: CanId, code: u8 },
    Replies(Vec<EcuDtcReply>),
}

impl OBD {
    /// Each service has its own cursor. Invalid entries are consumed, never retried.
    pub fn next_ordered_dtc_read(
        &mut self,
        service: DtcService,
    ) -> Result<RecordedDtcRead, ReplayError> {
        self.require_ordered_replay()?;
        if self.complete_ordered_entries().is_none() {
            return Err(ReplayError::InvalidRecording);
        }
        let (index, entries) = self.select_recorded_entry(&Command::new_svc(service.request()))?;
        let entry = &entries[index];
        if entry.request_type != Some(CommandType::ServiceQuery) {
            return Err(ReplayError::CommandTypeMismatch);
        }
        let raw = entry.elm_body().ok_or(ReplayError::InvalidResponse)?;
        let outcome = if raw.is_empty() {
            RecordedDtcOutcome::Empty
        } else {
            let body = strip_searching_status_lines(raw);
            if is_explicit_no_data(&body) {
                RecordedDtcOutcome::NoData
            } else {
                match decode_elm_dtc_transaction(&body, service) {
                    Ok(replies) if !replies.is_empty() => RecordedDtcOutcome::Replies(replies),
                    Err(DtcTransactionError::NegativeResponse { ecu, code, .. }) => {
                        RecordedDtcOutcome::Negative { ecu, code }
                    }
                    _ => return Err(ReplayError::InvalidResponse),
                }
            }
        };
        Ok(RecordedDtcRead {
            entry: index + 1,
            service,
            outcome,
        })
    }
}
