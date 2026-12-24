// Synthetic regressions from OBDium #13, adapted to the typed frame boundary.
use super::*;

const PASSIVE: &str = concat!(
    "BO_ 123 Sensor: 2 Sender\r\n",
    " SG_ Reading : 7|16@0- (0.25,-2) [-100|100] \"°C\" Node,Other\r\n",
);

#[test]
fn caps_accept_the_last_valid_definition_and_reject_one_more() {
    use std::fmt::Write;
    let mut source = String::from(PASSIVE);
    for id in 0..4095 {
        writeln!(source, "BO_ {} Other: 1 ECU", 0x8000_0000u32 + id).unwrap();
    }
    assert!(parse_encoded(&source, 123).is_ok());
    source.push_str("BO_ 124 Extra: 1 ECU\n");
    assert!(matches!(
        parse_encoded(&source, 123),
        Err(DbcError::TooLarge)
    ));

    let mut source =
        String::from("BO_ 123 Sensor: 3 ECU\n SG_ Sel M : 0|12@1+ (1,0) [0|4095] \"\" ECU\n");
    for index in 0..4095 {
        writeln!(
            source,
            " SG_ S{index} m{index} : 16|8@1+ (1,0) [0|255] \"\" ECU"
        )
        .unwrap();
    }
    let sample = decode_dbc_signal(&source, "S4094", observed(&[0xfe, 0x0f, 17])).unwrap();
    assert_eq!(sample.raw, 17);
    source.push_str(" SG_ Last m4095 : 16|8@1+ (1,0) [0|255] \"\" ECU\n");
    assert!(matches!(
        parse_encoded(&source, 123),
        Err(DbcError::TooLarge)
    ));
}

#[test]
fn selected_definition_requires_matching_width_id_and_exact_length() {
    let message = parse_dbc_message(PASSIVE, CanId::Standard(123)).unwrap();
    assert_eq!(message.id(), CanId::Standard(123));
    assert_eq!(message.unit("Reading"), Some("°C"));
    let frame = observed(&[0xff, 0xf0]);
    let reading = message.decode("Reading", frame).unwrap();
    assert_eq!(reading.raw, -16);
    assert_eq!(reading.scaled, -6.0);
    for ecu in [CanId::Extended(123), CanId::Standard(124)] {
        assert_eq!(
            message.decode("Reading", CanFrame { ecu, ..frame }),
            Err(DbcError::WrongFrame)
        );
    }
    for data in [&[0xff][..], &[0xff, 0xf0, 0][..]] {
        assert_eq!(
            message.decode("Reading", observed(data)),
            Err(DbcError::Truncated)
        );
    }
    let zero = message.decode("Reading", observed(&[0, 8])).unwrap();
    assert_eq!(zero.scaled, 0.0);
    assert_eq!(zero.raw, 8);
}

#[test]
fn exact_unsigned_maximum_and_negative_minimum_survive_bit_extraction() {
    let source = "BO_ 123 Sensor: 8 ECU\n SG_ Value : 7|64@0+ (1,0) [0|0] \"\" Node";
    let frame = observed(&[0xff; 8]);
    assert_eq!(
        decode_dbc_signal(source, "Value", frame).unwrap().raw,
        i128::from(u64::MAX)
    );
    let signed = source.replace("@0+", "@0-");
    let minimum = observed(&[0x80, 0, 0, 0, 0, 0, 0, 0]);
    assert_eq!(
        decode_dbc_signal(&signed, "Value", minimum).unwrap().raw,
        i128::from(i64::MIN)
    );
    let overflow = source.replace("(1,0)", "(1e308,0)");
    assert_eq!(
        decode_dbc_signal(&overflow, "Value", frame),
        Err(DbcError::Scaling)
    );
}

