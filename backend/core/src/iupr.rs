//! Offline Mode 09 in-use performance counters for classic CAN normal addressing.
//! Lengths follow the historical SAE J1979-DA OCT2011 profile (G8/G11).
//! No live requests, monitor support inference or compliance verdict.

use std::collections::{BTreeMap, btree_map::Entry};

use crate::isotp::{parse_elm_classic_can_reply, CanId, IsoTpError};

// Match the existing ISO-TP responder limit per collected transaction.
// A report combines two independent transactions, so their union may be larger.
const MAX_TRANSACTION_ECUS: usize = 32;
const MAX_REPORT_ECUS: usize = 2 * MAX_TRANSACTION_ECUS;

fn valid_ecu(ecu: CanId) -> bool {
    match ecu {
        CanId::Standard(id) => id <= 0x7ff,
        CanId::Extended(id) => id <= 0x1fff_ffff,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IuprInfoType {
    Info08,
    Info0B,
}

impl IuprInfoType {
    fn code(self) -> u8 {
        match self {
            Self::Info08 => 0x08,
            Self::Info0B => 0x0B,
        }
    }

    fn accepts_count(self, count: u8) -> bool {
        match self {
            Self::Info08 => matches!(count, 16 | 20),
            Self::Info0B => matches!(count, 16 | 18),
        }
    }
}

/// Ordered counters reported by one responder; zero is a value, not proof
/// that its monitor is implemented. No engine type is inferred.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IuprCounters {
    pub ecu: CanId,
    pub info_type: IuprInfoType,
    pub counters: Vec<u16>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum IuprError {
    #[error("ISO-TP IUPR reply: {0}")]
    Transport(#[from] IsoTpError),
    #[error("Adapter explicitly reported no IUPR data")]
    NoData,
    #[error("Negative Mode 09 response from {ecu:?}: {code:#04x}")]
    NegativeResponse { ecu: CanId, code: u8 },
    #[error("Unexpected IUPR response from {0:?}")]
    UnexpectedResponse(CanId),
    #[error("Unsupported IUPR counter count {count} from {ecu:?}")]
    InvalidCount { ecu: CanId, count: u8 },
    #[error("Invalid IUPR payload length from {0:?}")]
    InvalidLength(CanId),
}

/// Decode an already collected reply to the requested InfoType. All responders
/// must validate; never return a partial batch as a successful observation.
/// The caller establishes the session, adapter configuration and transaction.
pub fn parse_can_iupr(raw: &str, info_type: IuprInfoType) -> Result<Vec<IuprCounters>, IuprError> {
    // Let ISO-TP enforce its resource bounds before interpreting standalone
    // adapter text. Mixed responses remain framing errors.
    let replies = match parse_elm_classic_can_reply(raw) {
        Err(IsoTpError::InvalidElmLine(_)) if matches!(raw.trim_ascii(), "NO DATA" | "NODATA") => {
            return Err(IuprError::NoData);
        }
        result => result?,
    };
    replies
        .into_iter()
        .map(|reply| decode_payload(reply.ecu, info_type, &reply.payload))
        .collect()
}

fn decode_payload(
    ecu: CanId,
    info_type: IuprInfoType,
    payload: &[u8],
) -> Result<IuprCounters, IuprError> {
    let (count, data) = match payload {
        [0x7F, 0x09, code] => return Err(IuprError::NegativeResponse { ecu, code: *code }),
        [0x49, actual, count, data @ ..] if *actual == info_type.code() => (*count, data),
        [0x49, actual] if *actual == info_type.code() => return Err(IuprError::InvalidLength(ecu)),
        _ => return Err(IuprError::UnexpectedResponse(ecu)),
    };
    if !info_type.accepts_count(count) {
        return Err(IuprError::InvalidCount { ecu, count });
    }
    if data.len() != usize::from(count) * 2 {
        return Err(IuprError::InvalidLength(ecu));
    }
    let (words, _) = data.as_chunks::<2>();
    Ok(IuprCounters {
        ecu,
        info_type,
        counters: words.iter().copied().map(u16::from_be_bytes).collect(),
    })
}

/// Monitor group labels for the explicitly selected historical 2011 layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IuprMonitor {
    CatalystBank1,
    CatalystBank2,
    PrimaryOxygenBank1,
    PrimaryOxygenBank2,
    EgrOrVvt,
    SecondaryAir,
    Evap,
    SecondaryOxygenBank1,
    SecondaryOxygenBank2,
    NmhcCatalyst,
    NoxScrCatalyst,
    NoxAdsorber,
    ParticulateFilter,
    ExhaustGasSensor,
    BoostPressure,
    FuelSystem,
}

const INFO08_MONITORS: [IuprMonitor; 9] = [
    IuprMonitor::CatalystBank1,
    IuprMonitor::CatalystBank2,
    IuprMonitor::PrimaryOxygenBank1,
    IuprMonitor::PrimaryOxygenBank2,
    IuprMonitor::EgrOrVvt,
    IuprMonitor::SecondaryAir,
    IuprMonitor::Evap,
    IuprMonitor::SecondaryOxygenBank1,
    IuprMonitor::SecondaryOxygenBank2,
];
const INFO0B_MONITORS: [IuprMonitor; 8] = [
    IuprMonitor::NmhcCatalyst,
    IuprMonitor::NoxScrCatalyst,
    IuprMonitor::NoxAdsorber,
    IuprMonitor::ParticulateFilter,
    IuprMonitor::ExhaustGasSensor,
    IuprMonitor::EgrOrVvt,
    IuprMonitor::BoostPressure,
    IuprMonitor::FuelSystem,
];

/// One reported numerator/denominator pair, not a pass/fail result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IuprMonitorCounts {
    pub monitor: IuprMonitor,
    pub numerator: u16,
    pub denominator: u16,
}

impl IuprMonitorCounts {
    /// Arithmetic ratio only. Zero values do not establish monitor support.
    /// No regulatory threshold is applied; zero denominator is undefined.
    pub fn arithmetic_ratio(&self) -> Option<f64> {
        counter_ratio(self.numerator, self.denominator)
    }
}

/// A projection of the historical G8/G11 layout. The first two words are
/// global counts, never a numerator/denominator pair. Omitted trailing
/// groups remain absent rather than being synthesized as zero.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoricalIuprProfile {
    pub ecu: CanId,
    pub info_type: IuprInfoType,
    pub general_denominator: u16,
    pub ignition_cycles: u16,
    pub monitors: Vec<IuprMonitorCounts>,
}

