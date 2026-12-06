//! Strict, per-ECU decoding for a collected Mode 09 PID 02 transaction.

use crate::isotp::{parse_elm_classic_can_reply, CanId, IsoTpError};
use crate::pid_support::EcuSource;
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
    replies: Vec<EcuVinReply>,
    missing_sources: Vec<EcuSource>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VinReadStatus {
    Observed,
    NoData,
}

impl VinRead {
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
            replies: Vec::new(),
            missing_sources: expected_sources.to_vec(),
        }
    }
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum VinTransactionError {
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

/// Decode all classic-CAN ECU replies without combining or dropping ECU data.
///
/// The caller owns transaction boundaries and must supply source identities
/// from an explicit PID 00 probe in this same adapter session.
pub fn decode_elm_vin_transaction(
    raw: &str,
    expected_sources: &[EcuSource],
) -> Result<VinRead, VinTransactionError> {
    let replies = parse_elm_classic_can_reply(raw)?;
    let mut observed_sources = Vec::with_capacity(replies.len());
    let mut decoded = Vec::with_capacity(replies.len());

    for reply in replies {
        let source = match reply.ecu {
            CanId::Standard(id) => EcuSource::Can11(id),
            CanId::Extended(id) => EcuSource::Can29(id),
        };
        if !expected_sources.contains(&source) {
            return Err(VinTransactionError::UnexpectedSource(source));
        }
        // A correlated negative response has its own three-byte format.
        // Never interpret its NRC as a VIN character or retry automatically.
        if let [0x7F, 0x09, code] = reply.payload.as_slice() {
            return Err(VinTransactionError::NegativeResponse {
                ecu: source,
                code: *code,
            });
        }
        if reply.payload.len() != 3 + VIN_LENGTH {
            return Err(VinTransactionError::InvalidLength {
                ecu: source,
                actual: reply.payload.len(),
            });
        }
        if reply.payload[..2] != [VIN_RESPONSE_SERVICE, VIN_RESPONSE_PID] {
            return Err(VinTransactionError::UnexpectedHeader {
                ecu: source,
                actual: [reply.payload[0], reply.payload[1]],
            });
        }
        if reply.payload[2] != VIN_RECORD {
            return Err(VinTransactionError::UnexpectedRecord {
                ecu: source,
                actual: reply.payload[2],
            });
        }

        let vin_bytes = &reply.payload[3..];
        for (index, byte) in vin_bytes.iter().copied().enumerate() {
            let allowed = byte.is_ascii_digit()
                || (byte.is_ascii_uppercase() && !matches!(byte, b'I' | b'O' | b'Q'));
            if !allowed {
                return Err(VinTransactionError::InvalidCharacter { ecu: source, index });
            }
        }

        let vin = vin_bytes.iter().copied().map(char::from).collect();
        observed_sources.push(source);
        decoded.push(EcuVinReply {
            source,
            vin: VinValue(vin),
        });
    }

    let missing_sources = expected_sources
        .iter()
        .copied()
        .filter(|source| !observed_sources.contains(source))
        .collect();
    Ok(VinRead {
        status: VinReadStatus::Observed,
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
        for raw in [
            "7E8 03 7F 01 11",
            "7E8 02 7F 09",
            "7E8 04 7F 09 11 00",
        ] {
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
        assert_eq!(
            decode_elm_vin_transaction(&raw, &[source, EcuSource::Can11(0x7E9)]),
            Err(VinTransactionError::NegativeResponse {
                ecu: EcuSource::Can11(0x7E9),
                code: 0x22,
            })
        );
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