#[test]
fn input_limits_and_invalid_ids_fail_before_using_a_record() {
    for ecu in [CanId::Standard(0x800), CanId::Extended(0x2000_0000)] {
        assert!(matches!(
            parse_dbc_message(PASSIVE, ecu),
            Err(DbcError::Layout)
        ));
    }
    for oversized in [
        " ".repeat(2 * 1024 * 1024 + 1),
        format!("{}{}", " ".repeat(4097), PASSIVE),
        format!("{PASSIVE}{}", "\n".repeat(65535)),
    ] {
        assert!(matches!(
            parse_encoded(&oversized, 123),
            Err(DbcError::TooLarge)
        ));
    }
    for invalid in [
        PASSIVE.replace("@0-", "@€"),
        PASSIVE.replace("0.25", "0"),
        PASSIVE.replace("-100|100", "3|1"),
        PASSIVE.replace("Node,Other", "Node,"),
        PASSIVE.replace("Reading", "Reading\0"),
        PASSIVE.replace("°C", &"X".repeat(65)),
        PASSIVE.replace("BO_ 123", "BO_ 536870912"),
        PASSIVE.replace("Reading", "Reading m1M"),
    ] {
        assert!(parse_encoded(&invalid, 123).is_err());
    }
}

#[test]
fn metadata_cannot_conceal_another_definition_or_alter_the_signal_format() {
    for invalid in [
        "VAL_ 123 Reading 0 \"ok\"; SIG_VALTYPE_ 123 Reading : 1;",
        "BA_ \"Name\" \"ok\" SG_MUL_VAL_ 123 Reading Selector 1-2;",
        "VAL_ 123 Reading 0 \"ok\" SIG_VALTYPE_ 123 Reading : 1;",
        "VAL_ 123 Reading 0 \"bad\\",
        "CM_ malformed \"header\";",
    ] {
        assert!(
            parse_encoded(&format!("{PASSIVE}{invalid}"), 123).is_err(),
            "{invalid}"
        );
    }
}

fn parse_encoded(source: &str, id: u32) -> Result<DbcMessage, DbcError> {
    parse_dbc_message(source, dbc_id(id)?)
}

fn decode_encoded(
    source: &str,
    id: u32,
    name: &str,
    data: &[u8],
) -> Result<DecodedSignal, DbcError> {
    decode_dbc_signal(
        source,
        name,
        CanFrame {
            ecu: dbc_id(id)?,
            data,
        },
    )
}

fn observed(data: &[u8]) -> CanFrame<'_> {
    CanFrame {
        ecu: CanId::Standard(123),
        data,
    }
}

#[test]
fn decodes_aligned_and_cross_byte_signals() {
    let little = decode_signal(&[0x34, 0x12], 0, 16, BitOrder::Intel, false, 0.5, -1.0)
        .expect("valid Intel");
    assert_eq!(little.raw, 0x1234);
    assert_eq!(little.scaled, 2329.0);
    let big = decode_signal(&[0x12, 0x34], 7, 16, BitOrder::Motorola, false, 1.0, 0.0)
        .expect("valid Motorola");
    assert_eq!(big.raw, 0x1234);
    let signed = decode_signal(&[0xf0, 0x0f], 4, 8, BitOrder::Intel, true, 1.0, 0.0)
        .expect("signed crossing");
    assert_eq!(signed.raw, -1);
    let cross = decode_signal(&[0x03, 0xa0], 1, 5, BitOrder::Motorola, false, 1.0, 0.0)
        .expect("Motorola crossing");
    assert_eq!(cross.raw, 29);
}

#[test]
fn rejects_invalid_layout_truncation_and_nonfinite_values() {
    assert!(matches!(
        decode_signal(&[0], 0, 0, BitOrder::Intel, false, 1.0, 0.0),
        Err(DbcError::Layout)
    ));
    assert!(matches!(
        decode_signal(&[0], 7, 2, BitOrder::Intel, false, 1.0, 0.0),
        Err(DbcError::Truncated)
    ));
    assert!(matches!(
        decode_signal(&[1], 0, 1, BitOrder::Intel, false, f64::NAN, 0.0),
        Err(DbcError::Scaling)
    ));
    let max =
        decode_signal(&[0xff; 8], 0, 64, BitOrder::Intel, true, 1.0, 0.0).expect("64-bit signed");
    assert_eq!(max.raw, -1);
}

