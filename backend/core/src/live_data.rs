//! Checked, ECU-specific readings of a small standard Mode 01 PID set.
//! No serial I/O, automatic polling, arbitrary commands or OEM assumptions.

use crate::isotp::IsoTpError;
use crate::pid_support::{parse_probed_can_replies, EcuPid00, EcuSource, PidSupport};
use crate::scalar::{Scalar, Unit, UnitPreferences};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LivePid {
    EngineLoad,
    CoolantTemperature,
    ManifoldAbsolutePressure,
    EngineSpeed,
    VehicleSpeed,
    IntakeAirTemperature,
    MassAirFlow,
    ThrottlePosition,
}

pub(crate) const LIVE_PIDS: [LivePid; 8] = [
    LivePid::EngineSpeed,
    LivePid::VehicleSpeed,
    LivePid::EngineLoad,
    LivePid::CoolantTemperature,
    LivePid::IntakeAirTemperature,
    LivePid::ManifoldAbsolutePressure,
    LivePid::MassAirFlow,
    LivePid::ThrottlePosition,
];

pub(crate) fn expected_sources(ecus: &[EcuPid00], pid: LivePid) -> Vec<EcuSource> {
    ecus.iter()
        .filter(|ecu| ecu.support(pid.number()) == PidSupport::ReportedSupported)
        .map(EcuPid00::source)
        .collect()
}

impl LivePid {
    pub(crate) fn decode_reply(self, payload: &[u8]) -> Option<LivePayload> {
        match payload {
            [0x7F, 0x01, code] => Some(LivePayload::Negative(*code)),
            [0x41, number, bytes @ ..] if *number == self.number() => {
                self.decode_data(bytes, None).map(LivePayload::Value)
            }
            _ => None,
        }
    }

    /// Unit of a validated, unconverted observation from this PID.
    pub fn canonical_unit(self) -> Unit {
        match self {
            Self::EngineLoad => Unit::Percent,
            Self::CoolantTemperature => Unit::Celsius,
            Self::ManifoldAbsolutePressure => Unit::KiloPascal,
            Self::EngineSpeed => Unit::RPM,
            Self::VehicleSpeed => Unit::KilometersPerHour,
            Self::IntakeAirTemperature => Unit::Celsius,
            Self::MassAirFlow => Unit::GramsPerSecond,
            Self::ThrottlePosition => Unit::Percent,
        }
    }

    /// Service-independent identifier for matching and display. This does not authorize a read.
    pub fn number(self) -> u8 {
        match self {
            Self::EngineLoad => 0x04,
            Self::CoolantTemperature => 0x05,
            Self::ManifoldAbsolutePressure => 0x0B,
            Self::EngineSpeed => 0x0C,
            Self::VehicleSpeed => 0x0D,
            Self::IntakeAirTemperature => 0x0F,
            Self::MassAirFlow => 0x10,
            Self::ThrottlePosition => 0x11,
        }
    }

    /// Numerical limits for detached, already converted monitor files. An
    /// in-range number grants no live support, provenance or scale evidence.
    pub fn recorded_value_range(self) -> Option<std::ops::RangeInclusive<f32>> {
        if self.requires_verified_ecu_scale() {
            return Some(0.0..=crate::pid::scaling::recorded_maximum(self.number())?);
        }
        let length = if self == Self::EngineSpeed { 2 } else { 1 };
        let bound = |byte| {
            self.decode_data(&[byte; 2][..length], None)
                .map(|s| s.value)
        };
        Some(bound(0)?..=bound(u8::MAX)?)
    }

