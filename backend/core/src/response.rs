use crate::isotp::CanId;
use crate::obd::{Error, ReplayError};
use crate::scalar::Scalar;
use std::borrow::Cow;

/// Never erase an embedded marker and join unrelated pieces of a response.
pub(crate) fn strip_searching_status_lines(raw: &str) -> Cow<'_, str> {
    let is_searching = |line: &str| line.trim_ascii().eq_ignore_ascii_case("SEARCHING...");
    let lines = raw.split_inclusive(['\r', '\n']);
    if !lines.clone().any(is_searching) {
        return Cow::Borrowed(raw);
    }
    Cow::Owned(lines.filter(|line| !is_searching(line)).collect())
}

/// Adapter failures are separate from empty frames and malformed CAN payloads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CanAdapterError {
    #[error("CAN adapter reported {0:?}")]
    Fault(crate::AdapterFailureKind),
    #[error("Vehicle protocol unavailable")]
    ProtocolUnavailable,
    #[error("Ambiguous adapter status")]
    InvalidStatus,
}

/// Check the original byte count before scanning or allocating a normalized reply.
pub(crate) fn prepare_can_reply<E>(raw: &str) -> Result<Cow<'_, str>, E>
where
    E: From<CanAdapterError> + From<crate::isotp::IsoTpError>,
{
    if raw.len() > crate::obd::MAX_ADAPTER_REPLY_BYTES {
        return Err(crate::isotp::IsoTpError::ReplyTooLarge.into());
    }
    if let Some(error) = crate::obd::adapter_reply_error(raw) {
        let status = match error {
            Error::VehicleProtocolUnavailable => CanAdapterError::ProtocolUnavailable,
            _ => error
                .adapter_failure_kind()
                .map_or(CanAdapterError::InvalidStatus, CanAdapterError::Fault),
        };
        return Err(status.into());
    }
    Ok(strip_searching_status_lines(raw))
}

/// Recognizes only complete adapter no-data status lines.
pub(crate) fn is_explicit_no_data(response: &str) -> bool {
    let status = response.trim_ascii();
    status.eq_ignore_ascii_case("NO DATA") || status.eq_ignore_ascii_case("NODATA")
}

#[derive(Debug, Default, Clone)]
pub struct Response {
    /// A projected PID contains exactly one reassembled application payload.
    /// AT responses can instead carry a formatted adapter string.
    pub(crate) formatted_response: Option<String>,
    /// Original framing for recording and per-ECU decoding.
    pub(crate) raw_response: Option<String>,
    /// Positive or negative service, identifier and data, without transport padding.
    pub(crate) payload: Option<String>,
    pub(crate) service: [u8; 2],
    pub(crate) responding_ecus: Vec<CanId>,
    /// Number of application bytes, including the service and identifier.
    pub(crate) payload_size: usize,

    pub(crate) query_error: Option<Box<Error>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PidPayloadError {
    #[error("PID response is unavailable")]
    Missing,
    #[error("PID response contains an invalid hexadecimal byte")]
    InvalidHex,
    #[error("PID response does not match the expected service and identifier")]
    UnexpectedHeader,
    #[error("PID response does not contain exactly the expected data bytes")]
    InvalidLength,
}

impl Response {
    /// Validate an already extracted payload with an exact positive header and data size.
    /// This does not establish ECU identity, freshness or correct transport reassembly.
    pub fn checked_pid_data<const N: usize>(
        &self,
        header: &[u8],
    ) -> Result<[u8; N], PidPayloadError> {
        let mut tokens = self.payload_tokens()?;
        for expected in header {
            if next_byte(&mut tokens)? != *expected {
                return Err(PidPayloadError::UnexpectedHeader);
            }
        }

        let mut data = [0; N];
        for byte in &mut data {
            *byte = next_byte(&mut tokens)?;
        }
        if tokens.next().is_some() {
            return Err(PidPayloadError::InvalidLength);
        }
        Ok(data)
    }

    /// Convert only a validated measurement; never evaluate its formula on absent bytes.
    pub(crate) fn map_checked_pid_data<const N: usize>(
        &self,
        header: &[u8],
        op: impl FnOnce([u8; N]) -> Scalar,
    ) -> Scalar {
        match self.checked_pid_data::<N>(header) {
            Ok(data) => op(data),
            Err(_) => Scalar::no_data(),
        }
    }

