use std::fmt;

use crate::{
    scalar::{Scalar, Unit, UnitPreferences},
    BankNumber, Command, PidPayloadError, Response, OBD,
};

const MODE_01_POSITIVE_RESPONSE: u8 = 0x41;
const PID_SHORT_TERM_TRIM_BANK_1: u8 = 0x06;
const PID_LONG_TERM_TRIM_BANK_1: u8 = 0x07;
const PID_SHORT_TERM_TRIM_BANK_2: u8 = 0x08;
const PID_LONG_TERM_TRIM_BANK_2: u8 = 0x09;
const PID_COMMANDED_EVAP_PURGE: u8 = 0x2E;
const PID_FUEL_TYPE: u8 = 0x51;
const PID_ALCOHOL_FUEL_PERCENTAGE: u8 = 0x52;
const PID_FUEL_INJECTION_TIMING: u8 = 0x5D;
const PID_CYLINDER_FUEL_RATE: u8 = 0xA2;

/// The primary trim has two historical layouts. All other fields here have fixed lengths.
pub(crate) fn fuel_data_lengths(pid: u8) -> Option<std::ops::RangeInclusive<usize>> {
    match pid {
        PID_SHORT_TERM_TRIM_BANK_1
        | PID_LONG_TERM_TRIM_BANK_1
        | PID_SHORT_TERM_TRIM_BANK_2
        | PID_LONG_TERM_TRIM_BANK_2 => Some(1..=2),
        PID_COMMANDED_EVAP_PURGE | PID_FUEL_TYPE | PID_ALCOHOL_FUEL_PERCENTAGE => Some(1..=1),
        PID_FUEL_INJECTION_TIMING | PID_CYLINDER_FUEL_RATE => Some(2..=2),
        _ => None,
    }
}

#[derive(Debug)]
pub enum FuelType {
    Type(&'static str),
}

impl fmt::Display for FuelType {
    #[inline(always)]
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FuelType::Type(s) => write!(f, "{}", s),
        }
    }
}

impl FuelType {
    pub fn from_u8(num: u8) -> Self {
        match num {
            0x01 => Self::Type("Gasoline"),
            0x02 => Self::Type("Methanol"),
            0x03 => Self::Type("Ethanol"),
            0x04 => Self::Type("Diesel"),
            0x05 => Self::Type("LPG"),
            0x06 => Self::Type("CNG"),
            0x07 => Self::Type("Propane"),
            0x08 => Self::Type("Electric"),
            0x09 => Self::Type("Bifuel Gasoline"),
            0x0A => Self::Type("Bifuel Methanol"),
            0x0B => Self::Type("Bifuel Ethanol"),
            0x0C => Self::Type("Bifuel LPG"),
            0x0D => Self::Type("Bifuel CNG"),
            0x0E => Self::Type("Bifuel Propane"),
            0x0F => Self::Type("Bifuel Electric"),
            0x10 => Self::Type("Bifuel ElectricEngine"),
            0x11 => Self::Type("Hybrid Gasoline"),
            0x12 => Self::Type("Hybrid Ethanol"),
            0x13 => Self::Type("Hybrid Diesel"),
            0x14 => Self::Type("Hybrid Electric"),
            0x15 => Self::Type("Hybrid ElectricEngine"),
            0x16 => Self::Type("Hybrid Regenerative"),
            0x17 => Self::Type("Bifuel Diesel"),
            _ => Self::Type("Unknown"),
        }
    }
}

fn fuel_trim_definition(bank: &BankNumber, short_term: bool) -> (u8, &'static [u8; 4]) {
    match (bank, short_term) {
        (BankNumber::Bank1, true) => (PID_SHORT_TERM_TRIM_BANK_1, b"0106"),
        (BankNumber::Bank1, false) => (PID_LONG_TERM_TRIM_BANK_1, b"0107"),
        (BankNumber::Bank2, true) => (PID_SHORT_TERM_TRIM_BANK_2, b"0108"),
        (BankNumber::Bank2, false) => (PID_LONG_TERM_TRIM_BANK_2, b"0109"),
    }
}

