use super::scaling::{
    explicit_maf_maximum, maf_configuration_byte, standard_oxygen_volts, standard_ratio,
};
use crate::{
    isotp::CanId,
    pid_support::{EcuSource, Pid00Inventory},
    protocol::{ProtocolSelection, CAN_11_RESPONSE_IDS, CAN_29_RESPONSE_IDS},
    response::PidPayloadError,
    scalar::{Scalar, Unit},
    vin_transaction::parse_vin_replies as parse_addressed_replies,
    Command, SensorNumber, OBD,
};

#[derive(Debug, PartialEq, Eq)]
pub enum SecondaryAirStatus {
    Status(&'static str),
}

impl SecondaryAirStatus {
    pub fn from_u8(num: u8) -> Self {
        match num {
            1u8 => Self::Status("Upstream"),
            2u8 => Self::Status("Downstream of catalytic converter"),
            4u8 => Self::Status("From the outside atmosphere or off"),
            8u8 => Self::Status("Pump commanded on for diagnostics"),
            _ => Self::Status("Unknown secondary air status"),
        }
    }
}

impl OBD {
    /// PID 01 12, one byte. An absent or malformed reply is an error, never
    /// a decoded status (BUG-006: a missing byte used to read as zero).
    pub fn secondary_air_status(&mut self) -> Result<SecondaryAirStatus, PidPayloadError> {
        let [a] = self
            .query(Command::new_pid(b"0112"))
            .checked_pid_data::<1>(&[0x41, 0x12])?;
        Ok(SecondaryAirStatus::from_u8(a))
    }

    pub fn intake_air_temp(&mut self) -> Scalar {
        self.query(Command::new_pid(b"010F"))
            .map_checked_pid_data::<1>(&[0x41, 0x0F], |[a]| {
                Scalar::new(
                    f32::from(a) - 40.0,
                    Unit::Celsius,
                    Some(self.unit_preferences),
                )
            })
    }

    pub fn intake_manifold_abs_pressure(&mut self) -> Scalar {
        self.query(Command::new_pid(b"010B"))
            .map_checked_pid_data::<1>(&[0x41, 0x0B], |[a]| {
                Scalar::new(f32::from(a), Unit::KiloPascal, Some(self.unit_preferences))
            })
    }

    pub fn maf_air_flow_rate(&mut self) -> Scalar {
        let Some(bytes) = self.read_addressed_air_data(0x10, b"0110") else {
            return Scalar::no_data();
        };
        Scalar::new(
            f32::from(u16::from_be_bytes(bytes)) / 100.0,
            Unit::GramsPerSecond,
            Some(self.unit_preferences),
        )
    } // Mass airflow sensor

    pub fn ambient_air_temp(&mut self) -> Scalar {
        self.query(Command::new_pid(b"0146"))
            .map_checked_pid_data::<1>(&[0x41, 0x46], |[a]| {
                Scalar::new(
                    f32::from(a) - 40.0,
                    Unit::Celsius,
                    Some(self.unit_preferences),
                )
            })
    }

    pub fn max_air_flow_rate_from_maf(&mut self) -> Scalar {
        let Some(limit) = self
            .read_addressed_air_data(0x50, b"0150")
            .and_then(maf_configuration_byte)
            .and_then(explicit_maf_maximum)
        else {
            return Scalar::no_data();
        };
        Scalar::new(
            f32::from(limit),
            Unit::GramsPerSecond,
            Some(self.unit_preferences),
        )
    }