    pub fn new(raw: String, escaped: String) -> Self {
        Self {
            formatted_response: Some(raw),
            raw_response: Some(escaped),
            payload: None,
            payload_size: 0,
            service: [0; 2],
            responding_ecus: Vec::new(),
            query_error: None,
        }
    }

    pub fn no_data() -> Self {
        Self {
            formatted_response: Some("NO DATA".to_string()),
            raw_response: Some("NO DATA".to_string()),
            ..Default::default()
        }
    }

    pub(crate) fn with_query_error(error: Error) -> Self {
        Self {
            query_error: Some(Box::new(error)),
            ..Default::default()
        }
    }

    /// Failed transactions have no observation. A genuine NO DATA reply is an observation.
    pub fn query_error(&self) -> Option<&Error> {
        self.query_error.as_deref()
    }

    /// Return the replay lookup failure, if this response does not represent an observation.
    pub fn replay_error(&self) -> Option<ReplayError> {
        match self.query_error() {
            Some(Error::Replay(error)) => Some(*error),
            _ => None,
        }
    }

    pub fn map_no_data<F>(self, op: F) -> Scalar
    where
        F: FnOnce(Self) -> Scalar,
    {
        if self.payload_size == 0 {
            return Scalar::no_data();
        }

        op(self)
    }

    pub fn full_response(&self) -> Option<String> {
        self.formatted_response.clone()
    }

    pub fn raw_response(&self) -> Option<String> {
        self.raw_response.clone()
    }

    /// Source addresses retained by this projection. An unframed legacy
    /// recording has no verified source. It never inherits a live address.
    pub fn responding_ecus(&self) -> &[CanId] {
        &self.responding_ecus
    }

    pub fn get_payload_size(&self) -> &usize {
        &self.payload_size
    }

    pub fn get_payload(&self) -> Option<String> {
        self.payload.clone()
    }

    fn payload_tokens(&self) -> Result<std::str::SplitAsciiWhitespace<'_>, PidPayloadError> {
        let payload = self.payload.as_deref().ok_or(PidPayloadError::Missing)?;
        if self.query_error.is_some() {
            return Err(PidPayloadError::Missing);
        }
        if self.responding_ecus.len() > 1 || payload.len() > crate::obd::MAX_ADAPTER_REPLY_BYTES {
            return Err(PidPayloadError::InvalidLength);
        }
        if payload.trim_ascii().is_empty() || is_explicit_no_data(payload) {
            return Err(PidPayloadError::Missing);
        }
        Ok(payload.split_ascii_whitespace())
    }