fn decode_primary_fuel_trim(
    response: &Response,
    pid: u8,
    preferences: UnitPreferences,
) -> Result<Scalar, PidPayloadError> {
    if !matches!(
        pid,
        PID_SHORT_TERM_TRIM_BANK_1
            | PID_LONG_TERM_TRIM_BANK_1
            | PID_SHORT_TERM_TRIM_BANK_2
            | PID_LONG_TERM_TRIM_BANK_2
    ) {
        return Err(PidPayloadError::UnexpectedHeader);
    }

    let header = [MODE_01_POSITIVE_RESPONSE, pid];
    let primary = match response.checked_pid_data::<1>(&header) {
        Ok([primary]) => primary,
        Err(PidPayloadError::InvalidLength) => {
            let [primary, _secondary] = response.checked_pid_data::<2>(&header)?;
            primary
        }
        Err(error) => return Err(error),
    };

    Ok(Scalar::new(
        (f32::from(primary) - 128.0) * (100.0 / 128.0),
        Unit::Percent,
        Some(preferences),
    ))
}

/// Decode the primary short-term bank trim; an optional second byte is validated but not assigned to a bank.
pub fn decode_short_term_fuel_trim(
    response: &Response,
    bank: &BankNumber,
    preferences: UnitPreferences,
) -> Result<Scalar, PidPayloadError> {
    decode_primary_fuel_trim(response, fuel_trim_definition(bank, true).0, preferences)
}

/// Decode the primary long-term bank trim; an optional second byte is validated but not assigned to a bank.
pub fn decode_long_term_fuel_trim(
    response: &Response,
    bank: &BankNumber,
    preferences: UnitPreferences,
) -> Result<Scalar, PidPayloadError> {
    decode_primary_fuel_trim(response, fuel_trim_definition(bank, false).0, preferences)
}

/// Decode the ECU-reported fuel type, preserving unknown codes separately from malformed replies.
pub fn decode_fuel_type(response: &Response) -> Result<FuelType, PidPayloadError> {
    let [raw] = response.checked_pid_data::<1>(&[MODE_01_POSITIVE_RESPONSE, PID_FUEL_TYPE])?;
    Ok(FuelType::from_u8(raw))
}

/// Decode reported alcohol content, which may represent ethanol or methanol.
pub fn decode_alcohol_fuel_percentage(
    response: &Response,
    preferences: UnitPreferences,
) -> Result<Scalar, PidPayloadError> {
    let [raw] = response
        .checked_pid_data::<1>(&[MODE_01_POSITIVE_RESPONSE, PID_ALCOHOL_FUEL_PERCENTAGE])?;
    Ok(Scalar::new(
        (100.0 / 255.0) * f32::from(raw),
        Unit::Percent,
        Some(preferences),
    ))
}

/// Decode commanded EVAP purge percentage; this is not valve feedback.
pub fn decode_commanded_evap_purge(
    response: &Response,
    preferences: UnitPreferences,
) -> Result<Scalar, PidPayloadError> {
    let [raw] =
        response.checked_pid_data::<1>(&[MODE_01_POSITIVE_RESPONSE, PID_COMMANDED_EVAP_PURGE])?;
    Ok(Scalar::new(
        (100.0 / 255.0) * f32::from(raw),
        Unit::Percent,
        Some(preferences),
    ))
}

/// Decode main injection start angle relative to TDC, not spark advance.
pub fn decode_fuel_injection_timing(
    response: &Response,
    preferences: UnitPreferences,
) -> Result<Scalar, PidPayloadError> {
    let bytes =
        response.checked_pid_data::<2>(&[MODE_01_POSITIVE_RESPONSE, PID_FUEL_INJECTION_TIMING])?;
    Ok(Scalar::new(
        f32::from(u16::from_be_bytes(bytes)) / 128.0 - 210.0,
        Unit::Degrees,
        Some(preferences),
    ))
}

/// Decode per-cylinder fuel mass per stroke, not engine-wide flow.
pub fn decode_cylinder_fuel_rate(
    response: &Response,
    preferences: UnitPreferences,
) -> Result<Scalar, PidPayloadError> {
    let bytes =
        response.checked_pid_data::<2>(&[MODE_01_POSITIVE_RESPONSE, PID_CYLINDER_FUEL_RATE])?;
    Ok(Scalar::new(
        f32::from(u16::from_be_bytes(bytes)) / 32.0,
        Unit::MiligramsPerStroke,
        Some(preferences),
    ))
}