    /// Conventional oxygen sensor voltage and short-term fuel trim.
    /// Sensor numbers refer to PID slots, not inferred bank assignments.
    pub fn read_oxygen_sensor(&mut self, sensor: &SensorNumber) -> (Scalar, Scalar) {
        let (pid, command) = match sensor {
            SensorNumber::Sensor1 => (0x14, b"0114"),
            SensorNumber::Sensor2 => (0x15, b"0115"),
            SensorNumber::Sensor3 => (0x16, b"0116"),
            SensorNumber::Sensor4 => (0x17, b"0117"),
            SensorNumber::Sensor5 => (0x18, b"0118"),
            SensorNumber::Sensor6 => (0x19, b"0119"),
            SensorNumber::Sensor7 => (0x1A, b"011A"),
            SensorNumber::Sensor8 => (0x1B, b"011B"),
        };
        let Some([voltage, trim]) = self.read_addressed_air_data(pid, command) else {
            return (Scalar::no_data(), Scalar::no_data());
        };
        decode_narrowband_oxygen(voltage, trim)
    }

    /// Legacy Mode 01 base scales for lambda and voltage, in that order.
    /// This two-scalar API cannot represent several responding ECUs. Never
    /// select one silently, infer bank assignments or publish half a pair.
    pub fn read_oxygen_sensor_abcd(&mut self, sensor: &SensorNumber) -> (Scalar, Scalar) {
        let Some((ratio, volts)) = self.read_wideband_pair(sensor) else {
            return (Scalar::no_data(), Scalar::no_data());
        };
        (
            Scalar::new(ratio, Unit::Ratio, Some(self.unit_preferences)),
            Scalar::new(volts, Unit::Volts, Some(self.unit_preferences)),
        )
    }

    fn read_wideband_pair(&mut self, sensor: &SensorNumber) -> Option<(f32, f32)> {
        let (pid, command) = match sensor {
            SensorNumber::Sensor1 => (0x24, b"0124"),
            SensorNumber::Sensor2 => (0x25, b"0125"),
            SensorNumber::Sensor3 => (0x26, b"0126"),
            SensorNumber::Sensor4 => (0x27, b"0127"),
            SensorNumber::Sensor5 => (0x28, b"0128"),
            SensorNumber::Sensor6 => (0x29, b"0129"),
            SensorNumber::Sensor7 => (0x2A, b"012A"),
            SensorNumber::Sensor8 => (0x2B, b"012B"),
        };
        let [a, b, c, d] = self.read_addressed_air_data(pid, command)?;
        Some((
            standard_ratio(f64::from(u16::from_be_bytes([a, b]))) as f32,
            standard_oxygen_volts(f64::from(u16::from_be_bytes([c, d]))) as f32,
        ))
    }

    fn read_addressed_air_data<const N: usize>(
        &mut self,
        pid: u8,
        command: &[u8; 4],
    ) -> Option<[u8; N]> {
        // A send retires the probe. Retain only the evidence for this read.
        let inventory = self.current_pid00();
        let protocol = match ProtocolSelection::try_from(self.get_protocol_number()).ok()? {
            ProtocolSelection::Manual(protocol) => Some(protocol),
            ProtocolSelection::Automatic => inventory.map(Pid00Inventory::protocol),
        };
        let width = match protocol {
            Some(protocol) => Some(protocol.can_parameters()?.0),
            None => None,
        };
        let sources = inventory.map(|probe| {
            probe
                .ecus()
                .iter()
                .map(|ecu| ecu.source())
                .collect::<Vec<_>>()
        });

        let response = self.query(Command::new_pid(command));
        // Use the addressed frame. The flattened legacy payload can lose
        // bytes when measurement data contains the textual ECU identifier.
        let raw = response.raw_response.as_deref()?;
        let replies = parse_addressed_replies(raw, width == Some(29)).ok()?;
        let [reply] = replies.as_slice() else {
            return None;
        };
        let bits = match reply.ecu {
            CanId::Standard(id) if CAN_11_RESPONSE_IDS.contains(&u32::from(id)) => 11,
            CanId::Extended(id) if CAN_29_RESPONSE_IDS.contains(&id) => 29,
            _ => return None,
        };
        if width.is_some_and(|expected| expected != bits)
            || sources.is_some_and(|known| !known.contains(&EcuSource::from(reply.ecu)))
        {
            return None;
        }
        match reply.payload.as_slice() {
            [0x41, actual, data @ ..] if *actual == pid => data.try_into().ok(),
            _ => None,
        }
    }

