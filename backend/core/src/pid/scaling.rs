//! Detached classic-CAN sensor scaling for the J1979 MAY2007 profile.
//! No live requests, cache, session creation or implicit default on failure.

use crate::isotp::{parse_elm_classic_can_reply, CanId, IsoTpError};
use crate::pid::sensors::{parse_can_sensor_maxima, SensorMaximaError};
use crate::pid_support::{CanPidInventory, PidSupport};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ConfiguredValue {
    MapKpa(f64),
    MafGramsPerSecond(f64),
    EquivalenceRatio(f64),
    OxygenVoltage { ratio: f64, volts: f64 },
    OxygenCurrent { ratio: f64, milliamps: f64 },
}

#[derive(Debug, Clone, PartialEq)]
pub struct ConfiguredMeasurement {
    pub ecu: CanId,
    pub pid: u8,
    pub raw: Vec<u8>,
    pub configuration_pid: u8,
    pub configuration: [u8; 4],
    pub value: ConfiguredValue,
}

/// Configuration provenance is distinct from a numerical zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScaleEvidence {
    ReportedUnsupported,
    ExplicitConfiguration([u8; 4]),
}

#[derive(Debug, Clone, PartialEq)]
pub struct CapabilityScaledMeasurement {
    pub ecu: CanId,
    pub pid: u8,
    pub raw: Vec<u8>,
    pub configuration_pid: u8,
    pub evidence: ScaleEvidence,
    pub value: ConfiguredValue,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ScalingError {
    #[error("Unsupported configured measurement PID {0:#04x}")]
    UnsupportedPid(u8),
    #[error("PID 4F configuration: {0}")]
    Maxima(#[from] SensorMaximaError),
    #[error("Configuration transport: {0}")]
    ConfigurationTransport(IsoTpError),
    #[error("Measurement transport: {0}")]
    MeasurementTransport(IsoTpError),
    #[error("Unexpected PID 50 configuration from {0:?}")]
    InvalidMafConfiguration(CanId),
    #[error("PID 50 reserved bytes are nonzero from {0:?}")]
    ReservedMafConfiguration(CanId),
    #[error("A single protocol cannot mix 11-bit and 29-bit replies")]
    MixedIdentifierWidths,
    #[error("Negative PID 50 response from {ecu:?}: {code:#04x}")]
    NegativeMafConfiguration { ecu: CanId, code: u8 },
    #[error("Negative measurement response from {ecu:?}: {code:#04x}")]
    NegativeMeasurement { ecu: CanId, code: u8 },
    #[error("Invalid measurement service, PID or length from {0:?}")]
    InvalidMeasurement(CanId),
    #[error("Missing configuration from {0:?}")]
    MissingConfiguration(CanId),
    #[error("Configuration without measurement from {0:?}")]
    UnexpectedConfiguration(CanId),
    #[error("No ECU reported support for measurement PID {0:#04x}")]
    NoSupportedMeasurement(u8),
    #[error("Measurement not reported supported by ECU {0:?}")]
    UnexpectedMeasurement(CanId),
    #[error("Missing measurement from ECU {0:?}")]
    MissingMeasurement(CanId),
    #[error("Configuration support not established for ECU {0:?}")]
    UnknownConfigurationSupport(CanId),
}

/// Decode two complete collected replies in the MAY2007 scaling profile.
/// The caller MUST establish same vehicle/session/protocol and transaction
/// boundaries. Match exact CAN identifier (including width), not reply order.
/// Require a valid configuration from every measurement ECU and vice versa.
/// Explicit zero selects the original PID scale. Absent configuration is an
/// error, even if a different caller might have proved PID non-support.
pub fn decode_configured_measurements(
    pid: u8,
    measurement_raw: &str,
    configuration_raw: &str,
) -> Result<Vec<ConfiguredMeasurement>, ScalingError> {
    let configuration_pid = match pid {
        0x0B | 0x24..=0x2B | 0x34..=0x3B | 0x44 => 0x4F,
        0x10 => 0x50,
        _ => return Err(ScalingError::UnsupportedPid(pid)),
    };

    let configurations = parse_configurations(configuration_pid, configuration_raw)?;

    let replies =
        parse_elm_classic_can_reply(measurement_raw).map_err(ScalingError::MeasurementTransport)?;
    if replies
        .windows(2)
        .any(|pair| std::mem::discriminant(&pair[0].ecu) != std::mem::discriminant(&pair[1].ecu))
    {
        return Err(ScalingError::MixedIdentifierWidths);
    }
    let mut measurements = Vec::with_capacity(replies.len());
    for reply in &replies {
        let data = measurement_data(reply.ecu, pid, &reply.payload)?;
        let config = configurations
            .iter()
            .find(|(ecu, _)| *ecu == reply.ecu)
            .ok_or(ScalingError::MissingConfiguration(reply.ecu))?;
        let value =
            scale(pid, data, config.1).ok_or(ScalingError::InvalidMeasurement(reply.ecu))?;
        measurements.push(ConfiguredMeasurement {
            ecu: reply.ecu,
            pid,
            raw: data.to_vec(),
            configuration_pid,
            configuration: config.1,
            value,
        });
    }
    for (ecu, _) in &configurations {
        if !replies.iter().any(|reply| reply.ecu == *ecu) {
            return Err(ScalingError::UnexpectedConfiguration(*ecu));
        }
    }
    Ok(measurements)
}

pub(super) fn maf_configuration_byte(data: [u8; 4]) -> Option<u8> {
    match data {
        [a, 0, 0, 0] => Some(a),
        _ => None,
    }
}

// Zero selects the base scale for PID 10. It does not declare a zero limit.
pub(super) fn explicit_maf_maximum(a: u8) -> Option<u16> {
    (a != 0).then_some(u16::from(a) * 10)
}

fn parse_configurations(
    configuration_pid: u8,
    configuration_raw: &str,
) -> Result<Vec<(CanId, [u8; 4])>, ScalingError> {
    if configuration_pid == 0x4F {
        Ok(parse_can_sensor_maxima(configuration_raw)?
            .into_iter()
            .map(|record| (record.ecu, record.raw))
            .collect())
    } else {
        parse_elm_classic_can_reply(configuration_raw)
            .map_err(ScalingError::ConfigurationTransport)?
            .iter()
            .map(|reply| match reply.payload.as_slice() {
                [0x41, 0x50, a, b, c, d] => maf_configuration_byte([*a, *b, *c, *d])
                    .map(|value| (reply.ecu, [value, 0, 0, 0]))
                    .ok_or(ScalingError::ReservedMafConfiguration(reply.ecu)),
                [0x7F, 0x01, code] => Err(ScalingError::NegativeMafConfiguration {
                    ecu: reply.ecu,
                    code: *code,
                }),
                _ => Err(ScalingError::InvalidMafConfiguration(reply.ecu)),
            })
            .collect()
    }
}

/// Offline integration of verified CAN capability pages with MAP/MAF scaling.
/// The caller must establish the same session and the historical MAY2007 profile.
/// No configuration reply is required only for explicitly unsupported config
/// PIDs. Unknown support blocks the result; absence never implies default.
/// Requires exactly the expected measurement and configuration responder sets.
pub fn decode_map_maf_with_inventory(
    inventory: &CanPidInventory,
    pid: u8,
    measurement_raw: &str,
    configuration_raw: Option<&str>,
) -> Result<Vec<CapabilityScaledMeasurement>, ScalingError> {
    let configuration_pid = match pid {
        0x0B => 0x4F,
        0x10 => 0x50,
        _ => return Err(ScalingError::UnsupportedPid(pid)),
    };
    let expected = inventory.reported_can_sources(pid);
    if expected.is_empty() {
        return Err(ScalingError::NoSupportedMeasurement(pid));
    }
    let mut requires_config = Vec::new();
    for &ecu in &expected {
        match inventory.support(ecu.into(), configuration_pid) {
            PidSupport::ReportedSupported => requires_config.push(ecu),
            PidSupport::ReportedUnsupported => {}
            PidSupport::Unknown => return Err(ScalingError::UnknownConfigurationSupport(ecu)),
        }
    }
    let configurations = match configuration_raw {
        Some(raw) => parse_configurations(configuration_pid, raw)?,
        None => Vec::new(),
    };
    for (ecu, _) in &configurations {
        if !requires_config.contains(ecu) {
            return Err(ScalingError::UnexpectedConfiguration(*ecu));
        }
    }
    for &ecu in &requires_config {
        if !configurations.iter().any(|(source, _)| *source == ecu) {
            return Err(ScalingError::MissingConfiguration(ecu));
        }
    }
    let replies =
        parse_elm_classic_can_reply(measurement_raw).map_err(ScalingError::MeasurementTransport)?;
    for &ecu in &expected {
        if !replies.iter().any(|reply| reply.ecu == ecu) {
            return Err(ScalingError::MissingMeasurement(ecu));
        }
    }
    let mut measurements = Vec::with_capacity(replies.len());
    for reply in &replies {
        if !expected.contains(&reply.ecu) {
            return Err(ScalingError::UnexpectedMeasurement(reply.ecu));
        }
        let data = measurement_data(reply.ecu, pid, &reply.payload)?;
        let (evidence, config) = match configurations.iter().find(|(ecu, _)| *ecu == reply.ecu) {
            Some((_, config)) => (ScaleEvidence::ExplicitConfiguration(*config), *config),
            None => (ScaleEvidence::ReportedUnsupported, [0; 4]),
        };
        let value = scale(pid, data, config).ok_or(ScalingError::InvalidMeasurement(reply.ecu))?;
        measurements.push(CapabilityScaledMeasurement {
            ecu: reply.ecu,
            pid,
            raw: data.to_vec(),
            configuration_pid,
            evidence,
            value,
        });
    }
    Ok(measurements)
}

fn measurement_data(ecu: CanId, pid: u8, payload: &[u8]) -> Result<&[u8], ScalingError> {
    match payload {
        [0x41, actual, data @ ..] if *actual == pid => Ok(data),
        [0x7F, 0x01, code] => Err(ScalingError::NegativeMeasurement { ecu, code: *code }),
        _ => Err(ScalingError::InvalidMeasurement(ecu)),
    }
}

// Shared with the legacy scalar projection. The configured reader still
// requires actual configuration evidence before it can select a base scale.
pub(super) fn standard_ratio(raw: f64) -> f64 {
    raw / 32768.0
}

pub(super) fn standard_oxygen_volts(raw: f64) -> f64 {
    raw / 8192.0
}

/// Upper envelope across all accepted configuration bytes. This can only
/// reject impossible recorded scalars. It is never evidence of a scale.
pub(crate) fn recorded_maximum(pid: u8) -> Option<f32> {
    let high = u8::MAX;
    let data: &[u8] = match pid {
        0x0B => &[high],
        0x10 => &[high, high],
        _ => return None,
    };
    match scale(pid, data, [high; 4])? {
        ConfiguredValue::MapKpa(value) | ConfiguredValue::MafGramsPerSecond(value) => {
            Some(value as f32)
        }
        _ => None,
    }
}

fn scale(pid: u8, data: &[u8], config: [u8; 4]) -> Option<ConfiguredValue> {
    let [a, b, c, d] = config.map(f64::from);
    let word = |hi, lo| f64::from(u16::from_be_bytes([hi, lo]));
    let ratio = |raw| {
        if a == 0.0 {
            standard_ratio(raw)
        } else {
            raw * a / 65535.0
        }
    };
    match (pid, data) {
        (0x0B, [raw]) => Some(ConfiguredValue::MapKpa(if d == 0.0 {
            f64::from(*raw)
        } else {
            f64::from(*raw) * d * 10.0 / 255.0
        })),
        (0x10, [hi, lo]) => {
            let raw = word(*hi, *lo);
            Some(ConfiguredValue::MafGramsPerSecond(
                match explicit_maf_maximum(config[0]) {
                    Some(limit) => raw * f64::from(limit) / 65535.0,
                    None => raw / 100.0,
                },
            ))
        }
        (0x44, [hi, lo]) => Some(ConfiguredValue::EquivalenceRatio(ratio(word(*hi, *lo)))),
        (0x24..=0x2B, [hi, lo, v_hi, v_lo]) => {
            let raw = word(*v_hi, *v_lo);
            Some(ConfiguredValue::OxygenVoltage {
                ratio: ratio(word(*hi, *lo)),
                volts: if b == 0.0 {
                    standard_oxygen_volts(raw)
                } else {
                    raw * b / 65535.0
                },
            })
        }
        (0x34..=0x3B, [hi, lo, i_hi, i_lo]) => {
            // Offset binary: 8000 is physical zero, not signed i16 minimum.
            let centered = word(*i_hi, *i_lo) - 32768.0;
            Some(ConfiguredValue::OxygenCurrent {
                ratio: ratio(word(*hi, *lo)),
                milliamps: if c == 0.0 {
                    centered / 256.0
                } else {
                    centered * c / 32768.0
                },
            })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: CanId = CanId::Standard(0x7E8);
    const B: CanId = CanId::Standard(0x7E9);
    const DEFAULT: &str = "7E8 06 41 4F 00 00 00 00";
    const MAP: &str = "7E8 03 41 0B 7F";

    fn scaling_inventory(complete: bool) -> CanPidInventory {
        use crate::pid_support::Pid00Inventory;
        use crate::protocol::{confirm_automatic_probe, parse_reported_protocol};

        let report = parse_reported_protocol("A6").unwrap();
        let initial = "7E8 06 41 00 00 21 00 01\r7E9 06 41 00 00 21 00 01";
        let probe = confirm_automatic_probe(report, initial).unwrap();
        let mut inventory = CanPidInventory::new(Pid00Inventory::from_probe(probe)).unwrap();
        if complete {
            inventory
                .append_reply("7E8 06 41 20 00 00 00 01\r7E9 06 41 20 00 00 00 01")
                .unwrap();
            inventory
                .append_reply("7E8 06 41 40 00 03 00 00\r7E9 06 41 40 00 00 00 00")
                .unwrap();
        }
        inventory
    }

    #[test]
    fn capability_scaling_distinguishes_explicit_and_unsupported_configuration() {
        let inventory = scaling_inventory(true);
        let raw = "7E8 03 41 0B FF\r7E9 03 41 0B FF";
        let config = "7E8 06 41 4F 00 00 00 64";
        let result = decode_map_maf_with_inventory(&inventory, 0x0B, raw, Some(config)).unwrap();
        assert_eq!(result[0].ecu, A);
        assert_eq!(result[0].value, ConfiguredValue::MapKpa(1000.0));
        assert_eq!(
            result[0].evidence,
            ScaleEvidence::ExplicitConfiguration([0, 0, 0, 100])
        );
        assert_eq!(result[1].ecu, B);
        assert_eq!(result[1].value, ConfiguredValue::MapKpa(255.0));
        assert_eq!(result[1].evidence, ScaleEvidence::ReportedUnsupported);
    }

    #[test]
    fn explicit_zero_configuration_is_not_inferred_non_support() {
        let inventory = scaling_inventory(true);
        let raw = "7E8 04 41 10 00 00\r7E9 04 41 10 FF FF";
        let config = "7E8 06 41 50 00 00 00 00";
        let result = decode_map_maf_with_inventory(&inventory, 0x10, raw, Some(config)).unwrap();
        assert_eq!(result[0].value, ConfiguredValue::MafGramsPerSecond(0.0));
        assert_eq!(
            result[0].evidence,
            ScaleEvidence::ExplicitConfiguration([0; 4])
        );
        assert_eq!(result[1].value, ConfiguredValue::MafGramsPerSecond(655.35));
        assert_eq!(result[1].evidence, ScaleEvidence::ReportedUnsupported);
    }

    #[test]
    fn capability_scaling_reports_negative_measurement_and_config_without_partial_values() {
        let inventory = scaling_inventory(true);
        let raw = "7E8 03 41 0B FF\r7E9 03 7F 01 22";
        assert_eq!(
            decode_map_maf_with_inventory(&inventory, 0x0B, raw, Some(DEFAULT)),
            Err(ScalingError::NegativeMeasurement { ecu: B, code: 0x22 })
        );
        assert_eq!(
            decode_map_maf_with_inventory(
                &inventory,
                0x10,
                "7E8 04 41 10 00 00\r7E9 04 41 10 FF FF",
                Some("7E8 03 7F 01 31"),
            ),
            Err(ScalingError::NegativeMafConfiguration { ecu: A, code: 0x31 })
        );
    }

    #[test]
    fn extended_inventory_requires_the_exact_responder_even_for_a_default_scale() {
        use crate::pid_support::Pid00Inventory;
        use crate::protocol::{confirm_automatic_probe, parse_reported_protocol};

        let report = parse_reported_protocol("A7").unwrap();
        let probe = confirm_automatic_probe(report, "18DAF110 06 41 00 00 20 00 01").unwrap();
        let mut inventory = CanPidInventory::new(Pid00Inventory::from_probe(probe)).unwrap();
        inventory
            .append_reply("18DAF110 06 41 20 00 00 00 01")
            .unwrap();
        inventory
            .append_reply("18DAF110 06 41 40 00 00 00 00")
            .unwrap();
        let source = CanId::Extended(0x18DAF110);
        assert_eq!(inventory.reported_can_sources(0x0B), [source]);
        assert!(inventory.reported_can_sources(0x10).is_empty());
        let reply = "18DAF110 03 41 0B FF";
        let result = decode_map_maf_with_inventory(&inventory, 0x0B, reply, None).unwrap();
        assert_eq!(result[0].ecu, source);
        assert_eq!(result[0].value, ConfiguredValue::MapKpa(255.0));
        assert_eq!(result[0].evidence, ScaleEvidence::ReportedUnsupported);
        assert_eq!(
            decode_map_maf_with_inventory(&inventory, 0x0B, MAP, None),
            Err(ScalingError::MissingMeasurement(source)),
        );
        assert_eq!(
            decode_map_maf_with_inventory(&inventory, 0x10, reply, None),
            Err(ScalingError::NoSupportedMeasurement(0x10)),
        );
    }

    #[test]
    fn capability_scaling_rejects_unknown_missing_and_unexpected_evidence() {
        let raw = "7E8 03 41 0B FF\r7E9 03 41 0B FF";
        let config = "7E8 06 41 4F 00 00 00 64";
        let unknown = scaling_inventory(false);
        assert_eq!(
            decode_map_maf_with_inventory(&unknown, 0x0B, raw, None),
            Err(ScalingError::UnknownConfigurationSupport(A))
        );
        let inventory = scaling_inventory(true);
        assert_eq!(
            decode_map_maf_with_inventory(&inventory, 0x0B, raw, None),
            Err(ScalingError::MissingConfiguration(A))
        );
        assert_eq!(
            decode_map_maf_with_inventory(&inventory, 0x0B, MAP, Some(config)),
            Err(ScalingError::MissingMeasurement(B))
        );
        let extra = format!("{config}\r7E9 06 41 4F 00 00 00 00");
        assert_eq!(
            decode_map_maf_with_inventory(&inventory, 0x0B, raw, Some(&extra)),
            Err(ScalingError::UnexpectedConfiguration(B))
        );
        let extra = format!("{raw}\r000007E8 03 41 0B FF");
        assert_eq!(
            decode_map_maf_with_inventory(&inventory, 0x0B, &extra, Some(config)),
            Err(ScalingError::UnexpectedMeasurement(CanId::Extended(0x7E8)))
        );
    }

    fn close(actual: f64, expected: f64) {
        assert!(
            (actual - expected).abs() < 0.00001,
            "{actual} != {expected}"
        );
    }

    #[test]
    fn map_uses_reported_scale_and_retains_original_evidence() {
        let records =
            decode_configured_measurements(0x0B, MAP, "7E8 06 41 4F 00 00 00 4D").unwrap();
        let reading = &records[0];
        let ConfiguredValue::MapKpa(value) = reading.value else {
            panic!("expected MAP");
        };
        close(value, 383.4901960784314);
        assert_eq!(reading.ecu, A);
        assert_eq!(reading.raw, [127]);
        assert_eq!(reading.configuration, [0, 0, 0, 77]);
        assert_eq!(reading.configuration_pid, 0x4F);
        assert_eq!(
            decode_configured_measurements(0x0B, MAP, DEFAULT).unwrap()[0].value,
            ConfiguredValue::MapKpa(127.0)
        );
    }

    #[test]
    fn maf_uses_pid50_and_preserves_zero() {
        let config = "7E8 06 41 50 64 00 00 00";
        let result = decode_configured_measurements(0x10, "7E8 04 41 10 E2 90", config).unwrap();
        let ConfiguredValue::MafGramsPerSecond(value) = result[0].value else {
            panic!("expected MAF");
        };
        close(value, 885.0232700083925);
        let zero = decode_configured_measurements(0x10, "7E8 04 41 10 00 00", config).unwrap();
        assert_eq!(zero[0].value, ConfiguredValue::MafGramsPerSecond(0.0));
        let default =
            decode_configured_measurements(0x10, "7E8 04 41 10 FF FF", "7E8 06 41 50 00 00 00 00")
                .unwrap();
        assert_eq!(default[0].value, ConfiguredValue::MafGramsPerSecond(655.35));
    }

    #[test]
    fn voltage_and_equivalence_ratio_use_independent_scales() {
        let config = [4, 16, 0, 0];
        let Some(ConfiguredValue::OxygenVoltage { ratio, volts }) =
            scale(0x24, &[0x7D, 0, 0x9C, 0x40], config)
        else {
            panic!("expected voltage");
        };
        close(ratio, 1.95315480277714);
        close(volts, 9.76577401388571);
        assert_eq!(
            scale(0x44, &[0xFF, 0xFF], config),
            Some(ConfiguredValue::EquivalenceRatio(4.0))
        );
        assert_eq!(
            scale(0x2B, &[0x80, 0, 0x20, 0], [0; 4]),
            Some(ConfiguredValue::OxygenVoltage {
                ratio: 1.0,
                volts: 1.0
            })
        );
    }

    #[test]
    fn oxygen_current_uses_offset_binary_and_correct_sign() {
        for (raw, expected) in [
            (0x0000u16, -64.0),
            (0x5C40, -17.875),
            (0x8000, 0.0),
            (0x9C40, 14.125),
            (0xFFFF, 63.998046875),
        ] {
            let [hi, lo] = raw.to_be_bytes();
            let Some(ConfiguredValue::OxygenCurrent { ratio, milliamps }) =
                scale(0x34, &[0x80, 0, hi, lo], [0, 0, 64, 0])
            else {
                panic!("expected current");
            };
            assert_eq!(ratio, 1.0);
            close(milliamps, expected);
        }
        assert_eq!(
            scale(0x3B, &[0x80, 0, 0, 0], [0; 4]),
            Some(ConfiguredValue::OxygenCurrent {
                ratio: 1.0,
                milliamps: -128.0
            })
        );
    }

    #[test]
    fn each_ecu_uses_its_own_configuration() {
        let readings = "7E9 03 41 0B FF\r7E8 03 41 0B FF";
        let configs = "7E8 06 41 4F 00 00 00 00\r7E9 06 41 4F 00 00 00 64";
        let result = decode_configured_measurements(0x0B, readings, configs).unwrap();
        assert_eq!(result[0].ecu, A);
        assert_eq!(result[0].value, ConfiguredValue::MapKpa(255.0));
        assert_eq!(result[1].ecu, B);
        assert_eq!(result[1].value, ConfiguredValue::MapKpa(1000.0));
    }

    #[test]
    fn missing_extra_or_different_address_width_never_gets_a_default() {
        assert_eq!(
            decode_configured_measurements(0x0B, MAP, ""),
            Err(ScalingError::Maxima(SensorMaximaError::Transport(
                IsoTpError::NoFrames
            )))
        );
        assert_eq!(
            decode_configured_measurements(0x0B, MAP, "7E9 06 41 4F 00 00 00 00"),
            Err(ScalingError::MissingConfiguration(A))
        );
        let extra = format!("{DEFAULT}\r7E9 06 41 4F 00 00 00 00");
        assert_eq!(
            decode_configured_measurements(0x0B, MAP, &extra),
            Err(ScalingError::UnexpectedConfiguration(B))
        );
        assert_eq!(
            decode_configured_measurements(0x0B, MAP, "000007E8 06 41 4F 00 00 00 00"),
            Err(ScalingError::MissingConfiguration(A))
        );
    }

    #[test]
    fn matching_pairs_still_require_a_single_can_identifier_width() {
        let measurements = format!("{MAP}\r18DAF110 03 41 0B FF");
        let configurations = format!("{DEFAULT}\r18DAF110 06 41 4F 00 00 00 64");
        assert_eq!(
            decode_configured_measurements(0x0B, &measurements, &configurations),
            Err(ScalingError::MixedIdentifierWidths)
        );
        let extended = decode_configured_measurements(
            0x0B,
            "18DAF110 03 41 0B FF",
            "18DAF110 06 41 4F 00 00 00 64",
        )
        .unwrap();
        assert_eq!(extended[0].ecu, CanId::Extended(0x18DAF110));
        assert_eq!(extended[0].value, ConfiguredValue::MapKpa(1000.0));
    }

    #[test]
    fn negative_measurement_or_configuration_preserves_the_responder_and_code() {
        assert_eq!(
            decode_configured_measurements(0x0B, "7E8 03 7F 01 11", DEFAULT),
            Err(ScalingError::NegativeMeasurement { ecu: A, code: 0x11 })
        );
        assert_eq!(
            decode_configured_measurements(0x0B, "7E9 03 7F 01 12", DEFAULT),
            Err(ScalingError::NegativeMeasurement { ecu: B, code: 0x12 })
        );
        assert_eq!(
            decode_configured_measurements(
                0x10,
                "7E8 04 41 10 00 00\r7E9 04 41 10 FF FF",
                "7E8 06 41 50 00 00 00 00\r7E9 03 7F 01 31"
            ),
            Err(ScalingError::NegativeMafConfiguration { ecu: B, code: 0x31 })
        );
        assert_eq!(
            decode_configured_measurements(0x0B, MAP, "7E8 03 7F 01 12"),
            Err(ScalingError::Maxima(SensorMaximaError::NegativeResponse {
                ecu: A,
                code: 0x12
            }))
        );
    }

    #[test]
    fn invalid_measurements_and_configuration_are_rejected() {
        for raw in [
            "7E8 02 41 0B",
            "7E8 04 41 0B 7F 00",
            "7E8 03 41 0C 7F",
            "7E8 03 7F 02 11",
            "7E8 04 7F 01 11 00",
        ] {
            assert_eq!(
                decode_configured_measurements(0x0B, raw, DEFAULT),
                Err(ScalingError::InvalidMeasurement(A))
            );
        }
        assert_eq!(
            decode_configured_measurements(0x10, "7E8 04 41 10 00 00", "7E8 06 41 50 64 01 00 00"),
            Err(ScalingError::ReservedMafConfiguration(A))
        );
        assert_eq!(
            decode_configured_measurements(0x10, "7E8 04 41 10 00 00", DEFAULT),
            Err(ScalingError::InvalidMafConfiguration(A))
        );
        assert_eq!(
            decode_configured_measurements(0x66, MAP, DEFAULT),
            Err(ScalingError::UnsupportedPid(0x66))
        );
    }
}