#[test]
fn dbc_preview_rejects_ambiguous_and_unsupported_layouts() {
    let header = "BO_ 123 Example: 2 ECU\n";
    let signal = " SG_ Value : 0|16@1+ (0.5,-1) [0|100] \"\" ECU\n";
    let valid = format!("{header}{signal}");
    let result = decode_encoded(&valid, 123, "Value", &[0x34, 0x12]).expect("simple");
    assert_eq!(result.raw, 0x1234);
    assert_eq!(result.scaled, 2329.0);
    for dbc in [
        format!("{valid}{signal}"),
        format!("{valid}{header}{signal}"),
        valid.replace("Value :", "Value m1 :"),
        format!("{valid}SIG_VALTYPE_ 123 Value : 1;"),
        format!("{valid}SG_MUL_VAL_ 123 Value Switch 1-2;"),
        valid.replace("0|16", "8|16"),
        valid.replace("0.5", "NaN"),
    ] {
        assert!(decode_encoded(&dbc, 123, "Value", &[0x34, 0x12]).is_err());
    }
    assert!(decode_encoded(&valid, 0x8000_007b, "Value", &[0x34, 0x12]).is_err());
}

#[test]
fn dbc_preview_preserves_standard_and_extended_identity() {
    let dbc = concat!(
        "BO_ 123 Standard: 1 ECU\n",
        " SG_ Value : 0|8@1+ (1,0) [0|255] \"\" ECU\n",
        "BO_ 2147483771 Extended: 1 ECU\n",
        " SG_ Value : 0|8@1+ (2,0) [0|510] \"\" ECU\n",
        "BO_ 2684354559 MaxExtended: 1 ECU\n",
        " SG_ Value : 0|8@1+ (3,0) [0|765] \"\" ECU\n",
    );
    let standard = decode_encoded(dbc, 123, "Value", &[10]).expect("standard");
    let extended = decode_encoded(dbc, 0x8000_007b, "Value", &[10]).expect("extended");
    let maximum = decode_encoded(dbc, 0x9fff_ffff, "Value", &[10]).expect("maximum");
    assert_eq!(standard.scaled, 10.0);
    assert_eq!(extended.scaled, 20.0);
    assert_eq!(maximum.scaled, 30.0);
    for invalid in [0x800, 0x1fff_ffff, 0xa000_007b, 0xc000_007b, u32::MAX] {
        assert!(matches!(
            decode_encoded(dbc, invalid, "Value", &[10]),
            Err(DbcError::Layout)
        ));
    }
}

#[test]
fn dbc_preview_rejects_tab_separated_extended_metadata() {
    let dbc = concat!(
        "BO_ 2147483771 Extended: 1 ECU\n",
        " SG_ Value : 0|8@1+ (1,0) [0|255] \"\" ECU\n",
    );
    for metadata in [
        "SIG_VALTYPE_\t2147483771 Value : 1;",
        "SG_MUL_VAL_\t2147483771 Value Switch 1-2;",
    ] {
        let input = format!("{dbc}{metadata}");
        assert!(matches!(
            decode_encoded(&input, 0x8000_007b, "Value", &[10]),
            Err(DbcError::Syntax(_))
        ));
    }
    let unrelated = format!("{dbc}SIG_VALTYPE_\t123 Value : 1;");
    assert!(decode_encoded(&unrelated, 0x8000_007b, "Value", &[10]).is_ok());
}

#[test]
fn simple_multiplex_uses_raw_selector_and_rejects_inactive_signals() {
    let dbc = concat!(
        "BO_ 123 Example: 2 ECU\n",
        " SG_ First m1 : 8|8@1+ (2,0) [0|510] \"\" ECU\n",
        " SG_ Second m2 : 8|8@1+ (3,0) [0|765] \"\" ECU\n",
        " SG_ Selector M : 0|2@1+ (10,5) [5|35] \"\" ECU\n",
        " SG_ Common : 2|6@1+ (1,0) [0|63] \"\" ECU\n",
    );
    let first = decode_encoded(dbc, 123, "First", &[1, 0]).expect("active zero");
    assert_eq!(first.raw, 0);
    assert_eq!(first.scaled, 0.0);
    assert!(matches!(
        decode_encoded(dbc, 123, "Second", &[1, 0]),
        Err(DbcError::InactiveSignal)
    ));
    let second = decode_encoded(dbc, 123, "Second", &[2, 10]).expect("second branch");
    assert_eq!(second.scaled, 30.0);
    let selector = decode_encoded(dbc, 123, "Selector", &[1, 0]).expect("selector");
    assert_eq!(selector.scaled, 15.0);
    assert!(decode_encoded(dbc, 123, "Common", &[3, 0]).is_ok());
}