impl IuprCounters {
    /// Interpret only the accepted lengths of the SAE J1979-DA OCT2011
    /// G8/G11 layouts. The caller must establish profile applicability.
    /// Revalidate public addresses and counter lengths; invalid fields return None.
    /// No vehicle type, model year or monitor support is inferred.
    pub fn historical_profile(&self) -> Option<HistoricalIuprProfile> {
        project_historical_profile(self.ecu, self.info_type, &self.counters)
    }
}

fn project_historical_profile(
    ecu: CanId,
    info_type: IuprInfoType,
    counters: &[u16],
) -> Option<HistoricalIuprProfile> {
    if !valid_ecu(ecu) {
        return None;
    }
    let count = u8::try_from(counters.len()).ok()?;
    if !info_type.accepts_count(count) {
        return None;
    }
    let [general_denominator, ignition_cycles, pairs @ ..] = counters else {
        return None;
    };
    let labels: &[IuprMonitor] = match info_type {
        IuprInfoType::Info08 => &INFO08_MONITORS,
        IuprInfoType::Info0B => &INFO0B_MONITORS,
    };
    let (pairs, remainder) = pairs.as_chunks::<2>();
    if !remainder.is_empty() || pairs.len() > labels.len() {
        return None;
    }
    let monitors = labels
        .iter()
        .copied()
        .zip(pairs.iter().copied())
        .map(|(monitor, [numerator, denominator])| IuprMonitorCounts {
            monitor,
            numerator,
            denominator,
        })
        .collect();
    Some(HistoricalIuprProfile {
        ecu,
        info_type,
        general_denominator: *general_denominator,
        ignition_cycles: *ignition_cycles,
        monitors,
    })
}

/// Independent observations for one ECU; no engine type is inferred from
/// the presence or absence of either InfoType.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IuprObservation {
    pub ecu: CanId,
    pub info08: Option<Vec<u16>>,
    pub info0b: Option<Vec<u16>>,
}

/// Adapter-wide NO DATA flags are distinct from an individual ECU not
/// responding. A report containing neither InfoType invents no ECUs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IuprObservationReport {
    pub info08_adapter_no_data: bool,
    pub info0b_adapter_no_data: bool,
    pub ecus: Vec<IuprObservation>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum IuprObservationError {
    #[error("Mode 09 InfoType 08 transaction: {0}")]
    Info08(IuprError),
    #[error("Mode 09 InfoType 0B transaction: {0}")]
    Info0B(IuprError),
}

