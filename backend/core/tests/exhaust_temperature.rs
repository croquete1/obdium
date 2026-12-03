use obdium::exhaust_temperature::decode_elm_exhaust_temperature_transaction;
use obdium::isotp::CanId;

#[test]
fn public_egt_decoder_keeps_multi_frame_can_source_identity() {
    let raw = "7E8 10 0B 41 78 01 01 90 00\r7E8 21 00 00 00 00 00";
    let readings = decode_elm_exhaust_temperature_transaction(0x78, raw)
        .expect("valid external call into the public core API");

    assert_eq!(readings.len(), 1);
    assert_eq!(readings[0].ecu, CanId::Standard(0x7E8));
    assert_eq!(readings[0].tenths_celsius[0], Some(0));
}
