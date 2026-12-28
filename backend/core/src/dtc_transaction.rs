//! Read-only decoding of collected diagnostic trouble code transactions.
//! No adapter commands are sent by this module.

mod legacy;
pub(crate) use legacy::decode_legacy_dtc_replies;

use crate::diagnostics::{decode_can_dtc_payload, DecodedDtc, DtcPayloadError};
use crate::isotp::{parse_elm_classic_can_reply, CanId, CanReply, IsoTpError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DtcService {
    Confirmed,
    Pending,
    Permanent,
}

impl DtcService {
    /// SAE J1979 request service: 03, 07 or 0A. All three are read-only.
    pub(crate) fn request(self) -> &'static [u8; 2] {
        match self {
            Self::Confirmed => b"03",
            Self::Pending => b"07",
            Self::Permanent => b"0A",
        }
    }

    /// Match a selector against a fixed service without accepting arbitrary commands.
    pub fn matches_read_code(self, code: &str) -> bool {
        code.as_bytes().eq_ignore_ascii_case(self.request())
    }

    pub(crate) fn request_byte(self) -> u8 {
        match self {
            Self::Confirmed => 0x03,
            Self::Pending => 0x07,
            Self::Permanent => 0x0A,
        }
    }

    pub(crate) fn response(self) -> u8 {
        self.request_byte() + 0x40
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EcuDtcReply<S = CanId> {
    pub ecu: S,
    /// Reassembled CAN payload or consecutive, intact seven-byte legacy
    /// application messages from this source, each with its own service byte.
    pub payload: Vec<u8>,
    pub codes: Vec<DecodedDtc>,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum DtcTransactionError<S = CanId> {
    #[error(transparent)]
    Transport(#[from] IsoTpError),
    #[error("ECU {ecu:?} returned service {actual:#04x}, expected {expected:#04x}")]
    UnexpectedService { ecu: S, expected: u8, actual: u8 },
    #[error("ECU {ecu:?} returned negative response {code:#04x} for service {service:#04x}")]
    NegativeResponse { ecu: S, service: u8, code: u8 },
    #[error(
        "DTC service {service:#04X}: negative responses (ECU, NRC) {refusals:02X?}, positive sources {positives:02X?} (hexadecimal)"
    )]
    MultipleResponses {
        service: u8,
        refusals: Vec<(S, u8)>,
        positives: Vec<S>,
    },
    #[error("Invalid DTC payload from ECU {ecu:?}: {source}")]
    Payload {
        ecu: S,
        #[source]
        source: DtcPayloadError,
    },
}

/// Failure of one explicit DTC service read. Never equivalent to "no codes".
#[derive(Debug, thiserror::Error)]
pub enum DtcReadError {
    #[error("DTC reads are not available while replaying recorded responses")]
    ReplayUnavailable,
    #[error(transparent)]
    Transport(#[from] crate::Error),
    #[error("No ECU returned data for the requested DTC service")]
    NoData,
    #[error(transparent)]
    Decode(#[from] DtcTransactionError),
}

/// Interpret a collected ELM transaction for exactly one requested DTC service.
///
/// Keep empty successful replies per ECU, preserve original payloads and reject
/// the entire batch on malformed, negative or mismatched responses. A complete
/// observed batch is not proof that every ECU on the vehicle has responded.
/// The caller is responsible for freshness, addressing and adapter configuration.
pub fn decode_elm_dtc_transaction(
    raw: &str,
    service: DtcService,
) -> Result<Vec<EcuDtcReply>, DtcTransactionError> {
    decode_dtc_replies(parse_elm_classic_can_reply(raw)?, service)
}

pub(crate) fn decode_dtc_replies(
    replies: Vec<CanReply>,
    service: DtcService,
) -> Result<Vec<EcuDtcReply>, DtcTransactionError> {
    let mut positives = Vec::new();
    let mut refusals = Vec::new();
    for reply in replies {
        match decode_dtc_reply(reply, service) {
            Ok(reply) => positives.push(reply),
            Err(DtcTransactionError::NegativeResponse { ecu, code, .. }) => {
                refusals.push((ecu, code));
            }
            Err(error) => return Err(error),
        }
    }
    finalize_replies(service, positives, refusals)
}

// Delay reporting refusals until all peer payloads have been validated.
// A mixed result identifies the responders but must never publish codes.
fn finalize_replies<S: Copy>(
    service: DtcService,
    replies: Vec<EcuDtcReply<S>>,
    refusals: Vec<(S, u8)>,
) -> Result<Vec<EcuDtcReply<S>>, DtcTransactionError<S>> {
    let service = service.request_byte();
    match refusals.as_slice() {
        [] => Ok(replies),
        &[(ecu, code)] if replies.is_empty() => {
            Err(DtcTransactionError::NegativeResponse { ecu, service, code })
        }
        _ => Err(DtcTransactionError::MultipleResponses {
            service,
            refusals,
            positives: replies.into_iter().map(|reply| reply.ecu).collect(),
        }),
    }
}

pub(crate) fn decode_dtc_reply(
    reply: CanReply,
    service: DtcService,
) -> Result<EcuDtcReply, DtcTransactionError> {
    let expected = service.response();
    // A negative response belongs to this request only when its
    // complete payload echoes the requested service.
    if let [0x7F, echoed, code] = reply.payload.as_slice() {
        if *echoed == service.request_byte() {
            return Err(DtcTransactionError::NegativeResponse {
                ecu: reply.ecu,
                service: *echoed,
                code: *code,
            });
        }
    }
    if let Some(&actual) = reply.payload.first() {
        if actual != expected {
            return Err(DtcTransactionError::UnexpectedService {
                ecu: reply.ecu,
                expected,
                actual,
            });
        }
    }
    let codes =
        decode_can_dtc_payload(&reply.payload).map_err(|source| DtcTransactionError::Payload {
            ecu: reply.ecu,
            source,
        })?;
    Ok(EcuDtcReply {
        ecu: reply.ecu,
        payload: reply.payload,
        codes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagnostics::DtcStatus;

    #[test]
    fn only_exact_read_codes_match_their_dtc_service() {
        for (service, code) in [
            (DtcService::Confirmed, "03"),
            (DtcService::Pending, "07"),
            (DtcService::Permanent, "0A"),
        ] {
            for input in [
                "03", "07", "0A", "0a", "04", "08", "03 04", "03\r", " 03", "3", "０３", "", "ATI",
            ] {
                assert_eq!(
                    service.matches_read_code(input),
                    input.eq_ignore_ascii_case(code),
                    "{input:?}"
                );
            }
        }
    }

    #[test]
    fn interleaved_replies_preserve_ecu_identity_and_exact_codes() {
        let raw = "7E8 10 08 43 03 14 3C 03 00\r7E9 04 43 01 14 3C\r7E8 21 43 4A";
        let replies = decode_elm_dtc_transaction(raw, DtcService::Confirmed).unwrap();
        assert_eq!(replies.len(), 2);
        assert_eq!(replies[0].ecu, CanId::Standard(0x7E8));
        assert_eq!(replies[1].ecu, CanId::Standard(0x7E9));
        let names: Vec<_> = replies[0]
            .codes
            .iter()
            .map(|code| code.code.as_str())
            .collect();
        assert_eq!(names, ["P143C", "P0300", "C034A"]);
        assert_eq!(replies[1].codes[0].code, "P143C");
        assert_eq!(replies[0].payload, [0x43, 3, 0x14, 0x3C, 3, 0, 0x43, 0x4A]);
    }

    #[test]
    fn same_code_can_have_distinct_statuses() {
        for (service, raw, status) in [
            (
                DtcService::Confirmed,
                "7E8 04 43 01 14 3C",
                DtcStatus::Confirmed,
            ),
            (
                DtcService::Pending,
                "7E8 04 47 01 14 3C",
                DtcStatus::Pending,
            ),
            (
                DtcService::Permanent,
                "7E8 04 4A 01 14 3C",
                DtcStatus::Permanent,
            ),
        ] {
            let replies = decode_elm_dtc_transaction(raw, service).unwrap();
            assert_eq!(replies[0].codes[0].status, status);
            assert_eq!(replies[0].codes[0].code, "P143C");
        }
    }

    #[test]
    fn explicit_zero_count_retains_responding_ecu() {
        let replies = decode_elm_dtc_transaction("7E8 02 43 00", DtcService::Confirmed).unwrap();
        assert_eq!(replies.len(), 1);
        assert_eq!(replies[0].ecu, CanId::Standard(0x7E8));
        assert!(replies[0].codes.is_empty());
        assert_eq!(replies[0].payload, [0x43, 0]);
    }

    #[test]
    fn wrong_service_cannot_be_reported_as_requested_status() {
        assert_eq!(
            decode_elm_dtc_transaction("7E8 04 47 01 14 3C", DtcService::Confirmed),
            Err(DtcTransactionError::UnexpectedService {
                ecu: CanId::Standard(0x7E8),
                expected: 0x43,
                actual: 0x47,
            })
        );
    }

    #[test]
    fn dtc_refusal_cannot_hide_a_malformed_peer_or_a_second_refusal() {
        let read = |raw| decode_elm_dtc_transaction(raw, DtcService::Confirmed);
        assert!(matches!(
            read("7E8 03 7F 03 78\r7E9 02 43 01"),
            Err(DtcTransactionError::Payload {
                ecu: CanId::Standard(0x7E9),
                source: DtcPayloadError::InvalidLength
            })
        ));
        assert_eq!(
            read("7E8 03 7F 03 78\r7E9 03 7F 03 12"),
            Err(DtcTransactionError::MultipleResponses {
                service: 3,
                refusals: vec![
                    (CanId::Standard(0x7E8), 0x78),
                    (CanId::Standard(0x7E9), 0x12)
                ],
                positives: Vec::new(),
            })
        );
    }

    #[test]
    fn negative_reply_rejects_otherwise_valid_batch() {
        assert_eq!(
            decode_elm_dtc_transaction("7E8 02 43 00\r7E9 03 7F 03 11", DtcService::Confirmed),
            Err(DtcTransactionError::MultipleResponses {
                service: 0x03,
                refusals: vec![(CanId::Standard(0x7E9), 0x11)],
                positives: vec![CanId::Standard(0x7E8)],
            })
        );
    }

    #[test]
    fn dtc_mixed_error_keeps_service_sources_and_nrc_in_bridge_detail() {
        let detail =
            decode_elm_dtc_transaction("7E8 03 7F 07 78\r7E9 04 47 01 03 00", DtcService::Pending)
                .unwrap_err()
                .to_string();
        for field in [
            "0x07",
            "(Standard(7E8), 78)",
            "positive sources [Standard(7E9)]",
            "NRC",
            "hexadecimal",
        ] {
            assert!(detail.contains(field), "{detail}");
        }
        assert!(!detail.contains("P0300"));
    }

    #[test]
    fn negative_replies_preserve_service_code_and_address_width() {
        for (service, raw, ecu, echoed, code) in [
            (
                DtcService::Confirmed,
                "7E8 03 7F 03 78",
                CanId::Standard(0x7E8),
                0x03,
                0x78,
            ),
            (
                DtcService::Pending,
                "18DAF110 03 7F 07 22",
                CanId::Extended(0x18DAF110),
                0x07,
                0x22,
            ),
            (
                DtcService::Permanent,
                "7E9 03 7F 0A FE",
                CanId::Standard(0x7E9),
                0x0A,
                0xFE,
            ),
        ] {
            assert_eq!(
                decode_elm_dtc_transaction(raw, service),
                Err(DtcTransactionError::NegativeResponse {
                    ecu,
                    service: echoed,
                    code,
                })
            );
        }
    }

    #[test]
    fn malformed_or_wrong_service_negative_replies_are_not_correlated() {
        for raw in [
            "7E8 02 7F 03",
            "7E8 04 7F 03 78 00",
            "7E8 03 7F 07 78",
            "7E8 01 7F",
        ] {
            assert_eq!(
                decode_elm_dtc_transaction(raw, DtcService::Confirmed),
                Err(DtcTransactionError::UnexpectedService {
                    ecu: CanId::Standard(0x7E8),
                    expected: 0x43,
                    actual: 0x7F,
                })
            );
        }
    }

    #[test]
    fn bad_count_preserves_failing_ecu_in_error() {
        assert_eq!(
            decode_elm_dtc_transaction("7E8 02 43 00\r7E9 04 43 02 14 3C", DtcService::Confirmed),
            Err(DtcTransactionError::Payload {
                ecu: CanId::Standard(0x7E9),
                source: DtcPayloadError::InvalidLength,
            })
        );
    }

    #[test]
    fn missing_or_incomplete_replies_are_not_no_codes() {
        assert_eq!(
            decode_elm_dtc_transaction("", DtcService::Confirmed),
            Err(DtcTransactionError::Transport(IsoTpError::NoFrames))
        );
        assert_eq!(
            decode_elm_dtc_transaction("7E8 10 08 43 03 14 3C 03 00", DtcService::Confirmed),
            Err(DtcTransactionError::Transport(IsoTpError::Incomplete(
                CanId::Standard(0x7E8)
            )))
        );
    }
}
