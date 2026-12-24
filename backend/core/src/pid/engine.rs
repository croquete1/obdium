use std::fmt;

use crate::live_data::LivePid;

use crate::{
    scalar::{Scalar, Unit},
    Command, PidPayloadError, Response, Service, OBD,
};

const MODE_01_POSITIVE_RESPONSE: u8 = 0x41;
const PID_DRIVER_DEMAND_ENGINE_TORQUE: u8 = 0x61;
const PID_ECU_CALCULATED_ENGINE_TORQUE: u8 = 0x62;
const PID_REFERENCE_ENGINE_TORQUE: u8 = 0x63;
const PID_ENGINE_TORQUE_POINTS: u8 = 0x64;

/// Positive Mode 01 data lengths accepted by the torque decoders below.
pub(crate) fn torque_data_len(pid: u8) -> Option<usize> {
    match pid {
        PID_DRIVER_DEMAND_ENGINE_TORQUE | PID_ECU_CALCULATED_ENGINE_TORQUE => Some(1),
        PID_REFERENCE_ENGINE_TORQUE => Some(2),
        PID_ENGINE_TORQUE_POINTS => Some(5),
        _ => None,
    }
}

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

/// PID 67 in the documented two-sensor, three-data-byte profile.
fn coolant_sensors_from_response(
    response: &crate::Response,
    preferences: crate::scalar::UnitPreferences,
) -> (Scalar, Scalar) {
    let Ok([support, first, second]) = response.checked_pid_data::<3>(&[0x41, 0x67]) else {
        return (Scalar::no_data(), Scalar::no_data());
    };
    if support & !0x03 != 0 {
        return (Scalar::no_data(), Scalar::no_data());
    }
    let temperature = |mask, raw| {
        if support & mask == 0 {
            Scalar::no_data()
        } else {
            Scalar::new(f32::from(raw) - 40.0, Unit::Celsius, Some(preferences))
        }
    };
    (temperature(0x01, first), temperature(0x02, second))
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
        let response = self.query(Command::new_pid(b"0167"));
        coolant_sensors_from_response(&response, self.unit_preferences)
    }

    /// Engine mass fuel rate, not the separate vehicle-wide rate.
    pub fn engine_fuel_rate(&mut self) -> Scalar {
        self.engine_and_vehicle_fuel_rates().0
    }

    /// PID 9D four-byte profile: engine and vehicle mass fuel rates.
    /// Keep the two quantities independent; never sum or substitute them.
    pub fn engine_and_vehicle_fuel_rates(&mut self) -> (Scalar, Scalar) {
        let response = self.query(Command::new_pid(b"019D"));
        let Ok([a, b, c, d]) = response.checked_pid_data::<4>(&[0x41, 0x9D]) else {
            return (Scalar::no_data(), Scalar::no_data());
        };
        let rate = |bytes| {
            Scalar::new(
                f32::from(u16::from_be_bytes(bytes)) / 50.0,
                Unit::GramsPerSecond,
                Some(self.unit_preferences),
            )
        };
        (rate([a, b]), rate([c, d]))
    }

    /// Time since engine start, independent of ignition family.
    pub fn engine_runtime(&mut self) -> Scalar {
        self.query(Command::new_pid(b"011F"))
            .map_checked_pid_data::<2>(&[0x41, 0x1F], |bytes| {
                Scalar::new(
                    f32::from(u16::from_be_bytes(bytes)),
                    Unit::Seconds,
                    Some(self.unit_preferences),
                )
            })
    }

    /// Preserve the exact wire counter in tenths of a kilometre.
    pub fn odometer_raw_tenths_km(&mut self) -> Option<u32> {
        self.query(Command::new_pid(b"01A6"))
            .checked_pid_data::<4>(&[0x41, 0xA6])
            .ok()
            .map(u32::from_be_bytes)
    }

    /// Legacy scalar presentation; use the raw accessor for exact evidence.
    pub fn odometer(&mut self) -> Scalar {
        match self.odometer_raw_tenths_km() {
            Some(raw) => Scalar::new(
                (f64::from(raw) / 10.0) as f32,
                Unit::Kilometers,
                Some(self.unit_preferences),
            ),
            None => Scalar::no_data(),
        }
    }

    pub fn engine_oil_temp(&mut self, mode: Service) -> Scalar {
        match mode {
            Service::Mode01 => self
                .query(Command::new_pid(b"015C"))
                .map_checked_pid_data::<1>(&[0x41, 0x5C], |[a]| {
                    Scalar::new(
                        f32::from(a) - 40.0,
                        Unit::Celsius,
                        Some(self.unit_preferences),
                    )
                }),
            // No vehicle/ECU-specific definition has been verified here.
            Service::Mode22 => Scalar::no_data(),
        }
    }

    /// No generic dual oil-temperature PID has been validated for these channels.
    /// Keep the legacy event/API shape without querying coolant sensors as oil.
    pub fn engine_oil_temp_sensors(&mut self) -> (Scalar, Scalar) {
        (Scalar::no_data(), Scalar::no_data())
    }

    /// Legacy placeholder: no verified OEM oil-pressure profile is selected.
    /// NoData indicates an unavailable measurement, not ECU-reported non-support.
    pub fn engine_oil_pressure(&mut self) -> Scalar {
        Scalar::no_data()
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

    /// Legacy placeholder: no verified OEM oil-life profile is selected.
    /// DID 1940 is not a universal oil-life percentage.
    pub fn engine_oil_life(&mut self) -> Scalar {
        Scalar::no_data()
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

#[cfg(test)]
mod coolant_sensor_tests {
    use super::*;
    use crate::Response;

    fn fixture(payload: &str) -> Response {
        Response {
            payload: Some(payload.into()),
            ..Default::default()
        }
    }

    #[test]
    fn coolant_sensor_slots_use_independent_support_and_values() {
        for (payload, expected) in [
            ("41 67 03 78 82", [Some(80.0), Some(90.0)]),
            ("41 67 01 28 FF", [Some(0.0), None]),
            ("41 67 02 FF 00", [None, Some(-40.0)]),
            ("41 67 03 00 FF", [Some(-40.0), Some(215.0)]),
            ("41 67 00 FF FF", [None, None]),
        ] {
            let (first, second) =
                coolant_sensors_from_response(&fixture(payload), Default::default());
            for (reading, expected) in [first, second].into_iter().zip(expected) {
                if let Some(expected) = expected {
                    assert_eq!(reading.unit, Unit::Celsius);
                    assert_eq!(reading.value, expected);
                } else {
                    assert_eq!(reading.unit, Unit::NoData);
                }
            }
        }
    }

    #[test]
    fn coolant_sensor_payload_rejects_malformed_and_unverified_layouts() {
        for payload in [
            "41 67 03 78",
            "41 67 03 GG 82",
            "41 67 03 78 82 00",
            "41 67 04 78 82",
            "41 67 83 78 82",
            "41 68 03 78 82",
            "42 67 03 78 82",
            "NO DATA",
        ] {
            let (first, second) =
                coolant_sensors_from_response(&fixture(payload), Default::default());
            assert_eq!(first.unit, Unit::NoData, "{payload}");
            assert_eq!(second.unit, Unit::NoData, "{payload}");
        }
    }

    #[test]
    fn coolant_sensor_preferences_convert_only_available_readings() {
        let mut preferences = crate::scalar::UnitPreferences::default();
        preferences.set_temp(Unit::Fahrenheit);
        let (first, second) =
            coolant_sensors_from_response(&fixture("41 67 02 FF 28"), preferences);
        assert_eq!(first.unit, Unit::NoData);
        assert_eq!(second.unit, Unit::Fahrenheit);
        assert_eq!(second.value, 32.0);
    }
}