    /// Validate the entire measurement before exposing any byte to a formula.
    /// A valid prefix cannot compensate for a corrupt identifier or trailing token.
    pub(crate) fn component_tokens(
        &self,
        expected: Option<[u8; 3]>,
    ) -> Result<std::str::SplitAsciiWhitespace<'_>, PidPayloadError> {
        let mut tokens = self.payload_tokens()?;
        let service = next_byte(&mut tokens)?;
        let identifier = next_byte(&mut tokens)?;
        match service {
            0x41 if expected.is_none() => {}
            0x62 => {
                let did_low = next_byte(&mut tokens)?;
                if expected.is_some_and(|header| header != [service, identifier, did_low]) {
                    return Err(PidPayloadError::UnexpectedHeader);
                }
            }
            _ => return Err(PidPayloadError::UnexpectedHeader),
        }
        let mut remaining = tokens.clone();
        next_byte(&mut remaining)?;
        for token in remaining {
            parse_hex_byte(token.as_bytes()).ok_or(PidPayloadError::InvalidHex)?;
        }
        Ok(tokens)
    }

    /// Return the original ASCII tokens for compatibility with existing clients.
    pub fn get_payload_components(&self) -> Vec<Vec<u8>> {
        match self.component_tokens(None) {
            Ok(tokens) => tokens.map(|token| token.as_bytes().to_vec()).collect(),
            Err(_) => Vec::new(),
        }
    }

    /// Zero-based data byte after the Mode 01 PID or Mode 22 DID.
    /// Use checked_pid_data when the identifier and length are known.
    pub fn checked_component(&self, index: usize) -> Result<u8, PidPayloadError> {
        let token = self
            .component_tokens(None)?
            .nth(index)
            .ok_or(PidPayloadError::InvalidLength)?;
        parse_hex_byte(token.as_bytes()).ok_or(PidPayloadError::InvalidHex)
    }

    pub fn a_value(&self) -> f32 {
        self.get_component(0)
    }

    pub fn b_value(&self) -> f32 {
        self.get_component(1)
    }

    pub fn c_value(&self) -> f32 {
        self.get_component(2)
    }

    pub fn d_value(&self) -> f32 {
        self.get_component(3)
    }

    pub fn e_value(&self) -> f32 {
        self.get_component(4)
    }

    /// Returns the payload byte at `index` as `f32`.
    ///
    /// A missing byte or a token that is not exactly two hexadecimal digits is
    /// reported as `f32::NAN` instead of a fabricated zero or a panic, so that
    /// downstream scaling yields a non-finite value that the measurement
    /// boundary (`stats::Card::from_scalar`) publishes as no data (BUG-006).
    fn get_component(&self, index: usize) -> f32 {
        self.checked_component(index).map_or(f32::NAN, f32::from)
    }

    pub(crate) fn from_pid_payload(
        source: Option<CanId>,
        bytes: &[u8],
        raw: String,
    ) -> Option<Self> {
        let service = match bytes.first()? {
            0x41 => *b"41",
            0x49 => *b"49",
            0x62 => *b"62",
            0x7F => *b"7F",
            _ => return None,
        };
        use std::fmt::Write;
        let mut text = String::with_capacity(bytes.len().checked_mul(3)?);
        for byte in bytes {
            if !text.is_empty() {
                text.push(' ');
            }
            write!(&mut text, "{byte:02X}").ok()?;
        }
        let mut response = Self::new(text.clone(), raw);
        response.payload = Some(text);
        response.service = service;
        response.payload_size = bytes.len();
        if let Some(source) = source {
            response.responding_ecus.push(source);
        }
        Some(response)
    }
}

fn next_byte(tokens: &mut std::str::SplitAsciiWhitespace<'_>) -> Result<u8, PidPayloadError> {
    let token = tokens.next().ok_or(PidPayloadError::InvalidLength)?;
    parse_hex_byte(token.as_bytes()).ok_or(PidPayloadError::InvalidHex)
}

/// Parses one payload token consisting of exactly two ASCII hex digits.
pub(crate) fn parse_hex_byte(token: &[u8]) -> Option<u8> {
    let [high, low] = token else {
        return None;
    };
    let digit = |c: u8| char::from(c).to_digit(16);
    Some(((digit(*high)? << 4) | digit(*low)?) as u8)
}

#[cfg(test)]
mod checked_payload_tests {
    use super::*;

    fn fixture(payload: &str) -> Response {
        Response {
            payload: Some(payload.into()),
            ..Default::default()
        }
    }

    #[test]
    fn exact_payload_supports_two_and_three_byte_headers() {
        assert_eq!(
            fixture("41 0c 00 ff").checked_pid_data::<2>(&[0x41, 0x0C]),
            Ok([0, 255])
        );
        assert_eq!(
            fixture("62 F4 0D 2B").checked_pid_data::<1>(&[0x62, 0xF4, 0x0D]),
            Ok([43])
        );
    }

    #[test]
    fn unicode_whitespace_does_not_turn_malformed_input_into_missing_data() {
        for payload in ["\u{2003}", "\u{00a0}NO DATA", "NO DATA\u{2028}"] {
            assert_eq!(
                fixture(payload).checked_pid_data::<1>(&[0x41, 0x0D]),
                Err(PidPayloadError::InvalidHex)
            );
        }
        assert_eq!(
            fixture("\tno data\r\n").checked_pid_data::<1>(&[0x41, 0x0D]),
            Err(PidPayloadError::Missing)
        );
    }

    #[test]
    fn unavailable_payload_is_explicit() {
        assert_eq!(
            Response::default().checked_pid_data::<1>(&[0x41, 0x0C]),
            Err(PidPayloadError::Missing)
        );
        assert_eq!(
            fixture("NO DATA").checked_pid_data::<1>(&[0x41, 0x0C]),
            Err(PidPayloadError::Missing)
        );
    }