    /// Independent MAF A/B readings; unsupported is not a measured zero.
    pub fn read_mass_air_flow_sensor(&mut self) -> (Scalar, Scalar) {
        let Some([support, b, c, d, e]) = self.read_addressed_air_data(0x66, b"0166") else {
            return (Scalar::no_data(), Scalar::no_data());
        };
        if support & !0x03 != 0 {
            return (Scalar::no_data(), Scalar::no_data());
        }
        let flow = |mask, bytes| {
            if support & mask == 0 {
                Scalar::no_data()
            } else {
                Scalar::new(
                    f32::from(u16::from_be_bytes(bytes)) / 32.0,
                    Unit::GramsPerSecond,
                    None,
                )
            }
        };
        (flow(0x01, [b, c]), flow(0x02, [d, e]))
    }

    pub fn abs_barometric_pressure(&mut self) -> Scalar {
        self.query(Command::new_pid(b"0133"))
            .map_checked_pid_data::<1>(&[0x41, 0x33], |[a]| {
                Scalar::new(f32::from(a), Unit::KiloPascal, Some(self.unit_preferences))
            })
    }
}

fn decode_narrowband_oxygen(voltage: u8, trim: u8) -> (Scalar, Scalar) {
    let trim = if trim == 0xFF {
        // This sensor is not used in fuel-trim calculations.
        Scalar::no_data()
    } else {
        Scalar::new(
            f32::from(trim) * (100.0 / 128.0) - 100.0,
            Unit::Percent,
            None,
        )
    };
    (
        Scalar::new(f32::from(voltage) / 200.0, Unit::Volts, None),
        trim,
    )
}

#[cfg(test)]
fn ordered_air_replay() -> OBD {
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(file!());
    let path = source
        .ancestors()
        .nth(4)
        .unwrap()
        .join("data/requests.json");
    let mut obd = OBD::new();
    obd.start_ordered_replay_from(&path).unwrap();
    obd
}

#[cfg(test)]
mod maf_tests {
    use super::*;

    fn read_maximum(frame: &str) -> Scalar {
        let mut obd = OBD::new();
        let reply = format!("{frame}\r>");
        let written = obd.attach_scripted_port(&[reply.as_bytes()]);
        let maximum = obd.max_air_flow_rate_from_maf();
        assert_eq!(written(), b"ATZ\rATE0\rATL0\rATH1\rATSP0\r0150\r");
        maximum
    }

    #[test]
    fn maf_maximum_requires_the_complete_configuration() {
        for frame in [
            "7E8 03 41 50 64",
            "7E8 06 41 50 64 00 00",
            "7E8 07 41 50 64 00 00 00 00",
            "7E8 06 41 50 64 00 GG 00",
            "7E8 06 41 4F 64 00 00 00",
            "7E8 06 42 50 64 00 00 00",
            "7E8 03 7F 01 78",
            "NO DATA",
        ] {
            assert_eq!(read_maximum(frame).unit, Unit::NoData, "{frame}");
        }
    }

    #[test]
    fn maf_maximum_requires_a_single_diagnostic_source() {
        for frame in [
            "123 06 41 50 64 00 00 00",
            "7E8 06 41 50 64 00 00 00\r7E9 06 41 50 20 00 00 00",
            "7E8 06 41 50 64 00 00 00\r7E9 03 7F 01 12",
        ] {
            assert_eq!(read_maximum(frame).unit, Unit::NoData, "{frame}");
        }
    }

    #[test]
    fn maf_maximum_rejects_reserved_bytes() {
        for tail in ["01 00 00", "00 01 00", "00 00 01"] {
            let frame = format!("7E8 06 41 50 64 {tail}");
            assert_eq!(read_maximum(&frame).unit, Unit::NoData, "{frame}");
        }
    }

