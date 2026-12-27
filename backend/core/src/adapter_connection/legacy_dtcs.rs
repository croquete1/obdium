//! Explicit read-only requests on the five non-CAN selections.

use super::{check_budget, DtcRead, NativeAdapter, NativeReadError};
use crate::dtc_transaction::{decode_legacy_dtc_replies, DtcService, DtcTransactionError};
use crate::pid_support::EcuSource;
use crate::protocol::parse_legacy_messages;
use crate::{Command, Error};

impl NativeAdapter {
    pub(crate) fn read_dtcs(
        &mut self,
        service: DtcService,
        before_deadline: impl Fn() -> bool,
    ) -> Result<DtcRead, NativeReadError> {
        let capabilities = self.current_capabilities()?;
        let protocol = capabilities.protocol;
        if protocol.can_parameters().is_some() {
            check_budget(&before_deadline).map_err(NativeReadError::Transport)?;
            return self.read_can_dtcs(service);
        }
        let generation = capabilities.generation;
        let automatic = self.obd.get_protocol_number() == 0;
        let expected: Vec<_> = capabilities.ecus.iter().map(|ecu| ecu.source()).collect();
        if expected.is_empty() {
            return Err(NativeReadError::ProbeRequired);
        }

        // The selected DTC service is authoritative for this read. PID 01 is a
        // separate readiness observation and must not gate or qualify it.
        if service == DtcService::Permanent {
            return Err(NativeReadError::UnsupportedProtocol);
        }
        self.read_capabilities = None;
        check_budget(&before_deadline).map_err(NativeReadError::Transport)?;
        self.obd
            .send_command(&mut Command::new_svc(service.request()))
            .map_err(NativeReadError::Transport)?;
        let raw = self
            .obd
            .read_until(b'>')
            .map_err(NativeReadError::Transport)?;
        if crate::response::is_explicit_no_data(&raw) {
            return Err(NativeReadError::NoDtcData);
        }
        let frames = parse_legacy_messages(protocol, &raw)
            .map_err(|_| NativeReadError::Transport(Error::InvalidResponse))?;
        for frame in &frames {
            let ecu = EcuSource::Legacy(frame.source);
            if !expected.contains(&ecu) {
                return Err(NativeReadError::UnexpectedSource(ecu));
            }
        }
        let decoded = decode_legacy_dtc_replies(frames, service);
        if matches!(
            decoded,
            Ok(_)
                | Err(DtcTransactionError::NegativeResponse { .. }
                    | DtcTransactionError::MultipleResponses { .. })
        ) {
            check_budget(&before_deadline).map_err(NativeReadError::Transport)?;
            self.confirm_protocol(protocol, generation, automatic)?;
        }
        let replies = decoded?;
        let missing_sources = expected
            .into_iter()
            .filter(|ecu| !replies.iter().any(|reply| reply.ecu == *ecu))
            .collect();
        Ok(DtcRead {
            service,
            replies,
            missing_sources,
        })
    }
}