/// Historical monitor evidence for one ECU, with each InfoType independent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoricalIuprObservation {
    pub ecu: CanId,
    pub info08: Option<HistoricalIuprProfile>,
    pub info0b: Option<HistoricalIuprProfile>,
}

/// Typed projection for a consumer that needs named monitor groups.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoricalIuprReport {
    pub info08_adapter_no_data: bool,
    pub info0b_adapter_no_data: bool,
    pub ecus: Vec<HistoricalIuprObservation>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum IuprProjectionError {
    #[error("Invalid historical counter count {count} for {info_type:?} from {ecu:?}")]
    InvalidCount {
        ecu: CanId,
        info_type: IuprInfoType,
        count: usize,
    },
    #[error("Adapter NO DATA conflicts with {info_type:?} counters from {ecu:?}")]
    ConflictingNoData { ecu: CanId, info_type: IuprInfoType },
    #[error("Too many ECUs in IUPR report: {0}")]
    TooManyEcus(usize),
    #[error("Too many responding ECUs for {0:?}")]
    TooManyResponders(IuprInfoType),
    #[error("Invalid CAN identifier in IUPR report: {0:?}")]
    InvalidEcu(CanId),
    #[error("Duplicate ECU in IUPR report: {0:?}")]
    DuplicateEcu(CanId),
    #[error("No counters for ECU {0:?}")]
    MissingCounters(CanId),
    #[error("No transaction evidence for {0:?}")]
    MissingTransaction(IuprInfoType),
}

impl IuprObservationReport {
    /// Explicitly select the historical G8/G11 projection. Preserve missing
    /// observations and adapter-wide NO DATA without synthesizing counters.
    /// Revalidate address widths, counts and report consistency atomically.
    /// The caller still establishes session provenance and profile applicability.
    pub fn historical_profiles(&self) -> Result<HistoricalIuprReport, IuprProjectionError> {
        if self.ecus.len() > MAX_REPORT_ECUS {
            return Err(IuprProjectionError::TooManyEcus(self.ecus.len()));
        }
        let mut ecus = BTreeMap::new();
        let mut observed08 = 0;
        let mut observed0b = 0;
        for observation in &self.ecus {
            let ecu = observation.ecu;
            if !valid_ecu(ecu) {
                return Err(IuprProjectionError::InvalidEcu(ecu));
            }
            let Entry::Vacant(entry) = ecus.entry(ecu) else {
                return Err(IuprProjectionError::DuplicateEcu(ecu));
            };
            if observation.info08.is_none() && observation.info0b.is_none() {
                return Err(IuprProjectionError::MissingCounters(ecu));
            }
            let project = |info_type, counters: Option<&[u16]>, no_data: bool| {
                let Some(counters) = counters else {
                    return Ok(None);
                };
                if no_data {
                    return Err(IuprProjectionError::ConflictingNoData { ecu, info_type });
                }
                project_historical_profile(ecu, info_type, counters)
                    .map(Some)
                    .ok_or(IuprProjectionError::InvalidCount {
                        ecu,
                        info_type,
                        count: counters.len(),
                    })
            };
            let info08 = project(
                IuprInfoType::Info08,
                observation.info08.as_deref(),
                self.info08_adapter_no_data,
            )?;
            let info0b = project(
                IuprInfoType::Info0B,
                observation.info0b.as_deref(),
                self.info0b_adapter_no_data,
            )?;
            observed08 += usize::from(info08.is_some());
            observed0b += usize::from(info0b.is_some());
            if observed08 > MAX_TRANSACTION_ECUS {
                return Err(IuprProjectionError::TooManyResponders(IuprInfoType::Info08));
            }
            if observed0b > MAX_TRANSACTION_ECUS {
                return Err(IuprProjectionError::TooManyResponders(IuprInfoType::Info0B));
            }
            entry.insert(HistoricalIuprObservation {
                ecu,
                info08,
                info0b,
            });
        }
        if observed08 == 0 && !self.info08_adapter_no_data {
            return Err(IuprProjectionError::MissingTransaction(
                IuprInfoType::Info08,
            ));
        }
        if observed0b == 0 && !self.info0b_adapter_no_data {
            return Err(IuprProjectionError::MissingTransaction(
                IuprInfoType::Info0B,
            ));
        }
        Ok(HistoricalIuprReport {
            info08_adapter_no_data: self.info08_adapter_no_data,
            info0b_adapter_no_data: self.info0b_adapter_no_data,
            ecus: ecus.into_values().collect(),
        })
    }
}

