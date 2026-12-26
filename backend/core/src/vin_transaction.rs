//! Strict, per-ECU decoding for a collected Mode 09 PID 02 transaction.

mod legacy;
pub(crate) use legacy::{LegacyVinRequest, LegacyVinStep};

// Preserve the VIN entry point for callers with an explicit header policy.
pub(crate) use crate::isotp::parse_elm_obd_can_reply as parse_vin_replies;
use crate::isotp::IsoTpError;
use crate::pid_support::{parse_probed_can_replies, EcuSource};
use std::fmt;

const VIN_RESPONSE_SERVICE: u8 = 0x49;
const VIN_RESPONSE_PID: u8 = 0x02;
const VIN_RECORD: u8 = 0x01;
const VIN_LENGTH: usize = 17;

/// A VIN value that is redacted whenever an enclosing result is debug-printed.
#[derive(Clone, PartialEq, Eq)]
pub struct VinValue(String);

impl VinValue {
    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub(crate) fn into_string(self) -> String {
        self.0
    }
}

impl fmt::Debug for VinValue {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("[redacted VIN]")
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct EcuVinReply {
    source: EcuSource,
    vin: VinValue,
}

impl EcuVinReply {
    pub fn source(&self) -> EcuSource {
        self.source
    }

    pub fn vin(&self) -> &VinValue {
        &self.vin
    }
}

/// Successfully validated VIN replies and expected ECUs that did not respond.
#[derive(Debug, PartialEq, Eq)]
pub struct VinRead {
    status: VinReadStatus,
    request: VinRequest,
    unsupported_sources: Vec<EcuSource>,
    replies: Vec<EcuVinReply>,
    missing_sources: Vec<EcuSource>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VinReadStatus {
    Observed,
    NoData,
    /// No source advertised the required pair of information types.
    Unsupported,
    /// An expected source did not reply to a prerequisite request.
    Incomplete,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VinRequest {
    Support,
    Count,
    Value,
}

impl VinRequest {
    pub fn command(self) -> &'static [u8; 4] {
        match self {
            Self::Support => b"0900",
            Self::Count => b"0901",
            Self::Value => b"0902",
        }
    }
}

impl VinRead {
    pub fn last_request(&self) -> VinRequest {
        self.request
    }

    pub fn unsupported_sources(&self) -> &[EcuSource] {
        &self.unsupported_sources
    }

    pub fn status(&self) -> VinReadStatus {
        self.status
    }

    pub fn replies(&self) -> &[EcuVinReply] {
        &self.replies
    }

    pub fn missing_sources(&self) -> &[EcuSource] {
        &self.missing_sources
    }