    #[test]
    fn invalid_hex_is_explicit_and_never_panics() {
        for payload in ["41 0C GG", "41 0C +1", "41 0C é", "41 0C F"] {
            assert_eq!(
                fixture(payload).checked_pid_data::<1>(&[0x41, 0x0C]),
                Err(PidPayloadError::InvalidHex)
            );
        }
    }

    #[test]
    fn measurement_formula_is_not_called_for_invalid_payloads() {
        for payload in [
            "",
            "NO DATA",
            "41 0D",
            "41 0D GG",
            "41 0C 00",
            "41 0D 00 01",
        ] {
            let result = fixture(payload).map_checked_pid_data::<1>(&[0x41, 0x0D], |_| {
                panic!("formula must not run on invalid data")
            });
            assert_eq!(result.unit, crate::scalar::Unit::NoData);
        }
    }

    #[test]
    fn validated_zero_and_maximum_are_real_measurements() {
        use crate::scalar::Unit;
        for (payload, expected) in [("41 0D 00", 0.0), ("41 0D FF", 255.0)] {
            let result = fixture(payload).map_checked_pid_data::<1>(&[0x41, 0x0D], |[a]| {
                Scalar::new(f32::from(a), Unit::KilometersPerHour, None)
            });
            assert_eq!(result.value, expected);
            assert_eq!(result.unit, Unit::KilometersPerHour);
        }
    }

    #[test]
    fn signed_temperature_offset_is_applied_only_to_valid_data() {
        use crate::scalar::Unit;
        for (payload, expected) in [("41 05 00", -40.0), ("41 05 28", 0.0), ("41 05 FF", 215.0)] {
            let result = fixture(payload).map_checked_pid_data::<1>(&[0x41, 0x05], |[a]| {
                Scalar::new(f32::from(a) - 40.0, Unit::Celsius, None)
            });
            assert_eq!(result.value, expected);
            assert_eq!(result.unit, Unit::Celsius);
        }
    }

    #[test]
    fn actual_parser_preserves_complete_two_byte_measurement() {
        let mut obd = crate::OBD::new();
        let _writes = obd.attach_scripted_port(&[b"7E8 04 41 10 00 64\r>"]);
        let response = obd.query(crate::Command::new_pid(b"0110"));
        let flow = response.map_checked_pid_data::<2>(&[0x41, 0x10], |bytes| {
            Scalar::new(
                f32::from(u16::from_be_bytes(bytes)) / 100.0,
                crate::scalar::Unit::GramsPerSecond,
                None,
            )
        });
        assert_eq!(flow.value, 1.0);
        assert_eq!(flow.unit, crate::scalar::Unit::GramsPerSecond);
    }

    #[test]
    fn actual_parser_truncated_reply_cannot_produce_measurement() {
        let mut obd = crate::OBD::new();
        let _writes = obd.attach_scripted_port(&[b"7E8 04 41 10 00\r>"]);
        let response = obd.query(crate::Command::new_pid(b"0110"));
        assert!(matches!(
            response.query_error(),
            Some(Error::InvalidResponse)
        ));
        let result = response.map_checked_pid_data::<2>(&[0x41, 0x10], |_| {
            panic!("truncated response must not reach scaling")
        });
        assert_eq!(result.unit, crate::scalar::Unit::NoData);
    }

    #[test]
    fn two_byte_scaling_preserves_unsigned_boundaries() {
        for (payload, expected) in [("41 1F 00 00", 0.0), ("41 1F FF FF", 65535.0)] {
            let result = fixture(payload).map_checked_pid_data::<2>(&[0x41, 0x1F], |bytes| {
                Scalar::new(
                    f32::from(u16::from_be_bytes(bytes)),
                    crate::scalar::Unit::Seconds,
                    None,
                )
            });
            assert_eq!(result.value, expected);
            assert_eq!(result.unit, crate::scalar::Unit::Seconds);
        }
    }

    #[test]
    fn wrong_header_and_wrong_length_are_rejected() {
        assert_eq!(
            fixture("41 0D 01").checked_pid_data::<1>(&[0x41, 0x0C]),
            Err(PidPayloadError::UnexpectedHeader)
        );
        for payload in ["41", "41 0C", "41 0C 00 01"] {
            assert_eq!(
                fixture(payload).checked_pid_data::<1>(&[0x41, 0x0C]),
                Err(PidPayloadError::InvalidLength)
            );
        }
    }
}