#[test]
fn simple_multiplex_rejects_missing_duplicate_and_unrepresentable_selectors() {
    let dbc = concat!(
        "BO_ 123 Example: 2 ECU\n",
        " SG_ Value m1 : 8|8@1+ (1,0) [0|255] \"\" ECU\n",
        " SG_ Selector M : 0|2@1+ (1,0) [0|3] \"\" ECU\n",
    );
    for invalid in [
        dbc.replace("Value m1", "Value m4"),
        dbc.replace("Selector M", "Selector"),
        dbc.replace("Selector M", "Selector m1M"),
        dbc.replace("0|2@1+", "0|2@1-"),
        format!("{dbc} SG_ Other M : 2|2@1+ (1,0) [0|3] \"\" ECU\n"),
        format!("{dbc}SG_MUL_VAL_ 123 Value Selector 1-2;"),
    ] {
        assert!(decode_encoded(&invalid, 123, "Value", &[1, 10]).is_err());
    }
}

#[test]
fn dbc_rejects_simultaneously_active_overlap_in_both_orders() {
    let dbc = concat!(
        "BO_ 123 Example: 2 ECU\n",
        " SG_ Selector M : 0|2@1+ (1,0) [0|3] \"\" ECU\n",
        " SG_ First m1 : 8|8@1+ (1,0) [0|255] \"\" ECU\n",
        " SG_ Second m2 : 8|8@1+ (1,0) [0|255] \"\" ECU\n",
    );
    assert!(decode_encoded(dbc, 123, "First", &[1, 10]).is_ok());
    let common = " SG_ Common : 15|8@0+ (1,0) [0|255] \"\" ECU\n";
    let same = " SG_ Other m1 : 12|4@1+ (1,0) [0|15] \"\" ECU\n";
    let before = dbc.replace(" SG_ Selector", &format!("{common} SG_ Selector"));
    for invalid in [
        format!("{dbc}{common}"),
        before,
        format!("{dbc}{same}"),
        dbc.replace("0|2@1+", "8|2@1+"),
    ] {
        assert!(matches!(
            decode_encoded(&invalid, 123, "First", &[1, 10]),
            Err(DbcError::SignalOverlap)
        ));
    }
}

#[test]
fn dbc_validates_inactive_and_unselected_signal_definitions() {
    let dbc = concat!(
        "BO_ 123 Example: 2 ECU\n",
        " SG_ Selector M : 0|2@1+ (1,0) [0|3] \"\" ECU\n",
        " SG_ First m1 : 8|8@1+ (1,0) [0|255] \"\" ECU\n",
        " SG_ Second m2 : 8|8@1+ (1,0) [0|255] \"\" ECU\n",
    );
    let bad_layout = dbc.replace("Second m2 : 8|8", "Second m2 : 12|8");
    assert!(matches!(
        decode_encoded(&bad_layout, 123, "First", &[1, 10]),
        Err(DbcError::Truncated)
    ));
    let bad_scale = dbc.replace("Second m2 : 8|8@1+ (1,0)", "Second m2 : 8|8@1+ (NaN,0)");
    assert!(matches!(
        decode_encoded(&bad_scale, 123, "First", &[1, 10]),
        Err(DbcError::Scaling)
    ));
}

#[test]
fn dbc_bit_ownership_handles_cross_byte_and_64_byte_boundaries() {
    let dbc = concat!(
        "BO_ 123 Example: 64 ECU\n",
        " SG_ First : 63|16@0+ (1,0) [0|65535] \"\" ECU\n",
        " SG_ Last : 511|1@1+ (1,0) [0|1] \"\" ECU\n",
    );
    let mut payload = [0; 64];
    payload[63] = 128;
    let last = decode_encoded(dbc, 123, "Last", &payload).expect("last bit");
    assert_eq!(last.raw, 1);
    let overlap = format!("{dbc} SG_ Other : 64|1@1+ (1,0) [0|1] \"\" ECU\n");
    assert!(matches!(
        decode_encoded(&overlap, 123, "Last", &payload),
        Err(DbcError::SignalOverlap)
    ));
    let outside = dbc.replace("511|1", "511|2");
    assert!(matches!(
        decode_encoded(&outside, 123, "Last", &payload),
        Err(DbcError::Truncated)
    ));
}

