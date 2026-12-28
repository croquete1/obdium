use crate::{scalar::Unit, Command, Error, OBD};

#[test]
fn rpm_preserves_address_like_bytes_and_padding() {
    let mut obd = OBD::new();
    let writes = obd.attach_scripted_protocol(
        6,
        &[
            b"7E8 04 41 0C 7E 80\r>",
            b"7E8 04 41 0C 07 E8\r>",
            b"7E8 04 41 0C 1A F8 00 00 00\r>",
            b"7E8 04 41 0C 00 00\r>",
        ],
    );
    let init = writes().len();
    for rpm in [8096.0, 506.0, 1726.0, 0.0] {
        let reading = obd.rpm();
        assert_eq!(reading.unit, Unit::RPM, "expected {rpm}");
        assert_eq!(reading.value, rpm);
    }
    assert_eq!(&writes()[init..], b"010C\r010C\r010C\r010C\r");
}

#[test]
fn rpm_does_not_scale_truncated_or_ambiguous_frames() {
    for frame in [
        "7E8 05 41 0C 1A F8",   // declared length exceeds received bytes
        "7E8 03 41 0C 00 00",   // a padding byte cannot complete a reading
        "7E8 04 41 0C 00 00 D", // trailing half byte
        "7E8 04 41 0C 1 AF8",
        "7E8 04 41 0C 00 00\r7E9 04 41 0C 01 00",
        "7E8 04 41 0C 00 00\r7E9 10 08 41 0C 00 01 02 03",
        "7E7 04 41 0C 00 00",
        "18DAF110 04 41 0C 00 00",
    ] {
        let mut obd = OBD::new();
        let reply = format!("{frame}\r>");
        let writes = obd.attach_scripted_protocol(6, &[reply.as_bytes(), b"7E8 04 41 0C 00 04\r>"]);
        let init = writes().len();
        assert_eq!(obd.rpm().unit, Unit::NoData, "{frame:?}");
        let next = obd.rpm();
        assert_eq!(next.unit, Unit::RPM);
        assert_eq!(next.value, 1.0);
        assert_eq!(&writes()[init..], b"010C\r010C\r");
    }
}

#[test]
fn extended_headers_require_an_established_layout_and_keep_the_source() {
    for (protocol, frame) in [(0, "18DAF110"), (7, "18 DA F1 10")] {
        let mut obd = OBD::new();
        let reply = format!("{frame} 04 41 0C 7E 80\r>");
        let _writes = obd.attach_scripted_protocol(protocol, &[reply.as_bytes()]);
        let response = obd.query(Command::new_pid(b"010C"));
        assert_eq!(
            response.checked_pid_data::<2>(&[0x41, 0x0C]),
            Ok([0x7E, 0x80])
        );
        assert_eq!(
            response.responding_ecus(),
            [crate::isotp::CanId::Extended(0x18DAF110)]
        );
    }
}

#[test]
fn custom_equations_never_use_another_parameter_or_service() {
    for (command, frame) in [
        ("010D", "7E8 03 41 05 00"),
        ("010D", "7E8 04 62 F4 0D 00"),
        ("22F40D", "7E8 04 62 F4 0E 00"),
        ("22F40D", "7E8 04 62 F4 0D 01\r7E9 04 62 F4 0D 02"),
    ] {
        let mut obd = OBD::new();
        let reply = format!("{frame}\r>");
        let _writes = obd.attach_scripted_port(&[reply.as_bytes()]);
        let response = obd.query(Command::new_arb(command));
        assert!(
            obd.calculate_dynamic_equation("A * 1.0", "RPM", &response)
                .is_err(),
            "{command}: {frame}"
        );
        assert!(response.query_error().is_some());
        assert!(response.get_payload().is_none());
    }
}

#[test]
fn direct_pid_receive_is_bound_to_the_command_actually_sent() {
    let mut obd = OBD::new();
    let _writes = obd.attach_scripted_port(&[b"7E8 03 41 05 00\r>", b"7E8 03 41 0D 00\r>"]);
    obd.send_command(&mut Command::new_pid(b"010D")).unwrap();
    assert!(matches!(
        obd.get_pid_response(),
        Err(Error::InvalidResponse)
    ));
    obd.send_command(&mut Command::new_pid(b"010D")).unwrap();
    let valid = obd.get_pid_response().unwrap();
    assert_eq!(valid.checked_pid_data::<1>(&[0x41, 0x0D]), Ok([0]));
}