    #[test]
    fn maf_maximum_distinguishes_base_scale_from_a_measured_zero() {
        let mut obd = OBD::new();
        let written =
            obd.attach_scripted_port(&[b"7E8 06 41 50 00 00 00 00\r>", b"7E8 04 41 10 00 00\r>"]);
        assert_eq!(obd.max_air_flow_rate_from_maf().unit, Unit::NoData);
        let measured = obd.maf_air_flow_rate();
        assert_eq!((measured.unit, measured.value), (Unit::GramsPerSecond, 0.0));
        assert_eq!(written(), b"ATZ\rATE0\rATL0\rATH1\rATSP0\r0150\r0110\r");
    }

    #[test]
    fn maf_maximum_preserves_explicit_limits_and_padding() {
        for (frame, expected) in [
            ("7E8 06 41 50 01 00 00 00", 10.0),
            ("7E8 06 41 50 64 00 00 00 AA", 1000.0),
            ("18DAF110 06 41 50 FF 00 00 00", 2550.0),
        ] {
            let value = read_maximum(frame);
            assert_eq!(
                (value.unit, value.value),
                (Unit::GramsPerSecond, expected),
                "{frame}"
            );
        }
    }

    #[test]
    fn maf_ordered_replay_keeps_fractional_samples() {
        let mut obd = ordered_air_replay();
        for expected in [44.43, 0.20, 6.46] {
            let flow = obd.maf_air_flow_rate();
            assert_eq!((flow.unit, flow.value), (Unit::GramsPerSecond, expected));
        }
        assert!(!obd.is_connected());
    }

    #[test]
    fn maf_preserves_header_like_octets_padding_and_zero() {
        let mut obd = OBD::new();
        let written = obd.attach_scripted_port(&[
            b"7E8 04 41 10 7E 80\r>",
            b"18DAF110 04 41 10 00 00 AA AA AA\r>",
            b"7E8 07 41 66 03 7E 80 00 10\r>",
        ]);
        for expected in [323.84, 0.0] {
            let flow = obd.maf_air_flow_rate();
            assert_eq!((flow.unit, flow.value), (Unit::GramsPerSecond, expected));
        }
        let (a, b) = obd.read_mass_air_flow_sensor();
        assert_eq!((a.unit, a.value), (Unit::GramsPerSecond, 1012.0));
        assert_eq!((b.unit, b.value), (Unit::GramsPerSecond, 0.5));
        assert_eq!(
            written(),
            b"ATZ\rATE0\rATL0\rATH1\rATSP0\r0110\r0110\r0166\r"
        );
    }

    #[test]
    fn maf_rejects_unrelated_or_ambiguous_frames() {
        for raw in [
            "123 04 41 10 00 64",
            "7E8 03 41 10 00 64",
            "7E8 04 41 10 00",
            "7E8 04 41 0C 00 64",
            "7E8 04 42 10 00 64",
            "7E8 04 41 10 00 GG",
            "7E8 04 41 10 00 64\r7E9 04 41 10 00 65",
            "7E8 03 7F 01 78",
            "NO DATA",
        ] {
            let mut obd = OBD::new();
            let reply = format!("{raw}\r>");
            let written = obd.attach_scripted_port(&[reply.as_bytes()]);
            assert_eq!(obd.maf_air_flow_rate().unit, Unit::NoData, "{raw}");
            assert_eq!(written(), b"ATZ\rATE0\rATL0\rATH1\rATSP0\r0110\r");
        }
    }

    #[test]
    fn maf_checks_the_compound_responder_before_applying_the_mask() {
        let mut obd = OBD::new();
        let written = obd.attach_scripted_port(&[
            b"123 07 41 66 03 00 00 00 10\r>",
            b"7E8 07 41 66 03 00 00 00 10\r7E9 03 7F 01 12\r>",
        ]);
        for _ in 0..2 {
            let (a, b) = obd.read_mass_air_flow_sensor();
            assert_eq!((a.unit, b.unit), (Unit::NoData, Unit::NoData));
        }
        assert_eq!(written(), b"ATZ\rATE0\rATL0\rATH1\rATSP0\r0166\r0166\r");
    }
}

#[cfg(test)]
mod oxygen_reading_tests {
    use super::*;