#[derive(Debug)]
pub enum FuelSystemStatus {
    Status(&'static str),
}

impl FuelSystemStatus {
    pub fn from_u8(num: u8) -> Self {
        match num {
            0u8 => Self::Status("No active fuel system status reported"),
            1u8 => Self::Status("Open loop due to insufficient engine temperature"),
            2u8 => Self::Status("Closed loop, using O2 sensor feedback for fuel mix"),
            4u8 => Self::Status("Open loop due to engine load, or fuel cut due to deceleration"),
            8u8 => Self::Status("Open loop due to system failure"),
            16u8 => Self::Status("Closed loop. Feedback system fault. Using atleast one O2 sensor"),
            _ => Self::Status("Unknown fuel system status"),
        }
    }
}

impl OBD {
    pub fn short_term_fuel_trim(&mut self, bank: &BankNumber) -> Scalar {
        let (pid, request) = fuel_trim_definition(bank, true);
        decode_primary_fuel_trim(
            &self.query(Command::new_pid(request)),
            pid,
            self.unit_preferences,
        )
        .unwrap_or_else(|_| Scalar::no_data())
    }

    pub fn long_term_fuel_trim(&mut self, bank: &BankNumber) -> Scalar {
        let (pid, request) = fuel_trim_definition(bank, false);

        decode_primary_fuel_trim(
            &self.query(Command::new_pid(request)),
            pid,
            self.unit_preferences,
        )
        .unwrap_or_else(|_| Scalar::no_data())
    }

    pub fn fuel_system_status(&mut self) -> (FuelSystemStatus, FuelSystemStatus) {
        let response = self.query(Command::new_pid(b"0103"));
        match response.checked_pid_data::<2>(&[MODE_01_POSITIVE_RESPONSE, 0x03]) {
            Ok([a, b]) => (FuelSystemStatus::from_u8(a), FuelSystemStatus::from_u8(b)),
            Err(_) => (
                FuelSystemStatus::Status("Fuel system status unavailable"),
                FuelSystemStatus::Status("Fuel system status unavailable"),
            ),
        }
    }

    pub fn fuel_pressure(&mut self) -> Scalar {
        self.query(Command::new_pid(b"010A"))
            .map_checked_pid_data::<1>(&[0x41, 0x0A], |[a]| {
                Scalar::new(
                    f32::from(a) * 3.0,
                    Unit::KiloPascal,
                    Some(self.unit_preferences),
                )
            })
    }

    pub fn fuel_tank_level(&mut self) -> Scalar {
        self.query(Command::new_pid(b"012F"))
            .map_checked_pid_data::<1>(&[0x41, 0x2F], |[a]| {
                Scalar::new(
                    (100.0 / 255.0) * f32::from(a),
                    Unit::Percent,
                    Some(self.unit_preferences),
                )
            })
    }

    pub fn fuel_rail_pressure(&mut self) -> Scalar {
        self.query(Command::new_pid(b"0122"))
            .map_checked_pid_data::<2>(&[0x41, 0x22], |bytes| {
                Scalar::new(
                    0.079 * f32::from(u16::from_be_bytes(bytes)),
                    Unit::KiloPascal,
                    Some(self.unit_preferences),
                )
            })
    }

    pub fn fuel_rail_guage_pressure(&mut self) -> Scalar {
        self.query(Command::new_pid(b"0123"))
            .map_checked_pid_data::<2>(&[0x41, 0x23], |bytes| {
                Scalar::new(
                    10.0 * f32::from(u16::from_be_bytes(bytes)),
                    Unit::KiloPascal,
                    Some(self.unit_preferences),
                )
            })
    }

    pub fn fuel_type(&mut self) -> FuelType {
        decode_fuel_type(&self.query(Command::new_pid(b"0151")))
            .unwrap_or(FuelType::Type("Unavailable"))
    }

    /// Alcohol content reported by the ECU, not necessarily ethanol alone.
    pub fn alcohol_fuel_percentage(&mut self) -> Scalar {
        decode_alcohol_fuel_percentage(
            &self.query(Command::new_pid(b"0152")),
            self.unit_preferences,
        )
        .unwrap_or_else(|_| Scalar::no_data())
    }

    /// Compatibility accessor; PID 52 also applies to methanol fuel.
    pub fn ethanol_fuel_percentage(&mut self) -> Scalar {
        self.alcohol_fuel_percentage()
    }

    pub fn fuel_injection_timing(&mut self) -> Scalar {
        decode_fuel_injection_timing(
            &self.query(Command::new_pid(b"015D")),
            self.unit_preferences,
        )
        .unwrap_or_else(|_| Scalar::no_data())
    }

