//! Offline CAN Mode 09 calibration and ECU name evidence. No live acquisition or trust verdict.

use std::collections::BTreeMap;

use crate::isotp::{
    parse_elm_classic_can_reply, parse_elm_cvn_replies_after_pending, CanId, CanReply, IsoTpError,
    ReceivePadding,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalibrationRecords<const N: usize> {
    pub ecu: CanId,
    pub records: Vec<[u8; N]>,
}

pub type CalibrationIds = CalibrationRecords<16>;
pub type CalibrationVerificationNumbers = CalibrationRecords<4>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CalibrationError {
    #[error("ISO-TP calibration reply: {0}")]
    Transport(#[from] IsoTpError),
    #[error("Adapter explicitly reported no calibration data")]
    NoData,
    #[error("Unexpected calibration response from {0:?}")]
    UnexpectedResponse(CanId),
    #[error("Negative Mode 09 response from {ecu:?}: {code:#04x}")]
    NegativeResponse { ecu: CanId, code: u8 },
    #[error("Calibration record count or length mismatch from {0:?}")]
    InvalidLength(CanId),
}

/// Decode fixed-width CALIDs. Retain all bytes, including NUL and spaces,
/// without inferring manufacturer-specific text or padding conventions.
pub fn parse_can_calibration_ids(raw: &str) -> Result<Vec<CalibrationIds>, CalibrationError> {
    parse_records::<16>(raw, 0x04, parse_elm_classic_can_reply)
}

/// Decode CVNs as four-byte words, not variable-width integers or text.
pub fn parse_can_cvns(raw: &str) -> Result<Vec<CalibrationVerificationNumbers>, CalibrationError> {
    parse_records::<4>(raw, 0x06, parse_elm_classic_can_reply)
}

/// Only for collected CVN transactions with independently established request,
/// responder timing and profile. A pending frame never counts as a CVN record.
pub fn parse_can_cvns_after_pending(
    raw: &str,
    padding: ReceivePadding,
) -> Result<Vec<CalibrationVerificationNumbers>, CalibrationError> {
    parse_records::<4>(raw, 0x06, |input| {
        parse_elm_cvn_replies_after_pending(input, padding)
    })
}

fn parse_records<const N: usize>(
    raw: &str,
    info_type: u8,
    parse: impl FnOnce(&str) -> Result<Vec<CanReply>, IsoTpError>,
) -> Result<Vec<CalibrationRecords<N>>, CalibrationError> {
    let replies = match parse(raw) {
        Err(IsoTpError::InvalidElmLine(_)) if matches!(raw.trim_ascii(), "NO DATA" | "NODATA") => {
            return Err(CalibrationError::NoData);
        }
        result => result?,
    };
    replies
        .iter()
        .map(|reply| {
            let ecu = reply.ecu;
            let (count, data) = match reply.payload.as_slice() {
                [0x7F, 0x09, code] => {
                    return Err(CalibrationError::NegativeResponse { ecu, code: *code });
                }
                [0x49, actual, count, data @ ..] if *actual == info_type => {
                    (usize::from(*count), data)
                }
                [0x49, actual] if *actual == info_type => {
                    return Err(CalibrationError::InvalidLength(ecu));
                }
                _ => return Err(CalibrationError::UnexpectedResponse(ecu)),
            };
            let (records, remainder) = data.as_chunks::<N>();
            if count == 0 || !remainder.is_empty() || records.len() != count {
                return Err(CalibrationError::InvalidLength(ecu));
            }
            Ok(CalibrationRecords {
                ecu,
                records: records.to_vec(),
            })
        })
        .collect()
}

/// Initial Mode 09 InfoType support page reported by one ECU.
/// A cleared bit is evidence only for this ECU and this observed page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InfoTypeSupport {
    pub ecu: CanId,
    bitmap: [u8; 4],
}

impl InfoTypeSupport {
    pub fn bitmap(&self) -> [u8; 4] {
        self.bitmap
    }

    /// The initial page covers data InfoTypes 01 through 1F.
    /// 20 is a continuation marker; later or unqueried types are unknown.
    pub fn reports_info_type(&self, info_type: u8) -> Option<bool> {
        if !(1..0x20).contains(&info_type) {
            return None;
        }
        let bitmap = u32::from_be_bytes(self.bitmap);
        Some(bitmap & (1u32 << (32 - info_type)) != 0)
    }

    /// This marker alone proves nothing about individual later InfoTypes.
    pub fn next_page_advertised(&self) -> bool {
        self.bitmap[3] & 1 != 0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum InfoTypeSupportError {
    #[error("ISO-TP vehicle information support reply: {0}")]
    Transport(#[from] IsoTpError),
    #[error("Adapter explicitly reported no vehicle information data")]
    NoData,
    #[error("Unexpected vehicle information support response from {0:?}")]
    UnexpectedResponse(CanId),
    #[error("Negative Mode 09 response from {ecu:?}: {code:#04x}")]
    NegativeResponse { ecu: CanId, code: u8 },
    #[error("Invalid vehicle information support bitmap from {0:?}")]
    InvalidLength(CanId),
}

/// Decode collected replies to 0900, without issuing any adapter command.
/// Do not combine different ECUs' bitmaps or infer support from silence.
pub fn parse_can_info_type_support(
    raw: &str,
) -> Result<Vec<InfoTypeSupport>, InfoTypeSupportError> {
    let replies = match parse_elm_classic_can_reply(raw) {
        Err(IsoTpError::InvalidElmLine(_)) if matches!(raw.trim_ascii(), "NO DATA" | "NODATA") => {
            return Err(InfoTypeSupportError::NoData);
        }
        result => result?,
    };
    replies
        .iter()
        .map(|reply| {
            let ecu = reply.ecu;
            match reply.payload.as_slice() {
                [0x7F, 0x09, code] => {
                    Err(InfoTypeSupportError::NegativeResponse { ecu, code: *code })
                }
                [0x49, 0x00, a, b, c, d] => Ok(InfoTypeSupport {
                    ecu,
                    bitmap: [*a, *b, *c, *d],
                }),
                [0x49, 0x00, ..] => Err(InfoTypeSupportError::InvalidLength(ecu)),
                _ => Err(InfoTypeSupportError::UnexpectedResponse(ecu)),
            }
        })
        .collect()
}

/// An ECU name reported through Mode 09 InfoType 0A, not verified identity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EcuName {
    pub ecu: CanId,
    pub raw: [u8; 20],
}

impl EcuName {
    /// Optional plain-text projection. Keep raw evidence independently.
    /// NUL padding becomes spaces; other control and non-ASCII bytes are
    /// not interpreted as text. An entirely blank name remains unknown.
    pub fn reported_text(&self) -> Option<String> {
        if !self.raw.iter().all(|byte| matches!(*byte, 0 | 0x20..=0x7e)) {
            return None;
        }
        let text: String = self
            .raw
            .iter()
            .map(|&byte| if byte == 0 { ' ' } else { char::from(byte) })
            .collect();
        let text = text.trim();
        (!text.is_empty()).then(|| text.to_owned())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum EcuNameError {
    #[error("ISO-TP ECU name reply: {0}")]
    Transport(#[from] IsoTpError),
    #[error("Adapter explicitly reported no ECU name data")]
    NoData,
    #[error("Unexpected ECU name response from {0:?}")]
    UnexpectedResponse(CanId),
    #[error("Negative Mode 09 response from {ecu:?}: {code:#04x}")]
    NegativeResponse { ecu: CanId, code: u8 },
    #[error("ECU name item count or length mismatch from {0:?}")]
    InvalidLength(CanId),
}

/// Decode collected header-on classic CAN Mode 09 InfoType 0A replies.
/// Each responder reports exactly one 20-byte item. Preserve address width
/// and every name byte; do not infer ECU type from its name or address.
/// No vehicle I/O, retries, or session association are performed here.
pub fn parse_can_ecu_names(raw: &str) -> Result<Vec<EcuName>, EcuNameError> {
    let replies = match parse_elm_classic_can_reply(raw) {
        Err(IsoTpError::InvalidElmLine(_)) if matches!(raw.trim_ascii(), "NO DATA" | "NODATA") => {
            return Err(EcuNameError::NoData);
        }
        result => result?,
    };
    replies
        .iter()
        .map(|reply| {
            let ecu = reply.ecu;
            match reply.payload.as_slice() {
                [0x7F, 0x09, code] => Err(EcuNameError::NegativeResponse { ecu, code: *code }),
                [0x49, 0x0A, 1, data @ ..] => {
                    let raw = data
                        .try_into()
                        .map_err(|_| EcuNameError::InvalidLength(ecu))?;
                    Ok(EcuName { ecu, raw })
                }
                [0x49, 0x0A, ..] => Err(EcuNameError::InvalidLength(ecu)),
                _ => Err(EcuNameError::UnexpectedResponse(ecu)),
            }
        })
        .collect()
}

/// Keep name acquisition separate from the observed capability bitmap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EcuNameObservation {
    NotObserved,
    /// The adapter reported no data for the entire name transaction.
    AdapterNoData,
    /// Raw bytes can be present without a usable text projection.
    Reported(EcuName),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EcuIdentificationEvidence {
    pub ecu: CanId,
    /// None means this ECU did not occur in the observed 0900 page.
    pub name_advertised: Option<bool>,
    pub name: EcuNameObservation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum EcuIdentificationError {
    #[error("Mode 09 support transaction: {0}")]
    Support(#[from] InfoTypeSupportError),
    #[error("Mode 09 name transaction: {0}")]
    Name(#[from] EcuNameError),
}

/// Correlate two collected transactions from the same verified session,
/// vehicle and addressing profile. The caller establishes this provenance.
/// Retain additional responders and missing observations; a returned name
/// does not rewrite a cleared capability bit or authenticate an ECU.
pub fn correlate_can_ecu_identification(
    support_raw: &str,
    name_raw: &str,
) -> Result<Vec<EcuIdentificationEvidence>, EcuIdentificationError> {
    let pages = parse_can_info_type_support(support_raw)?;
    let (names, missing) = match parse_can_ecu_names(name_raw) {
        Ok(names) => (names, EcuNameObservation::NotObserved),
        Err(EcuNameError::NoData) => (Vec::new(), EcuNameObservation::AdapterNoData),
        Err(error) => return Err(error.into()),
    };
    let mut evidence: BTreeMap<CanId, EcuIdentificationEvidence> = pages
        .into_iter()
        .map(|page| {
            (
                page.ecu,
                EcuIdentificationEvidence {
                    ecu: page.ecu,
                    name_advertised: page.reports_info_type(0x0A),
                    name: missing,
                },
            )
        })
        .collect();
    for name in names {
        evidence
            .entry(name.ecu)
            .or_insert(EcuIdentificationEvidence {
                ecu: name.ecu,
                name_advertised: None,
                name: EcuNameObservation::NotObserved,
            })
            .name = EcuNameObservation::Reported(name);
    }
    Ok(evidence.into_values().collect())
}

/// CALIDs and CVNs reported by one ECU, with matching record counts.
/// No positional pairing or authenticity verdict is inferred.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalibrationEvidence {
    pub ecu: CanId,
    pub ids: Vec<[u8; 16]>,
    pub cvns: Vec<[u8; 4]>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CalibrationAssociationError {
    #[error("CALID response: {0}")]
    Calid(CalibrationError),
    #[error("CVN response: {0}")]
    Cvn(CalibrationError),
    #[error("Missing CVN response from {0:?}")]
    MissingCvn(CanId),
    #[error("Missing CALID response from {0:?}")]
    MissingCalid(CanId),
    #[error("CALID/CVN counts differ for {0:?}")]
    CountMismatch(CanId),
}

/// Compare two collected Mode 09 replies. The caller must establish that both
/// transactions belong to the same vehicle, session and addressing profile.
/// Equal CAN IDs and counts alone cannot establish that provenance. Preserve
/// independent record order; do not infer a per-record pairing or trust verdict.
/// No live acquisition, caching or partial success.
pub fn compare_can_calibration_evidence(
    calid_raw: &str,
    cvn_raw: &str,
) -> Result<Vec<CalibrationEvidence>, CalibrationAssociationError> {
    let ids = parse_can_calibration_ids(calid_raw).map_err(CalibrationAssociationError::Calid)?;
    let mut cvns = parse_can_cvns(cvn_raw).map_err(CalibrationAssociationError::Cvn)?;
    let mut evidence = Vec::with_capacity(ids.len());

    for id in ids {
        let index = cvns
            .iter()
            .position(|cvn| cvn.ecu == id.ecu)
            .ok_or(CalibrationAssociationError::MissingCvn(id.ecu))?;
        let cvn = cvns.remove(index);
        if id.records.len() != cvn.records.len() {
            return Err(CalibrationAssociationError::CountMismatch(id.ecu));
        }
        evidence.push(CalibrationEvidence {
            ecu: id.ecu,
            ids: id.records,
            cvns: cvn.records,
        });
    }
    if let Some(extra) = cvns.first() {
        return Err(CalibrationAssociationError::MissingCalid(extra.ecu));
    }
    Ok(evidence)
}

/// Independent observations, not positional CALID/CVN pairs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalibrationObservation {
    pub ecu: CanId,
    pub ids: Option<Vec<[u8; 16]>>,
    pub cvns: Option<Vec<[u8; 4]>>,
}

/// The adapter-wide absence flags are independent of per-ECU silence.
/// If both transactions report NO DATA, the ECU list is empty; no ECU is
/// invented. A matching count is not evidence of firmware authenticity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalibrationObservationReport {
    pub calid_adapter_no_data: bool,
    pub cvn_adapter_no_data: bool,
    pub ecus: Vec<CalibrationObservation>,
}

/// Preserve incomplete but valid calibration observations. The caller must
/// establish common session, vehicle and addressing provenance. A malformed
/// or negative transaction rejects the report; explicit adapter NO DATA is
/// retained separately. The strict comparison API remains available for
/// consumers requiring matching responders and counts.
pub fn collect_can_calibration_observations(
    calid_raw: &str,
    cvn_raw: &str,
) -> Result<CalibrationObservationReport, CalibrationAssociationError> {
    let (ids, calid_adapter_no_data) = match parse_can_calibration_ids(calid_raw) {
        Ok(ids) => (ids, false),
        Err(CalibrationError::NoData) => (Vec::new(), true),
        Err(error) => return Err(CalibrationAssociationError::Calid(error)),
    };
    let (cvns, cvn_adapter_no_data) = match parse_can_cvns(cvn_raw) {
        Ok(cvns) => (cvns, false),
        Err(CalibrationError::NoData) => (Vec::new(), true),
        Err(error) => return Err(CalibrationAssociationError::Cvn(error)),
    };
    let mut ecus: BTreeMap<CanId, CalibrationObservation> = ids
        .into_iter()
        .map(|id| {
            (
                id.ecu,
                CalibrationObservation {
                    ecu: id.ecu,
                    ids: Some(id.records),
                    cvns: None,
                },
            )
        })
        .collect();
    for cvn in cvns {
        ecus.entry(cvn.ecu)
            .or_insert(CalibrationObservation {
                ecu: cvn.ecu,
                ids: None,
                cvns: None,
            })
            .cvns = Some(cvn.records);
    }
    Ok(CalibrationObservationReport {
        calid_adapter_no_data,
        cvn_adapter_no_data,
        ecus: ecus.into_values().collect(),
    })
}

/// Preserve leading zeroes; this is a reported verification number, not
/// proof of authenticity, a signature, or a successful integrity check.
pub fn format_cvn(bytes: [u8; 4]) -> String {
    format!("{:08X}", u32::from_be_bytes(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: CanId = CanId::Standard(0x7E8);
    const B: CanId = CanId::Standard(0x7E9);

    #[test]
    fn info_type_support_keeps_per_ecu_bitmaps() {
        let pages = parse_can_info_type_support(concat!(
            "7E8 06 49 00 54 40 00 01\r",
            "7E9 06 49 00 40 00 00 00\r",
            "18DAF110 06 49 00 00 00 00 00"
        ))
        .unwrap();
        assert_eq!(pages.len(), 3);
        let a = pages.iter().find(|page| page.ecu == A).unwrap();
        let b = pages.iter().find(|page| page.ecu == B).unwrap();
        assert_eq!(a.bitmap(), [0x54, 0x40, 0, 1]);
        for info_type in [2, 4, 6, 10] {
            assert_eq!(a.reports_info_type(info_type), Some(true));
        }
        assert_eq!(b.reports_info_type(2), Some(true));
        for info_type in [4, 6, 10] {
            assert_eq!(b.reports_info_type(info_type), Some(false));
        }
        assert!(a.next_page_advertised());
        assert!(!b.next_page_advertised());
        let extended = pages
            .iter()
            .find(|page| page.ecu == CanId::Extended(0x18DAF110))
            .unwrap();
        assert_eq!(extended.reports_info_type(10), Some(false));
        assert_eq!(extended.bitmap(), [0; 4]);
    }

    #[test]
    fn info_type_support_distinguishes_page_boundaries_and_continuation() {
        let pages = parse_can_info_type_support("7E8 06 49 00 80 00 00 03").unwrap();
        let page = &pages[0];
        assert_eq!(page.reports_info_type(1), Some(true));
        assert_eq!(page.reports_info_type(2), Some(false));
        assert_eq!(page.reports_info_type(0x1F), Some(true));
        for info_type in [0, 0x20, 0x21, 0xFF] {
            assert_eq!(page.reports_info_type(info_type), None);
        }
        assert!(page.next_page_advertised());
    }

    #[test]
    fn info_type_support_errors_do_not_become_empty_capabilities() {
        let good = "7E8 06 49 00 54 40 00 01";
        let negative = format!("{good}\r7E9 03 7F 09 11");
        assert_eq!(
            parse_can_info_type_support(&negative),
            Err(InfoTypeSupportError::NegativeResponse { ecu: B, code: 0x11 })
        );
        for raw in [
            "7E8 02 49 00",
            "7E8 05 49 00 54 40 00",
            "7E8 07 49 00 54 40 00 01 00",
        ] {
            assert_eq!(
                parse_can_info_type_support(raw),
                Err(InfoTypeSupportError::InvalidLength(A))
            );
        }
        assert_eq!(
            parse_can_info_type_support("7E8 06 49 20 00 00 00 00"),
            Err(InfoTypeSupportError::UnexpectedResponse(A))
        );
        for raw in ["NO DATA", " NODATA\r\n"] {
            assert_eq!(
                parse_can_info_type_support(raw),
                Err(InfoTypeSupportError::NoData)
            );
        }
        assert_eq!(
            parse_can_info_type_support(""),
            Err(InfoTypeSupportError::Transport(IsoTpError::NoFrames))
        );
    }

    const NAME_A: &str = concat!(
        "7E8 10 17 49 0A 01 45 43 4D\r",
        "7E8 21 00 2D 54 45 53 54 20\r",
        "7E8 22 45 4E 47 49 4E 45 00\r",
        "7E8 23 00 00 00"
    );
    const NAME_B: &str = concat!(
        "18DAF110 10 17 49 0A 01 54 43 4D\r",
        "18DAF110 21 00 2D 54 45 53 54 20\r",
        "18DAF110 22 47 45 41 52 42 4F 58\r",
        "18DAF110 23 00 00 00"
    );

    #[test]
    fn ecu_names_keep_raw_bytes_and_distinct_address_widths() {
        let raw = format!("{NAME_A}\r{NAME_B}");
        let names = parse_can_ecu_names(&raw).unwrap();
        assert_eq!(names.len(), 2);
        let standard = names.iter().find(|name| name.ecu == A).unwrap();
        assert_eq!(standard.raw, *b"ECM\0-TEST ENGINE\0\0\0\0");
        assert_eq!(
            standard.reported_text().as_deref(),
            Some("ECM -TEST ENGINE")
        );
        let extended = names
            .iter()
            .find(|name| name.ecu == CanId::Extended(0x18DAF110))
            .unwrap();
        assert_eq!(extended.raw, *b"TCM\0-TEST GEARBOX\0\0\0");
        assert_eq!(
            extended.reported_text().as_deref(),
            Some("TCM -TEST GEARBOX")
        );
    }

    #[test]
    fn identification_retains_missing_conflicting_and_additional_responders() {
        let support = concat!("7E8 06 49 00 00 00 00 00\r", "7E9 06 49 00 00 40 00 00");
        let extended = NAME_A.replace("7E8", "000007E8");
        let raw = format!("{NAME_A}\r{extended}");
        let evidence = correlate_can_ecu_identification(support, &raw).unwrap();
        assert_eq!(evidence.len(), 3);
        assert_eq!(evidence[0].ecu, A);
        assert_eq!(evidence[0].name_advertised, Some(false));
        assert_eq!(evidence[1].ecu, B);
        assert_eq!(evidence[1].name_advertised, Some(true));
        assert_eq!(evidence[1].name, EcuNameObservation::NotObserved);
        assert_eq!(evidence[2].ecu, CanId::Extended(0x7E8));
        assert_eq!(evidence[2].name_advertised, None);
        for index in [0, 2] {
            let EcuNameObservation::Reported(name) = evidence[index].name else {
                panic!("expected name evidence");
            };
            assert_eq!(name.ecu, evidence[index].ecu);
            assert_eq!(name.raw, *b"ECM\0-TEST ENGINE\0\0\0\0");
        }
    }

    #[test]
    fn explicit_no_data_is_not_empty_or_malformed_transport() {
        let support = "7E8 06 49 00 00 40 00 00";
        for raw in ["NO DATA", " NODATA\r\n"] {
            assert_eq!(parse_can_ecu_names(raw), Err(EcuNameError::NoData));
            let evidence = correlate_can_ecu_identification(support, raw).unwrap();
            assert_eq!(evidence.len(), 1);
            assert_eq!(evidence[0].name_advertised, Some(true));
            assert_eq!(evidence[0].name, EcuNameObservation::AdapterNoData);
        }
        assert_eq!(
            correlate_can_ecu_identification(support, ""),
            Err(EcuIdentificationError::Name(EcuNameError::Transport(
                IsoTpError::NoFrames
            )))
        );
        let mixed = format!("{NAME_A}\rNO DATA");
        assert_eq!(
            correlate_can_ecu_identification(support, &mixed),
            Err(EcuIdentificationError::Name(EcuNameError::Transport(
                IsoTpError::InvalidElmLine(5)
            )))
        );
        let oversized = format!("{}NO DATA", " ".repeat(64 * 1024));
        assert_eq!(
            parse_can_ecu_names(&oversized),
            Err(EcuNameError::Transport(IsoTpError::ReplyTooLarge))
        );
        assert_eq!(
            parse_can_info_type_support(&oversized),
            Err(InfoTypeSupportError::Transport(IsoTpError::ReplyTooLarge))
        );
    }

    #[test]
    fn identification_rejects_negative_name_and_invalid_support_transactions() {
        let support = "7E8 06 49 00 00 40 00 00";
        let negative = format!("{NAME_A}\r7E9 03 7F 09 78");
        assert_eq!(
            correlate_can_ecu_identification(support, &negative),
            Err(EcuIdentificationError::Name(
                EcuNameError::NegativeResponse { ecu: B, code: 0x78 }
            ))
        );
        assert_eq!(
            correlate_can_ecu_identification("NO DATA", NAME_A),
            Err(EcuIdentificationError::Support(
                InfoTypeSupportError::NoData
            ))
        );
    }

    #[test]
    fn ecu_name_requires_one_complete_item() {
        for raw in ["7E8 02 49 0A", "7E8 03 49 0A 01", "7E8 04 49 0A 01 41"] {
            assert_eq!(
                parse_can_ecu_names(raw),
                Err(EcuNameError::InvalidLength(A))
            );
        }
        for count in ["00", "02"] {
            let raw = NAME_A.replace("49 0A 01", &format!("49 0A {count}"));
            assert_eq!(
                parse_can_ecu_names(&raw),
                Err(EcuNameError::InvalidLength(A))
            );
        }
    }

    #[test]
    fn ecu_name_failure_preserves_responder_and_rejects_batch() {
        let raw = format!("{NAME_A}\r7E9 03 7F 09 78");
        assert_eq!(
            parse_can_ecu_names(&raw),
            Err(EcuNameError::NegativeResponse { ecu: B, code: 0x78 })
        );
        assert_eq!(
            parse_can_ecu_names("7E8 03 49 04 01"),
            Err(EcuNameError::UnexpectedResponse(A))
        );
        assert_eq!(
            parse_can_ecu_names("7E8 10 17 49 0A 01 45 43 4D"),
            Err(EcuNameError::Transport(IsoTpError::Incomplete(A)))
        );
        assert_eq!(
            parse_can_ecu_names(""),
            Err(EcuNameError::Transport(IsoTpError::NoFrames))
        );
    }

    #[test]
    fn ecu_name_display_does_not_invent_or_decode_unsafe_text() {
        for raw in [[0; 20], [b' '; 20], [0x1b; 20], [0xff; 20]] {
            let name = EcuName { ecu: A, raw };
            assert_eq!(name.reported_text(), None);
            assert_eq!(name.raw, raw);
        }
        let name = EcuName {
            ecu: A,
            raw: *b"  MODULE-ABC   \0\0\0\0\0",
        };
        assert_eq!(name.reported_text().as_deref(), Some("MODULE-ABC"));
    }

    #[test]
    fn calibration_id_keeps_all_sixteen_bytes() {
        let raw = concat!(
            "7E8 10 13 49 04 01 41 42 43\r",
            "7E8 21 44 45 46 47 48 49 4A\r",
            "7E8 22 4B 4C 4D 4E 20 00"
        );
        let records = parse_can_calibration_ids(raw).unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].ecu, A);
        assert_eq!(records[0].records, [*b"ABCDEFGHIJKLMN \0"]);
    }

    #[test]
    fn pending_cvn_opt_in_validates_final_counts_and_keeps_each_responder() {
        let raw="7E8 03 7F 09 78\r7E9 07 49 06 01 00 01 02 03\r7E8 03 7F 09 78\r7E8 07 49 06 01 00 00 00 00";
        assert_eq!(
            parse_can_cvns(raw),
            Err(CalibrationError::Transport(IsoTpError::UnexpectedFrame(A)))
        );
        let records = parse_can_cvns_after_pending(raw, ReceivePadding::Ignore).unwrap();
        assert_eq!(
            records,
            [
                CalibrationRecords {
                    ecu: A,
                    records: vec![[0, 0, 0, 0]]
                },
                CalibrationRecords {
                    ecu: B,
                    records: vec![[0, 1, 2, 3]]
                }
            ]
        );
        for invalid in [
            "7E8 07 49 06 02 00 00 00 01",
            "7E8 06 49 06 01 00 00 00",
            "7E8 03 49 06 00",
            "7E8 02 49 06",
        ] {
            let raw = format!("7E8 03 7F 09 78\r{invalid}");
            assert_eq!(
                parse_can_cvns_after_pending(&raw, ReceivePadding::Ignore),
                Err(CalibrationError::InvalidLength(A))
            );
        }
        assert_eq!(
            parse_can_cvns_after_pending(
                "7E8 03 7F 09 78\r7E8 03 7F 09 22",
                ReceivePadding::Ignore
            ),
            Err(CalibrationError::NegativeResponse { ecu: A, code: 0x22 })
        );
        assert_eq!(
            parse_can_cvns_after_pending("NO DATA", ReceivePadding::Ignore),
            Err(CalibrationError::NoData)
        );
    }

    #[test]
    fn multiple_cvns_preserve_order_and_leading_zeroes() {
        let raw = "7E8 10 0B 49 06 02 00 01 02\r7E8 21 03 00 00 00 00";
        let records = parse_can_cvns(raw).unwrap();
        assert_eq!(records[0].records, [[0, 1, 2, 3], [0, 0, 0, 0]]);
        assert_eq!(format_cvn(records[0].records[0]), "00010203");
        assert_eq!(format_cvn(records[0].records[1]), "00000000");
        assert_eq!(format_cvn([0xFF; 4]), "FFFFFFFF");
    }

    #[test]
    fn separate_ecus_keep_independent_verification_numbers() {
        let raw = concat!(
            "7E8 07 49 06 01 00 00 00 01\r",
            "7E9 07 49 06 01 00 00 00 02"
        );
        let records = parse_can_cvns(raw).unwrap();
        assert_eq!(records[0].ecu, A);
        assert_eq!(records[1].ecu, B);
        assert_eq!(records[0].records, [[0, 0, 0, 1]]);
        assert_eq!(records[1].records, [[0, 0, 0, 2]]);
    }

    #[test]
    fn declared_count_must_match_complete_words() {
        for raw in [
            "7E8 07 49 06 02 00 00 00 01",
            "7E8 06 49 06 01 00 00 00",
            "7E8 03 49 06 00",
            "7E8 02 49 06",
        ] {
            assert_eq!(parse_can_cvns(raw), Err(CalibrationError::InvalidLength(A)));
        }
        let raw = concat!(
            "7E8 10 13 49 04 02 41 42 43\r",
            "7E8 21 44 45 46 47 48 49 4A\r",
            "7E8 22 4B 4C 4D 4E 20 00"
        );
        assert_eq!(
            parse_can_calibration_ids(raw),
            Err(CalibrationError::InvalidLength(A))
        );
    }

    #[test]
    fn malformed_or_negative_responder_rejects_batch() {
        let good = "7E8 07 49 06 01 00 00 00 01";
        let raw = format!("{good}\r7E9 03 7F 09 11");
        assert_eq!(
            parse_can_cvns(&raw),
            Err(CalibrationError::NegativeResponse { ecu: B, code: 0x11 })
        );
        let raw = format!("{good}\r7E9 07 49 04 01 00 00 00 01");
        assert_eq!(
            parse_can_cvns(&raw),
            Err(CalibrationError::UnexpectedResponse(B))
        );
        assert_eq!(
            parse_can_cvns("7E8 10 0B 49 06 02 00 01 02"),
            Err(CalibrationError::Transport(IsoTpError::Incomplete(A)))
        );
    }

    const CALID_A: &str = concat!(
        "7E8 10 13 49 04 01 41 42 43\r",
        "7E8 21 44 45 46 47 48 49 4A\r",
        "7E8 22 4B 4C 4D 4E 20 00"
    );
    const CVN_A: &str = "7E8 07 49 06 01 00 01 02 03";
    const CVN_B: &str = "7E9 07 49 06 01 00 00 00 02";

    #[test]
    fn calibration_observations_keep_unmatched_counts_and_address_width() {
        let cvns = "7E8 10 0B 49 06 02 00 01 02\r7E8 21 03 00 00 00 00";
        let extended = CVN_A.replace("7E8", "000007E8");
        let ids = format!("{CALID_A}\r{}", CALID_A.replace("7E8", "7E9"));
        let raw = format!("{cvns}\r{extended}");
        let report = collect_can_calibration_observations(&ids, &raw).unwrap();
        assert!(!report.calid_adapter_no_data);
        assert!(!report.cvn_adapter_no_data);
        assert_eq!(report.ecus.len(), 3);
        assert_eq!(report.ecus[0].ecu, A);
        assert_eq!(
            report.ecus[0].ids.as_deref(),
            Some(&[*b"ABCDEFGHIJKLMN \0"][..])
        );
        assert_eq!(
            report.ecus[0].cvns.as_deref(),
            Some(&[[0, 1, 2, 3], [0; 4]][..])
        );
        assert_eq!(report.ecus[1].ecu, B);
        assert!(report.ecus[1].ids.is_some());
        assert_eq!(report.ecus[1].cvns, None);
        assert_eq!(report.ecus[2].ecu, CanId::Extended(0x7E8));
        assert_eq!(report.ecus[2].ids, None);
        assert_eq!(report.ecus[2].cvns.as_deref(), Some(&[[0, 1, 2, 3]][..]));
        assert_eq!(
            compare_can_calibration_evidence(&ids, &raw),
            Err(CalibrationAssociationError::CountMismatch(A))
        );
    }

    #[test]
    fn calibration_observations_keep_adapter_no_data_distinct_from_silence() {
        for raw in ["NO DATA", " NODATA\r\n"] {
            let report = collect_can_calibration_observations(CALID_A, raw).unwrap();
            assert!(!report.calid_adapter_no_data);
            assert!(report.cvn_adapter_no_data);
            assert_eq!(report.ecus.len(), 1);
            assert!(report.ecus[0].ids.is_some());
            assert_eq!(report.ecus[0].cvns, None);

            let report = collect_can_calibration_observations(raw, CVN_A).unwrap();
            assert!(report.calid_adapter_no_data);
            assert!(!report.cvn_adapter_no_data);
            assert_eq!(report.ecus[0].ids, None);
            assert!(report.ecus[0].cvns.is_some());

            let report = collect_can_calibration_observations(raw, raw).unwrap();
            assert!(report.calid_adapter_no_data && report.cvn_adapter_no_data);
            assert!(report.ecus.is_empty());
            assert_eq!(
                compare_can_calibration_evidence(CALID_A, raw),
                Err(CalibrationAssociationError::Cvn(CalibrationError::NoData))
            );
        }
    }

    #[test]
    fn calibration_observations_reject_malformed_or_negative_transactions() {
        let oversized = format!("{}NO DATA", " ".repeat(64 * 1024));
        assert_eq!(
            collect_can_calibration_observations(&oversized, CVN_A),
            Err(CalibrationAssociationError::Calid(
                CalibrationError::Transport(IsoTpError::ReplyTooLarge)
            ))
        );
        assert_eq!(
            collect_can_calibration_observations(CALID_A, ""),
            Err(CalibrationAssociationError::Cvn(
                CalibrationError::Transport(IsoTpError::NoFrames)
            ))
        );
        assert_eq!(
            collect_can_calibration_observations("NO DATA", "7E8 03 7F 09 78"),
            Err(CalibrationAssociationError::Cvn(
                CalibrationError::NegativeResponse { ecu: A, code: 0x78 }
            ))
        );
        let mixed = format!("{CVN_A}\rNO DATA");
        assert!(matches!(
            collect_can_calibration_observations(CALID_A, &mixed),
            Err(CalibrationAssociationError::Cvn(
                CalibrationError::Transport(_)
            ))
        ));
    }

    #[test]
    fn calibration_evidence_matches_ecu_not_response_order() {
        let calid_b = CALID_A
            .replace("7E8", "7E9")
            .replace("41 42 43", "58 59 5A");
        let ids = format!("{calid_b}\r{CALID_A}");
        let cvns = format!("{CVN_A}\r{CVN_B}");
        let result = compare_can_calibration_evidence(&ids, &cvns).unwrap();
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].ecu, A);
        assert_eq!(result[0].ids, [*b"ABCDEFGHIJKLMN \0"]);
        assert_eq!(result[0].cvns, [[0, 1, 2, 3]]);
        assert_eq!(result[1].ecu, B);
        assert_eq!(result[1].ids, [*b"XYZDEFGHIJKLMN \0"]);
        assert_eq!(result[1].cvns, [[0, 0, 0, 2]]);
    }

    #[test]
    fn calibration_evidence_rejects_missing_and_additional_ecus() {
        assert_eq!(
            compare_can_calibration_evidence(CALID_A, CVN_B),
            Err(CalibrationAssociationError::MissingCvn(A))
        );
        let cvns = format!("{CVN_A}\r{CVN_B}");
        assert_eq!(
            compare_can_calibration_evidence(CALID_A, &cvns),
            Err(CalibrationAssociationError::MissingCalid(B))
        );
    }

    #[test]
    fn calibration_evidence_rejects_count_mismatch_per_ecu() {
        let cvns = "7E8 10 0B 49 06 02 00 01 02\r7E8 21 03 00 00 00 00";
        assert_eq!(
            compare_can_calibration_evidence(CALID_A, cvns),
            Err(CalibrationAssociationError::CountMismatch(A))
        );
    }

    #[test]
    fn calibration_evidence_distinguishes_can_address_width() {
        let extended = CVN_A.replace("7E8", "000007E8");
        assert_eq!(
            compare_can_calibration_evidence(CALID_A, &extended),
            Err(CalibrationAssociationError::MissingCvn(A))
        );
    }

    #[test]
    fn calibration_evidence_keeps_failure_origin() {
        assert_eq!(
            compare_can_calibration_evidence("7E8 03 7F 09 11", CVN_A),
            Err(CalibrationAssociationError::Calid(
                CalibrationError::NegativeResponse { ecu: A, code: 0x11 }
            ))
        );
        assert_eq!(
            compare_can_calibration_evidence(CALID_A, "7E8 06 49 06 01 00 00 00"),
            Err(CalibrationAssociationError::Cvn(
                CalibrationError::InvalidLength(A)
            ))
        );
    }
}
