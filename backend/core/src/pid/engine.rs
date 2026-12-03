use std::fmt;

use crate::live_data::LivePid;

use crate::{
    scalar::{Scalar, Unit},
    Command, PidPayloadError, Response, SensorNumber, Service, OBD,
};

const MODE_01_POSITIVE_RESPONSE: u8 = 0x41;
const PID_DRIVER_DEMAND_ENGINE_TORQUE: u8 = 0x61;
const PID_ECU_CALCULATED_ENGINE_TORQUE: u8 = 0x62;
const PID_REFERENCE_ENGINE_TORQUE: u8 = 0x63;
const PID_ENGINE_TORQUE_POINTS: u8 = 0x64;

#[derive(Clone, Copy, Debug)]
pub enum CylinderNumber {
    Cylinder1,
    Cylinder2,
    Cylinder3,
    Cylinder4,
    Cylinder5,
    Cylinder6,
    Cylinder7,
    Cylinder8,
    Cylinder9,
    Cylinder10,
    Cylinder11,
    Cylinder12,
}

#[derive(PartialEq, Eq)]
pub enum EngineType {
    SparkIgnition,
    CompressionIgnition,
    Unknown,
}

impl EngineType {
    pub fn as_str(&self) -> &str {
        match self {
            EngineType::SparkIgnition => "Internal Combustion Engine",
            EngineType::CompressionIgnition => "Compression Ignition Engine",
            EngineType::Unknown => "Unkown",
        }
    }
}

impl fmt::Display for EngineType {
    #[inline(always)]
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

fn rpm_from_response(
    response: &crate::Response,
    preferences: crate::scalar::UnitPreferences,
) -> Scalar {
    match response.checked_pid_data::<2>(&[0x41, 0x0C]) {
        Ok(bytes) => LivePid::EngineSpeed
            .decode_data(&bytes, Some(preferences))
            .unwrap_or_else(Scalar::no_data),
        Err(_) => Scalar::no_data(),
    }
}

fn engine_type_from_response(response: &crate::Response) -> EngineType {
    // Mode 01 PID 01: byte B bit 3 selects the ignition monitor family.
    match response.checked_pid_data::<4>(&[0x41, 0x01]) {
        Ok([_, flags, _, _]) if flags & 0x08 != 0 => EngineType::CompressionIgnition,
        Ok(_) => EngineType::SparkIgnition,
        Err(_) => EngineType::Unknown,
    }
}

/// Decode driver-demanded indicated torque as a percentage of reference torque.
pub fn decode_driver_demand_engine_torque(
    response: &Response,
    preferences: crate::scalar::UnitPreferences,
) -> Result<Scalar, PidPayloadError> {
    decode_engine_torque_percent(response, PID_DRIVER_DEMAND_ENGINE_TORQUE, preferences)
}

/// Decode ECU-calculated indicated torque; this is not measured wheel torque.
pub fn decode_ecu_calculated_engine_torque(
    response: &Response,
    preferences: crate::scalar::UnitPreferences,
) -> Result<Scalar, PidPayloadError> {
    decode_engine_torque_percent(response, PID_ECU_CALCULATED_ENGINE_TORQUE, preferences)
}

fn decode_engine_torque_percent(
    response: &Response,
    pid: u8,
    preferences: crate::scalar::UnitPreferences,
) -> Result<Scalar, PidPayloadError> {
    let [value] = response.checked_pid_data::<1>(&[MODE_01_POSITIVE_RESPONSE, pid])?;
    Ok(Scalar::new(
        f32::from(value) - 125.0,
        Unit::Percent,
        Some(preferences),
    ))
}

/// Decode the unsigned, big-endian reference engine torque in newton metres.
pub fn decode_reference_engine_torque(
    response: &Response,
    preferences: crate::scalar::UnitPreferences,
) -> Result<Scalar, PidPayloadError> {
    let bytes = response
        .checked_pid_data::<2>(&[MODE_01_POSITIVE_RESPONSE, PID_REFERENCE_ENGINE_TORQUE])?;
    Ok(Scalar::new(
        f32::from(u16::from_be_bytes(bytes)),
        Unit::NewtonMeters,
        Some(preferences),
    ))
}

/// Decode idle plus four ordered engine-point percentages, not a time series.
pub fn decode_engine_torque_points(
    response: &Response,
    preferences: crate::scalar::UnitPreferences,
) -> Result<[Scalar; 5], PidPayloadError> {
    let bytes =
        response.checked_pid_data::<5>(&[MODE_01_POSITIVE_RESPONSE, PID_ENGINE_TORQUE_POINTS])?;
    Ok(bytes.map(|value| Scalar::new(f32::from(value) - 125.0, Unit::Percent, Some(preferences))))
}

impl OBD {
    pub fn rpm(&mut self) -> Scalar {
        let response = self.query(Command::new_pid(b"010C"));
        rpm_from_response(&response, self.unit_preferences)
    }