    #[test]
    fn unused_trim_does_not_discard_valid_voltage() {
        let (voltage, trim) = read_narrowband(0, "7E8 04 41 14 64 FF");
        assert_eq!(voltage.unit, Unit::Volts);
        assert_eq!(voltage.value, 0.5);
        assert_eq!(trim.unit, Unit::NoData);
    }

    #[test]
    fn actual_trim_zero_and_boundaries_remain_measurements() {
        for (payload, expected) in [
            ("41 14 00 00", -100.0),
            ("41 14 00 80", 0.0),
            ("41 14 00 FE", 98.4375),
        ] {
            let (voltage, trim) = read_narrowband(0, &format!("7E8 04 {payload}"));
            assert_eq!(voltage.unit, Unit::Volts);
            assert_eq!(voltage.value, 0.0);
            assert_eq!(trim.unit, Unit::Percent);
            assert_eq!(trim.value, expected);
        }
    }

    #[test]
    fn rejects_wrong_pid_service_and_malformed_or_partial_data() {
        for frame in [
            "NO DATA",
            "7E8 04 41 15 64 80",
            "7E8 04 42 14 64 80",
            "7E8 03 41 14 64",
            "7E8 04 41 14 64 GG",
            "7E8 05 41 14 64 80 00",
        ] {
            let (voltage, trim) = read_narrowband(0, frame);
            assert_eq!(voltage.unit, Unit::NoData);
            assert_eq!(trim.unit, Unit::NoData);
        }
    }

    #[test]
    fn every_narrowband_slot_requires_its_own_pid() {
        for pid in 0x14..=0x1B {
            let (voltage, trim) =
                read_narrowband(pid - 0x14, &format!("7E8 04 41 {pid:02X} 64 80"));
            assert_eq!(voltage.value, 0.5);
            assert_eq!(voltage.unit, Unit::Volts);
            assert_eq!(trim.value, 0.0);
            assert_eq!(trim.unit, Unit::Percent);
        }
    }

    const OXYGEN_SLOTS: [SensorNumber; 8] = [
        SensorNumber::Sensor1,
        SensorNumber::Sensor2,
        SensorNumber::Sensor3,
        SensorNumber::Sensor4,
        SensorNumber::Sensor5,
        SensorNumber::Sensor6,
        SensorNumber::Sensor7,
        SensorNumber::Sensor8,
    ];

    fn read_narrowband(slot: usize, frame: &str) -> (Scalar, Scalar) {
        let mut obd = OBD::new();
        let reply = format!("{frame}\r>");
        let written = obd.attach_scripted_port(&[reply.as_bytes()]);
        let pair = obd.read_oxygen_sensor(&OXYGEN_SLOTS[slot]);
        let command = format!("ATZ\rATE0\rATL0\rATH1\rATSP0\r01{:02X}\r", 0x14 + slot);
        assert_eq!(written(), command.as_bytes());
        pair
    }

    #[test]
    fn narrowband_preserves_header_like_octets_for_all_slots() {
        for slot in 0..8 {
            let frame = format!("7E8 04 41 {:02X} 7E 80", 0x14 + slot);
            let (voltage, trim) = read_narrowband(slot, &frame);
            assert_eq!((voltage.unit, voltage.value), (Unit::Volts, 0.63));
            assert_eq!((trim.unit, trim.value), (Unit::Percent, 0.0));
            assert_unavailable(read_narrowband((slot + 1) % 8, &frame), &frame);
        }
    }

    #[test]
    fn narrowband_requires_one_diagnostic_responder_and_correct_frame_length() {
        for frame in [
            "123 04 41 14 64 80",
            "7E8 03 41 14 64 80",
            "7E8 05 41 14 64 80",
            "7E8 04 41 14 64 80\r7E9 04 41 14 00 FF",
            "7E8 04 41 14 64 80\r7E9 03 7F 01 12",
            "18 DA F1 10 04 41 14 64 80",
        ] {
            assert_unavailable(read_narrowband(0, frame), frame);
        }
    }