#[test]
fn every_two_byte_value_survives_the_can_projection() {
    use super::{parameter::Parameter, PidAddressing};

    let context = PidAddressing::default();
    for raw in 0..=u16::MAX {
        let [a, b] = raw.to_be_bytes();
        let reply = format!("7E8 04 41 0C {a:02X} {b:02X}");
        let result = Parameter::Mode01(0x0C).decode(&reply, &context).unwrap();
        assert_eq!(result.checked_pid_data::<2>(&[0x41, 0x0C]), Ok([a, b]));
        assert_eq!(result.a_value(), f32::from(a));
        assert_eq!(result.b_value(), f32::from(b));
    }
}

#[test]
fn invalid_ascii_and_non_ascii_tokens_cannot_realign_the_payload() {
    use super::{parameter::Parameter, PidAddressing};

    let context = PidAddressing::default();
    let frame = "7E8 04 41 0C 00 FF";
    for (index, original) in frame.char_indices() {
        for byte in u8::MIN..=u8::MAX {
            let mutant = char::from(byte);
            if (original == ' ' && mutant.is_ascii_whitespace())
                || (original != ' ' && mutant.is_ascii_hexdigit())
            {
                continue;
            }
            let mut mutated = frame.to_owned();
            mutated.replace_range(index..=index, &mutant.to_string());
            assert!(
                Parameter::Mode01(0x0C).decode(&mutated, &context).is_err(),
                "{mutated:?}"
            );
        }
    }
}

#[test]
fn pid00_evidence_belongs_only_to_the_pending_parameter() {
    let mut obd = OBD::new();
    let writes = obd.attach_scripted_port(&[
        b"7E8 06 41 00 00 18 00 00\r>",
        b"A6\r>",
        b"7E9 04 41 0C 00 04\r>",
        b"7E9 04 41 0C 00 08\r>",
    ]);
    let init = writes().len();
    obd.refresh_current_pid00().unwrap();
    let first = obd.query(Command::new_pid(b"010C"));
    assert!(matches!(
        first.query_error(),
        Some(Error::PidAddress(crate::PidAddressError::UnexpectedEcu(
            crate::pid_support::EcuSource::Can11(0x7E9)
        )))
    ));
    assert!(first.get_payload().is_none());
    assert!(obd.current_pid00().is_none());
    let second = obd.rpm();
    assert_eq!(second.unit, Unit::RPM);
    assert_eq!(second.value, 2.0);
    assert_eq!(&writes()[init..], b"0100\rAT DPN\r010C\r010C\r");
}

#[test]
fn unsupported_parameter_does_not_consume_a_reply_or_the_probe() {
    let mut obd = OBD::new();
    let writes = obd.attach_scripted_port(&[
        b"7E8 06 41 00 00 08 00 00\r>",
        b"A6\r>",
        b"7E8 03 41 0D 00\r>",
    ]);
    let init = writes().len();
    obd.refresh_current_pid00().unwrap();
    let invalid = obd.query(Command::new_pid(b"010C"));
    assert!(matches!(
        invalid.query_error(),
        Some(Error::PidAddress(crate::PidAddressError::UnsupportedPid(
            0x0C
        )))
    ));
    assert_eq!(&writes()[init..], b"0100\rAT DPN\r");
    assert!(obd.current_pid00().is_some());
    let next = obd.query(Command::new_pid(b"010D"));
    assert_eq!(next.checked_pid_data::<1>(&[0x41, 0x0D]), Ok([0]));
    assert_eq!(&writes()[init..], b"0100\rAT DPN\r010D\r");
}

