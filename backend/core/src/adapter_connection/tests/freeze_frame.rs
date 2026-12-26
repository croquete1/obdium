use super::*;
use crate::freeze_frame::Observation;

const PROBE: &[u8] = b"7E8 06 41 00 00 00 00 00\r>";
const PROTOCOL: &[u8] = b"A6\r>";
const MAP: &[u8] = b"7E8 07 42 00 00 40 08 00 00\r>";
const IDENTITY: &[u8] = b"7E8 05 42 02 00 03 10\r>";
const SPEED: &[u8] = b"7E8 04 42 0D 00 00\r>";
const PREFIX: &[u8] = b"ATZ\rATE0\rATL0\rATH1\rATSP0\r0100\rAT DPN\r";
const PID: Option<LivePid> = Some(LivePid::VehicleSpeed);

#[test]
fn explicit_frame_reads_only_the_supported_source_and_consumes_one_probe() {
    let mut adapter = NativeAdapter::new();
    assert!(matches!(
        adapter.read_frame(PID, || true),
        Err(NativeReadError::Disconnected)
    ));
    let written = adapter.obd.attach_scripted_port(&[
        b"7E8 06 41 00 00 00 00 00\r7E9 06 41 00 FF FF FF FF\r>",
        PROTOCOL,
        b"7E9 07 42 00 00 00 00 00 00\r7E8 07 42 00 00 40 08 00 00\r>",
        IDENTITY,
        SPEED,
        PROTOCOL,
    ]);
    assert!(matches!(
        adapter.read_frame(PID, || true),
        Err(NativeReadError::ProbeRequired)
    ));
    adapter.probe_capabilities().unwrap();
    assert_eq!(written(), PREFIX);
    let read = adapter.read_frame(PID, || true).unwrap();
    assert_eq!(read.protocol(), ObdProtocol::Can11At500);
    assert_eq!(read.requested(), PID);
    assert_eq!(read.sources().len(), 2);
    let first = &read.sources()[&EcuSource::Can11(0x7E8)];
    let second = &read.sources()[&EcuSource::Can11(0x7E9)];
    let Observation::Value(id) = &first.identity else {
        panic!("no identity")
    };
    let Observation::Value(sample) = &first.measurement else {
        panic!("no measurement")
    };
    assert_eq!(id.code.as_deref(), Some("P0310"));
    assert_eq!(sample.value.value, 0.0);
    assert_eq!(sample.payload, [0x42, 0x0D, 0, 0]);
    assert!(matches!(second.identity, Observation::Unsupported));
    assert!(matches!(second.measurement, Observation::Unsupported));
    assert!(matches!(
        adapter.read_frame(PID, || true),
        Err(NativeReadError::ProbeRequired)
    ));
    assert_eq!(
        written().strip_prefix(PREFIX),
        Some(&b"020000\r020200\r020D00\rAT DPN\r"[..])
    );
}

#[test]
fn partial_or_pending_frame_never_retries_or_sends_another_ecu_request() {
    for reply in [
        b"7E8 03 7F 02 78\r>".as_slice(),
        b"NO DATA\r>",
        b"7E8 05 42 02 00 00 00\r>",
    ] {
        let mut adapter = NativeAdapter::new();
        let written = adapter
            .obd
            .attach_scripted_port(&[PROBE, PROTOCOL, MAP, reply, PROTOCOL]);
        adapter.probe_capabilities().unwrap();
        let read = adapter.read_frame(PID, || true).unwrap();
        let row = &read.sources()[&EcuSource::Can11(0x7E8)];
        match &row.identity {
            Observation::Negative(raw) => {
                assert_eq!(reply, b"7E8 03 7F 02 78\r>");
                assert_eq!(*raw, [0x7F, 0x02, 0x78]);
            }
            Observation::NoData => assert_eq!(reply, b"NO DATA\r>"),
            Observation::Value(id) => {
                assert_eq!(reply, b"7E8 05 42 02 00 00 00\r>");
                assert_eq!(id.code, None);
            }
            _ => panic!("lost response distinction"),
        }
        assert!(matches!(row.measurement, Observation::NotRequested));
        assert_eq!(
            written().strip_prefix(PREFIX),
            Some(&b"020000\r020200\rAT DPN\r"[..])
        );
    }
}

