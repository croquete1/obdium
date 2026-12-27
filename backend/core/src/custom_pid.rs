//! Explicit user-defined Mode 01 and Mode 22 reads with bounded formula evaluation.
//!
//! Definitions are user supplied and their source, meaning and scaling are
//! unverified. Mode 01 support comes only from the same-session PID inventory.
//! The service and request shape are fixed; callers cannot supply an adapter
//! command.

use crate::isotp::IsoTpError;
use crate::pid_support::{parse_probed_can_replies, EcuSource};
use crate::response::is_explicit_no_data;
use crate::scalar::Unit;
use std::str::FromStr;

const MAX_NAME_BYTES: usize = 64;
const MAX_SOURCE_BYTES: usize = 256;
const MAX_EQUATION_BYTES: usize = 128;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomPidDefinition {
    name: String,
    mode: CustomPidMode,
    identifier: u16,
    data_length: u8,
    equation: String,
    unit: Unit,
    source: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CustomPidMode {
    Mode01,
    Mode22,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CustomPidDefinitionError {
    #[error("name is empty, too long, or contains control characters")]
    Name,
    #[error("DID must contain exactly four hexadecimal digits")]
    Did,
    #[error("identifier must match the selected mode's hexadecimal width")]
    Identifier,
    #[error("data byte count must be between one and five")]
    DataLength,
    #[error("formula must use A through E and bounded arithmetic only")]
    Formula,
    #[error("unit is not supported")]
    Unit,
    #[error("source is empty, too long, or contains control characters")]
    Source,
}

impl CustomPidDefinition {
    pub fn new(
        name: &str,
        did: &str,
        data_length: u8,
        equation: &str,
        unit: &str,
        source: &str,
    ) -> Result<Self, CustomPidDefinitionError> {
        Self::new_for_mode(
            CustomPidMode::Mode22,
            name,
            did,
            data_length,
            equation,
            unit,
            source,
        )
        .map_err(|error| match error {
            CustomPidDefinitionError::Identifier => CustomPidDefinitionError::Did,
            other => other,
        })
    }

    pub fn new_for_mode(
        mode: CustomPidMode,
        name: &str,
        identifier: &str,
        data_length: u8,
        equation: &str,
        unit: &str,
        source: &str,
    ) -> Result<Self, CustomPidDefinitionError> {
        let name = bounded_text(name, MAX_NAME_BYTES).ok_or(CustomPidDefinitionError::Name)?;
        let identifier = parse_identifier(mode, identifier)?;
        if mode == CustomPidMode::Mode01 && identifier % 0x20 == 0 {
            return Err(CustomPidDefinitionError::Identifier);
        }
        if !(1..=5).contains(&data_length) {
            return Err(CustomPidDefinitionError::DataLength);
        }
        let equation = validate_equation(equation, data_length)?;
        let unit = Unit::from_str(unit).map_err(|_| CustomPidDefinitionError::Unit)?;
        if matches!(unit, Unit::Unknown | Unit::NoData) {
            return Err(CustomPidDefinitionError::Unit);
        }
        let source =
            bounded_text(source, MAX_SOURCE_BYTES).ok_or(CustomPidDefinitionError::Source)?;

        Ok(Self {
            name,
            mode,
            identifier,
            data_length,
            equation,
            unit,
            source,
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// Compatibility accessor. Use `identifier` for mode-independent code.
    pub fn did(&self) -> u16 {
        self.identifier
    }

    pub fn mode(&self) -> CustomPidMode {
        self.mode
    }

    pub fn identifier(&self) -> u16 {
        self.identifier
    }

    pub fn mode01_pid(&self) -> Option<u8> {
        if self.mode == CustomPidMode::Mode01 {
            u8::try_from(self.identifier).ok()
        } else {
            None
        }
    }

    pub fn data_length(&self) -> u8 {
        self.data_length
    }

    pub fn equation(&self) -> &str {
        &self.equation
    }

    pub fn unit(&self) -> Unit {
        self.unit
    }

    pub fn unit_label(&self) -> &'static str {
        if self.unit == Unit::Ratio {
            "ratio"
        } else {
            self.unit.as_str()
        }
    }

    pub fn source(&self) -> &str {
        &self.source
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomPidReadRequest {
    definition: CustomPidDefinition,
    expected_sources: Vec<EcuSource>,
}

impl CustomPidReadRequest {
    pub(crate) fn new(definition: CustomPidDefinition, expected_sources: Vec<EcuSource>) -> Self {
        Self {
            definition,
            expected_sources,
        }
    }

    pub(crate) fn definition(&self) -> &CustomPidDefinition {
        &self.definition
    }

    pub(crate) fn expected_sources(&self) -> &[EcuSource] {
        &self.expected_sources
    }
}

fn bounded_text(value: &str, max_bytes: usize) -> Option<String> {
    let trimmed = value.trim();
    (!trimmed.is_empty() && trimmed.len() <= max_bytes && !trimmed.chars().any(char::is_control))
        .then(|| trimmed.to_owned())
}

fn parse_identifier(mode: CustomPidMode, value: &str) -> Result<u16, CustomPidDefinitionError> {
    let expected_len = match mode {
        CustomPidMode::Mode01 => 2,
        CustomPidMode::Mode22 => 4,
    };
    if value.len() != expected_len || !value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(CustomPidDefinitionError::Identifier);
    }
    u16::from_str_radix(value, 16).map_err(|_| CustomPidDefinitionError::Identifier)
}

fn validate_equation(value: &str, data_length: u8) -> Result<String, CustomPidDefinitionError> {
    use evalexpr::{DefaultNumericTypes, Operator, Value};

    let equation = value.trim();
    if equation.is_empty()
        || equation.len() > MAX_EQUATION_BYTES
        || !equation.is_ascii()
        || !equation.bytes().all(|byte| {
            byte.is_ascii_whitespace()
                || byte.is_ascii_digit()
                || matches!(byte, b'A'..=b'E' | b'a'..=b'e' | b'.' | b'+' | b'-' | b'*' | b'/' | b'(' | b')')
        })
    {
        return Err(CustomPidDefinitionError::Formula);
    }

    let equation = equation.to_ascii_uppercase();
    let tree = evalexpr::build_operator_tree::<DefaultNumericTypes>(&equation)
        .map_err(|_| CustomPidDefinitionError::Formula)?;
    let mut has_variable = false;
    // Parsing can succeed with missing operands. Validate the complete tree
    // before allowing the definition to reach the diagnostic worker.
    for node in std::iter::once(&tree).chain(tree.iter()) {
        let operands = match node.operator() {
            Operator::RootNode | Operator::Neg => 1,
            Operator::Add | Operator::Sub | Operator::Mul | Operator::Div => 2,
            Operator::Const {
                value: Value::Int(_),
            } => 0,
            Operator::Const {
                value: Value::Float(value),
            } if value.is_finite() => 0,
            Operator::VariableIdentifierRead { identifier } => match identifier.as_bytes() {
                [byte @ b'A'..=b'E'] if *byte - b'A' < data_length => {
                    has_variable = true;
                    0
                }
                _ => return Err(CustomPidDefinitionError::Formula),
            },
            _ => return Err(CustomPidDefinitionError::Formula),
        };
        if node.children().len() != operands {
            return Err(CustomPidDefinitionError::Formula);
        }
    }
    if !has_variable {
        return Err(CustomPidDefinitionError::Formula);
    }

    Ok(equation)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CustomPidReadStatus {
    Observed,
    AdapterNoData,
    NoEcuReply,
}

/// User-defined measurement retains f64 independently of the legacy Scalar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CustomPidMeasurement {
    pub value: f64,
    pub unit: Unit,
}

#[derive(Debug)]
pub enum CustomPidEcuStatus {
    Value(CustomPidMeasurement),
    NegativeResponse { code: u8 },
}

#[derive(Debug)]
pub struct CustomPidEcuReply {
    pub source: EcuSource,
    pub status: CustomPidEcuStatus,
    /// Validated response bytes, including service and PID/DID or NRC.
    pub payload: Vec<u8>,
}

#[derive(Debug)]
pub struct CustomPidRead {
    pub definition: CustomPidDefinition,
    pub status: CustomPidReadStatus,
    pub replies: Vec<CustomPidEcuReply>,
    pub missing_sources: Vec<EcuSource>,
}

#[derive(Debug, thiserror::Error)]
pub enum CustomPidReadError {
    #[error("custom PID read requires at least one ECU from the current probe")]
    NoExpectedSources,
    #[error("Mode 01 custom PID reads require current, explicit support evidence")]
    SupportNotVerified,
    #[error("custom PID response failed CAN/ISO-TP validation: {0}")]
    Framing(#[from] IsoTpError),
    #[error("custom PID response came from an ECU outside the current probe: {0:?}")]
    UnexpectedSource(EcuSource),
    #[error("custom PID response contains a duplicate ECU: {0:?}")]
    DuplicateSource(EcuSource),
    #[error("custom diagnostic response is pending for ECU {0:?} without a final response")]
    ResponsePending(EcuSource),
    #[error("custom diagnostic response does not match the requested identifier")]
    InvalidResponse,
    #[error("custom PID formula does not match the returned data bytes")]
    InvalidPayload,
}

/// Expected sources come from the same session's explicit Mode 01 evidence.
/// Mode 22 callers use the current probe; Mode 01 callers use a completed
/// inventory and include only ECUs reporting support for the selected PID.
pub fn decode_custom_pid_response(
    raw: &str,
    definition: &CustomPidDefinition,
    expected_sources: &[EcuSource],
) -> Result<CustomPidRead, CustomPidReadError> {
    if expected_sources.is_empty() {
        return Err(CustomPidReadError::NoExpectedSources);
    }

    if is_explicit_no_data(raw) {
        return Ok(CustomPidRead {
            definition: definition.clone(),
            status: CustomPidReadStatus::AdapterNoData,
            replies: Vec::new(),
            missing_sources: expected_sources.to_vec(),
        });
    }
    if raw.trim().is_empty() {
        return Ok(CustomPidRead {
            definition: definition.clone(),
            status: CustomPidReadStatus::NoEcuReply,
            replies: Vec::new(),
            missing_sources: expected_sources.to_vec(),
        });
    }

    let mut replies = Vec::new();
    for reply in parse_probed_can_replies(
        raw,
        expected_sources,
        CustomPidReadError::Framing,
        CustomPidReadError::UnexpectedSource,
    )? {
        let source = EcuSource::from(reply.ecu);
        if replies
            .iter()
            .any(|existing: &CustomPidEcuReply| existing.source == source)
        {
            return Err(CustomPidReadError::DuplicateSource(source));
        }

        let payload = reply.payload.as_slice();
        let status = match (definition.mode(), payload) {
            (CustomPidMode::Mode01, [0x41, pid, data @ ..])
                if u16::from(*pid) == definition.identifier() =>
            {
                if data.len() != usize::from(definition.data_length()) {
                    return Err(CustomPidReadError::InvalidPayload);
                }
                CustomPidEcuStatus::Value(evaluate_equation(
                    definition.equation(),
                    definition.unit(),
                    data,
                )?)
            }
            (CustomPidMode::Mode22, [0x62, high, low, data @ ..])
                if u16::from_be_bytes([*high, *low]) == definition.identifier() =>
            {
                if data.len() != usize::from(definition.data_length()) {
                    return Err(CustomPidReadError::InvalidPayload);
                }
                CustomPidEcuStatus::Value(evaluate_equation(
                    definition.equation(),
                    definition.unit(),
                    data,
                )?)
            }
            (CustomPidMode::Mode01, [0x7F, 0x01, 0x78])
            | (CustomPidMode::Mode22, [0x7F, 0x22, 0x78]) => {
                return Err(CustomPidReadError::ResponsePending(source));
            }
            (CustomPidMode::Mode01, [0x7F, 0x01, code])
            | (CustomPidMode::Mode22, [0x7F, 0x22, code]) => {
                CustomPidEcuStatus::NegativeResponse { code: *code }
            }
            _ => return Err(CustomPidReadError::InvalidResponse),
        };
        replies.push(CustomPidEcuReply {
            source,
            status,
            payload: reply.payload,
        });
    }

    let missing_sources = expected_sources
        .iter()
        .copied()
        .filter(|source| !replies.iter().any(|reply| reply.source == *source))
        .collect::<Vec<_>>();
    let status = if replies.is_empty() {
        CustomPidReadStatus::NoEcuReply
    } else {
        CustomPidReadStatus::Observed
    };

    Ok(CustomPidRead {
        definition: definition.clone(),
        status,
        replies,
        missing_sources,
    })
}

fn evaluate_equation(
    equation: &str,
    unit: Unit,
    data: &[u8],
) -> Result<CustomPidMeasurement, CustomPidReadError> {
    use evalexpr::{
        eval_float_with_context, ContextWithMutableVariables, DefaultNumericTypes, HashMapContext,
        Value,
    };

    let mut context = HashMapContext::<DefaultNumericTypes>::new();
    for (index, variable) in ["A", "B", "C", "D", "E"].into_iter().enumerate() {
        let Some(byte) = data.get(index) else {
            break;
        };
        context
            .set_value(variable.into(), Value::from_float(f64::from(*byte)))
            .map_err(|_| CustomPidReadError::InvalidPayload)?;
    }

    let value = eval_float_with_context(equation, &context)
        .map_err(|_| CustomPidReadError::InvalidPayload)?;
    if !value.is_finite() {
        return Err(CustomPidReadError::InvalidPayload);
    }
    Ok(CustomPidMeasurement { value, unit })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn definition() -> CustomPidDefinition {
        CustomPidDefinition::new(
            "Oil temperature",
            "F40D",
            1,
            "A - 40",
            "°C",
            "Workshop manual p. 12",
        )
        .expect("valid user-defined Mode 22 PID")
    }

    #[test]
    fn definition_accepts_only_bounded_read_metadata() {
        let valid = definition();
        assert_eq!(valid.did(), 0xF40D);
        assert_eq!(valid.equation(), "A - 40");
        assert_eq!(valid.source(), "Workshop manual p. 12");
        assert_eq!(valid.unit_label(), "°C");

        for did in ["", "220F40D", "F4 0D", "GGGG", "F40D\n"] {
            assert!(matches!(
                CustomPidDefinition::new("valid", did, 1, "A", "RPM", "manual"),
                Err(CustomPidDefinitionError::Did)
            ));
        }
        assert!(matches!(
            CustomPidDefinition::new(
                &"x".repeat(MAX_NAME_BYTES + 1),
                "F40D",
                1,
                "A",
                "RPM",
                "manual"
            ),
            Err(CustomPidDefinitionError::Name)
        ));
        assert!(matches!(
            CustomPidDefinition::new("name", "F40D", 1, "A", "NoData", "manual"),
            Err(CustomPidDefinitionError::Unit)
        ));
        assert!(matches!(
            CustomPidDefinition::new("name", "F40D", 0, "A", "RPM", "manual"),
            Err(CustomPidDefinitionError::DataLength)
        ));
        assert!(matches!(
            CustomPidDefinition::new("name", "F40D", 1, "A", "RPM", "  "),
            Err(CustomPidDefinitionError::Source)
        ));
    }

    #[test]
    fn mode01_custom_pid_uses_one_byte_identifier_and_exact_response_header() {
        let definition = CustomPidDefinition::new_for_mode(
            CustomPidMode::Mode01,
            "Engine speed",
            "0c",
            2,
            "(A * 256 + B) / 4",
            "RPM",
            "SAE J1979",
        )
        .expect("valid Mode 01 definition");
        assert_eq!(definition.mode(), CustomPidMode::Mode01);
        assert_eq!(definition.identifier(), 0x0C);

        let read = decode_custom_pid_response(
            "7E8 04 41 0C 1A F8",
            &definition,
            &[EcuSource::Can11(0x7E8)],
        )
        .expect("valid Mode 01 response");
        assert!(matches!(
            &read.replies[0].status,
            CustomPidEcuStatus::Value(value) if value.value == 1726.0
        ));
        assert_eq!(read.replies[0].payload, [0x41, 0x0C, 0x1A, 0xF8]);

        for invalid in ["00", "20", "40", "80", "A0", "E0", "C", "00C", "0G", "010C"] {
            assert!(matches!(
                CustomPidDefinition::new_for_mode(
                    CustomPidMode::Mode01,
                    "Engine speed",
                    invalid,
                    2,
                    "A + B",
                    "RPM",
                    "SAE J1979",
                ),
                Err(CustomPidDefinitionError::Identifier)
            ));
        }
        assert!(matches!(
            decode_custom_pid_response(
                "7E8 04 41 0D 1A F8",
                &definition,
                &[EcuSource::Can11(0x7E8)],
            ),
            Err(CustomPidReadError::InvalidResponse)
        ));
        assert!(matches!(
            decode_custom_pid_response(
                "7E8 03 7F 01 31",
                &definition,
                &[EcuSource::Can11(0x7E8)],
            ),
            Ok(CustomPidRead { replies, .. })
                if matches!(
                    &replies[0].status,
                    CustomPidEcuStatus::NegativeResponse { code: 0x31 }
                )
        ));
        assert!(matches!(
            decode_custom_pid_response("7E8 03 7F 01 78", &definition, &[EcuSource::Can11(0x7E8)],),
            Err(CustomPidReadError::ResponsePending(EcuSource::Can11(0x7E8)))
        ));
    }

    #[test]
    fn formula_rejects_functions_commands_and_unbounded_input() {
        for equation in [
            "A + B",
            "AA + 1",
            "AB + A",
            "A(1)",
            "sqrt(A)",
            "A; 2201",
            "A^2",
            "F + A",
            "1.0",
            "A / 0.0 + 1e999",
        ] {
            assert!(
                matches!(
                    CustomPidDefinition::new("name", "F40D", 1, equation, "RPM", "manual"),
                    Err(CustomPidDefinitionError::Formula)
                ),
                "equation: {equation}"
            );
        }
        assert!(matches!(
            CustomPidDefinition::new(
                "name",
                "F40D",
                1,
                &format!("A{}", "+".repeat(MAX_EQUATION_BYTES)),
                "RPM",
                "manual"
            ),
            Err(CustomPidDefinitionError::Formula)
        ));
    }

    #[test]
    fn response_keeps_multiple_ecus_zero_values_negative_codes_and_missing_sources() {
        let expected = [
            EcuSource::Can11(0x7E8),
            EcuSource::Can11(0x7E9),
            EcuSource::Can11(0x7EA),
        ];
        let read = decode_custom_pid_response(
            "7E8 04 62 F4 0D 28\r7E9 03 7F 22 31\r",
            &definition(),
            &expected,
        )
        .expect("valid mixed ECU responses");

        assert_eq!(read.status, CustomPidReadStatus::Observed);
        assert_eq!(read.replies.len(), 2);
        assert_eq!(read.replies[0].source, expected[0]);
        assert!(
            matches!(&read.replies[0].status, CustomPidEcuStatus::Value(value) if value.value == 0.0)
        );
        assert_eq!(read.replies[0].payload, [0x62, 0xF4, 0x0D, 0x28]);
        assert_eq!(read.replies[1].source, expected[1]);
        assert!(matches!(
            read.replies[1].status,
            CustomPidEcuStatus::NegativeResponse { code: 0x31 }
        ));
        assert_eq!(read.missing_sources, [expected[2]]);
    }

    #[test]
    fn no_data_no_ecu_reply_and_mismatched_response_remain_distinct() {
        let expected = [EcuSource::Can11(0x7E8)];
        let no_data = decode_custom_pid_response("NO DATA", &definition(), &expected).unwrap();
        assert_eq!(no_data.status, CustomPidReadStatus::AdapterNoData);
        assert_eq!(no_data.missing_sources, expected);

        let no_reply = decode_custom_pid_response("", &definition(), &expected).unwrap();
        assert_eq!(no_reply.status, CustomPidReadStatus::NoEcuReply);
        assert_eq!(no_reply.missing_sources, expected);

        assert!(matches!(
            decode_custom_pid_response("7E8 04 62 F4 0C 28", &definition(), &expected),
            Err(CustomPidReadError::InvalidResponse)
        ));
    }

    #[test]
    fn response_pending_never_becomes_a_final_negative_result() {
        let expected = [EcuSource::Can11(0x7E8)];
        assert!(matches!(
            decode_custom_pid_response("7E8 03 7F 22 78", &definition(), &expected),
            Err(CustomPidReadError::ResponsePending(source)) if source == expected[0]
        ));
    }

    #[test]
    fn malformed_unexpected_and_ambiguous_replies_fail_the_whole_read() {
        let expected = [EcuSource::Can11(0x7E8)];
        for raw in [
            "7E8 04 62 F4 0D",                        // truncated positive reply
            "7E8 04 62 F4 0D GG",                     // malformed hex
            "7E8 04 7F 22 31 00",                     // malformed negative reply
            "7E9 04 62 F4 0D 28",                     // not in the current probe
            "7E8 04 62 F4 0D 28\r7E9 04 62 F4 0D 28", // mixed known and unknown ECU
        ] {
            assert!(
                decode_custom_pid_response(raw, &definition(), &expected).is_err(),
                "raw: {raw}"
            );
        }
        assert!(matches!(
            decode_custom_pid_response("7E8 04 62 F4 0D 28", &definition(), &[]),
            Err(CustomPidReadError::NoExpectedSources)
        ));
    }

    #[test]
    fn formula_byte_shortfall_and_non_finite_results_are_errors() {
        let two_byte =
            CustomPidDefinition::new("name", "F40D", 2, "A + B", "RPM", "manual").unwrap();
        let combined =
            CustomPidDefinition::new("name", "F40D", 2, "A * 256 + B", "RPM", "manual").unwrap();
        let decoded = decode_custom_pid_response(
            "7E8 05 62 F4 0D 01 02",
            &combined,
            &[EcuSource::Can11(0x7E8)],
        )
        .expect("valid two-byte formula");
        assert!(matches!(
            &decoded.replies[0].status,
            CustomPidEcuStatus::Value(value) if value.value == 258.0
        ));

        assert!(matches!(
            decode_custom_pid_response("7E8 04 62 F4 0D 28", &two_byte, &[EcuSource::Can11(0x7E8)]),
            Err(CustomPidReadError::InvalidPayload)
        ));
        let divide =
            CustomPidDefinition::new("name", "F40D", 2, "A / (B - B)", "RPM", "manual").unwrap();
        assert!(matches!(
            decode_custom_pid_response(
                "7E8 05 62 F4 0D 28 28",
                &divide,
                &[EcuSource::Can11(0x7E8)]
            ),
            Err(CustomPidReadError::InvalidPayload)
        ));
    }

    #[test]
    fn five_byte_formula_decodes_a_reassembled_classic_can_reply() {
        let definition = CustomPidDefinition::new(
            "Five byte value",
            "F40D",
            5,
            "A + B * 10 + C * 100 + D * 1000 + E * 10000",
            "RPM",
            "synthetic ISO-TP fixture",
        )
        .expect("valid five-byte definition");

        let read = decode_custom_pid_response(
            "7E8 10 08 62 F4 0D 01 02 03\r7E8 21 04 05",
            &definition,
            &[EcuSource::Can11(0x7E8)],
        )
        .expect("valid reassembled response");

        assert_eq!(read.replies[0].payload, [0x62, 0xF4, 0x0D, 1, 2, 3, 4, 5]);
        assert!(matches!(
            &read.replies[0].status,
            CustomPidEcuStatus::Value(value) if value.value == 54_321.0
        ));
    }

    #[test]
    fn incomplete_formulas_are_rejected_before_request_dispatch() {
        let define =
            |equation| CustomPidDefinition::new("name", "F40D", 2, equation, "RPM", "manual");
        assert!(define("-(A + B) / 2.0").is_ok());
        for equation in [
            "A +",
            "* A",
            "A / ()",
            "A + (B *)",
            "A + -",
            "A B",
            "() + A",
        ] {
            assert!(
                matches!(define(equation), Err(CustomPidDefinitionError::Formula)),
                "{equation}"
            );
        }
    }

    #[test]
    fn exact_variable_tokens_and_arithmetic_are_validated_at_definition_time() {
        let valid =
            CustomPidDefinition::new("name", "F40D", 2, "(a + B) / 2.0", "RPM", "manual").unwrap();
        assert_eq!(valid.equation(), "(A + B) / 2.0");
        for equation in ["AA", "AB + A", "A(1)", "A + C", "1E2"] {
            assert!(
                matches!(
                    CustomPidDefinition::new("name", "F40D", 2, equation, "RPM", "manual"),
                    Err(CustomPidDefinitionError::Formula)
                ),
                "{equation}"
            );
        }
    }

    #[test]
    fn adjacent_large_integers_remain_distinct_in_reassembled_replies() {
        let definition = CustomPidDefinition::new(
            "Counter",
            "F40D",
            5,
            "A*4294967296+B*16777216+C*65536+D*256+E",
            "ratio",
            "synthetic",
        )
        .unwrap();
        let expected = [EcuSource::Can11(0x7E8)];
        for (raw, value) in [
            ("7E8 10 08 62 F4 0D 01 00 00\r7E8 21 00 00", 4_294_967_296.0),
            ("7E8 10 08 62 F4 0D 01 00 00\r7E8 21 00 01", 4_294_967_297.0),
        ] {
            let read = decode_custom_pid_response(raw, &definition, &expected).unwrap();
            assert!(matches!(
                &read.replies[0].status,
                CustomPidEcuStatus::Value(measurement) if measurement.value == value
            ));
        }
    }

    #[test]
    fn large_finite_f64_result_is_preserved() {
        let definition = CustomPidDefinition::new(
            "name",
            "F40D",
            1,
            "A * 100000000000000000000000000000000000000.0",
            "RPM",
            "manual",
        )
        .unwrap();
        let read = decode_custom_pid_response(
            "7E8 04 62 F4 0D FF",
            &definition,
            &[EcuSource::Can11(0x7E8)],
        )
        .unwrap();
        assert!(matches!(
            &read.replies[0].status,
            CustomPidEcuStatus::Value(measurement)
                if measurement.value.is_finite() && measurement.value > f64::from(f32::MAX)
        ));
    }
}
