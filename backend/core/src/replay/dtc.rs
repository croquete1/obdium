//! One recorded read-only service at a time. Never access a live adapter.
use crate::{
    cmd::Command,
    dtc_transaction::{decode_dtc_reply, DtcService, DtcTransactionError, EcuDtcReply},
    replay::RecordedCanOutcome,
    ReplayError, OBD,
};

#[derive(Debug)]
pub struct RecordedDtcRead {
    pub entry: usize,
    pub service: DtcService,
    pub outcome: RecordedDtcOutcome,
}

pub type RecordedDtcOutcome = RecordedCanOutcome<EcuDtcReply>;

impl OBD {
    /// Each service has its own cursor. Invalid entries are consumed, never retried.
    pub fn next_ordered_dtc_read(
        &mut self,
        service: DtcService,
    ) -> Result<RecordedDtcRead, ReplayError> {
        let (entry, outcome) =
            self.next_complete_can_response(&Command::new_svc(service.request()), |body| {
                RecordedDtcOutcome::diagnostics(
                    body,
                    |reply| decode_dtc_reply(reply, service),
                    |error| match error {
                        DtcTransactionError::NegativeResponse { code, .. } => Some(code),
                        _ => None,
                    },
                )
            })?;
        Ok(RecordedDtcRead {
            entry,
            service,
            outcome,
        })
    }
}