    pub fn engine_load(&mut self) -> Scalar {
        self.query(Command::new_pid(b"0104"))
            .map_checked_pid_data::<1>(&[0x41, 0x04], |[a]| {
                LivePid::EngineLoad
                    .decode_data(&[a], Some(self.unit_preferences))
                    .unwrap_or_else(Scalar::no_data)
            })
    }

    pub fn coolant_temp(&mut self) -> Scalar {
        self.query(Command::new_pid(b"0105"))
            .map_checked_pid_data::<1>(&[0x41, 0x05], |[a]| {
                LivePid::CoolantTemperature
                    .decode_data(&[a], Some(self.unit_preferences))
                    .unwrap_or_else(Scalar::no_data)
            })
    }

    pub fn coolant_temp_sensors(&mut self) -> (Scalar, Scalar) {
        let mut coolant_temp = (Scalar::no_data(), Scalar::no_data());
        let response = self.query(Command::new_pid(b"0167"));
        if *response.get_payload_size() == 0 {
            return coolant_temp;
        }

        let sensors_supported = self.sensors_supported_for(response.a_value() as u8);

        if sensors_supported.contains(&SensorNumber::Sensor1) {
            coolant_temp.0 = Scalar::new(
                response.b_value() - 40.0,
                Unit::Celsius,
                Some(self.unit_preferences),
            )
        }

        if sensors_supported.contains(&SensorNumber::Sensor2) {
            coolant_temp.1 = Scalar::new(
                response.c_value() - 40.0,
                Unit::Celsius,
                Some(self.unit_preferences),
            );
        }

        coolant_temp
    }

    pub fn engine_fuel_rate(&mut self) -> Scalar {
        self.query(Command::new_pid(b"019D")).map_no_data(|r| {
            Scalar::new(
                r.a_value(),
                Unit::GramsPerSecond,
                Some(self.unit_preferences),
            )
        })
    }

    pub fn engine_runtime(&mut self) -> Scalar {
        if self.get_engine_type() == EngineType::CompressionIgnition {
            return self.engine_runtime_diesel();
        }

        self.query(Command::new_pid(b"011F"))
            .map_checked_pid_data::<2>(&[0x41, 0x1F], |bytes| {
                Scalar::new(
                    f32::from(u16::from_be_bytes(bytes)),
                    Unit::Seconds,
                    Some(self.unit_preferences),
                )
            })
    }

    fn engine_runtime_diesel(&mut self) -> Scalar {
        let response = self.query(Command::new_pid(b"017F"));
        if *response.get_payload_size() == 0 {
            return Scalar::no_data();
        }

        let b = response.b_value();
        let c = response.c_value();
        let d = response.d_value();
        let e = response.e_value();
        let b_power = f32::powf(2f32, 24f32);
        let c_power = f32::powf(2f32, 16f32);
        let d_power = f32::powf(2f32, 8f32);

        Scalar::new(
            (b * b_power) + (c * c_power) + (d * d_power) + e,
            Unit::Seconds,
            Some(self.unit_preferences),
        )
    }

    pub fn odometer(&mut self) -> Scalar {
        let response = self.query(Command::new_pid(b"01A6"));
        if *response.get_payload_size() == 0 {
            return Scalar::no_data();
        }

        let a = response.a_value();
        let b = response.b_value();
        let c = response.c_value();
        let d = response.d_value();

        let a_power = f32::powf(2f32, 24f32);
        let b_power = f32::powf(2f32, 16f32);
        let c_power = f32::powf(2f32, 8f32);

        Scalar::new(
            ((a * a_power) + (b * b_power) + (c * c_power) + d) / 10.0,
            Unit::Kilometers,
            Some(self.unit_preferences),
        )
    }

    pub fn engine_oil_temp(&mut self, mode: Service) -> Scalar {
        let command = match mode {
            Service::Mode01 => Command::new_pid(b"015C"),
            Service::Mode22 => Command::new_arb("221154"),
        };

        self.query(command).map_no_data(|r| {
            Scalar::new(
                r.a_value() - 40.0,
                Unit::Celsius,
                Some(self.unit_preferences),
            )
        })
    }