#[test]
fn reassembly_keeps_data_but_discards_transport_padding_for_mode22() {
    let mut obd = OBD::new();
    let writes = obd.attach_scripted_protocol(
        6,
        &[
            b"7E8 10 08 62 F4 0D 00 7E 80\r7E8 21 01 02 FF FF FF FF FF\r>",
            b"7E8 10 08 62 F4 0D 00 7E 80\r7E8 22 01 02\r>",
            b"7E8 03 7F 22 31\r>",
            b"7E8 03 7F 01 31\r>",
        ],
    );
    let init = writes().len();
    let mut read = || obd.query(Command::new_mode22(0xF40D));
    let valid = read();
    assert_eq!(
        valid.checked_pid_data::<5>(&[0x62, 0xF4, 0x0D]),
        Ok([0, 0x7E, 0x80, 1, 2])
    );
    assert_eq!(
        valid.responding_ecus(),
        [crate::isotp::CanId::Standard(0x7E8)]
    );
    assert!(read().query_error().is_some());
    let nrc = read();
    assert_eq!(nrc.get_payload().as_deref(), Some("7F 22 31"));
    assert!(nrc.a_value().is_nan());
    assert!(read().query_error().is_some());
    assert_eq!(&writes()[init..], b"22F40D\r22F40D\r22F40D\r22F40D\r");
}

#[test]
fn one_scalar_cannot_stand_in_for_missing_or_multiple_expected_sources() {
    for (reply, partial) in [
        (b"7E8 04 41 0C 00 04\r>".as_slice(), true),
        (b"7E8 04 41 0C 00 04\r7E9 04 41 0C 00 08\r>", false),
    ] {
        let mut obd = OBD::new();
        let writes = obd.attach_scripted_port(&[
            b"7E8 06 41 00 00 10 00 00\r7E9 06 41 00 00 10 00 00\r>",
            b"A6\r>",
            reply,
            b"7E8 04 41 0C 00 04\r>",
        ]);
        let init = writes().len();
        obd.refresh_current_pid00().unwrap();
        let result = obd.query(Command::new_pid(b"010C"));
        assert!(matches!(
            (partial, result.query_error()),
            (true, Some(Error::IncompletePidResponders))
                | (false, Some(Error::MultiplePidResponders))
        ));
        assert!(result.get_payload().is_none());
        assert_eq!(obd.rpm().value, 1.0);
        assert_eq!(&writes()[init..], b"0100\rAT DPN\r010C\r010C\r");
    }
}

#[test]
fn known_pid_widths_are_checked_before_a_custom_formula_runs() {
    for (command, frame) in [
        ("010C", "7E8 03 41 0C 01"),
        ("010D", "7E8 04 41 0D 00 01"),
        ("0101", "7E8 03 41 01 00"),
        ("0163", "7E8 03 41 63 00"),
        ("0106", "7E8 05 41 06 00 01 02"),
    ] {
        let mut obd = OBD::new();
        let reply = format!("{frame}\r>");
        let _writes = obd.attach_scripted_port(&[reply.as_bytes()]);
        let response = obd.query(Command::new_arb(command));
        assert!(
            obd.calculate_dynamic_equation("A * 1.0", "RPM", &response)
                .is_err(),
            "{command}: {frame}"
        );
    }
}

#[test]
fn split_extended_frames_need_can29_and_command_binding_survives_rejection() {
    let mut obd = OBD::new();
    let writes =
        obd.attach_scripted_port(&[b"18 DA F1 10 04 41 0C 07 E8\r>", b"7E8 04 41 0C 07 E8\r>"]);
    let init = writes().len();
    assert!(matches!(
        obd.query(Command::new_pid(b"010C")).query_error(),
        Some(Error::InvalidResponse)
    ));
    obd.send_command(&mut Command::new_pid(b"010C")).unwrap();
    assert!(matches!(
        obd.send_command(&mut Command::new_pid(b"010D")),
        Err(Error::ReplyPending)
    ));
    let response = obd.get_pid_response().unwrap();
    assert_eq!(response.checked_pid_data::<2>(&[0x41, 0x0C]), Ok([7, 0xE8]));
    assert_eq!(&writes()[init..], b"010C\r010C\r");
}

