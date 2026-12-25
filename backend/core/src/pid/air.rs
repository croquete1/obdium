use crate::{
    response::PidPayloadError,
    scalar::{Scalar, Unit},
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
        self.query(Command::new_pid(b"0110"))
            .map_checked_pid_data::<2>(&[0x41, 0x10], |bytes| {
                Scalar::new(
                    f32::from(u16::from_be_bytes(bytes)) / 100.0,
                    Unit::GramsPerSecond,
                    Some(self.unit_preferences),
                )
            })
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
        self.query(Command::new_pid(b"0150")).map_no_data(|r| {
            Scalar::new(
                r.a_value() * 10.0,
                Unit::GramsPerSecond,
                Some(self.unit_preferences),
            )
        })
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
        let response = self.query(Command::new_pid(command));
        decode_narrowband_oxygen(&response, pid)
    }

    // Returns 2 values
    // ABCD stands for the bytes in the payload and
    // what they represent.
    //
    // AB (AB Bytes) - Air-Fuel equivalance ratio
    // CD (CD Bytes) - Voltage
    //
    // Unlike read_oxygen_sensor, this doesn't return the
    // short term fuel trim.
    pub fn read_oxygen_sensor_abcd(&mut self, sensor: &SensorNumber) -> (Scalar, Scalar) {
        let command = match sensor {
            SensorNumber::Sensor1 => Command::new_pid(b"0124"),
            SensorNumber::Sensor2 => Command::new_pid(b"0125"),
            SensorNumber::Sensor3 => Command::new_pid(b"0126"),
            SensorNumber::Sensor4 => Command::new_pid(b"0127"),
            SensorNumber::Sensor5 => Command::new_pid(b"0128"),
            SensorNumber::Sensor6 => Command::new_pid(b"0129"),
            SensorNumber::Sensor7 => Command::new_pid(b"012A"),
            SensorNumber::Sensor8 => Command::new_pid(b"012B"),
        };

        let response = self.query(command);
        if *response.get_payload_size() == 0 {
            return (Scalar::no_data(), Scalar::no_data());
        }

        let ratio = (2.0 / 65536.0) * ((256.0 * response.a_value()) + response.b_value());
        let voltage = (8.0 / 65536.0) * ((256.0 * response.c_value()) + response.d_value());
        (
            Scalar::new(ratio, Unit::Ratio, Some(self.unit_preferences)),
            Scalar::new(voltage, Unit::Volts, Some(self.unit_preferences)),
        )
    }

    /// Independent MAF A/B readings; unsupported is not a measured zero.
    pub fn read_mass_air_flow_sensor(&mut self) -> (Scalar, Scalar) {
        let response = self.query(Command::new_pid(b"0166"));
        let Ok([support, b, c, d, e]) = response.checked_pid_data::<5>(&[0x41, 0x66]) else {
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

fn decode_narrowband_oxygen(response: &crate::Response, pid: u8) -> (Scalar, Scalar) {
    let Ok([voltage, trim]) = response.checked_pid_data::<2>(&[0x41, pid]) else {
        return (Scalar::no_data(), Scalar::no_data());
    };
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
mod oxygen_reading_tests {
    use super::*;
    use crate::Response;

    fn fixture(payload: &str) -> Response {
        Response {
            payload: Some(payload.into()),
            ..Default::default()
        }
    }

    #[test]
    fn unused_trim_does_not_discard_valid_voltage() {
        let obd = OBD::new();
        let reply = obd.parse_pid_response("7E8 04 41 14 64 FF\r").unwrap();
        let (voltage, trim) = decode_narrowband_oxygen(&reply, 0x14);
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
            let (voltage, trim) = decode_narrowband_oxygen(&fixture(payload), 0x14);
            assert_eq!(voltage.unit, Unit::Volts);
            assert_eq!(voltage.value, 0.0);
            assert_eq!(trim.unit, Unit::Percent);
            assert_eq!(trim.value, expected);
        }
    }

    #[test]
    fn rejects_wrong_pid_service_and_malformed_or_partial_data() {
        for payload in [
            "NO DATA",
            "41 15 64 80",
            "42 14 64 80",
            "41 14 64",
            "41 14 64 GG",
            "41 14 64 80 00",
        ] {
            let (voltage, trim) = decode_narrowband_oxygen(&fixture(payload), 0x14);
            assert_eq!(voltage.unit, Unit::NoData);
            assert_eq!(trim.unit, Unit::NoData);
        }
    }

    #[test]
    fn every_narrowband_slot_requires_its_own_pid() {
        for pid in 0x14..=0x1B {
            let reply = fixture(&format!("41 {pid:02X} 64 80"));
            let (voltage, trim) = decode_narrowband_oxygen(&reply, pid);
            assert_eq!(voltage.value, 0.5);
            assert_eq!(voltage.unit, Unit::Volts);
            assert_eq!(trim.value, 0.0);
            assert_eq!(trim.unit, Unit::Percent);
        }
    }
}
