use obdium::aftertreatment::{
    decode_can_aftertreatment, decode_can_nox, AftertreatmentData, DefType, NoxLayout,
    NoxSensorReading,
};
use obdium::isotp::CanId;

#[test]
fn public_aftertreatment_decoder_preserves_ecu_and_raw_payload() {
    let readings = decode_can_aftertreatment(0x9B, "7E8 06 41 9B 3F 82 28 FF")
        .expect("valid external call into the public core API");

    assert_eq!(readings.len(), 1);
    assert_eq!(readings[0].ecu, CanId::Standard(0x7E8));
    assert_eq!(readings[0].pid, 0x9B);
    assert_eq!(readings[0].raw, [0x3F, 0x82, 0x28, 0xFF]);
    assert_eq!(
        readings[0].data,
        AftertreatmentData::DefSensor {
            fluid_type: Some(DefType::ProperMixture),
            concentration_quarter_percent: Some(130),
            temperature_celsius: Some(0),
            tank_level_raw: Some(255),
        }
    );
}

#[test]
fn public_nox_decoder_requires_profile_layout_and_keeps_no_result_distinct() {
    let raw = "7E8 10 0B 41 83 11 00 64 00\r7E8 21 C8 00 00 00 00";
    let readings = decode_can_nox(NoxLayout::NoResultUpperNibble, raw)
        .expect("verified layout must be selected by the caller");

    assert_eq!(readings.len(), 1);
    assert_eq!(readings[0].ecu, CanId::Standard(0x7E8));
    assert_eq!(readings[0].pid, 0x83);
    assert_eq!(readings[0].raw, [0x11, 0, 100, 0, 200, 0, 0, 0, 0]);
    assert_eq!(
        readings[0].data,
        AftertreatmentData::Nox {
            layout: NoxLayout::NoResultUpperNibble,
            sensors: [
                NoxSensorReading::NoResult,
                NoxSensorReading::Unsupported,
                NoxSensorReading::Unsupported,
                NoxSensorReading::Unsupported,
            ],
        }
    );
    assert!(decode_can_nox(NoxLayout::ReservedUpperNibble, raw).is_err());
}

#[test]
fn public_aftertreatment_decoder_accepts_only_complete_search_status_lines() {
    let valid = "7E8 06 41 9B 3F 82 28 FF";
    let decode = |raw: &str| decode_can_aftertreatment(0x9B, raw);
    assert_eq!(decode(&format!("SEARCHING...\r{valid}")), decode(valid));
    assert!(decode(&valid.replace("41 9B", "41 SEARCHING...9B")).is_err());
    assert!(decode(&format!("{valid}\rNO DATA")).is_err());
}

#[test]
fn public_diesel_decoders_distinguish_refusal_empty_and_adapter_failure() {
    use obdium::{
        aftertreatment::AftertreatmentError as E, isotp::IsoTpError, AdapterFailureKind,
        CanAdapterError,
    };
    let decode = |raw: &str| decode_can_aftertreatment(0x9B, raw);
    let nox = |raw: &str| decode_can_nox(NoxLayout::NoResultUpperNibble, raw);
    for (raw, expected) in [
        ("", E::Transport(IsoTpError::NoFrames)),
        ("SEARCHING...\rNO DATA", E::NoData),
        (
            "18DAF110 03 7F 01 22",
            E::NegativeResponse {
                ecu: CanId::Extended(0x18DAF110),
                code: 0x22,
            },
        ),
        ("7E8 03 7F 02 22", E::InvalidPayload(CanId::Standard(0x7E8))),
        (
            "7E8 04 7F 01 22 00",
            E::InvalidPayload(CanId::Standard(0x7E8)),
        ),
        (
            "7E8 06 41 9B 3F 82 28 FF\rBUFFER FULL",
            E::Adapter(CanAdapterError::Fault(AdapterFailureKind::BufferFull)),
        ),
        (
            "UNABLE TO CONNECT",
            E::Adapter(CanAdapterError::ProtocolUnavailable),
        ),
    ] {
        assert_eq!(decode(raw), Err(expected));
        assert_eq!(nox(raw), Err(expected));
    }
    assert_eq!(
        decode("7E8 06 41 9B 3F 82 28 FF\r7E9 03 7F 01 11"),
        Err(E::NegativeResponse {
            ecu: CanId::Standard(0x7E9),
            code: 0x11
        })
    );
}
