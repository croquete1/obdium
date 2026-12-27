use super::*;
use crate::live_data::LivePid;
use crate::pid_support::EcuSource;
use crate::replay::parse_recording;
use crate::scalar::Unit;

const PROBE_WITH_MAF: &[u8] = b"7E8 06 41 00 00 01 00 01\r>";
const PROTOCOL: &[u8] = b"A6\r>";

#[test]
fn configured_maf_uses_same_operation_inventory_and_records_scale_evidence() {
    let mut adapter = NativeAdapter::new();
    let writes = adapter.obd.attach_scripted_port(&[
        PROBE_WITH_MAF,
        PROTOCOL,
        PROBE_WITH_MAF,
        PROTOCOL,
        b"7E8 06 41 20 00 00 00 01\r>",
        b"7E8 06 41 40 00 01 00 00\r>",
        PROTOCOL,
        b"7E8 06 41 50 64 00 00 00\r>",
        b"7E8 04 41 10 FF FF\r>",
    ]);
    adapter.probe_capabilities().expect("initial CAN probe");

    let (read, recording) = adapter.capture_read_for_transaction(77, |adapter| {
        adapter.read_can_configured_live(LivePid::MassAirFlow, || true)
    });
    let read = read.expect("configured MAF result");
    let row = &read.read().readings[0];
    assert_eq!(row.source, EcuSource::Can11(0x7E8));
    assert_eq!(row.value.value, 1000.0);
    assert_eq!(row.value.unit, Unit::GramsPerSecond);
    assert_eq!(
        read.evidence()[0].evidence,
        crate::live_data::LiveScaleEvidenceKind::ExplicitConfiguration([100, 0, 0, 0])
    );

    let recording = recording.expect("captured configured operation");
    let entries = parse_recording(recording.json_lines()).expect("valid JSONL recording");
    assert_eq!(entries.len(), 7);
    assert_eq!(entries[0]["request"], "0100");
    assert_eq!(entries[1]["request"], "AT DPN");
    assert_eq!(entries[2]["request"], "0120");
    assert_eq!(entries[3]["request"], "0140");
    assert_eq!(entries[4]["request"], "AT DPN");
    assert_eq!(entries[5]["request"], "0150");
    assert_eq!(entries[6]["request"], "0110");
    assert!(entries.iter().all(|entry| entry["transaction_id"] == 77));
    assert_eq!(
        writes(),
        b"ATZ\rATE0\rATL0\rATH1\rATSP0\r0100\rAT DPN\r0100\rAT DPN\r0120\r0140\rAT DPN\r0150\r0110\r"
    );
}

#[test]
fn configured_read_budget_expires_before_collection_without_extra_dispatch() {
    let mut adapter = NativeAdapter::new();
    let writes = adapter
        .obd
        .attach_scripted_port(&[PROBE_WITH_MAF, PROTOCOL]);
    adapter.probe_capabilities().expect("initial CAN probe");

    assert!(matches!(
        adapter.read_can_configured_live(LivePid::MassAirFlow, || false),
        Err(NativeReadError::Transport(Error::ReplyDeadlineExceeded))
    ));
    assert_eq!(writes(), b"ATZ\rATE0\rATL0\rATH1\rATSP0\r0100\rAT DPN\r");
}

#[test]
fn configured_read_preserves_explicit_no_data_as_a_live_read_error() {
    for no_data in [
        b"NO DATA\r>".as_slice(),
        b"SEARCHING...\rNO DATA\r>".as_slice(),
    ] {
        let mut adapter = NativeAdapter::new();
        let writes = adapter.obd.attach_scripted_port(&[
            PROBE_WITH_MAF,
            PROTOCOL,
            PROBE_WITH_MAF,
            PROTOCOL,
            b"7E8 06 41 20 00 00 00 01\r>",
            b"7E8 06 41 40 00 01 00 00\r>",
            PROTOCOL,
            b"7E8 06 41 50 64 00 00 00\r>",
            no_data,
        ]);
        adapter.probe_capabilities().expect("initial CAN probe");

        assert!(matches!(
            adapter.read_can_configured_live(LivePid::MassAirFlow, || true),
            Err(NativeReadError::Live(LiveReadError::NoData))
        ));
        assert_eq!(
            writes(),
            b"ATZ\rATE0\rATL0\rATH1\rATSP0\r0100\rAT DPN\r0100\rAT DPN\r0120\r0140\rAT DPN\r0150\r0110\r"
        );
    }
}
