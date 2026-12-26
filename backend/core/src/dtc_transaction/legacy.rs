//! SAE J1979 (May 2007), sections 6.3 and 6.7. Legacy messages
//! contain three code slots, without the count byte used by CAN.

use super::{DtcService, DtcTransactionError, EcuDtcReply};
use crate::diagnostics::{decode_dtc_pair, DtcPayloadError, DtcStatus};
use crate::pid_support::EcuSource;
use crate::protocol::LegacyReply;
use std::collections::BTreeMap;

type Reply = EcuDtcReply<EcuSource>;
type Failure = DtcTransactionError<EcuSource>;

// PID 01 has a seven-bit count. Use the same conservative resource
// ceiling for pending codes, without assuming PID 01 counts them.
const MAX_CODES: usize = 127;

fn invalid(ecu: EcuSource) -> Failure {
    Failure::Payload {
        ecu,
        source: DtcPayloadError::InvalidLegacyGroup,
    }
}

fn append_message(reply: &mut Reply, payload: &[u8], status: DtcStatus) -> Result<(), Failure> {
    let [_, slots @ ..] = payload else {
        return Err(invalid(reply.ecu));
    };
    if slots.len() != 6 || reply.payload.ends_with(&[0, 0]) {
        return Err(invalid(reply.ecu));
    }
    let previous = reply.codes.len();
    let mut padding = false;
    for &pair in slots.as_chunks::<2>().0 {
        if pair == [0, 0] {
            padding = true;
            continue;
        }
        if padding || reply.codes.len() == MAX_CODES {
            return Err(invalid(reply.ecu));
        }
        let decoded = decode_dtc_pair(pair, status).map_err(|source| Failure::Payload {
            ecu: reply.ecu,
            source,
        })?;
        if reply.codes.contains(&decoded) {
            return Err(invalid(reply.ecu));
        }
        reply.codes.push(decoded);
    }
    // A wholly empty response must be the only message from this ECU.
    if previous != 0 && reply.codes.len() == previous {
        return Err(invalid(reply.ecu));
    }
    reply.payload.extend_from_slice(payload);
    Ok(())
}

pub(crate) fn decode_legacy_dtc_replies(
    frames: Vec<LegacyReply>,
    service: DtcService,
) -> Result<Vec<Reply>, Failure> {
    let mut replies = BTreeMap::new();
    let mut refusals = BTreeMap::new();
    for frame in frames {
        let ecu = EcuSource::Legacy(frame.source);
        if refusals.contains_key(&ecu) {
            return Err(invalid(ecu));
        }
        let payload = frame.payload.as_slice();
        if let [0x7F, echoed, code] = payload {
            if *echoed != service.request_byte() || replies.contains_key(&ecu) {
                return Err(invalid(ecu));
            }
            refusals.insert(ecu, *code);
            continue;
        }
        let Some(&actual) = payload.first() else {
            return Err(invalid(ecu));
        };
        let expected = service.response();
        if actual != expected {
            return Err(Failure::UnexpectedService {
                ecu,
                expected,
                actual,
            });
        }
        let status = match service {
            DtcService::Confirmed => DtcStatus::Confirmed,
            DtcService::Pending => DtcStatus::Pending,
            DtcService::Permanent => return Err(invalid(ecu)),
        };
        let reply = replies.entry(ecu).or_insert_with(|| Reply {
            ecu,
            payload: Vec::new(),
            codes: Vec::new(),
        });
        append_message(reply, payload, status)?;
    }
    if refusals.len() > 1 {
        return Err(Failure::MultipleNegativeResponses {
            service: service.request_byte(),
            replies: refusals.into_iter().collect(),
        });
    }
    if let Some((ecu, code)) = refusals.into_iter().next() {
        return Err(Failure::NegativeResponse {
            ecu,
            service: service.request_byte(),
            code,
        });
    }
    Ok(replies.into_values().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_dtcs_reject_overflow_instead_of_truncating_the_last_group() {
        for count in [127_u8, 128] {
            let codes: Vec<_> = (1..=count).collect();
            let frames = codes
                .chunks(3)
                .map(|group| {
                    let mut payload = vec![0x47, 0, 0, 0, 0, 0, 0];
                    for (i, code) in group.iter().enumerate() {
                        payload[2 + 2 * i] = *code;
                    }
                    LegacyReply {
                        source: 0x10,
                        payload,
                    }
                })
                .collect();
            let result = decode_legacy_dtc_replies(frames, DtcService::Pending);
            if count == 127 {
                let replies = result.unwrap();
                assert_eq!(replies.len(), 1);
                assert_eq!(replies[0].codes.len(), 127);
                assert_eq!(replies[0].codes[126].code, "P007F");
            } else {
                assert_eq!(result, Err(invalid(EcuSource::Legacy(0x10))));
            }
        }
    }
}
