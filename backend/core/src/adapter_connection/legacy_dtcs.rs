//! Explicit read-only requests on the five non-CAN selections.

use super::{check_budget, DtcRead, NativeAdapter, NativeReadError};
use crate::diagnostics::DtcPayloadError;
use crate::dtc_transaction::{decode_legacy_dtc_replies, DtcService, DtcTransactionError};
use crate::pid_support::{EcuSource, PidSupport};
use crate::protocol::parse_legacy_messages;
use crate::readiness::{EcuReadiness, ReadinessReadStatus};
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

        // Do not infer the confirmed count from a historical or prior
        // session observation. The explicit two-step request owns both reads.
        let counts = match service {
            DtcService::Permanent => return Err(NativeReadError::UnsupportedProtocol),
            DtcService::Pending => None,
            DtcService::Confirmed => {
                if !capabilities
                    .ecus
                    .iter()
                    .any(|ecu| ecu.support(1) == PidSupport::ReportedSupported)
                {
                    return Err(NativeReadError::ProbeRequired);
                }
                let read = self.read_readiness_while(&before_deadline)?;
                if read.status != ReadinessReadStatus::Observed || read.replies.is_empty() {
                    return Err(NativeReadError::NoDtcData);
                }
                if let Some(&source) = read.missing_sources.first() {
                    return Err(mismatched_count(source));
                }
                Some(read.replies)
            }
        };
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
            if !expected.contains(&ecu)
                || counts
                    .as_ref()
                    .is_some_and(|reports| !reports.iter().any(|report| report.source == ecu))
            {
                return Err(NativeReadError::UnexpectedSource(ecu));
            }
        }
        let decoded = decode_legacy_dtc_replies(frames, service);
        if matches!(
            decoded,
            Ok(_)
                | Err(DtcTransactionError::NegativeResponse { .. }
                    | DtcTransactionError::MultipleNegativeResponses { .. })
        ) {
            check_budget(&before_deadline).map_err(NativeReadError::Transport)?;
            self.confirm_legacy_protocol(protocol, generation, automatic)?;
        }
        let replies = decoded?;
        let missing_sources = expected
            .into_iter()
            .filter(|ecu| !replies.iter().any(|reply| reply.ecu == *ecu))
            .collect();
        let read = DtcRead {
            service,
            replies,
            missing_sources,
        };
        if let Some(counts) = counts {
            check_confirmed_counts(&read, &counts)?;
        }
        Ok(read)
    }
}

fn mismatched_count(ecu: EcuSource) -> NativeReadError {
    NativeReadError::LegacyDtc(DtcTransactionError::Payload {
        ecu,
        source: DtcPayloadError::CountMismatch,
    })
}

fn check_confirmed_counts(read: &DtcRead, counts: &[EcuReadiness]) -> Result<(), NativeReadError> {
    for count in counts {
        let expected = usize::from(count.reported_dtc_count);
        let reply = read.replies.iter().find(|reply| reply.ecu == count.source);
        match reply {
            Some(reply) if reply.codes.len() == expected => {}
            // Some interfaces allow silence with zero codes. Absence stays
            // in missing_sources, never an invented zero-code reply.
            None if expected == 0 => {}
            _ => return Err(mismatched_count(count.source)),
        }
    }
    Ok(())
}