    pub(crate) fn no_data(expected_sources: &[EcuSource]) -> Self {
        Self {
            status: VinReadStatus::NoData,
            request: VinRequest::Value,
            unsupported_sources: Vec::new(),
            replies: Vec::new(),
            missing_sources: expected_sources.to_vec(),
        }
    }
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum VinTransactionError {
    #[error("Invalid legacy Mode 09 message or sequence from ECU {0:?}")]
    InvalidMessage(EcuSource),
    #[error("ECUs returned negative responses to {request:?} in Mode 09")]
    Refusals {
        request: VinRequest,
        replies: Vec<(EcuSource, u8)>,
        positives: Vec<EcuSource>,
    },
    #[error("VIN response framing failed: {0}")]
    Framing(#[from] IsoTpError),
    #[error("VIN response came from an ECU outside the current probe: {0:?}")]
    UnexpectedSource(EcuSource),
    #[error("VIN response service or PID is invalid for ECU {ecu:?}: {actual:?}")]
    UnexpectedHeader { ecu: EcuSource, actual: [u8; 2] },
    #[error("ECU {ecu:?} returned a negative Mode 09 response: {code:#04x}")]
    NegativeResponse { ecu: EcuSource, code: u8 },
    #[error("VIN response length is invalid for ECU {ecu:?}: {actual}")]
    InvalidLength { ecu: EcuSource, actual: usize },
    #[error("VIN response record is invalid for ECU {ecu:?}: {actual:#04x}")]
    UnexpectedRecord { ecu: EcuSource, actual: u8 },
    #[error("VIN contains a forbidden character at byte {index} from ECU {ecu:?}")]
    InvalidCharacter { ecu: EcuSource, index: usize },
}

/// Validate one complete, source-checked Mode 09 PID 02 payload.
pub(crate) fn decode_vin_payload(
    source: EcuSource,
    payload: &[u8],
) -> Result<VinValue, VinTransactionError> {
    // A correlated negative response has its own three-byte format.
    // Never interpret its NRC as a VIN character or retry automatically.
    if let [0x7F, 0x09, code] = payload {
        return Err(VinTransactionError::NegativeResponse {
            ecu: source,
            code: *code,
        });
    }
    if payload.len() != 3 + VIN_LENGTH {
        return Err(VinTransactionError::InvalidLength {
            ecu: source,
            actual: payload.len(),
        });
    }
    if payload[..2] != [VIN_RESPONSE_SERVICE, VIN_RESPONSE_PID] {
        return Err(VinTransactionError::UnexpectedHeader {
            ecu: source,
            actual: [payload[0], payload[1]],
        });
    }
    if payload[2] != VIN_RECORD {
        return Err(VinTransactionError::UnexpectedRecord {
            ecu: source,
            actual: payload[2],
        });
    }

    decode_characters(source, &payload[3..])
}

fn decode_characters(source: EcuSource, vin_bytes: &[u8]) -> Result<VinValue, VinTransactionError> {
    if vin_bytes.len() != VIN_LENGTH {
        return Err(VinTransactionError::InvalidLength {
            ecu: source,
            actual: vin_bytes.len(),
        });
    }
    for (index, byte) in vin_bytes.iter().copied().enumerate() {
        let allowed = byte.is_ascii_digit()
            || (byte.is_ascii_uppercase() && !matches!(byte, b'I' | b'O' | b'Q'));
        if !allowed {
            return Err(VinTransactionError::InvalidCharacter { ecu: source, index });
        }
    }

    Ok(VinValue(
        vin_bytes.iter().copied().map(char::from).collect(),
    ))
}

/// Decode all classic-CAN ECU replies without combining or dropping ECU data.
///
/// The caller owns transaction boundaries and must supply source identities
/// from an explicit PID 00 probe in this same adapter session.
pub fn decode_elm_vin_transaction(
    raw: &str,
    expected_sources: &[EcuSource],
) -> Result<VinRead, VinTransactionError> {
    let replies = parse_probed_can_replies(
        raw,
        expected_sources,
        VinTransactionError::Framing,
        VinTransactionError::UnexpectedSource,
    )?;
    let mut observed_sources = Vec::with_capacity(replies.len());
    let mut decoded = Vec::with_capacity(replies.len());

    let mut refusals = Vec::new();
    for reply in replies {
        let source = EcuSource::from(reply.ecu);
        match decode_vin_payload(source, &reply.payload) {
            Ok(vin) => {
                observed_sources.push(source);
                decoded.push(EcuVinReply { source, vin });
            }
            Err(VinTransactionError::NegativeResponse { ecu, code }) => {
                refusals.push((ecu, code));
            }
            Err(error) => return Err(error),
        }
    }

    // Validate every payload before reporting a refusal. Retain the
    // responding addresses only. The error must never contain a VIN.
    match refusals.as_slice() {
        [] => {}
        &[(ecu, code)] if decoded.is_empty() => {
            return Err(VinTransactionError::NegativeResponse { ecu, code });
        }
        _ => {
            return Err(VinTransactionError::Refusals {
                request: VinRequest::Value,
                replies: refusals,
                positives: observed_sources,
            })
        }
    }

    let missing_sources = expected_sources
        .iter()
        .copied()
        .filter(|source| !observed_sources.contains(source))
        .collect();
    Ok(VinRead {
        status: VinReadStatus::Observed,
        request: VinRequest::Value,
        unsupported_sources: Vec::new(),
        replies: decoded,
        missing_sources,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ecu_reply(identifier: &str, vin: [u8; VIN_LENGTH]) -> [String; 3] {
        let mut payload = vec![VIN_RESPONSE_SERVICE, VIN_RESPONSE_PID, VIN_RECORD];
        payload.extend_from_slice(&vin);
        let bytes = |values: &[u8]| {
            values
                .iter()
                .map(|byte| format!("{byte:02X}"))
                .collect::<Vec<_>>()
                .join(" ")
        };
        [
            format!("{identifier} 10 14 {}", bytes(&payload[..6])),
            format!("{identifier} 21 {}", bytes(&payload[6..13])),
            format!("{identifier} 22 {}", bytes(&payload[13..])),
        ]
    }

    #[test]
    fn split_vin_headers_preserve_probed_extended_sources() {
        let first = ecu_reply("18 DA F1 10", [b'A'; VIN_LENGTH]);
        let second = ecu_reply("18 da f1 11", [b'B'; VIN_LENGTH]);
        let raw = first
            .iter()
            .zip(&second)
            .flat_map(|(a, b)| [a.as_str(), b.as_str()])
            .collect::<Vec<_>>()
            .join("\r");
        let sources = [EcuSource::Can29(0x18DAF110), EcuSource::Can29(0x18DAF111)];
        let read = decode_elm_vin_transaction(&raw, &sources).unwrap();
        assert_eq!(read.replies().len(), 2);
        for (i, &byte) in b"AB".iter().enumerate() {
            assert_eq!(read.replies()[i].source(), sources[i]);
            assert_eq!(
                read.replies()[i].vin().as_str().as_bytes(),
                &[byte; VIN_LENGTH]
            );
        }
        assert!(matches!(
            decode_elm_vin_transaction(&raw, &sources[..1]),
            Err(VinTransactionError::UnexpectedSource(EcuSource::Can29(
                0x18DAF111
            )))
        ));
        assert!(matches!(
            decode_elm_vin_transaction("18 DA F1 10 03 7F 09 78", &sources),
            Err(VinTransactionError::NegativeResponse {
                ecu: EcuSource::Can29(0x18DAF110),
                code: 0x78
            })
        ));
    }

    #[test]
    fn split_vin_headers_reject_mixed_layouts_and_unverified_sources() {
        let raw = ecu_reply("18 DA F1 10", [b'A'; VIN_LENGTH]).join("\r");
        let source = EcuSource::Can29(0x18DAF110);
        assert!(matches!(
            decode_elm_vin_transaction(
                &" ".repeat(crate::isotp::MAX_ELM_REPLY_BYTES + 1),
                &[source]
            ),
            Err(VinTransactionError::Framing(IsoTpError::ReplyTooLarge))
        ));
        for bad in [
            raw.replacen("18 DA F1 10", "18DAF110", 1),
            raw.replace("18 DA F1 10 21", "18DAF110 21"),
            raw.replace("18 DA F1 10 21", "18 DA F1 11 21"),
            raw.replace("F1 10", "F1 1"),
            raw.replace("F1 10", "F1 +1"),
            raw.replace("F1 10", "F1 100"),
            raw.replace("F1 10", "F1 GG"),
            raw.replace("18 DA F1 10", "18 DA 10 F1"),
        ] {
            assert!(decode_elm_vin_transaction(&bad, &[source]).is_err());
        }
        for sources in [
            &[][..],
            &[EcuSource::Can11(0x7E8)],
            &[source, EcuSource::Can11(0x7E8)],
        ] {
            assert!(decode_elm_vin_transaction(&raw, sources).is_err());
        }
    }

    #[test]
    fn vin_refusal_cannot_hide_a_malformed_peer_or_another_nrc() {
        let sources = [EcuSource::Can11(0x7E8), EcuSource::Can11(0x7E9)];
        let read = |raw| decode_elm_vin_transaction(raw, &sources);
        assert_eq!(
            read("7E8 03 7F 09 78\r7E9 04 49 02 01 41"),
            Err(VinTransactionError::InvalidLength {
                ecu: sources[1],
                actual: 4
            })
        );
        assert_eq!(
            read("7E8 03 7F 09 78\r7E9 03 7F 09 12"),
            Err(VinTransactionError::Refusals {
                request: VinRequest::Value,
                replies: vec![(sources[0], 0x78), (sources[1], 0x12)],
                positives: Vec::new(),
            })
        );
    }

    #[test]
    fn interleaved_vin_replies_remain_separate_and_missing_ecus_are_retained() {
        let first = ecu_reply("7E8", [b'A'; VIN_LENGTH]);
        let second = ecu_reply("7E9", [b'B'; VIN_LENGTH]);
        let raw = [
            first[0].as_str(),
            second[0].as_str(),
            first[1].as_str(),
            second[1].as_str(),
            first[2].as_str(),
            second[2].as_str(),
        ]
        .join("\r");

        let result = decode_elm_vin_transaction(
            &raw,
            &[
                EcuSource::Can11(0x7E8),
                EcuSource::Can11(0x7E9),
                EcuSource::Can11(0x7EA),
            ],
        )
        .expect("valid synthetic VIN replies");

        assert_eq!(result.replies().len(), 2);
        assert_eq!(result.replies()[0].source(), EcuSource::Can11(0x7E8));
        assert_eq!(
            result.replies()[0].vin().as_str().as_bytes(),
            &[b'A'; VIN_LENGTH]
        );
        assert_eq!(result.replies()[1].source(), EcuSource::Can11(0x7E9));
        assert_eq!(
            result.replies()[1].vin().as_str().as_bytes(),
            &[b'B'; VIN_LENGTH]
        );
        assert_eq!(result.missing_sources(), [EcuSource::Can11(0x7EA)]);
        let debug = format!("{result:?}");
        assert!(debug.contains("[redacted VIN]"));
        let synthetic_value = std::iter::repeat_n('A', VIN_LENGTH).collect::<String>();
        assert!(!debug.contains(&synthetic_value));
    }

    #[test]
    fn malformed_or_unexpected_responses_are_rejected() {
        let valid = ecu_reply("7E8", [b'A'; VIN_LENGTH]);
        let raw = valid.join("\r");
        assert!(matches!(
            decode_elm_vin_transaction(&raw, &[EcuSource::Can11(0x7E9)]),
            Err(VinTransactionError::UnexpectedSource(EcuSource::Can11(
                0x7E8
            )))
        ));

        let invalid_character = ecu_reply("7E8", [b'I'; VIN_LENGTH]).join("\r");
        assert!(matches!(
            decode_elm_vin_transaction(&invalid_character, &[EcuSource::Can11(0x7E8)]),
            Err(VinTransactionError::InvalidCharacter { index: 0, .. })
        ));

        assert!(matches!(
            decode_elm_vin_transaction(&valid[..2].join("\r"), &[EcuSource::Can11(0x7E8)]),
            Err(VinTransactionError::Framing(IsoTpError::Incomplete(_)))
        ));
    }

    #[test]
    fn correlated_negative_response_preserves_source_and_nrc() {
        let source = EcuSource::Can11(0x7E8);
        for (raw, code) in [("7E8 03 7F 09 11", 0x11), ("7E8 03 7F 09 78", 0x78)] {
            assert_eq!(
                decode_elm_vin_transaction(raw, &[source]),
                Err(VinTransactionError::NegativeResponse { ecu: source, code })
            );
        }

        let extended = EcuSource::Can29(0x18DAF110);
        assert_eq!(
            decode_elm_vin_transaction("18DAF110 03 7F 09 22", &[extended]),
            Err(VinTransactionError::NegativeResponse {
                ecu: extended,
                code: 0x22,
            })
        );
    }

    #[test]
    fn negative_response_must_match_source_service_and_exact_length() {
        let source = EcuSource::Can11(0x7E8);
        for raw in ["7E8 03 7F 01 11", "7E8 02 7F 09", "7E8 04 7F 09 11 00"] {
            assert!(matches!(
                decode_elm_vin_transaction(raw, &[source]),
                Err(VinTransactionError::InvalidLength { .. })
            ));
        }
        assert_eq!(
            decode_elm_vin_transaction("7E9 03 7F 09 11", &[source]),
            Err(VinTransactionError::UnexpectedSource(EcuSource::Can11(
                0x7E9
            )))
        );

        let positive = ecu_reply("7E8", [b'A'; VIN_LENGTH]).join("\r");
        let raw = format!("{positive}\r7E9 03 7F 09 22");
        let error =
            decode_elm_vin_transaction(&raw, &[source, EcuSource::Can11(0x7E9)]).unwrap_err();
        assert_eq!(
            error,
            VinTransactionError::Refusals {
                request: VinRequest::Value,
                replies: vec![(EcuSource::Can11(0x7E9), 0x22)],
                positives: vec![source],
            }
        );
        assert!(!format!("{error:?} {error}").contains(&"A".repeat(VIN_LENGTH)));
    }

    #[test]
    fn response_header_record_and_length_are_exact() {
        let mut wrong_header = ecu_reply("7E8", [b'A'; VIN_LENGTH]);
        wrong_header[0] = wrong_header[0].replace("49 02", "7F 09");
        assert!(matches!(
            decode_elm_vin_transaction(&wrong_header.join("\r"), &[EcuSource::Can11(0x7E8)]),
            Err(VinTransactionError::UnexpectedHeader { .. })
        ));

        let mut wrong_record = ecu_reply("7E8", [b'A'; VIN_LENGTH]);
        wrong_record[0] = wrong_record[0].replace("01 41", "02 41");
        assert!(matches!(
            decode_elm_vin_transaction(&wrong_record.join("\r"), &[EcuSource::Can11(0x7E8)]),
            Err(VinTransactionError::UnexpectedRecord { actual: 2, .. })
        ));

        assert!(matches!(
            decode_elm_vin_transaction("7E8 04 49 02 01 41", &[EcuSource::Can11(0x7E8)]),
            Err(VinTransactionError::InvalidLength { .. })
        ));
    }
}