/// Combine two already collected transactions from the same vehicle,
/// session and addressing profile. The caller establishes provenance.
/// Preserve each InfoType independently, with original counter order;
/// do not compare or combine their counters or infer monitor support.
/// Malformed or negative responses reject the report, never yielding
/// partial success. An isolated adapter NO DATA is an observation.
pub fn collect_can_iupr_observations(
    info08_raw: &str,
    info0b_raw: &str,
) -> Result<IuprObservationReport, IuprObservationError> {
    let (info08, info08_adapter_no_data) = match parse_can_iupr(info08_raw, IuprInfoType::Info08) {
        Ok(records) => (records, false),
        Err(IuprError::NoData) => (Vec::new(), true),
        Err(error) => return Err(IuprObservationError::Info08(error)),
    };
    let (info0b, info0b_adapter_no_data) = match parse_can_iupr(info0b_raw, IuprInfoType::Info0B) {
        Ok(records) => (records, false),
        Err(IuprError::NoData) => (Vec::new(), true),
        Err(error) => return Err(IuprObservationError::Info0B(error)),
    };
    let mut ecus: BTreeMap<CanId, IuprObservation> = info08
        .into_iter()
        .map(|record| {
            (
                record.ecu,
                IuprObservation {
                    ecu: record.ecu,
                    info08: Some(record.counters),
                    info0b: None,
                },
            )
        })
        .collect();
    for record in info0b {
        ecus.entry(record.ecu)
            .or_insert(IuprObservation {
                ecu: record.ecu,
                info08: None,
                info0b: None,
            })
            .info0b = Some(record.counters);
    }
    Ok(IuprObservationReport {
        info08_adapter_no_data,
        info0b_adapter_no_data,
        ecus: ecus.into_values().collect(),
    })
}

