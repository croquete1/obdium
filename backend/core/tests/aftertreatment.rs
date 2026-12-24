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