#[test]
fn parsed_dbc_message_reuses_definition_without_reusing_observations() {
    let dbc = concat!(
        "BO_ 123 Example: 2 ECU\n",
        " SG_ Selector M : 0|2@1+ (1,0) [0|3] \"\" ECU\n",
        " SG_ First m1 : 8|8@1+ (1,0) [0|255] \"\" ECU\n",
        " SG_ Second m2 : 8|8@1+ (2,0) [0|510] \"\" ECU\n",
    );
    let message = parse_encoded(dbc, 123).expect("valid definition");
    assert_eq!(
        message
            .decode("First", observed(&[1, 7]))
            .expect("first")
            .raw,
        7
    );
    assert_eq!(
        message
            .decode("First", observed(&[1, 0]))
            .expect("zero")
            .raw,
        0
    );
    assert!(matches!(
        message.decode("First", observed(&[2, 8])),
        Err(DbcError::InactiveSignal)
    ));
    assert_eq!(
        message
            .decode("Second", observed(&[2, 8]))
            .expect("second")
            .scaled,
        16.0
    );
    assert!(matches!(
        message.decode("Second", observed(&[2])),
        Err(DbcError::Truncated)
    ));
    assert!(message.decode("Unknown", observed(&[2, 8])).is_err());
}

#[test]
fn parsed_dbc_message_rejects_invalid_unobserved_definitions() {
    let dbc = concat!(
        "BO_ 123 Example: 1 ECU\n",
        " SG_ First : 0|8@1+ (1,0) [0|255] \"\" ECU\n",
        " SG_ Other : 7|1@1+ (1,0) [0|1] \"\" ECU\n",
    );
    assert!(matches!(
        parse_encoded(dbc, 123),
        Err(DbcError::SignalOverlap)
    ));
    let long_name = "X".repeat(129);
    let oversized =
        format!("BO_ 123 Example: 1 ECU\n SG_ {long_name} : 0|8@1+ (1,0) [0|255] \"\" ECU");
    assert!(matches!(
        parse_encoded(&oversized, 123),
        Err(DbcError::Layout)
    ));
}

#[test]
fn dbc_namespace_symbols_do_not_trigger_extended_metadata_errors() {
    let header = "VERSION \"\"\nNS_ :\n\tSIG_VALTYPE_\n\tBU_SG_REL_\n\tSG_MUL_VAL_\n\nBS_:\n";
    let frame = concat!(
        "BO_ 123 Example: 1 ECU\n",
        " SG_ Value : 0|8@1+ (1,0) [0|255] \"\" ECU\n",
    );
    let dbc = format!("{header}{frame}");
    let result = decode_encoded(&dbc, 123, "Value", &[42]).expect("namespace declarations");
    assert_eq!(result.raw, 42);
    for suffix in [
        "SIG_VALTYPE_ 123 Value : 1;",
        "SG_MUL_VAL_ 123 Value Selector 1-2;",
        "SIG_VALTYPE_",
        "NS_ :\nSG_MUL_VAL_",
    ] {
        assert!(decode_encoded(&format!("{dbc}{suffix}"), 123, "Value", &[42]).is_err());
    }
    let misplaced = format!("NS_:\nSIG_VALTYPE_ 123 Value : 1;\n{frame}");
    assert!(decode_encoded(&misplaced, 123, "Value", &[42]).is_err());
}

#[test]
fn dbc_multiline_comments_do_not_create_messages_or_metadata() {
    let dbc = concat!(
        "CM_ \"comment with a semicolon; and an escaped quote \\\"\n",
        "BO_ 123 Fake: 1 ECU\n",
        "SIG_VALTYPE_ 123 Fake : 1;\n",
        "NS_ :\n",
        "end\";\n",
        "BO_ 123 Real: 1 ECU\n",
        " SG_ Value : 0|8@1+ (1,0) [0|255] \"\" ECU\n",
        "CM_ BO_ 123 \"another comment\n",
        "SG_MUL_VAL_ 123 Value Selector 1-2;\n",
        "BO_ 123 Duplicate: 1 ECU\n",
        "end\";\n",
    );
    let sample = decode_encoded(dbc, 123, "Value", &[42]).expect("real definition");
    assert_eq!(sample.raw, 42);
    let actual_metadata = format!("{dbc}SIG_VALTYPE_ 123 Value : 1;");
    assert!(decode_encoded(&actual_metadata, 123, "Value", &[42]).is_err());
}