#[test]
fn mismatched_frame_source_or_changed_adapter_protocol_invalidates_the_result() {
    let mut adapter = NativeAdapter::new();
    let written =
        adapter
            .obd
            .attach_scripted_port(&[PROBE, PROTOCOL, MAP, b"7E9 05 42 02 00 03 10\r>"]);
    adapter.probe_capabilities().unwrap();
    assert!(matches!(
        adapter.read_frame(PID, || true),
        Err(NativeReadError::Frame(FrameError::UnexpectedSource(
            EcuSource::Can11(0x7E9)
        )))
    ));
    assert_eq!(
        written().strip_prefix(PREFIX),
        Some(&b"020000\r020200\r"[..])
    );
    for changed in [b"A8\r>".as_slice(), b"6\r>"] {
        let mut adapter = NativeAdapter::new();
        let written = adapter
            .obd
            .attach_scripted_port(&[PROBE, PROTOCOL, MAP, IDENTITY, changed]);
        adapter.probe_capabilities().unwrap();
        assert!(matches!(
            adapter.read_frame(None, || true),
            Err(NativeReadError::Transport(Error::InvalidResponse))
        ));
        assert_eq!(
            written().strip_prefix(PREFIX),
            Some(&b"020000\r020200\rAT DPN\r"[..])
        );
    }
}

#[test]
fn the_frame_deadline_applies_before_each_command_and_before_publication() {
    for expected in [
        b"".as_slice(),
        b"020000\r",
        b"020000\r020200\r",
        b"020000\r020200\r020D00\r",
        b"020000\r020200\r020D00\rAT DPN\r",
    ] {
        let mut adapter = NativeAdapter::new();
        let written = adapter
            .obd
            .attach_scripted_port(&[PROBE, PROTOCOL, MAP, IDENTITY, SPEED, PROTOCOL]);
        adapter.probe_capabilities().unwrap();
        let result = adapter.read_frame(PID, || written().len() < PREFIX.len() + expected.len());
        assert!(matches!(
            result,
            Err(NativeReadError::Transport(Error::ReplyDeadlineExceeded))
        ));
        assert_eq!(written().strip_prefix(PREFIX), Some(expected));
        assert!(matches!(
            adapter.read_frame(PID, || true),
            Err(NativeReadError::ProbeRequired)
        ));
    }
}

#[test]
fn frame_cancellation_or_a_stale_generation_cannot_write_the_next_request() {
    let shutdown = Arc::new(AtomicBool::new(false));
    let mut adapter = NativeAdapter::with_shutdown(Arc::clone(&shutdown));
    let written = adapter
        .obd
        .attach_scripted_port(&[PROBE, PROTOCOL, MAP, IDENTITY]);
    adapter.probe_capabilities().unwrap();
    let result = adapter.read_frame(PID, || {
        if written().ends_with(b"020000\r") {
            shutdown.store(true, std::sync::atomic::Ordering::Release);
        }
        true
    });
    assert!(matches!(
        result,
        Err(NativeReadError::Transport(Error::Cancelled))
    ));
    assert_eq!(written().strip_prefix(PREFIX), Some(&b"020000\r"[..]));
    assert!(!adapter.is_adapter_configured());

    let mut adapter = NativeAdapter::new();
    let written = adapter.obd.attach_scripted_port(&[PROBE, PROTOCOL]);
    adapter.probe_capabilities().unwrap();
    let old = adapter.read_capabilities.clone();
    adapter.disconnect();
    let second = adapter.obd.attach_scripted_port(&[]);
    let before = second();
    adapter.read_capabilities = old;
    assert!(matches!(
        adapter.read_frame(None, || true),
        Err(NativeReadError::ProbeRequired)
    ));
    assert_eq!(written(), PREFIX);
    assert_eq!(second(), before);
}

#[test]
fn frame_reads_reject_legacy_framing_and_unverified_scales_without_sending_bytes() {
    for (probe, protocol, requested) in [
        (
            b"48 6B 10 41 00 80 00 00 00 84\r>".as_slice(),
            b"A3\r>".as_slice(),
            None,
        ),
        (PROBE, PROTOCOL, Some(LivePid::ManifoldAbsolutePressure)),
        (PROBE, PROTOCOL, Some(LivePid::MassAirFlow)),
    ] {
        let mut adapter = NativeAdapter::new();
        let written = adapter.obd.attach_scripted_port(&[probe, protocol]);
        adapter.probe_capabilities().unwrap();
        let error = adapter.read_frame(requested, || true).unwrap_err();
        if requested.is_some() {
            assert!(matches!(
                error,
                NativeReadError::Frame(FrameError::UnsupportedParameter)
            ));
        } else {
            assert!(matches!(
                error,
                NativeReadError::Frame(FrameError::UnsupportedProbe)
            ));
        }
        assert_eq!(written(), PREFIX);
    }
}