    #[test]
    fn narrowband_accepts_padded_can_and_preserves_unused_trim() {
        let (voltage, trim) = read_narrowband(0, "18DAF110 04 41 14 64 FF AA AA AA");
        assert_eq!((voltage.unit, voltage.value), (Unit::Volts, 0.5));
        assert_eq!(trim.unit, Unit::NoData);
    }

    fn read_wideband(slot: usize, frame: &str) -> (Scalar, Scalar) {
        let mut obd = OBD::new();
        let reply = format!("{frame}\r>");
        let written = obd.attach_scripted_port(&[reply.as_bytes()]);
        let readings = obd.read_oxygen_sensor_abcd(&OXYGEN_SLOTS[slot]);
        let command = format!("ATZ\rATE0\rATL0\rATH1\rATSP0\r01{:02X}\r", 0x24 + slot);
        assert_eq!(written(), command.as_bytes());
        readings
    }

    fn assert_unavailable(pair: (Scalar, Scalar), case: &str) {
        assert_eq!(
            (pair.0.unit, pair.1.unit),
            (Unit::NoData, Unit::NoData),
            "{case}"
        );
    }

    #[test]
    fn wideband_service_and_slot_are_correlated_for_all_eight_requests() {
        for slot in 0..8 {
            let frame = format!("7E8 06 41 {:02X} 80 00 20 00", 0x24 + slot);
            let (lambda, volts) = read_wideband(slot, &frame);
            assert_eq!((lambda.unit, lambda.value), (Unit::Ratio, 1.0));
            assert_eq!((volts.unit, volts.value), (Unit::Volts, 1.0));
            assert_unavailable(read_wideband((slot + 1) % 8, &frame), &frame);
        }
        assert_unavailable(read_wideband(0, "7E8 06 42 24 80 00 20 00"), "service");
    }

    #[test]
    fn wideband_partial_and_invalid_readings_never_publish_a_half_pair() {
        for raw in [
            "7E8 04 41 24 80 00",
            "7E8 05 41 24 80 00 20",
            "7E8 06 41 24 80 00 20",
            "7E8 06 41 24 80 00 20 GG",
            "7E8 06 41 24 80 00 2 000",
            "7E8 07 41 24 80 00 20 00 00",
            "7E8 06 41 24 80 00 20 00 00 00",
            "7E8 03 7F 01 12",
            "NO DATA",
        ] {
            assert_unavailable(read_wideband(0, raw), raw);
        }
    }

    #[test]
    fn wideband_requires_one_diagnostic_responder_and_never_chooses_the_first() {
        for raw in [
            "123 06 41 24 80 00 20 00",
            "7E8 06 41 24 80 00 20 00\r7E9 06 41 24 40 00 10 00",
            "7E8 06 41 24 80 00 20 00\r7E8 06 41 24 80 00 20 00",
            "7E8 06 41 24 80 00 20 00\r7E9 03 7F 01 12",
            "18DAF110 06 41 24 80 00 20 00\r7E9 06 41 24 40 00 10 00",
            "18 DA F1 10 06 41 24 80 00 20 00",
        ] {
            assert_unavailable(read_wideband(0, raw), raw);
        }
    }

    #[test]
    fn wideband_retains_zeroes_fractions_and_data_that_resembles_a_header() {
        for (frame, expected, voltage) in [
            ("7E8 06 41 24 00 00 00 00", 0.0, 0.0),
            ("7E8 06 41 24 7E 80 01 00", 0.98828125, 0.03125),
            ("7E8 06 41 24 40 00 0A 00 AA", 0.5, 0.3125),
            ("18DAF110 06 41 24 80 00 20 00", 1.0, 1.0),
            (
                "7EF 06 41 24 FF FF FF FF",
                65535.0 / 32768.0,
                65535.0 / 8192.0,
            ),
        ] {
            let (lambda, volts) = read_wideband(0, frame);
            assert_eq!(
                (lambda.unit, lambda.value),
                (Unit::Ratio, expected),
                "{frame}"
            );
            assert_eq!((volts.unit, volts.value), (Unit::Volts, voltage), "{frame}");
        }
    }