#[test]
fn mode09_keeps_its_own_identifier_and_is_never_a_formula_measurement() {
    let mut obd = OBD::new();
    let writes = obd.attach_scripted_port(&[
        b"7E8 06 41 00 00 00 00 00\r>",
        b"A6\r>",
        b"7E8 03 49 01 00\r>",
        b"7E8 03 49 03 00\r>",
        b"7E8 03 7F 01 22\r>",
        b"7E8 03 7F 09 22\r>",
    ]);
    let init = writes().len();
    obd.refresh_current_pid00().unwrap();
    let first = obd.query(Command::new_pid(b"0901"));
    assert_eq!(first.checked_pid_data::<1>(&[0x49, 1]), Ok([0]));
    assert_eq!(
        first.checked_component(0),
        Err(crate::response::PidPayloadError::UnexpectedHeader)
    );
    assert!(obd
        .calculate_dynamic_equation("A * 1.0", "RPM", &first)
        .is_err());
    for _ in 0..2 {
        assert!(matches!(
            obd.query(Command::new_pid(b"0901")).query_error(),
            Some(Error::InvalidResponse)
        ));
    }
    let negative = obd.query(Command::new_pid(b"0901"));
    assert_eq!(negative.get_payload().as_deref(), Some("7F 09 22"));
    assert_eq!(&writes()[init..], b"0100\rAT DPN\r0901\r0901\r0901\r0901\r");
}

#[test]
fn addressed_reads_reject_command_mismatch_before_io_and_an_incomplete_set_after_io() {
    use super::AddressedPidReadError;
    let mut obd = OBD::new();
    let writes = obd.attach_scripted_port(&[
        b"7E8 06 41 00 00 01 00 00\r7E9 06 41 00 00 01 00 00\r>",
        b"A6\r>",
        b"7E8 04 41 10 00 00\r>",
        b"7E8 04 41 10 00 00\r>",
    ]);
    let init = writes().len();
    obd.refresh_current_pid00().unwrap();
    assert!(matches!(
        obd.read_addressed_pid_data_checked::<2>(0x10, b"010C"),
        Err(AddressedPidReadError::InvalidPayload)
    ));
    assert!(matches!(
        obd.read_addressed_pid_data_checked::<2>(0x10, b"0110"),
        Err(AddressedPidReadError::IncompleteResponders)
    ));
    assert_eq!(
        obd.read_addressed_pid_data_checked::<2>(0x10, b"0110")
            .unwrap(),
        [0, 0]
    );
    assert_eq!(&writes()[init..], b"0100\rAT DPN\r0110\r0110\r");
}

#[test]
fn terminal_trouble_code_queries_keep_raw_replies_separate_from_pid_values() {
    use crate::isotp::CanId;
    for (command, frame, source) in [
        ("03", "7E8 04 43 01 14 3C", CanId::Standard(0x7E8)),
        ("07", "7E9 02 47 00", CanId::Standard(0x7E9)),
        ("0A", "7EA 04 4A 01 01 33", CanId::Standard(0x7EA)),
    ] {
        let mut obd = OBD::new();
        let reply = format!("{frame}\r>");
        let writes = obd.attach_scripted_protocol(6, &[reply.as_bytes()]);
        let init = writes().len();
        obd.send_command(&mut Command::new_arb(command)).unwrap();
        let response = obd.get_pid_response().unwrap();
        assert_eq!(response.raw_response().unwrap().trim_ascii(), frame);
        assert_eq!(response.responding_ecus(), [source]);
        assert_eq!(response.get_payload(), None);
        assert!(response.checked_component(0).is_err());
        assert_eq!(&writes()[init..], format!("{command}\r").as_bytes());
    }
}