#[cfg(test)]
mod legacy_component_tests {
    use super::*;

    fn fixture(payload: &str) -> Response {
        Response {
            payload: Some(payload.into()),
            ..Default::default()
        }
    }

    #[test]
    fn valid_components_decode_exact_bytes() {
        let response = fixture("41 0C 1A F8 00 ff 7F");
        assert_eq!(response.a_value(), 26.0);
        assert_eq!(response.b_value(), 248.0);
        assert_eq!(response.c_value(), 0.0);
        assert_eq!(response.d_value(), 255.0);
        assert_eq!(response.e_value(), 127.0);

        let mode22 = fixture("62 F4 0D 2B");
        assert_eq!(mode22.a_value(), 43.0);
    }

    #[test]
    fn checked_component_distinguishes_zero_missing_header_and_malformed_bytes() {
        let response = fixture("62 F4 0D 00 ff");
        assert_eq!(response.checked_component(0), Ok(0));
        assert_eq!(response.checked_component(1), Ok(255));
        assert_eq!(
            response.checked_component(2),
            Err(PidPayloadError::InvalidLength)
        );
        assert_eq!(
            response.checked_component(usize::MAX),
            Err(PidPayloadError::InvalidLength)
        );
        assert_eq!(
            response.get_payload_components(),
            [b"00".to_vec(), b"ff".to_vec()]
        );
        assert_eq!(fixture("41  0C\t00 04").checked_component(1), Ok(4));
        assert_eq!(
            fixture("7F 01 22").checked_component(0),
            Err(PidPayloadError::UnexpectedHeader)
        );
        assert_eq!(
            fixture("41 0C 00 +1").checked_component(0),
            Err(PidPayloadError::InvalidHex)
        );
        assert_eq!(
            Response::no_data().checked_component(0),
            Err(PidPayloadError::Missing)
        );
        assert_eq!(
            Response::with_query_error(Error::ReplyIdleTimeout).checked_component(0),
            Err(PidPayloadError::Missing)
        );
    }

    #[test]
    fn all_byte_pairs_have_exactly_the_ascii_hex_domain() {
        for pair in 0..=u16::MAX {
            let bytes = pair.to_be_bytes();
            let expected = bytes
                .iter()
                .all(u8::is_ascii_hexdigit)
                .then(|| u8::from_str_radix(std::str::from_utf8(&bytes).unwrap(), 16).unwrap());
            assert_eq!(parse_hex_byte(&bytes), expected, "{bytes:?}");
        }
    }

    #[test]
    fn missing_component_is_not_reported_as_zero() {
        let response = fixture("41 0C 1A");
        assert_eq!(response.a_value(), 26.0);
        assert!(response.b_value().is_nan());
        assert!(Response::default().a_value().is_nan());
        assert!(fixture("NO DATA").a_value().is_nan());
    }

    #[test]
    fn hostile_tokens_never_panic_and_are_unavailable() {
        for payload in [
            "41 0C GG",
            "41 0C +1",
            "41 0C -1",
            "41 0C F",
            "41 0C 1FF",
            "41 0C é",
            "41 0Cé 12",
            "41é",
            "62 F4é",
        ] {
            let value = fixture(payload).a_value();
            assert!(value.is_nan(), "{payload:?} decoded to {value}");
        }
    }

    #[test]
    fn malformed_header_or_trailing_token_invalidates_every_component() {
        for payload in [
            "41 ZZ 00",
            "41x0C 00",
            "62 XX 00 00",
            "41 0C 00 GG",
            "41 0C 00 F",
            "41 0C 00 +1",
            "41 0C GG 00",
            "41 0C 00 é",
        ] {
            let response = fixture(payload);
            assert!(response.a_value().is_nan(), "{payload}");
            assert!(response.b_value().is_nan(), "{payload}");
            assert!(response.get_payload_components().is_empty(), "{payload}");
        }
    }

    #[test]
    fn unavailable_component_propagates_as_non_finite_measurement() {
        // Mirrors the two-byte formula used by several legacy PIDs.
        let response = fixture("41 0C 1A");
        let rpm = ((256.0 * response.a_value()) + response.b_value()) / 4.0;
        assert!(!rpm.is_finite());
    }
}
