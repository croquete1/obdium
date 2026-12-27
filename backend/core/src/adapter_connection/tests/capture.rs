use super::*;
use crate::diagnostic_worker::{
    DiagnosticDelivery, DiagnosticRequest as Request, DiagnosticResult as ResultKind,
    DiagnosticWorker,
};
use crate::replay::{export_legacy_array, RecordedFrameBody, ReplayEntry};
use std::time::{Duration, Instant};

use crate::replay::parse_recording;

#[test]
fn recorded_probe_keeps_both_ecus_and_the_protocol_in_order() {
    let mut adapter = NativeAdapter::new();
    let written = adapter.obd.attach_scripted_port(&[
        b"7E8 06 41 00 80 10 00 00\r7E9 06 41 00 80 08 00 00\r>",
        b"A6\r>",
    ]);
    let (sources, read) = adapter
        .capture_read(|adapter| adapter.probe_capabilities().map(|probe| probe.ecus().len()));
    assert_eq!(sources.unwrap(), 2);
    let read = read.unwrap();
    assert_eq!(read.entry_count(), 2);
    let bytes = read.json_lines();
    assert_eq!(bytes.last(), Some(&b'\n'));
    assert!(!format!("{read:?}").contains("7E9"));
    assert_eq!(written(), b"ATZ\rATE0\rATL0\rATH1\rATSP0\r0100\rAT DPN\r");
    let entries = parse_recording(bytes).unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0]["request"], "0100");
    assert_eq!(entries[0]["request_type"], "PIDCommand");
    assert_eq!(
        entries[0]["response"],
        "7E8 06 41 00 80 10 00 00\r7E9 06 41 00 80 08 00 00\r"
    );
    assert_eq!(entries[1]["request"], "AT DPN");
    assert_eq!(entries[1]["request_type"], "ATCommand");
    assert_eq!(entries[1]["response"], "A6\r");
}

const PROBE: &[u8] = b"7E8 06 41 00 80 10 00 00\r>";
const PROTOCOL: &[u8] = b"A6\r>";

fn submit(worker: &mut DiagnosticWorker, request: Request, record: bool) -> DiagnosticDelivery {
    let sequence = if record {
        worker.submit_with_recording(request, true)
    } else {
        worker.submit(request)
    }
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(delivery) = worker.poll_with_recording().unwrap() {
            assert_eq!(delivery.completion.sequence, sequence);
            return delivery;
        }
        assert!(Instant::now() < deadline, "scripted worker did not reply");
        std::thread::yield_now();
    }
}

#[test]
fn capture_is_per_request_and_distinguishes_zero_status_and_no_data() {
    let mut adapter = NativeAdapter::new();
    let written = adapter.obd.attach_scripted_port(&[
        PROBE,
        PROTOCOL,
        b"7E8 04 41 0C 00 00\r>",
        b"NO DATA\r>",
        b"7E8 02 47 00\r>",
        b"7E8 02 4A 00\r>",
    ]);
    let mut worker = DiagnosticWorker::spawn_for_adapter(move |_| adapter).unwrap();
    let probe = submit(&mut worker, Request::Probe, false);
    assert!(matches!(probe.completion.result, ResultKind::Probe(Ok(_))));
    assert!(probe.recording.is_none());
    for (request, command, kind, expected) in [
        (
            Request::ReadLive(LivePid::EngineSpeed),
            "010C",
            "PIDCommand",
            "7E8 04 41 0C 00 00\r",
        ),
        (Request::ReadReadiness, "0101", "PIDCommand", "NO DATA\r"),
        (
            Request::ReadDtcs(DtcService::Pending),
            "07",
            "ServiceQuery",
            "7E8 02 47 00\r",
        ),
    ] {
        let reply = submit(&mut worker, request, true);
        let recording = reply.recording.expect("captured read");
        let entries = parse_recording(recording.json_lines()).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0]["request"], command);
        assert_eq!(entries[0]["request_type"], kind);
        assert_eq!(entries[0]["response"], expected);
        let legacy = export_legacy_array(recording.json_lines()).unwrap();
        assert_eq!(parse_recording(&legacy).unwrap(), entries);
    }
    let last = submit(&mut worker, Request::ReadDtcs(DtcService::Permanent), false);
    assert!(matches!(last.completion.result, ResultKind::Dtcs(Ok(_))));
    assert!(last.recording.is_none());
    assert_eq!(
        written(),
        b"ATZ\rATE0\rATL0\rATH1\rATSP0\r0100\rAT DPN\r010C\r0101\r07\r0A\r"
    );
}