    /// No generic dual oil-temperature PID has been validated for these channels.
    /// Keep the legacy event/API shape without querying coolant sensors as oil.
    pub fn engine_oil_temp_sensors(&mut self) -> (Scalar, Scalar) {
        (Scalar::no_data(), Scalar::no_data())
    }

    pub fn engine_oil_pressure(&mut self) -> Scalar {
        self.query(Command::new_arb("221470")).map_no_data(|r| {
            Scalar::new(
                r.a_value() * 3.985,
                Unit::KiloPascal,
                Some(self.unit_preferences),
            )
        })
    }

    /// Driver-demanded indicated torque as a percentage of reference torque.
    pub fn drivers_demand_engine_torque(&mut self) -> Scalar {
        let response = self.query(Command::new_pid(b"0161"));
        match decode_driver_demand_engine_torque(&response, self.unit_preferences) {
            Ok(value) => value,
            Err(_) => Scalar::no_data(),
        }
    }

    /// ECU-calculated indicated torque; this is not measured wheel torque.
    pub fn actual_engine_torque(&mut self) -> Scalar {
        let response = self.query(Command::new_pid(b"0162"));
        match decode_ecu_calculated_engine_torque(&response, self.unit_preferences) {
            Ok(value) => value,
            Err(_) => Scalar::no_data(),
        }
    }

    pub fn reference_engine_torque(&mut self) -> Scalar {
        let response = self.query(Command::new_pid(b"0163"));
        match decode_reference_engine_torque(&response, self.unit_preferences) {
            Ok(value) => value,
            Err(_) => Scalar::no_data(),
        }
    }

    pub fn engine_oil_life(&mut self) -> Scalar {
        self.query(Command::new_arb("221940"))
            .map_no_data(|r| Scalar::new(r.a_value(), Unit::Percent, None))
    }

    /// Returns idle and four engine-point percentages, not a time series.
    pub fn engine_percent_torque_data(&mut self) -> (Scalar, Scalar, Scalar, Scalar, Scalar) {
        let response = self.query(Command::new_pid(b"0164"));
        let [idle, point1, point2, point3, point4] =
            match decode_engine_torque_points(&response, self.unit_preferences) {
                Ok(values) => values,
                Err(_) => std::array::from_fn(|_| Scalar::no_data()),
            };
        (idle, point1, point2, point3, point4)
    }

    pub fn get_engine_type(&mut self) -> EngineType {
        let response = self.query(Command::new_pid(b"0101"));
        engine_type_from_response(&response)
    }
}

#[cfg(test)]
mod checked_rpm_tests {
    use super::*;
    use crate::Response;

    fn fixture(payload: &str) -> Response {
        Response {
            payload: Some(payload.into()),
            payload_size: 4,
            ..Default::default()
        }
    }

    #[test]
    fn ignition_monitor_family_uses_bit_three_for_every_byte() {
        for flags in 0..=u8::MAX {
            let response = Response {
                payload: Some(format!("41 01 00 {flags:02X} 00 00")),
                payload_size: 6,
                ..Default::default()
            };
            let expected = if flags % 16 >= 8 {
                EngineType::CompressionIgnition
            } else {
                EngineType::SparkIgnition
            };
            assert!(
                engine_type_from_response(&response) == expected,
                "byte B: {flags:02X}"
            );
        }
    }

    #[test]
    fn incomplete_or_wrong_monitor_status_is_unknown() {
        assert!(matches!(
            engine_type_from_response(&Response::no_data()),
            EngineType::Unknown
        ));
        for payload in [
            "41 01 00 08",
            "41 01 00 GG 00 00",
            "41 01 00 08 00 00 00",
            "41 02 00 08 00 00",
            "42 01 00 08 00 00",
        ] {
            let response = Response {
                payload: Some(payload.into()),
                ..Default::default()
            };
            assert!(
                matches!(engine_type_from_response(&response), EngineType::Unknown),
                "payload: {payload}"
            );
        }
    }

    #[test]
    fn actual_zero_rpm_is_distinct_from_missing_data() {
        let zero = rpm_from_response(&fixture("41 0C 00 00"), Default::default());
        assert_eq!(zero.value, 0.0);
        assert_eq!(zero.unit, Unit::RPM);
        let missing = rpm_from_response(&Response::no_data(), Default::default());
        assert_eq!(missing.unit, Unit::NoData);
    }