    pub fn commanded_evap_purge(&mut self) -> Scalar {
        decode_commanded_evap_purge(
            &self.query(Command::new_pid(b"012E")),
            self.unit_preferences,
        )
        .unwrap_or_else(|_| Scalar::no_data())
    }

    pub fn evap_system_vapor_pressure(&mut self) -> Scalar {
        let Some([a, b]) = self.read_addressed_pid_data(0x32, b"0132") else {
            return Scalar::no_data();
        };
        // Preserve the legacy scale pending verified PID 32 signedness evidence (#95).
        Scalar::new(
            (256.0 * f32::from(a) + f32::from(b)) / 4.0,
            Unit::Pascal,
            Some(self.unit_preferences),
        )
    }

    pub fn cylinder_fuel_rate(&mut self) -> Scalar {
        decode_cylinder_fuel_rate(
            &self.query(Command::new_pid(b"01A2")),
            self.unit_preferences,
        )
        .unwrap_or_else(|_| Scalar::no_data())
    }
}

#[cfg(test)]
mod fuel_measurement_tests {
    use super::*;

    fn read_evap(frame: &str) -> Scalar {
        let mut obd = OBD::new();
        let reply = format!("{frame}\r>");
        let written = obd.attach_scripted_port(&[reply.as_bytes()]);
        let pressure = obd.evap_system_vapor_pressure();
        assert_eq!(written(), b"ATZ\rATE0\rATL0\rATH1\rATSP0\r0132\r");
        pressure
    }

    #[test]
    fn evap_frame_preserves_zero_and_existing_pressure_units() {
        for (frame, expected) in [
            ("7E8 04 41 32 00 00", 0.0),
            ("7E8 04 41 32 0F A0 AA AA AA", 1.0),
            ("18DAF110 04 41 32 07 D0", 0.5),
        ] {
            let value = read_evap(frame);
            assert_eq!(
                (value.unit, value.value),
                (Unit::KiloPascal, expected),
                "{frame}"
            );
        }
    }

    #[test]
    fn evap_frame_requires_matching_service_pid_and_length() {
        for frame in [
            "7E8 03 41 32 01",
            "7E8 05 41 32 00 01 02",
            "7E8 04 41 32 00 GG",
            "7E8 04 41 33 00 01",
            "7E8 04 42 32 00 01",
            "7E8 03 7F 01 12",
            "NO DATA",
        ] {
            assert_eq!(read_evap(frame).unit, Unit::NoData, "{frame}");
        }
    }

    #[test]
    fn evap_frame_requires_one_diagnostic_responder() {
        for frame in [
            "123 04 41 32 00 01",
            "7E8 04 41 32 00 01\r7E9 04 41 32 00 02",
            "7E8 04 41 32 00 01\r7E9 03 7F 01 78",
        ] {
            assert_eq!(read_evap(frame).unit, Unit::NoData, "{frame}");
        }
    }

    fn fixture(payload: &str) -> Response {
        Response {
            payload: Some(payload.into()),
            ..Default::default()
        }
    }

    #[test]
    fn trims_validate_both_historical_layouts_without_assigning_a_second_bank() {
        for (bank, short_pid, long_pid) in [
            (
                &BankNumber::Bank1,
                PID_SHORT_TERM_TRIM_BANK_1,
                PID_LONG_TERM_TRIM_BANK_1,
            ),
            (
                &BankNumber::Bank2,
                PID_SHORT_TERM_TRIM_BANK_2,
                PID_LONG_TERM_TRIM_BANK_2,
            ),
        ] {
            for pid in [short_pid, long_pid] {
                for (raw, expected) in [(0x00, -100.0), (0x80, 0.0), (0xFF, 99.21875)] {
                    for suffix in ["", " 80"] {
                        let response = fixture(&format!("41 {pid:02X} {raw:02X}{suffix}"));
                        let decoded = if pid == short_pid {
                            decode_short_term_fuel_trim(&response, bank, UnitPreferences::default())
                        } else {
                            decode_long_term_fuel_trim(&response, bank, UnitPreferences::default())
                        }
                        .expect("valid trim response");
                        assert_eq!(decoded.unit, Unit::Percent);
                        assert_eq!(decoded.value, expected);
                    }
                }
            }
        }
    }