    /// Display identifier only. Session support and scale checks still govern reads.
    pub fn read_code(self) -> Option<&'static str> {
        std::str::from_utf8(self.command()).ok()
    }

    /// Compare an exact four-byte Mode 01 selection without constructing a command from input.
    pub fn matches_read_code(self, code: &str) -> bool {
        code.as_bytes().eq_ignore_ascii_case(self.command())
    }

    pub(crate) fn command(self) -> &'static [u8; 4] {
        match self {
            Self::EngineLoad => b"0104",
            Self::CoolantTemperature => b"0105",
            Self::ManifoldAbsolutePressure => b"010B",
            Self::EngineSpeed => b"010C",
            Self::VehicleSpeed => b"010D",
            Self::IntakeAirTemperature => b"010F",
            Self::MassAirFlow => b"0110",
            Self::ThrottlePosition => b"0111",
        }
    }

    /// MAP and MAF require same-session, per-ECU configuration evidence.
    /// A reported support bit alone does not establish a scale.
    pub fn requires_verified_ecu_scale(self) -> bool {
        matches!(self, Self::ManifoldAbsolutePressure | Self::MassAirFlow)
    }

    /// Shared scaling for validated data bytes; legacy callers retain their
    /// unit preferences, while native results initially use canonical units.
    pub(crate) fn decode_data(
        self,
        bytes: &[u8],
        preferences: Option<UnitPreferences>,
    ) -> Option<Scalar> {
        let (value, unit) = match (self, bytes) {
            (Self::EngineLoad, [a]) => (f32::from(*a) / 2.55, Unit::Percent),
            (Self::CoolantTemperature, [a]) => (f32::from(*a) - 40.0, Unit::Celsius),
            (Self::ManifoldAbsolutePressure, [a]) => (f32::from(*a), Unit::KiloPascal),
            (Self::EngineSpeed, [a, b]) => {
                (f32::from(u16::from_be_bytes([*a, *b])) / 4.0, Unit::RPM)
            }
            (Self::VehicleSpeed, [a]) => (f32::from(*a), Unit::KilometersPerHour),
            (Self::IntakeAirTemperature, [a]) => (f32::from(*a) - 40.0, Unit::Celsius),
            (Self::MassAirFlow, [a, b]) => (
                f32::from(u16::from_be_bytes([*a, *b])) / 100.0,
                Unit::GramsPerSecond,
            ),
            (Self::ThrottlePosition, [a]) => (f32::from(*a) * (100.0 / 255.0), Unit::Percent),
            _ => return None,
        };
        Some(Scalar::new(value, unit, preferences))
    }
}

pub(crate) enum LivePayload {
    Value(Scalar),
    Negative(u8),
}

#[derive(Clone, Debug)]
pub struct EcuLiveReading {
    pub source: EcuSource,
    pub value: Scalar,
    pub payload: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct LiveRead {
    pub pid: LivePid,
    pub readings: Vec<EcuLiveReading>,
    /// ECUs that reported support but did not respond to this transaction.
    pub missing_sources: Vec<EcuSource>,
}

/// A checked live result whose ECU-specific scale evidence is retained with
/// the decoded rows. Only an explicit configured read can construct this type.
#[derive(Clone, Debug)]
pub struct ConfiguredLiveRead {
    read: LiveRead,
    evidence: Vec<LiveScaleEvidence>,
}

impl ConfiguredLiveRead {
    /// Fixed synthetic outcomes shared by core and native presentation tests.
    #[cfg(any(test, feature = "test-support"))]
    #[doc(hidden)]
    pub fn test_fixture(pid: LivePid) -> Option<Self> {
        let source = EcuSource::Can11(0x7E8);
        let (value, unit, configuration_pid, configuration, payload) = match pid {
            LivePid::ManifoldAbsolutePressure => (
                100.0,
                Unit::KiloPascal,
                0x4F,
                [0, 0, 0, 10],
                vec![0x41, 0x0B, 255],
            ),
            LivePid::MassAirFlow => (
                10.0,
                Unit::GramsPerSecond,
                0x50,
                [10, 0, 0, 0],
                vec![0x41, 0x10, 0x19, 0x9A],
            ),
            _ => return None,
        };
        Some(Self::new(
            LiveRead {
                pid,
                readings: vec![EcuLiveReading {
                    source,
                    value: Scalar::new(value, unit, None),
                    payload,
                }],
                missing_sources: Vec::new(),
            },
            vec![LiveScaleEvidence {
                source,
                configuration_pid,
                evidence: LiveScaleEvidenceKind::ExplicitConfiguration(configuration),
            }],
        ))
    }

    pub(crate) fn new(read: LiveRead, evidence: Vec<LiveScaleEvidence>) -> Self {
        Self { read, evidence }
    }

    pub fn read(&self) -> &LiveRead {
        &self.read
    }

