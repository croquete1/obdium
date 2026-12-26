//! Validated, ECU-specific Mode 01 PID 01 readiness observations.
//!
//! This module only decodes collected replies. It does not dispatch commands
//! or infer a vehicle-wide readiness result from missing ECU responses.

use crate::isotp::{parse_elm_classic_can_reply, CanId, CanReply, IsoTpError};
use crate::pid_support::EcuSource;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MonitorAvailability {
    Supported,
    Unsupported,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MonitorCompleteness {
    Complete,
    Incomplete,
    NotApplicable,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct ReadinessMonitor {
    pub name: &'static str,
    pub availability: MonitorAvailability,
    pub completeness: MonitorCompleteness,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct EcuReadiness {
    pub source: EcuSource,
    pub mil_on: bool,
    pub reported_dtc_count: u8,
    pub monitors: [ReadinessMonitor; 11],
    /// Validated 41 01 response bytes, retained as diagnostic evidence.
    pub raw_payload: [u8; 6],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadinessReadStatus {
    Observed,
    NoData,
    Unsupported,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadinessRead {
    pub status: ReadinessReadStatus,
    pub replies: Vec<EcuReadiness>,
    /// Probed, PID 01-supported ECUs that did not answer this request.
    pub missing_sources: Vec<EcuSource>,
    /// Probed ECUs that reported PID 01 as unsupported.
    pub unsupported_sources: Vec<EcuSource>,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum ReadinessDecodeError<S = CanId> {
    #[error(transparent)]
    Transport(#[from] IsoTpError),
    #[error("ECU {ecu:?} returned a negative response to PID 01: {code:#04x}")]
    NegativeResponse { ecu: S, code: u8 },
    #[error("Not all ECU replies for PID 01 were positive")]
    MultipleResponses {
        refusals: Vec<(S, u8)>,
        positives: Vec<EcuSource>,
    },
    #[error("ECU {ecu:?} returned an invalid negative response for PID 01")]
    InvalidNegativeResponse { ecu: S },
    #[error("ECU {ecu:?} returned unexpected service {actual:#04x} for readiness")]
    UnexpectedService { ecu: S, actual: u8 },
    #[error("ECU {ecu:?} returned PID {actual:#04x}, expected 01")]
    UnexpectedPid { ecu: S, actual: u8 },
    #[error("ECU {ecu:?} returned {actual} readiness bytes, expected 6")]
    InvalidLength { ecu: S, actual: usize },
    #[error("ECU {0:?} returned more than one readiness record")]
    DuplicateEcu(EcuSource),
}

fn monitor(name: &'static str, availability_bit: bool, incomplete_bit: bool) -> ReadinessMonitor {
    if availability_bit {
        ReadinessMonitor {
            name,
            availability: MonitorAvailability::Supported,
            completeness: if incomplete_bit {
                MonitorCompleteness::Incomplete
            } else {
                MonitorCompleteness::Complete
            },
        }
    } else {
        ReadinessMonitor {
            name,
            availability: MonitorAvailability::Unsupported,
            completeness: MonitorCompleteness::NotApplicable,
        }
    }
}

pub(crate) fn decode_pid01<S: Copy + Into<EcuSource>>(
    ecu: S,
    payload: &[u8],
) -> Result<EcuReadiness, ReadinessDecodeError<S>> {
    match payload.first().copied() {
        Some(0x7F) if payload.get(1) == Some(&0x01) => {
            return match payload {
                [0x7F, 0x01, code] => {
                    Err(ReadinessDecodeError::NegativeResponse { ecu, code: *code })
                }
                _ => Err(ReadinessDecodeError::InvalidNegativeResponse { ecu }),
            };
        }
        Some(0x7F) => return Err(ReadinessDecodeError::UnexpectedService { ecu, actual: 0x7F }),
        Some(service) if service != 0x41 => {
            return Err(ReadinessDecodeError::UnexpectedService {
                ecu,
                actual: service,
            });
        }
        Some(_) => {}
        None => return Err(ReadinessDecodeError::InvalidLength { ecu, actual: 0 }),
    }

    if let Some(&actual) = payload.get(1) {
        if actual != 0x01 {
            return Err(ReadinessDecodeError::UnexpectedPid { ecu, actual });
        }
    }
    if payload.len() != 6 {
        return Err(ReadinessDecodeError::InvalidLength {
            ecu,
            actual: payload.len(),
        });
    }
    let source = ecu.into();
    let mil_and_count = payload[2];
    let engine = payload[3];
    let supported = payload[4];
    let incomplete = payload[5];

    let common = ["Components", "Fuel System", "Misfire"];
    let spark = [
        "EGR and/or VVT System",
        "Oxygen Sensor Heater",
        "Oxygen Sensor",
        "Gasoline Particulate Filter",
        "Secondary Air System",
        "Evaporative System",
        "Heated Catalyst",
        "Catalyst",
    ];
    let compression = [
        "EGR and/or VVT System",
        "PM filter monitoring",
        "Exhaust Gas Sensor",
        "Reserved",
        "Boost Pressure",
        "Reserved",
        "NOx/SCR Monitor",
        "NMHC Catalyst",
    ];

    let mut monitors = std::array::from_fn(|_| monitor("Unknown", false, false));
    for (index, name) in common.into_iter().enumerate() {
        let bit = 1_u8 << (2 - index);
        let available = engine & bit != 0;
        monitors[index] = monitor(name, available, engine & (bit << 4) != 0);
    }

    let extended = if engine & 0x08 == 0 {
        spark
    } else {
        compression
    };
    for (index, name) in extended.into_iter().enumerate() {
        let bit = 1_u8 << (7 - index);
        // The historical non-CAN profile does not identify a gasoline
        // particulate filter at C4/D4. Do not infer a newer model year.
        if matches!(source, EcuSource::Legacy(_)) && (bit == 0x10 || name == "Reserved") {
            monitors[index + 3] = ReadinessMonitor {
                name: "Reserved",
                availability: MonitorAvailability::Unknown,
                completeness: MonitorCompleteness::Unknown,
            };
            continue;
        }
        let available = name != "Reserved" && supported & bit != 0;
        monitors[index + 3] = monitor(name, available, incomplete & bit != 0);
    }

    let raw_payload = [
        payload[0],
        payload[1],
        mil_and_count,
        engine,
        supported,
        incomplete,
    ];
    Ok(EcuReadiness {
        source,
        mil_on: mil_and_count & 0x80 != 0,
        reported_dtc_count: mil_and_count & 0x7F,
        monitors,
        raw_payload,
    })
}

/// Decode every complete ECU reply without selecting one arbitrarily.
pub fn decode_can_readiness_transaction(
    raw: &str,
) -> Result<Vec<EcuReadiness>, ReadinessDecodeError> {
    decode_readiness_replies(parse_elm_classic_can_reply(raw)?)
}

pub(crate) fn decode_readiness_replies(
    replies: Vec<CanReply>,
) -> Result<Vec<EcuReadiness>, ReadinessDecodeError> {
    decode_replies(replies.into_iter().map(|reply| (reply.ecu, reply.payload)))
}

pub(crate) fn decode_legacy_readiness_replies(
    replies: Vec<crate::protocol::LegacyReply>,
) -> Result<Vec<EcuReadiness>, ReadinessDecodeError<EcuSource>> {
    decode_replies(
        replies
            .into_iter()
            .map(|reply| (EcuSource::Legacy(reply.source), reply.payload)),
    )
}

fn decode_replies<S: Copy + Into<EcuSource>>(
    replies: impl ExactSizeIterator<Item = (S, Vec<u8>)>,
) -> Result<Vec<EcuReadiness>, ReadinessDecodeError<S>> {
    let mut readiness = Vec::with_capacity(replies.len());
    let mut refusals = Vec::new();
    for (source, payload) in replies {
        let decoded = match decode_pid01(source, &payload) {
            Ok(read) => read,
            Err(ReadinessDecodeError::NegativeResponse { ecu, code }) => {
                // A valid refusal cannot hide a malformed reply from a peer.
                refusals.push((ecu, code));
                continue;
            }
            Err(error) => return Err(error),
        };
        if readiness
            .iter()
            .any(|existing: &EcuReadiness| existing.source == decoded.source)
        {
            return Err(ReadinessDecodeError::DuplicateEcu(decoded.source));
        }
        readiness.push(decoded);
    }
    if !refusals.is_empty() {
        if let ([(ecu, code)], []) = (refusals.as_slice(), readiness.as_slice()) {
            return Err(ReadinessDecodeError::NegativeResponse {
                ecu: *ecu,
                code: *code,
            });
        }
        return Err(ReadinessDecodeError::MultipleResponses {
            refusals,
            positives: readiness.into_iter().map(|reply| reply.source).collect(),
        });
    }
    Ok(readiness)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_per_ecu_mil_dtc_count_and_spark_monitors() {
        let replies =
            decode_can_readiness_transaction("7E8 06 41 01 82 01 01 00\r7E9 06 41 01 00 00 00 00")
                .expect("valid two-ECU readiness transaction");
        assert_eq!(replies.len(), 2);
        assert_eq!(replies[0].source, EcuSource::Can11(0x7E8));
        assert!(replies[0].mil_on);
        assert_eq!(replies[0].reported_dtc_count, 2);
        assert_eq!(replies[0].raw_payload, [0x41, 0x01, 0x82, 0x01, 0x01, 0x00]);
        assert_eq!(replies[0].monitors[2].name, "Misfire");
        assert_eq!(
            replies[0].monitors[2].availability,
            MonitorAvailability::Supported
        );
        assert_eq!(
            replies[0].monitors[2].completeness,
            MonitorCompleteness::Complete
        );
        assert_eq!(replies[1].source, EcuSource::Can11(0x7E9));
        assert!(!replies[1].mil_on);
        assert_eq!(replies[1].reported_dtc_count, 0);
        assert_eq!(
            replies[1].monitors[10].availability,
            MonitorAvailability::Unsupported
        );
        assert_eq!(
            replies[1].monitors[10].completeness,
            MonitorCompleteness::NotApplicable
        );
    }

    #[test]
    fn decodes_compression_monitor_names_and_incomplete_state() {
        let replies = decode_can_readiness_transaction("18DAF110 06 41 01 00 08 40 40")
            .expect("valid 29-bit readiness reply");
        let reply = &replies[0];
        assert_eq!(reply.source, EcuSource::Can29(0x18DAF110));
        assert_eq!(reply.monitors[4].name, "PM filter monitoring");
        assert_eq!(
            reply.monitors[4].availability,
            MonitorAvailability::Supported
        );
        assert_eq!(
            reply.monitors[4].completeness,
            MonitorCompleteness::Incomplete
        );
        assert_eq!(reply.monitors[6].name, "Reserved");
        assert_eq!(
            reply.monitors[6].availability,
            MonitorAvailability::Unsupported
        );
    }

    #[test]
    fn rejects_wrong_pid_negative_and_truncated_replies() {
        assert!(matches!(
            decode_can_readiness_transaction("7E8 06 41 02 00 00 00 00"),
            Err(ReadinessDecodeError::UnexpectedPid {
                ecu: CanId::Standard(0x7E8),
                actual: 0x02
            })
        ));
        assert!(matches!(
            decode_can_readiness_transaction("7E8 03 7F 01 12"),
            Err(ReadinessDecodeError::NegativeResponse {
                ecu: CanId::Standard(0x7E8),
                code: 0x12
            })
        ));
        assert!(matches!(
            decode_can_readiness_transaction("7E8 05 41 01 00 00 00"),
            Err(ReadinessDecodeError::InvalidLength { actual: 5, .. })
        ));
        assert!(matches!(
            decode_can_readiness_transaction("NO DATA"),
            Err(ReadinessDecodeError::Transport(IsoTpError::InvalidElmLine(
                1
            )))
        ));
    }
}