    #[test]
    fn trim_decoders_reject_malformed_optional_bytes_and_wrong_pids() {
        for payload in [
            "41 06",
            "41 06 80 GG",
            "41 06 80 00 00",
            "41 07 80",
            "42 06 80",
            "NO DATA",
        ] {
            assert!(decode_short_term_fuel_trim(
                &fixture(payload),
                &BankNumber::Bank1,
                UnitPreferences::default(),
            )
            .is_err());
        }
    }

    #[test]
    fn fuel_type_separates_unknown_codes_from_unavailable_payloads() {
        assert_eq!(
            decode_fuel_type(&fixture("41 51 02")).unwrap().to_string(),
            "Methanol"
        );
        assert_eq!(
            decode_fuel_type(&fixture("41 51 03")).unwrap().to_string(),
            "Ethanol"
        );
        assert_eq!(
            decode_fuel_type(&fixture("41 51 00")).unwrap().to_string(),
            "Unknown"
        );
        for payload in ["41 51", "41 51 GG", "41 51 03 00", "41 52 03", "NO DATA"] {
            assert!(decode_fuel_type(&fixture(payload)).is_err(), "{payload}");
        }
    }

    #[test]
    fn fuel_percentage_decoders_preserve_endpoints_and_require_exact_payloads() {
        for (pid, decode) in [
            (
                PID_ALCOHOL_FUEL_PERCENTAGE,
                decode_alcohol_fuel_percentage
                    as fn(&Response, UnitPreferences) -> Result<Scalar, PidPayloadError>,
            ),
            (PID_COMMANDED_EVAP_PURGE, decode_commanded_evap_purge),
        ] {
            for (raw, expected) in [(0x00, 0.0), (0xFF, 100.0)] {
                let response = fixture(&format!("41 {pid:02X} {raw:02X}"));
                let decoded =
                    decode(&response, UnitPreferences::default()).expect("valid percentage");
                assert_eq!(decoded.unit, Unit::Percent);
                assert!((decoded.value - expected).abs() < 0.0001);
            }
            for suffix in ["", " GG", " 00 00"] {
                assert!(decode(
                    &fixture(&format!("41 {pid:02X}{suffix}")),
                    UnitPreferences::default(),
                )
                .is_err());
            }
        }
        assert!(
            decode_alcohol_fuel_percentage(&fixture("41 2E FF"), UnitPreferences::default(),)
                .is_err()
        );
    }

    #[test]
    fn injection_timing_preserves_tdc_sign_and_rejects_bad_payloads() {
        for (payload, expected) in [
            ("41 5D 00 00", -210.0),
            ("41 5D 68 80", -1.0),
            ("41 5D 69 00", 0.0),
            ("41 5D 69 80", 1.0),
            ("41 5D FF FF", 301.9921875),
        ] {
            let decoded =
                decode_fuel_injection_timing(&fixture(payload), UnitPreferences::default())
                    .expect("valid timing response");
            assert_eq!(decoded.unit, Unit::Degrees);
            assert!((f64::from(decoded.value) - expected).abs() < 0.0001);
        }
        for payload in [
            "41 5D 69",
            "41 5D 69 GG",
            "41 5D 69 00 00",
            "41 0E 69 00",
            "NO DATA",
        ] {
            assert!(
                decode_fuel_injection_timing(&fixture(payload), UnitPreferences::default(),)
                    .is_err()
            );
        }
    }

    #[test]
    fn cylinder_mass_uses_both_bytes_and_preserves_fractional_resolution() {
        for (payload, expected) in [
            ("41 A2 00 00", 0.0),
            ("41 A2 00 01", 0.03125),
            ("41 A2 04 00", 32.0),
            ("41 A2 FF FF", 2047.96875),
        ] {
            let decoded = decode_cylinder_fuel_rate(&fixture(payload), UnitPreferences::default())
                .expect("valid cylinder mass response");
            assert_eq!(decoded.unit, Unit::MiligramsPerStroke);
            assert!((f64::from(decoded.value) - expected).abs() < 0.0001);
        }
        for payload in [
            "41 A2 04",
            "41 A2 04 GG",
            "41 A2 04 00 00",
            "41 9D 04 00",
            "NO DATA",
        ] {
            assert!(
                decode_cylinder_fuel_rate(&fixture(payload), UnitPreferences::default(),).is_err()
            );
        }
    }
}