#[test]
fn dbc_rejects_unterminated_and_ambiguous_comments() {
    let dbc = concat!(
        "BO_ 123 Example: 1 ECU\n",
        " SG_ Value : 0|8@1+ (1,0) [0|255] \"\" ECU\n",
    );
    for suffix in [
        "CM_ \"never closed",
        "CM_ \"missing semicolon\"",
        "CM_ \"closed\"; SIG_VALTYPE_ 123 Value : 1;",
        "CM_ without_string;",
        "CM_ \"dangling escape\\",
    ] {
        let input = format!("{dbc}{suffix}");
        assert!(matches!(
            parse_encoded(&input, 123),
            Err(DbcError::Syntax(_))
        ));
    }
}

#[test]
fn dbc_comments_cannot_supply_missing_definitions() {
    let dbc = concat!("CM_ \"fake message\n", "BO_ 123 Fake: 1 ECU\n", "end\";\n",);
    assert!(matches!(parse_encoded(dbc, 123), Err(DbcError::Syntax(_))));
}

#[test]
fn dbc_rejects_multiline_non_comment_strings_before_decoding() {
    let frame = "BO_ 123 Real: 1 ECU\n SG_ Value : 0|8@1+ (1,0) [0|255] \"\" ECU\n";
    for prefix in [
        "VERSION \"open\n",
        "BA_ \"Name\" \"open\n",
        "VAL_ 456 Other 0 \"open\n",
        "BO_ 456 Other: 1 ECU\n SG_ Other : 0|8@1+ (1,0) [0|255] \"open\n",
    ] {
        let dbc = format!("{prefix}{frame}end\";\n");
        assert!(matches!(parse_encoded(&dbc, 123), Err(DbcError::Syntax(_))));
    }
}

#[test]
fn dbc_accepts_balanced_non_comment_strings_with_escapes() {
    let dbc = concat!(
        "VERSION \"quoted \\\"value\\\"\"\n",
        "BO_ 123 Real: 1 ECU\n",
        " SG_ Value : 0|8@1+ (1,0) [0|255] \"\" ECU\n",
        "VAL_ 123 Value 0 \"zero; \\\"quoted\\\"\" 1 \"one\";\n",
        "BA_ \"Name\" \"backslash \\\\\";\n",
    );
    let sample = decode_encoded(dbc, 123, "Value", &[0]).expect("balanced strings");
    assert_eq!(sample.raw, 0);
}

#[test]
fn reusable_and_one_shot_dbc_decoders_share_signal_name_limits() {
    let name = "X".repeat(128);
    let dbc = format!("BO_ 123 Example: 1 ECU\n SG_ {name} : 0|8@1+ (1,0) [0|255] \"\" ECU\n");
    let message = parse_encoded(&dbc, 123).expect("valid maximum-length name");
    assert_eq!(
        message
            .decode(&name, observed(&[42]))
            .expect("reusable")
            .raw,
        42
    );
    assert_eq!(
        decode_encoded(&dbc, 123, &name, &[42])
            .expect("one shot")
            .raw,
        42
    );
    let oversized = "X".repeat(129);
    for invalid in ["", oversized.as_str()] {
        assert!(matches!(
            message.decode(invalid, observed(&[42])),
            Err(DbcError::Layout)
        ));
        assert!(matches!(
            decode_encoded(&dbc, 123, invalid, &[42]),
            Err(DbcError::Layout)
        ));
        // Both entry points must reject invalid names before other work.
        assert!(matches!(
            message.decode(invalid, observed(&[])),
            Err(DbcError::Layout)
        ));
        assert!(matches!(
            decode_encoded("not a DBC", 123, invalid, &[]),
            Err(DbcError::Layout)
        ));
    }
    assert!(matches!(
        message.decode("unknown", observed(&[42])),
        Err(DbcError::Syntax(_))
    ));
}