    #[test]
    fn rpm_scaling_uses_both_bytes() {
        let rpm = rpm_from_response(&fixture("41 0C 1A F8"), Default::default());
        assert_eq!(rpm.value, 1726.0);
        assert_eq!(rpm.unit, Unit::RPM);
    }

    #[test]
    fn incomplete_or_invalid_rpm_is_not_a_measurement() {
        for payload in [
            "41 0C 1A",
            "41 0C GG F8",
            "41 0C +1 F8",
            "41 0C é F8",
            "41 0D 1A F8",
            "42 0C 1A F8",
            "41 0C 1A F8 41 0C 00 00",
        ] {
            let result = rpm_from_response(&fixture(payload), Default::default());
            assert_eq!(result.unit, Unit::NoData, "payload: {payload}");
        }
    }
}

#[cfg(test)]
mod torque_decoding_tests {
    use super::*;
    use crate::Response;

    fn fixture(payload: &str) -> Response {
        Response {
            payload: Some(payload.into()),
            ..Default::default()
        }
    }

    #[test]
    fn percent_torque_preserves_signed_values_and_encoded_endpoints() {
        let preferences = Default::default();
        for (raw, expected) in [
            (0, -125.0),
            (100, -25.0),
            (125, 0.0),
            (225, 100.0),
            (255, 130.0),
        ] {
            let demand = decode_driver_demand_engine_torque(
                &fixture(&format!("41 61 {raw:02X}")),
                preferences,
            )
            .expect("valid driver-demand fixture");
            let actual = decode_ecu_calculated_engine_torque(
                &fixture(&format!("41 62 {raw:02X}")),
                preferences,
            )
            .expect("valid ECU-calculated fixture");
            assert_eq!(demand.unit, Unit::Percent);
            assert_eq!(demand.value, expected);
            assert_eq!(actual.unit, Unit::Percent);
            assert_eq!(actual.value, expected);
        }

        assert!(matches!(
            decode_driver_demand_engine_torque(&fixture("41 61 GG"), preferences),
            Err(PidPayloadError::InvalidHex)
        ));
        assert!(matches!(
            decode_ecu_calculated_engine_torque(&fixture("41 62 7D 00"), preferences),
            Err(PidPayloadError::InvalidLength)
        ));
        assert!(matches!(
            decode_driver_demand_engine_torque(&fixture("42 61 7D"), preferences),
            Err(PidPayloadError::UnexpectedHeader)
        ));
        assert!(matches!(
            decode_ecu_calculated_engine_torque(&Response::no_data(), preferences),
            Err(PidPayloadError::Missing)
        ));
    }

    #[test]
    fn reference_torque_requires_both_bytes_and_preserves_zero() {
        for (payload, expected) in [
            ("41 63 00 00", 0.0),
            ("41 63 01 2C", 300.0),
            ("41 63 FF FF", 65535.0),
        ] {
            let torque = decode_reference_engine_torque(&fixture(payload), Default::default())
                .expect("valid reference-torque fixture");
            assert_eq!(torque.unit, Unit::NewtonMeters);
            assert_eq!(torque.value, expected);
        }

        for payload in [
            "41 63 01",
            "41 63 01 GG",
            "41 63 01 2C 00",
            "41 64 01 2C",
            "NO DATA",
        ] {
            let result = decode_reference_engine_torque(&fixture(payload), Default::default());
            assert!(result.is_err(), "payload: {payload}");
        }
        assert!(matches!(
            decode_reference_engine_torque(&fixture("41 63 01"), Default::default()),
            Err(PidPayloadError::InvalidLength)
        ));
    }

    #[test]
    fn torque_points_preserve_order_and_reject_incomplete_sets() {
        let points =
            decode_engine_torque_points(&fixture("41 64 64 7D 96 E1 FF"), Default::default())
                .expect("valid five-point torque fixture");
        assert_eq!(
            points.each_ref().map(|value| value.unit),
            [Unit::Percent; 5]
        );
        assert_eq!(
            points.map(|value| value.value),
            [-25.0, 0.0, 25.0, 100.0, 130.0]
        );

        for payload in [
            "41 64 64 7D 96 E1",
            "41 64 64 7D 96 E1 FF 00",
            "41 64 64 7D GG E1 FF",
            "42 64 64 7D 96 E1 FF",
            "NO DATA",
        ] {
            assert!(
                decode_engine_torque_points(&fixture(payload), Default::default()).is_err(),
                "payload: {payload}"
            );
        }
    }
}