/// Arithmetic only: the caller must establish the correct numerator and
/// denominator for a supported monitor. A zero denominator is undefined.
pub fn counter_ratio(numerator: u16, denominator: u16) -> Option<f64> {
    (denominator != 0).then(|| f64::from(numerator) / f64::from(denominator))
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: CanId = CanId::Standard(0x7E8);
    const B: CanId = CanId::Extended(0x7E8);
    const VALUES: [u16; 20] = [
        0, 1, 0x1234, 0xFFFF, 0x0102, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17,
    ];
    const SPARK_16: &str = concat!(
        "7E8 10 23 49 08 10 00 00 00\r",
        "7E8 21 01 12 34 FF FF 01 02\r",
        "7E8 22 00 03 00 04 00 05 00\r",
        "7E8 23 06 00 07 00 08 00 09\r",
        "7E8 24 00 0A 00 0B 00 0C 00\r",
        "7E8 25 0D"
    );
    const SPARK_20: &str = concat!(
        "7E8 10 2B 49 08 14 00 00 00\r",
        "7E8 21 01 12 34 FF FF 01 02\r",
        "7E8 22 00 03 00 04 00 05 00\r",
        "7E8 23 06 00 07 00 08 00 09\r",
        "7E8 24 00 0A 00 0B 00 0C 00\r",
        "7E8 25 0D 00 0E 00 0F 00 10\r",
        "7E8 26 00 11"
    );
    const COMPRESSION_18: &str = concat!(
        "7E8 10 27 49 0B 12 00 00 00\r",
        "7E8 21 01 12 34 FF FF 01 02\r",
        "7E8 22 00 03 00 04 00 05 00\r",
        "7E8 23 06 00 07 00 08 00 09\r",
        "7E8 24 00 0A 00 0B 00 0C 00\r",
        "7E8 25 0D 00 0E 00 0F"
    );

    #[test]
    fn all_historical_lengths_preserve_order_and_unsigned_values() {
        let compression_16 = SPARK_16.replace("49 08", "49 0B");
        for (raw, info_type, count) in [
            (SPARK_16, IuprInfoType::Info08, 16),
            (SPARK_20, IuprInfoType::Info08, 20),
            (compression_16.as_str(), IuprInfoType::Info0B, 16),
            (COMPRESSION_18, IuprInfoType::Info0B, 18),
        ] {
            let records = parse_can_iupr(raw, info_type).unwrap();
            assert_eq!(records.len(), 1);
            assert_eq!(records[0].ecu, A);
            assert_eq!(records[0].info_type, info_type);
            assert_eq!(records[0].counters, VALUES[..count]);
        }
    }

    #[test]
    fn interleaved_addresses_keep_distinct_widths_and_values() {
        let extended = SPARK_16
            .replace("7E8", "000007E8")
            .replace("49 08 10 00 00 00", "49 08 10 00 2A 00");
        let mut lines = Vec::new();
        for (a, b) in SPARK_16.split('\r').zip(extended.split('\r')) {
            lines.extend([b, a]);
        }
        let records = parse_can_iupr(&lines.join("\r"), IuprInfoType::Info08).unwrap();
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].ecu, A);
        assert_eq!(records[1].ecu, B);
        assert_eq!(records[0].counters, VALUES[..16]);
        let mut expected = VALUES[..16].to_vec();
        expected[0] = 42;
        assert_eq!(records[1].counters, expected);
    }

    #[test]
    fn rejects_unsupported_count_and_inconsistent_length() {
        for count in ["00", "0F", "12", "FF"] {
            let raw = SPARK_16.replace("49 08 10", &format!("49 08 {count}"));
            assert_eq!(
                parse_can_iupr(&raw, IuprInfoType::Info08),
                Err(IuprError::InvalidCount {
                    ecu: A,
                    count: u8::from_str_radix(count, 16).unwrap(),
                })
            );
        }
        let wrong_compression = SPARK_20.replace("49 08", "49 0B");
        assert_eq!(
            parse_can_iupr(&wrong_compression, IuprInfoType::Info0B),
            Err(IuprError::InvalidCount { ecu: A, count: 20 })
        );
        let wrong_count = SPARK_16.replace("49 08 10", "49 08 14");
        let short_payload = SPARK_16
            .replace("10 23", "10 22")
            .replace("\r7E8 25 0D", "");
        let long_payload = SPARK_16
            .replace("10 23", "10 24")
            .replace("25 0D", "25 0D 00");
        for raw in [
            wrong_count.as_str(),
            short_payload.as_str(),
            long_payload.as_str(),
            "7E8 02 49 08",
        ] {
            assert_eq!(
                parse_can_iupr(raw, IuprInfoType::Info08),
                Err(IuprError::InvalidLength(A))
            );
        }
    }

    #[test]
    fn rejects_wrong_service_and_negative_responder_in_a_batch() {
        for raw in ["7E8 03 41 08 10", "7E8 03 49 0B 10", "7E8 03 7F 01 11"] {
            assert_eq!(
                parse_can_iupr(raw, IuprInfoType::Info08),
                Err(IuprError::UnexpectedResponse(A))
            );
        }
        let negative = format!("{SPARK_16}\r7E9 03 7F 09 78");
        assert_eq!(
            parse_can_iupr(&negative, IuprInfoType::Info08),
            Err(IuprError::NegativeResponse {
                ecu: CanId::Standard(0x7E9),
                code: 0x78,
            })
        );
    }

    #[test]
    fn preserves_no_data_and_framing_failures() {
        for raw in ["NO DATA", " NODATA\r\n"] {
            assert_eq!(
                parse_can_iupr(raw, IuprInfoType::Info08),
                Err(IuprError::NoData)
            );
        }
        for (raw, error) in [
            (String::new(), IsoTpError::NoFrames),
            (
                "7E8 10 23 49 08 10 00 00 00".to_owned(),
                IsoTpError::Incomplete(A),
            ),
            (
                SPARK_16.replace("7E8 21", "7E8 22"),
                IsoTpError::Sequence(A),
            ),
            (
                format!("{SPARK_16}\rNO DATA"),
                IsoTpError::InvalidElmLine(7),
            ),
            (
                format!("{}NO DATA", " ".repeat(64 * 1024)),
                IsoTpError::ReplyTooLarge,
            ),
        ] {
            assert_eq!(
                parse_can_iupr(&raw, IuprInfoType::Info08),
                Err(IuprError::Transport(error))
            );
        }
    }

    #[test]
    fn observations_preserve_profiles_and_can_width() {
        let extended = SPARK_20.replace("7E8", "000007E8");
        let info08 = format!("{extended}\r{SPARK_16}");
        let other = COMPRESSION_18.replace("7E8", "7E9");
        let info0b = format!("{other}\r{COMPRESSION_18}");
        let report = collect_can_iupr_observations(&info08, &info0b).unwrap();
        assert!(!report.info08_adapter_no_data);
        assert!(!report.info0b_adapter_no_data);
        assert_eq!(report.ecus.len(), 3);
        assert_eq!(report.ecus[0].ecu, A);
        assert_eq!(report.ecus[0].info08.as_deref(), Some(&VALUES[..16]));
        assert_eq!(report.ecus[0].info0b.as_deref(), Some(&VALUES[..18]));
        assert_eq!(report.ecus[1].ecu, CanId::Standard(0x7E9));
        assert_eq!(report.ecus[1].info08, None);
        assert_eq!(report.ecus[1].info0b.as_deref(), Some(&VALUES[..18]));
        assert_eq!(report.ecus[2].ecu, B);
        assert_eq!(report.ecus[2].info08.as_deref(), Some(&VALUES[..20]));
        assert_eq!(report.ecus[2].info0b, None);
    }

    #[test]
    fn observations_keep_no_data_distinct_from_ecu_silence() {
        for raw in ["NO DATA", " NODATA\r\n"] {
            let report = collect_can_iupr_observations(SPARK_16, raw).unwrap();
            assert!(!report.info08_adapter_no_data);
            assert!(report.info0b_adapter_no_data);
            assert_eq!(report.ecus.len(), 1);
            assert_eq!(report.ecus[0].info08.as_deref(), Some(&VALUES[..16]));
            assert_eq!(report.ecus[0].info0b, None);
            let report = collect_can_iupr_observations(raw, COMPRESSION_18).unwrap();
            assert!(report.info08_adapter_no_data);
            assert!(!report.info0b_adapter_no_data);
            assert_eq!(report.ecus.len(), 1);
            assert_eq!(report.ecus[0].info08, None);
            assert_eq!(report.ecus[0].info0b.as_deref(), Some(&VALUES[..18]));
            let report = collect_can_iupr_observations(raw, raw).unwrap();
            assert!(report.info08_adapter_no_data && report.info0b_adapter_no_data);
            assert!(report.ecus.is_empty());
        }
    }

    #[test]
    fn observations_reject_invalid_transactions_without_partial_report() {
        assert_eq!(
            collect_can_iupr_observations("", COMPRESSION_18),
            Err(IuprObservationError::Info08(IuprError::Transport(
                IsoTpError::NoFrames
            )))
        );
        assert_eq!(
            collect_can_iupr_observations(SPARK_16, "7E8 03 7F 09 78"),
            Err(IuprObservationError::Info0B(IuprError::NegativeResponse {
                ecu: A,
                code: 0x78,
            }))
        );
        let mixed = format!("{COMPRESSION_18}\rNO DATA");
        assert!(matches!(
            collect_can_iupr_observations(SPARK_16, &mixed),
            Err(IuprObservationError::Info0B(IuprError::Transport(_)))
        ));
        let oversized = format!("{}NO DATA", " ".repeat(64 * 1024));
        assert_eq!(
            collect_can_iupr_observations(&oversized, "NO DATA"),
            Err(IuprObservationError::Info08(IuprError::Transport(
                IsoTpError::ReplyTooLarge
            )))
        );
        assert_eq!(
            collect_can_iupr_observations(SPARK_16, SPARK_16),
            Err(IuprObservationError::Info0B(IuprError::UnexpectedResponse(
                A
            )))
        );
    }

    #[test]
    fn historical_profiles_map_every_pair_without_inventing_optional_groups() {
        use IuprMonitor::*;
        let spark = [
            CatalystBank1,
            CatalystBank2,
            PrimaryOxygenBank1,
            PrimaryOxygenBank2,
            EgrOrVvt,
            SecondaryAir,
            Evap,
            SecondaryOxygenBank1,
            SecondaryOxygenBank2,
        ];
        let compression = [
            NmhcCatalyst,
            NoxScrCatalyst,
            NoxAdsorber,
            ParticulateFilter,
            ExhaustGasSensor,
            EgrOrVvt,
            BoostPressure,
            FuelSystem,
        ];
        let compression_16 = SPARK_16.replace("49 08", "49 0B");
        for (raw, info_type, expected) in [
            (SPARK_16, IuprInfoType::Info08, &spark[..7]),
            (SPARK_20, IuprInfoType::Info08, &spark[..]),
            (
                compression_16.as_str(),
                IuprInfoType::Info0B,
                &compression[..7],
            ),
            (COMPRESSION_18, IuprInfoType::Info0B, &compression[..]),
        ] {
            let decoded = parse_can_iupr(raw, info_type).unwrap();
            let profile = decoded[0].historical_profile().unwrap();
            assert_eq!(profile.ecu, A);
            assert_eq!(profile.info_type, info_type);
            assert_eq!(profile.general_denominator, 0);
            assert_eq!(profile.ignition_cycles, 1);
            assert_eq!(profile.monitors.len(), expected.len());
            for (index, (counts, label)) in profile.monitors.iter().zip(expected).enumerate() {
                assert_eq!(counts.monitor, *label);
                assert_eq!(counts.numerator, VALUES[2 + index * 2]);
                assert_eq!(counts.denominator, VALUES[3 + index * 2]);
            }
        }
    }

    #[test]
    fn historical_profile_revalidates_public_counter_lengths() {
        for (info_type, invalid) in [
            (IuprInfoType::Info08, [0, 15, 18, 21, 272]),
            (IuprInfoType::Info0B, [0, 15, 20, 21, 272]),
        ] {
            for length in invalid {
                let counters = IuprCounters {
                    ecu: B,
                    info_type,
                    counters: vec![0; length],
                };
                assert!(counters.historical_profile().is_none());
            }
        }
    }

    #[test]
    fn historical_profile_ratios_are_arithmetic_not_monitor_verdicts() {
        let mut counters = IuprCounters {
            ecu: B,
            info_type: IuprInfoType::Info08,
            counters: vec![0; 16],
        };
        counters.counters[2..6].copy_from_slice(&[0, 5, 6, 4]);
        counters.counters[6..10].copy_from_slice(&[u16::MAX, 1, 1, 0]);
        let profile = counters.historical_profile().unwrap();
        assert_eq!(profile.ecu, B);
        assert_eq!(profile.monitors[0].arithmetic_ratio(), Some(0.0));
        assert_eq!(profile.monitors[1].arithmetic_ratio(), Some(1.5));
        assert_eq!(profile.monitors[2].arithmetic_ratio(), Some(65535.0));
        assert_eq!(profile.monitors[3].arithmetic_ratio(), None);
        assert_eq!(profile.monitors[4].arithmetic_ratio(), None);
    }

    #[test]
    fn report_projection_preserves_ecu_width_and_independent_profiles() {
        let extended = SPARK_20.replace("7E8", "000007E8");
        let report =
            collect_can_iupr_observations(&format!("{extended}\r{SPARK_16}"), COMPRESSION_18)
                .unwrap();
        let projected = report.historical_profiles().unwrap();
        assert_eq!(projected.ecus.len(), 2);
        assert_eq!(projected.ecus[0].ecu, A);
        let a = &projected.ecus[0];
        let spark = a.info08.as_ref().unwrap();
        let compression = a.info0b.as_ref().unwrap();
        assert_eq!(spark.monitors.len(), 7);
        assert_eq!(compression.monitors.len(), 8);
        assert_eq!(spark.info_type, IuprInfoType::Info08);
        assert_eq!(compression.info_type, IuprInfoType::Info0B);
        assert_eq!(projected.ecus[1].ecu, B);
        assert_eq!(projected.ecus[1].info08.as_ref().unwrap().monitors.len(), 9);
        assert!(projected.ecus[1].info0b.is_none());
        assert_eq!(report.ecus[0].info08.as_deref(), Some(&VALUES[..16]));
    }

    #[test]
    fn report_projection_keeps_global_no_data_and_missing_profiles() {
        let report = collect_can_iupr_observations("NO DATA", COMPRESSION_18).unwrap();
        let projected = report.historical_profiles().unwrap();
        assert!(projected.info08_adapter_no_data);
        assert!(!projected.info0b_adapter_no_data);
        assert_eq!(projected.ecus.len(), 1);
        assert!(projected.ecus[0].info08.is_none());
        assert!(projected.ecus[0].info0b.is_some());
        let empty = collect_can_iupr_observations("NO DATA", "NO DATA")
            .unwrap()
            .historical_profiles()
            .unwrap();
        assert!(empty.info08_adapter_no_data && empty.info0b_adapter_no_data);
        assert!(empty.ecus.is_empty());
    }

    #[test]
    fn report_projection_rejects_malformed_public_observations() {
        let valid = collect_can_iupr_observations(SPARK_16, COMPRESSION_18).unwrap();
        let mut invalid = valid.clone();
        invalid.ecus[0].info08 = Some(vec![0; 15]);
        assert_eq!(
            invalid.historical_profiles(),
            Err(IuprProjectionError::InvalidCount {
                ecu: A,
                info_type: IuprInfoType::Info08,
                count: 15,
            })
        );
        let mut invalid = valid.clone();
        invalid.info0b_adapter_no_data = true;
        assert_eq!(
            invalid.historical_profiles(),
            Err(IuprProjectionError::ConflictingNoData {
                ecu: A,
                info_type: IuprInfoType::Info0B,
            })
        );
        let mut invalid = valid.clone();
        invalid.ecus.push(valid.ecus[0].clone());
        assert_eq!(
            invalid.historical_profiles(),
            Err(IuprProjectionError::DuplicateEcu(A))
        );
        let mut invalid = valid.clone();
        invalid.ecus[0].info08 = None;
        invalid.ecus[0].info0b = None;
        assert_eq!(
            invalid.historical_profiles(),
            Err(IuprProjectionError::MissingCounters(A))
        );
        let mut invalid = valid.clone();
        invalid.ecus[0].info0b = None;
        assert_eq!(
            invalid.historical_profiles(),
            Err(IuprProjectionError::MissingTransaction(
                IuprInfoType::Info0B
            ))
        );
        for ecu in [CanId::Standard(0x800), CanId::Extended(0x2000_0000)] {
            let mut invalid = valid.clone();
            invalid.ecus[0].ecu = ecu;
            assert_eq!(
                invalid.historical_profiles(),
                Err(IuprProjectionError::InvalidEcu(ecu))
            );
        }
    }

    #[test]
    fn individual_projection_checks_can_width() {
        for ecu in [CanId::Standard(0x7ff), CanId::Extended(0x1fff_ffff)] {
            let raw = IuprCounters {
                ecu,
                info_type: IuprInfoType::Info08,
                counters: vec![0; 16],
            };
            assert_eq!(raw.historical_profile().unwrap().ecu, ecu);
        }
        for ecu in [CanId::Standard(0x800), CanId::Extended(0x2000_0000)] {
            let raw = IuprCounters {
                ecu,
                info_type: IuprInfoType::Info08,
                counters: vec![0; 16],
            };
            assert!(raw.historical_profile().is_none());
        }
    }

    #[test]
    fn report_projection_limits_each_transaction_and_the_union() {
        // Derive genuine parsed transactions with disjoint ECU identities.
        let transaction = |raw: &str, start: u16, count: u16| {
            (start..start + count)
                .map(|id| raw.replace("7E8", &format!("{id:03X}")))
                .collect::<Vec<_>>()
                .join("\r")
        };
        let info08 = transaction(SPARK_16, 0x700, 32);
        let info0b = transaction(COMPRESSION_18, 0x740, 32);
        let valid = collect_can_iupr_observations(&info08, &info0b).unwrap();
        assert_eq!(valid.ecus.len(), 64);
        assert_eq!(valid.historical_profiles().unwrap().ecus.len(), 64);

        let mut oversized = valid.clone();
        oversized.ecus.push(IuprObservation {
            ecu: CanId::Standard(0x780),
            info08: Some(vec![0; 16]),
            info0b: None,
        });
        assert_eq!(
            oversized.historical_profiles(),
            Err(IuprProjectionError::TooManyEcus(65))
        );
        let mut invalid = valid.clone();
        invalid.ecus[32].info08 = Some(vec![0; 16]);
        assert_eq!(
            invalid.historical_profiles(),
            Err(IuprProjectionError::TooManyResponders(IuprInfoType::Info08))
        );
        let mut invalid = valid.clone();
        invalid.ecus[0].info0b = Some(vec![0; 16]);
        assert_eq!(
            invalid.historical_profiles(),
            Err(IuprProjectionError::TooManyResponders(IuprInfoType::Info0B))
        );
        for (raw, info_type) in [
            (transaction(SPARK_16, 0x700, 33), IuprInfoType::Info08),
            (transaction(COMPRESSION_18, 0x740, 33), IuprInfoType::Info0B),
        ] {
            assert!(matches!(
                parse_can_iupr(&raw, info_type),
                Err(IuprError::Transport(_))
            ));
        }
    }

    #[test]
    fn ratio_is_undefined_for_zero_denominator_and_not_clamped() {
        assert_eq!(counter_ratio(0, 0), None);
        assert_eq!(counter_ratio(1, 0), None);
        assert_eq!(counter_ratio(0, 5), Some(0.0));
        assert_eq!(counter_ratio(6, 4), Some(1.5));
        assert_eq!(counter_ratio(u16::MAX, 1), Some(65535.0));
    }
}