#[test]
fn terminal_trouble_code_queries_preserve_multiple_ecus_and_ignore_pid_support() {
    use crate::isotp::CanId;
    let mut obd = OBD::new();
    let writes = obd.attach_scripted_port(&[
        b"7E8 06 41 00 00 00 00 00\r>",
        b"A6\r>",
        b"7E8 10 0A 43 04 14 3C 03 00\r7E9 04 43 01 C1 00\r7E8 21 43 4A 01 01\r>",
    ]);
    let init = writes().len();
    obd.refresh_current_pid00().unwrap();
    obd.send_command(&mut Command::new_arb("03")).unwrap();
    let response = obd.get_pid_response().unwrap();
    assert_eq!(response.responding_ecus().len(), 2);
    for id in [0x7E8, 0x7E9] {
        assert!(response.responding_ecus().contains(&CanId::Standard(id)));
    }
    assert_eq!(
        response.raw_response().unwrap().trim_ascii(),
        "7E8 10 0A 43 04 14 3C 03 00\n7E9 04 43 01 C1 00\n7E8 21 43 4A 01 01"
    );
    assert_eq!(response.get_payload(), None);
    assert_eq!(&writes()[init..], b"0100\rAT DPN\r03\r");
}

#[test]
fn terminal_trouble_code_queries_require_the_matching_service_and_addressing() {
    use crate::{dtc_transaction::DtcTransactionError, isotp::CanId};
    for (reply, expected) in [
        ("7E8 02 47 00", "wrong service"),
        ("7E8 04 43 02 14 3C", "bad count"),
        ("7E8 03 7F 03 22", "negative"),
        ("7E8 02 43 00\r7E9 03 7F 03 22", "mixed"),
        ("7E8 02 43 00\r7E9 10 08 43 03 12 34", "truncated"),
        ("7E7 02 43 00", "wrong address"),
        ("18DAF110 02 43 00", "wrong address"),
        ("NO DATA", "no data"),
    ] {
        let mut obd = OBD::new();
        let reply = format!("{reply}\r>");
        let writes = obd.attach_scripted_protocol(6, &[reply.as_bytes(), b"7E8 04 41 0C 00 04\r>"]);
        let init = writes().len();
        obd.send_command(&mut Command::new_arb("03")).unwrap();
        let error = obd.get_pid_response().unwrap_err();
        match (expected, &error) {
            ("negative", Error::DtcResponse(detail)) => assert!(matches!(
                **detail,
                DtcTransactionError::NegativeResponse {
                    ecu: CanId::Standard(0x7E8),
                    service: 3,
                    code: 0x22
                }
            )),
            ("mixed", Error::DtcResponse(detail)) => assert!(matches!(detail.as_ref(),
                DtcTransactionError::MultipleResponses { service:3, refusals, positives }
                if refusals == &[(CanId::Standard(0x7E9),0x22)] && positives == &[CanId::Standard(0x7E8)])),
            ("wrong service", Error::DtcResponse(detail)) => assert!(matches!(
                **detail,
                DtcTransactionError::UnexpectedService {
                    expected: 0x43,
                    actual: 0x47,
                    ..
                }
            )),
            ("bad count", Error::DtcResponse(detail)) => {
                assert!(matches!(**detail, DtcTransactionError::Payload { .. }))
            }
            ("wrong address", Error::PidAddress(_))
            | ("truncated", Error::InvalidResponse)
            | ("no data", Error::NoData) => {}
            _ => panic!("unexpected result for {expected}: {error:?}"),
        }
        let next = obd.rpm();
        assert_eq!(next.unit, Unit::RPM);
        assert_eq!(next.value, 1.0);
        assert_eq!(&writes()[init..], b"03\r010C\r");
    }
}

#[test]
fn terminal_trouble_code_queries_accept_verified_extended_headers_only_for_dtc_services() {
    let mut obd = OBD::new();
    let reply: &[u8] = b"18 DA F1 10 02 4A 00\r>";
    let writes = obd.attach_scripted_protocol(7, &[reply, reply]);
    let init = writes().len();
    obd.send_command(&mut Command::new_arb("0A")).unwrap();
    let response = obd.get_pid_response().unwrap();
    assert_eq!(
        response.responding_ecus(),
        [crate::isotp::CanId::Extended(0x18DAF110)]
    );
    assert_eq!(response.get_payload(), None);
    obd.send_command(&mut Command::new_arb("ATI")).unwrap();
    assert!(matches!(
        obd.get_pid_response(),
        Err(Error::InvalidResponse)
    ));
    assert_eq!(&writes()[init..], b"0A\rATI\r");
}