    pub fn evidence(&self) -> &[LiveScaleEvidence] {
        &self.evidence
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LiveScaleEvidence {
    pub source: EcuSource,
    pub configuration_pid: u8,
    pub evidence: LiveScaleEvidenceKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveScaleEvidenceKind {
    ReportedUnsupported,
    ExplicitConfiguration([u8; 4]),
}

#[derive(Debug, thiserror::Error)]
pub enum LiveReadError {
    #[error("No probed ECU reported support for the requested PID")]
    NotReportedSupported,
    #[error("Adapter explicitly reported no data")]
    NoData,
    #[error(transparent)]
    Framing(#[from] IsoTpError),
    #[error("Invalid legacy response framing")]
    LegacyFraming,
    #[error("Unexpected or unadvertised responding ECU: {0:?}")]
    UnexpectedSource(EcuSource),
    #[error("ECU {source_ecu:?} returned negative response {code:#04x}")]
    NegativeResponse { source_ecu: EcuSource, code: u8 },
    #[error("Not all ECU replies for {pid:?} were positive")]
    MultipleResponses {
        pid: LivePid,
        refusals: Vec<(EcuSource, u8)>,
        positives: Vec<EcuSource>,
    },
    #[error("Invalid or mismatched PID payload from ECU {0:?}")]
    InvalidPayload(EcuSource),
}

pub(crate) fn decode_can_read(
    raw: &str,
    pid: LivePid,
    expected: &[EcuSource],
) -> Result<LiveRead, LiveReadError> {
    if expected.is_empty() {
        return Err(LiveReadError::NotReportedSupported);
    }
    if crate::response::is_explicit_no_data(raw) {
        return Err(LiveReadError::NoData);
    }
    let replies = parse_probed_can_replies(
        raw,
        expected,
        LiveReadError::Framing,
        LiveReadError::UnexpectedSource,
    )?;
    decode_readings(
        pid,
        expected,
        replies
            .into_iter()
            .map(|reply| (EcuSource::from(reply.ecu), reply.payload)),
    )
}

pub(crate) fn decode_legacy_read(
    protocol: crate::protocol::ObdProtocol,
    raw: &str,
    pid: LivePid,
    expected: &[EcuSource],
) -> Result<LiveRead, LiveReadError> {
    if expected.is_empty() {
        return Err(LiveReadError::NotReportedSupported);
    }
    if crate::response::is_explicit_no_data(raw) {
        return Err(LiveReadError::NoData);
    }
    let frames = crate::pid_support::parse_probed_legacy_replies(
        protocol,
        raw,
        expected,
        |_| LiveReadError::LegacyFraming,
        LiveReadError::UnexpectedSource,
    )?;
    decode_readings(
        pid,
        expected,
        frames
            .into_iter()
            .map(|frame| (EcuSource::Legacy(frame.source), frame.payload)),
    )
}

fn decode_readings(
    pid: LivePid,
    expected: &[EcuSource],
    replies: impl Iterator<Item = (EcuSource, Vec<u8>)>,
) -> Result<LiveRead, LiveReadError> {
    let mut readings = Vec::new();
    let mut refusals = Vec::new();
    for (source, payload) in replies {
        match pid.decode_reply(&payload) {
            Some(LivePayload::Negative(code)) => {
                // Validate the entire transaction before accepting even an NRC.
                refusals.push((source, code));
            }
            Some(LivePayload::Value(value)) => readings.push(EcuLiveReading {
                source,
                value,
                payload,
            }),
            None => return Err(LiveReadError::InvalidPayload(source)),
        }
    }
    if !refusals.is_empty() {
        if let ([(source_ecu, code)], []) = (refusals.as_slice(), readings.as_slice()) {
            return Err(LiveReadError::NegativeResponse {
                source_ecu: *source_ecu,
                code: *code,
            });
        }
        return Err(LiveReadError::MultipleResponses {
            pid,
            refusals,
            positives: readings.into_iter().map(|reading| reading.source).collect(),
        });
    }
    let missing_sources = expected
        .iter()
        .copied()
        .filter(|source| !readings.iter().any(|reading| reading.source == *source))
        .collect();
    Ok(LiveRead {
        pid,
        readings,
        missing_sources,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pid_support::Pid00Inventory;
    use crate::protocol::{confirm_automatic_probe, parse_reported_protocol};

    const ECU: EcuSource = EcuSource::Can11(0x7E8);
    const OTHER: EcuSource = EcuSource::Can11(0x7E9);

    #[test]
    fn detached_value_bounds_include_zero_and_all_supported_endpoint_scales() {
        for (pid, low, high) in [
            (LivePid::EngineLoad, 0.0, 100.0),
            (LivePid::ThrottlePosition, 0.0, 100.0),
            (LivePid::CoolantTemperature, -40.0, 215.0),
            (LivePid::IntakeAirTemperature, -40.0, 215.0),
            (LivePid::EngineSpeed, 0.0, 16_383.75),
            (LivePid::VehicleSpeed, 0.0, 255.0),
            (LivePid::ManifoldAbsolutePressure, 0.0, 2_550.0),
            (LivePid::MassAirFlow, 0.0, 2_550.0),
        ] {
            let limits = pid.recorded_value_range().unwrap();
            assert_eq!(limits, low..=high);
            assert!(!limits.contains(&f32::NAN));
            assert!(!limits.contains(&(high + 1.0)));
        }
        assert!(LivePid::MassAirFlow.requires_verified_ecu_scale());
        assert!(LivePid::ManifoldAbsolutePressure.requires_verified_ecu_scale());
    }

    #[test]
    fn displayed_codes_match_the_typed_mode_01_selector() {
        for pid in LIVE_PIDS {
            let code = pid.read_code().expect("ASCII code");
            assert_eq!(code, format!("01{:02X}", pid.number()));
            assert!(pid.matches_read_code(code));
        }
    }

    #[test]
    fn eight_standard_measurements_preserve_scaling_and_units() {
        for (pid, raw, value, unit) in [
            (LivePid::EngineLoad, "7E8 03 41 04 FF", 100.0, Unit::Percent),
            (
                LivePid::CoolantTemperature,
                "7E8 03 41 05 00",
                -40.0,
                Unit::Celsius,
            ),
            (
                LivePid::EngineSpeed,
                "7E8 04 41 0C 1A F8",
                1726.0,
                Unit::RPM,
            ),
            (
                LivePid::VehicleSpeed,
                "7E8 03 41 0D 64",
                100.0,
                Unit::KilometersPerHour,
            ),
            (
                LivePid::ManifoldAbsolutePressure,
                "7E8 03 41 0B 64",
                100.0,
                Unit::KiloPascal,
            ),
            (
                LivePid::IntakeAirTemperature,
                "7E8 03 41 0F 40",
                24.0,
                Unit::Celsius,
            ),
            (
                LivePid::MassAirFlow,
                "7E8 04 41 10 13 88",
                50.0,
                Unit::GramsPerSecond,
            ),
            (
                LivePid::ThrottlePosition,
                "7E8 03 41 11 FF",
                100.0,
                Unit::Percent,
            ),
        ] {
            let result = decode_can_read(raw, pid, &[ECU]).expect("reading");
            assert_eq!(result.pid, pid);
            assert_eq!(result.readings[0].source, ECU);
            assert!((result.readings[0].value.value - value).abs() < 0.001);
            assert_eq!(result.readings[0].value.unit, unit);
            assert!(result.missing_sources.is_empty());
        }
    }

    #[test]
    fn added_measurements_accept_real_zero_and_reject_wrong_payload_widths() {
        for (pid, raw, unit) in [
            (
                LivePid::ManifoldAbsolutePressure,
                "7E8 03 41 0B 00",
                Unit::KiloPascal,
            ),
            (
                LivePid::IntakeAirTemperature,
                "7E8 03 41 0F 28",
                Unit::Celsius,
            ),
            (
                LivePid::MassAirFlow,
                "7E8 04 41 10 00 00",
                Unit::GramsPerSecond,
            ),
            (LivePid::ThrottlePosition, "7E8 03 41 11 00", Unit::Percent),
        ] {
            let result = decode_can_read(raw, pid, &[ECU]).expect("valid zero measurement");
            assert_eq!(result.readings[0].value.value, 0.0);
            assert_eq!(result.readings[0].value.unit, unit);
        }

        for pid in [
            LivePid::ManifoldAbsolutePressure,
            LivePid::IntakeAirTemperature,
            LivePid::MassAirFlow,
            LivePid::ThrottlePosition,
        ] {
            assert!(pid.decode_data(&[], None).is_none());
            assert!(pid.decode_data(&[1, 2, 3], None).is_none());
        }
        assert!(LivePid::MassAirFlow.decode_data(&[1], None).is_none());
    }

    #[test]
    fn capability_bitmap_limits_dispatch_to_reported_sources() {
        let report = parse_reported_protocol("A6").unwrap();
        let raw = "7E8 06 41 00 00 10 00 00\r7E9 06 41 00 00 00 00 00";
        let inventory = Pid00Inventory::from_probe(confirm_automatic_probe(report, raw).unwrap());
        assert_eq!(
            expected_sources(inventory.ecus(), LivePid::EngineSpeed),
            [ECU]
        );
        assert!(expected_sources(inventory.ecus(), LivePid::VehicleSpeed).is_empty());
        assert!(expected_sources(inventory.ecus(), LivePid::ManifoldAbsolutePressure).is_empty());
    }

    #[test]
    fn zero_is_a_real_measurement_and_missing_ecus_are_explicit() {
        let result =
            decode_can_read("7E8 04 41 0C 00 00", LivePid::EngineSpeed, &[ECU, OTHER]).unwrap();
        assert_eq!(result.readings[0].value.value, 0.0);
        assert_eq!(result.readings[0].payload, [0x41, 0x0C, 0, 0]);
        assert_eq!(result.missing_sources, [OTHER]);
    }

    #[test]
    fn unicode_whitespace_invalidates_the_entire_can_batch() {
        let read = |raw: &str| decode_can_read(raw, LivePid::VehicleSpeed, &[ECU, OTHER]);
        for second in [
            "\u{00a0}7E9 03 41 0D 64",
            "7E9 03 41 0D 64\u{2003}",
            "\u{2028}",
        ] {
            let raw = format!("7E8 03 41 0D 00\r{second}");
            assert!(
                matches!(
                    read(&raw),
                    Err(LiveReadError::Framing(IsoTpError::InvalidElmLine(2)))
                ),
                "{second:?}"
            );
        }
        let valid = read(" 7E8 03 41 0D 00\t\r\n\t7E9 03 41 0D 64 ").unwrap();
        assert_eq!(valid.readings.len(), 2);
        assert_eq!(valid.readings[0].value.value, 0.0);
        assert_eq!(valid.readings[1].value.value, 100.0);
        assert!(matches!(read("\tNO DATA\r\n"), Err(LiveReadError::NoData)));
    }

    #[test]
    fn multi_ecu_readings_are_not_merged() {
        let raw = "7E8 03 41 0D 00\r7E9 03 41 0D 64";
        let result = decode_can_read(raw, LivePid::VehicleSpeed, &[ECU, OTHER]).unwrap();
        assert_eq!(result.readings.len(), 2);
        assert_eq!(result.readings[0].value.value, 0.0);
        assert_eq!(result.readings[1].value.value, 100.0);
    }

    #[test]
    fn absent_unsupported_and_negative_replies_are_distinct() {
        assert!(matches!(
            decode_can_read("NO DATA", LivePid::EngineSpeed, &[ECU]),
            Err(LiveReadError::NoData)
        ));
        assert!(matches!(
            decode_can_read("", LivePid::EngineSpeed, &[]),
            Err(LiveReadError::NotReportedSupported)
        ));
        assert!(matches!(
            decode_can_read("7E8 03 7F 01 12", LivePid::EngineSpeed, &[ECU]),
            Err(LiveReadError::NegativeResponse { code: 0x12, .. })
        ));
    }

    #[test]
    fn wrong_pid_service_length_or_source_rejects_entire_batch() {
        for raw in [
            "7E8 03 41 0D 00",
            "7E8 04 42 0C 00 00",
            "7E8 03 41 0C 00",
            "7E8 05 41 0C 00 00 00",
        ] {
            assert!(matches!(
                decode_can_read(raw, LivePid::EngineSpeed, &[ECU]),
                Err(LiveReadError::InvalidPayload(ECU))
            ));
        }
        assert!(matches!(
            decode_can_read("7E9 04 41 0C 00 00", LivePid::EngineSpeed, &[ECU]),
            Err(LiveReadError::UnexpectedSource(OTHER))
        ));
    }
}