#[test]
fn typed_frame_round_trips_as_offline_data_without_dispatch_authority() {
    let mut adapter = NativeAdapter::new();
    let written = adapter.obd.attach_scripted_port(&[
        PROBE,
        PROTOCOL,
        b"7E8 07 42 00 00 40 08 00 00\r>",
        b"7E8 05 42 02 00 03 10\r>",
        b"7E8 04 42 0D 00 00\r>",
        PROTOCOL,
    ]);
    let mut worker = DiagnosticWorker::spawn_for_adapter(move |_| adapter).unwrap();
    let probe = submit(&mut worker, Request::Probe, true);
    assert_eq!(probe.recording.unwrap().entry_count(), 2);
    let response = submit(
        &mut worker,
        Request::ReadFrame(Some(LivePid::VehicleSpeed)),
        true,
    );
    assert!(matches!(
        response.completion.result,
        ResultKind::Frame(Ok(_))
    ));
    let batch = response.recording.unwrap();
    let entries = parse_recording(batch.json_lines()).unwrap();
    assert_eq!(batch.entry_count(), 4);
    assert_eq!(entries.len(), 4);
    assert_eq!(entries[3]["request"], "AT DPN");
    for (value, (request, payload)) in entries[..3].iter().zip([
        ("020000", "7E8 07 42 00 00 40 08 00 00"),
        ("020200", "7E8 05 42 02 00 03 10"),
        ("020D00", "7E8 04 42 0D 00 00"),
    ]) {
        let entry: ReplayEntry = serde_json::from_value(value.clone()).unwrap();
        assert!(entry.is_arbitrary());
        assert_eq!(entry.request, request);
        assert!(!Command::new_arb(request).allowed_for_dispatch());
        assert!(
            matches!(entry.recorded_frame_body().unwrap(), RecordedFrameBody::Payload(body) if body == payload)
        );
    }
    assert_eq!(
        written(),
        b"ATZ\rATE0\rATL0\rATH1\rATSP0\r0100\rAT DPN\r020000\r020200\r020D00\rAT DPN\r"
    );
}

#[test]
fn identification_and_custom_reads_are_never_in_standard_recordings() {
    let mut adapter = NativeAdapter::new();
    let written = adapter.obd.attach_scripted_port(&[
        PROBE,
        PROTOCOL,
        b"7E8 04 62 F4 0D 28\r>",
        b"NO DATA\r>",
        b"ATI\rELM327 v1.5\r>",
    ]);
    let mut worker = DiagnosticWorker::spawn_for_adapter(move |_| adapter).unwrap();
    submit(&mut worker, Request::Probe, false);
    for request in [
        Request::ReadCustomPid(oil_temperature_pid()),
        Request::ReadVin,
        Request::ReadAdapterIdentity,
        Request::Disconnect,
    ] {
        assert!(!request.can_record());
        let reply = submit(&mut worker, request, true);
        assert!(matches!(
            reply.completion.result,
            ResultKind::CustomPid(Ok(_))
                | ResultKind::Vin(Ok(_))
                | ResultKind::AdapterIdentity(Ok(_))
                | ResultKind::Disconnected
        ));
        assert!(reply.recording.is_none());
    }
    assert_eq!(
        written(),
        b"ATZ\rATE0\rATL0\rATH1\rATSP0\r0100\rAT DPN\r22F40D\r0902\rATI\r"
    );
}

#[test]
fn failed_confirmation_discards_the_whole_group_without_retry() {
    for final_reply in [b"A7\r>".as_slice(), b"LV RESET\r>", b"invalid\r>", b""] {
        let mut adapter = NativeAdapter::new();
        let written = adapter.obd.attach_scripted_port(&[PROBE, final_reply]);
        let mut worker = DiagnosticWorker::spawn_for_adapter(move |_| adapter).unwrap();
        let reply = submit(&mut worker, Request::Probe, true);
        assert!(matches!(reply.completion.result, ResultKind::Probe(Err(_))));
        assert!(reply.recording.is_none());
        assert_eq!(written(), b"ATZ\rATE0\rATL0\rATH1\rATSP0\r0100\rAT DPN\r");
    }
}

#[test]
fn the_complete_eight_range_inventory_fits_with_both_protocol_checks() {
    let mut adapter = NativeAdapter::new();
    let written = adapter.obd.attach_scripted_port(&[
        b"7E8 06 41 00 00 00 00 01\r>",
        PROTOCOL,
        b"7E8 06 41 20 00 00 00 01\r>",
        b"7E8 06 41 40 00 00 00 01\r>",
        b"7E8 06 41 60 00 00 00 01\r>",
        b"7E8 06 41 80 00 00 00 01\r>",
        b"7E8 06 41 A0 00 00 00 01\r>",
        b"7E8 06 41 C0 00 00 00 01\r>",
        b"7E8 06 41 E0 80 00 00 00\r>",
        PROTOCOL,
    ]);
    let mut worker = DiagnosticWorker::spawn_for_adapter(move |_| adapter).unwrap();
    let reply = submit(&mut worker, Request::CollectPidInventory, true);
    assert!(matches!(
        reply.completion.result,
        ResultKind::PidInventory(Ok(_))
    ));
    let recording = reply.recording.unwrap();
    let entries = parse_recording(recording.json_lines()).unwrap();
    let requests: Vec<_> = entries
        .iter()
        .map(|value| value["request"].as_str().unwrap())
        .collect();
    assert_eq!(
        requests,
        ["0100", "AT DPN", "0120", "0140", "0160", "0180", "01A0", "01C0", "01E0", "AT DPN"]
    );
    assert_eq!(written(), b"ATZ\rATE0\rATL0\rATH1\rATSP0\r0100\rAT DPN\r0120\r0140\r0160\r0180\r01A0\r01C0\r01E0\rAT DPN\r");
}