    #[test]
    fn wideband_validates_a_prior_probe_before_sending_clears_its_evidence() {
        for (frame, valid) in [
            ("18 DA F1 10 06 41 24 80 00 20 00", true),
            ("18DAF111 06 41 24 80 00 20 00", false),
            ("7E8 06 41 24 80 00 20 00", false),
        ] {
            let mut obd = OBD::new();
            let reply = format!("{frame}\r>");
            let written = obd.attach_scripted_port(&[
                b"18DAF110 06 41 00 00 00 00 01\r>",
                b"A7\r>",
                reply.as_bytes(),
            ]);
            obd.refresh_current_pid00().unwrap();
            let pair = obd.read_oxygen_sensor_abcd(&SensorNumber::Sensor1);
            if valid {
                assert_eq!((pair.0.unit, pair.0.value), (Unit::Ratio, 1.0));
                assert_eq!((pair.1.unit, pair.1.value), (Unit::Volts, 1.0));
            } else {
                assert_unavailable(pair, frame);
            }
            assert!(obd.current_pid00().is_none());
            assert_eq!(
                written(),
                b"ATZ\rATE0\rATL0\rATH1\rATSP0\r0100\rAT DPN\r0124\r"
            );
        }
    }

    #[test]
    fn narrowband_ordered_replay_preserves_voltage_without_trim() {
        let mut obd = ordered_air_replay();
        for expected in [0.015, 0.74, 0.21] {
            assert_unavailable(obd.read_oxygen_sensor(&SensorNumber::Sensor1), "no data");
            let (voltage, trim) = obd.read_oxygen_sensor(&SensorNumber::Sensor2);
            assert_eq!((voltage.unit, voltage.value), (Unit::Volts, expected));
            assert_eq!(trim.unit, Unit::NoData);
        }
        assert_unavailable(obd.read_oxygen_sensor(&SensorNumber::Sensor2), "exhausted");
        assert!(!obd.is_connected());
    }

    #[test]
    fn wideband_ordered_replay_keeps_fractional_samples_and_absences_separate() {
        let mut obd = ordered_air_replay();
        for (ab, cd) in [(32842u16, 27633u16), (32881, 27633), (32391, 26993)] {
            let (lambda, volts) = obd.read_oxygen_sensor_abcd(&SensorNumber::Sensor1);
            assert_eq!(
                (lambda.unit, lambda.value),
                (Unit::Ratio, f32::from(ab) / 32768.0)
            );
            assert_eq!(
                (volts.unit, volts.value),
                (Unit::Volts, f32::from(cd) / 8192.0)
            );
        }
        assert_unavailable(
            obd.read_oxygen_sensor_abcd(&SensorNumber::Sensor1),
            "exhausted",
        );
        for slot in &OXYGEN_SLOTS[1..] {
            assert_unavailable(obd.read_oxygen_sensor_abcd(slot), "no data");
        }
        assert!(!obd.is_connected());
    }

    #[test]
    fn wideband_metadata_retains_two_live_series_for_every_slot() {
        for sensor in 1..=8 {
            let pid = format!("{:02X}", 0x23 + sensor);
            let entries: Vec<_> = crate::dicts::PID_INFOS
                .iter()
                .filter(|entry| entry.mode == "01" && entry.pid == pid)
                .collect();
            assert_eq!(entries.len(), 2);
            assert_eq!(entries[0].pid_name, format!("O2 Sensor ({sensor}) AFR"));
            assert_eq!(
                entries[1].pid_name,
                format!("O2 Sensor ({sensor}) Voltage (2)")
            );
            assert_eq!((entries[0].unit, entries[1].unit), ("ratio", "V"));
            assert_eq!(entries[0].formula, "2/65536(256A+B)");
            assert_eq!(entries[1].formula, "8/65536(256C+D)");
        }
    }
}
