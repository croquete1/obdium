//! Synthetic full-header transactions. Expected wire bytes are fixed fixtures.
use super::*;
use crate::scalar::Unit;

const START: &[u8] = b"ATZ\rATE0\rATL0\rATH1\rATSP0\r0100\rAT DPN\r";
const ISO: &[u8] = b"48 6B 10 41 00 00 18 00 00 1C\r>";
const A3: &[u8] = b"A3\r>";
const SOURCE: EcuSource = EcuSource::Legacy(0x10);

#[test]
fn legacy_live_automatic_and_manual_routes_preserve_headers_and_check_the_report() {
    for (number, probe, raw) in [
        (
            1,
            "41 6B 10 41 00 00 18 00 00 88",
            "41 6B 10 41 0C 0F A0 DE",
        ),
        (
            2,
            "48 6B 10 41 00 00 18 00 00 E2",
            "48 6B 10 41 0C 0F A0 51",
        ),
        (
            3,
            "48 6B 10 41 00 00 18 00 00 1C",
            "48 6B 10 41 0C 0F A0 BF",
        ),
        (
            4,
            "86 F1 10 41 00 00 18 00 00 E0",
            "84 F1 10 41 0C 0F A0 81",
        ),
        (
            5,
            "86 F1 10 41 00 00 18 00 00 E0",
            "84 F1 10 41 0C 0F A0 81",
        ),
    ] {
        for selected in [0, number] {
            let report = format!("{}{number}\r>", if selected == 0 { "A" } else { "" });
            let mut adapter = NativeAdapter::new();
            let writes = adapter.obd.attach_scripted_protocol(
                selected,
                &[
                    format!("{probe}\r>").as_bytes(),
                    report.as_bytes(),
                    format!("{raw}\r>").as_bytes(),
                    report.as_bytes(),
                ],
            );
            assert_eq!(
                adapter.probe_capabilities().unwrap().protocol() as u8,
                number
            );
            assert!(matches!(
                adapter.read_can_live(LivePid::EngineSpeed),
                Err(NativeReadError::UnsupportedProtocol)
            ));
            let read = adapter.read_live(LivePid::EngineSpeed, || true).unwrap();
            assert!(read.missing_sources.is_empty());
            assert_eq!(read.readings.len(), 1);
            let rpm = &read.readings[0];
            assert_eq!(rpm.source, SOURCE);
            assert_eq!(rpm.value.value, 1000.0);
            assert_eq!(rpm.value.unit, Unit::RPM);
            assert_eq!(rpm.payload, [0x41, 0x0C, 0x0F, 0xA0]);
            assert!(matches!(
                adapter.read_live(LivePid::EngineSpeed, || true),
                Err(NativeReadError::ProbeRequired)
            ));
            assert_eq!(
                writes(),
                format!("ATZ\rATE0\rATL0\rATH1\rATSP{selected}\r0100\rAT DPN\r010C\rAT DPN\r")
                    .as_bytes()
            );
        }
    }
}

#[test]
fn legacy_live_only_reads_advertised_and_verified_measurements() {
    for (pid, raw, expected, unit) in [
        (
            LivePid::EngineLoad,
            "48 6B 10 41 04 FF 07",
            100.0,
            Unit::Percent,
        ),
        (
            LivePid::CoolantTemperature,
            "48 6B 10 41 05 00 09",
            -40.0,
            Unit::Celsius,
        ),
        (
            LivePid::VehicleSpeed,
            "48 6B 10 41 0D 00 11",
            0.0,
            Unit::KilometersPerHour,
        ),
        (
            LivePid::IntakeAirTemperature,
            "48 6B 10 41 0F 28 3B",
            0.0,
            Unit::Celsius,
        ),
        (
            LivePid::ThrottlePosition,
            "48 6B 10 41 11 00 15",
            0.0,
            Unit::Percent,
        ),
    ] {
        let mut adapter = NativeAdapter::new();
        let writes = adapter.obd.attach_scripted_port(&[
            b"48 6B 10 41 00 18 3B 80 00 D7\r>",
            A3,
            format!("{raw}\r>").as_bytes(),
            A3,
        ]);
        adapter.probe_capabilities().unwrap();
        for blocked in [LivePid::ManifoldAbsolutePressure, LivePid::MassAirFlow] {
            assert!(matches!(
                adapter.read_live(blocked, || true),
                Err(NativeReadError::UnresolvedLiveScale)
            ));
        }
        let read = adapter.read_live(pid, || true).unwrap();
        assert_eq!(read.pid, pid);
        assert_eq!(read.readings[0].value.value, expected);
        assert_eq!(read.readings[0].value.unit, unit);
        assert_eq!(writes(), [START, pid.command(), b"\rAT DPN\r"].concat());
    }
}

#[test]
fn legacy_live_retains_each_source_and_reports_missing_peers() {
    let both = b"48 6B 10 41 00 00 18 00 00 1C\r48 6B 11 41 00 00 18 00 00 1D\r>";
    for raw in [
        "48 6B 11 41 0D 40 52",
        "48 6B 11 41 0D 40 52\r48 6B 10 41 0D 00 11",
    ] {
        let mut adapter = NativeAdapter::new();
        let writes =
            adapter
                .obd
                .attach_scripted_port(&[both, A3, format!("{raw}\r>").as_bytes(), A3]);
        adapter.probe_capabilities().unwrap();
        assert!(matches!(
            adapter.read_live(LivePid::EngineLoad, || true),
            Err(NativeReadError::Live(LiveReadError::NotReportedSupported))
        ));
        let read = adapter.read_live(LivePid::VehicleSpeed, || true).unwrap();
        assert_eq!(read.readings[0].source, EcuSource::Legacy(0x11));
        assert_eq!(read.readings[0].value.value, 64.0);
        if raw.contains('\r') {
            assert_eq!(read.readings.len(), 2);
            assert_eq!(read.readings[1].source, SOURCE);
            assert_eq!(read.readings[1].value.value, 0.0);
            assert!(read.missing_sources.is_empty());
        } else {
            assert_eq!(read.readings.len(), 1);
            assert_eq!(read.missing_sources, [SOURCE]);
        }
        assert_eq!(writes(), [START, b"010D\rAT DPN\r"].concat());
    }
}

#[test]
fn legacy_live_non_ascii_reply_is_rejected_by_transport_before_decoding() {
    let raw = "48 6B 10 41 0D\u{a0}00 11";
    let mut adapter = NativeAdapter::new();
    let writes = adapter
        .obd
        .attach_scripted_port(&[ISO, A3, format!("{raw}\r>").as_bytes()]);
    adapter.probe_capabilities().unwrap();
    assert!(matches!(
        adapter.read_live(LivePid::VehicleSpeed, || true),
        Err(NativeReadError::Transport(Error::InvalidResponse))
    ));
    assert_eq!(writes(), [START, b"010D\r"].concat());
    assert!(matches!(
        decode_legacy_read(ObdProtocol::Iso9141, raw, LivePid::VehicleSpeed, &[SOURCE]),
        Err(LiveReadError::LegacyFraming)
    ));
}

#[test]
fn legacy_live_rejects_bad_frames_and_statuses_without_retry() {
    for raw in [
        "41 0D 00",
        "48 6B 10 41 0D 00",
        "48 6B 10 41 0D 00 10",
        "48 6B 10 41 0D 00 11 00 00 00 00 00",
        "48 6B 10 41 0D 00 11\r48 6B 10 41 0D 00 11",
        "48 6B 10 41 0D 00 11\rNO DATA",
        "48 6B 10 41 0D 00 11\rSEARCHING...",
        "48 6B 10 41 0D 00 11\r7E8 03 41 0D 00",
        "41 6B 10 41 0D 00 86",
        "48 6B 10 41 0D 00 CA",
        "83 F1 10 41 0D 00 D2",
        "48 6B 10 4Z 0D 00 11",
    ] {
        let mut adapter = NativeAdapter::new();
        let writes = adapter
            .obd
            .attach_scripted_port(&[ISO, A3, format!("{raw}\r>").as_bytes()]);
        adapter.probe_capabilities().unwrap();
        let read = adapter.read_live(LivePid::VehicleSpeed, || true);
        assert!(
            matches!(
                read,
                Err(NativeReadError::Live(LiveReadError::LegacyFraming))
            ),
            "{raw} {read:?}"
        );
        assert_eq!(writes(), [START, b"010D\r"].concat());
    }
    for raw in [
        "48 6B 10 41 0C FF 0F",
        "48 6B 10 42 0D 00 12",
        "48 6B 10 41 0D 00 11 22",
        "48 6B 10 7F 02 78 BC",
    ] {
        assert!(matches!(
            decode_legacy_read(ObdProtocol::Iso9141, raw, LivePid::VehicleSpeed, &[SOURCE]),
            Err(LiveReadError::InvalidPayload(SOURCE))
        ));
    }
    assert!(matches!(
        decode_legacy_read(
            ObdProtocol::KwpSlow,
            "84 F1 10 41 0D 00 D3",
            LivePid::VehicleSpeed,
            &[SOURCE]
        ),
        Err(LiveReadError::LegacyFraming)
    ));
}

#[test]
fn legacy_live_distinguishes_pending_no_data_and_invalid_responders() {
    for raw in [
        "48 6B 10 7F 01 78 BB",
        "NO DATA",
        "48 6B 10 7F 01 78 BB\r48 6B 11 41 0D 40 52",
    ] {
        let mut adapter = NativeAdapter::new();
        let writes =
            adapter
                .obd
                .attach_scripted_port(&[ISO, A3, format!("{raw}\r>").as_bytes(), A3]);
        adapter.probe_capabilities().unwrap();
        let result = adapter.read_live(LivePid::VehicleSpeed, || true);
        let suffix: &[u8] = if raw.contains('\r') {
            assert!(matches!(
                result,
                Err(NativeReadError::Live(LiveReadError::UnexpectedSource(
                    EcuSource::Legacy(0x11)
                )))
            ));
            b"010D\r"
        } else if raw == "NO DATA" {
            assert!(matches!(
                result,
                Err(NativeReadError::Live(LiveReadError::NoData))
            ));
            b"010D\r"
        } else {
            assert!(matches!(
                result,
                Err(NativeReadError::Live(LiveReadError::NegativeResponse {
                    source_ecu: SOURCE,
                    code: 0x78
                }))
            ));
            b"010D\rAT DPN\r"
        };
        assert_eq!(writes(), [START, suffix].concat());
    }
}

#[test]
fn legacy_live_never_publishes_after_protocol_change_or_cancellation() {
    for final_reply in ["A5", "4", "A6", "NO DATA"] {
        let mut adapter = NativeAdapter::new();
        let writes = adapter.obd.attach_scripted_port(&[
            b"86 F1 10 41 00 00 18 00 00 E0\r>",
            b"A4\r>",
            b"83 F1 10 41 0D 00 D2\r>",
            format!("{final_reply}\r>").as_bytes(),
        ]);
        adapter.probe_capabilities().unwrap();
        assert!(matches!(
            adapter.read_live(LivePid::VehicleSpeed, || true),
            Err(NativeReadError::Transport(
                Error::InvalidResponse | Error::NoData
            ))
        ));
        assert!(matches!(
            adapter.read_live(LivePid::VehicleSpeed, || true),
            Err(NativeReadError::ProbeRequired)
        ));
        assert_eq!(writes(), [START, b"010D\rAT DPN\r"].concat());
    }
    let shutdown = Arc::new(AtomicBool::new(false));
    let mut adapter = NativeAdapter::with_shutdown(Arc::clone(&shutdown));
    let writes = adapter.obd.attach_scripted_port(&[ISO, A3]);
    adapter.probe_capabilities().unwrap();
    shutdown.store(true, std::sync::atomic::Ordering::Release);
    assert!(matches!(
        adapter.read_live(LivePid::VehicleSpeed, || true),
        Err(NativeReadError::Transport(Error::Cancelled))
    ));
    assert_eq!(writes(), START);
}

#[test]
fn legacy_live_never_attributes_two_refusals_to_just_one_ecu() {
    let both = b"48 6B 10 41 00 00 18 00 00 1C\r48 6B 11 41 00 00 18 00 00 1D\r>";
    let raw = b"48 6B 10 7F 01 78 BB\r48 6B 11 7F 01 12 56\r>";
    let mut adapter = NativeAdapter::new();
    let writes = adapter.obd.attach_scripted_port(&[both, A3, raw, A3]);
    adapter.probe_capabilities().unwrap();
    let error = adapter
        .read_live(LivePid::VehicleSpeed, || true)
        .unwrap_err();
    assert!(matches!(error,
        NativeReadError::Live(LiveReadError::MultipleResponses { pid: LivePid::VehicleSpeed, refusals, positives })
        if refusals == [(SOURCE,0x78),(EcuSource::Legacy(0x11),0x12)] && positives.is_empty()));

    assert!(writes().ends_with(b"010D\rAT DPN\r"));
}

#[test]
fn legacy_live_mixed_outcome_keeps_the_positive_source_without_publishing_a_value() {
    let both = b"48 6B 10 41 00 00 18 00 00 1C\r48 6B 11 41 00 00 18 00 00 1D\r>";
    let raw = b"48 6B 11 41 0D 40 52\r48 6B 10 7F 01 78 BB\r>";
    let mut adapter = NativeAdapter::new();
    let writes = adapter.obd.attach_scripted_port(&[both, A3, raw, A3]);
    adapter.probe_capabilities().unwrap();
    let result = adapter.read_live(LivePid::VehicleSpeed, || true);
    assert!(matches!(result,
        Err(NativeReadError::Live(LiveReadError::MultipleResponses { pid:LivePid::VehicleSpeed, refusals, positives }))
        if refusals == [(SOURCE,0x78)] && positives == [EcuSource::Legacy(0x11)]));
    assert_eq!(writes(), [START, b"010D\rAT DPN\r"].concat());
}

#[test]
fn legacy_live_stops_when_the_original_worker_deadline_expires() {
    use std::cell::Cell;
    for available in [0, 1] {
        let mut adapter = NativeAdapter::new();
        let writes = adapter
            .obd
            .attach_scripted_port(&[ISO, A3, b"48 6B 10 41 0D 00 11\r>", A3]);
        adapter.probe_capabilities().unwrap();
        let step = Cell::new(0);
        let result = adapter.read_live(LivePid::VehicleSpeed, || {
            let at = step.get();
            step.set(at + 1);
            at < available
        });
        assert!(matches!(
            result,
            Err(NativeReadError::Transport(Error::ReplyDeadlineExceeded))
        ));
        let suffix: &[u8] = if available == 0 { b"" } else { b"010D\r" };
        assert_eq!(writes(), [START, suffix].concat());
        assert!(matches!(
            adapter.read_live(LivePid::VehicleSpeed, || true),
            Err(NativeReadError::ProbeRequired)
        ));
    }
}

#[test]
fn legacy_live_and_can_keep_the_same_multi_ecu_evidence() {
    let first = EcuSource::Can11(0x7E8);
    let second = EcuSource::Can11(0x7E9);
    let decode = |raw| decode_can_read(raw, LivePid::VehicleSpeed, &[first, second]);
    assert!(matches!(decode("7E8 03 7F 01 78\r7E9 03 7F 01 12"),
        Err(LiveReadError::MultipleResponses { pid:LivePid::VehicleSpeed, refusals, positives })
        if refusals == [(first,0x78),(second,0x12)] && positives.is_empty()));
    assert!(matches!(decode("7E8 03 7F 01 78\r7E9 03 41 0D 00"),
        Err(LiveReadError::MultipleResponses { pid:LivePid::VehicleSpeed, refusals, positives })
        if refusals == [(first,0x78)] && positives == [second]));
    assert!(
        matches!(decode("7E8 03 7F 01 78\r7E9 03 41 0C 00"),Err(LiveReadError::InvalidPayload(ecu)) if ecu == second)
    );
}
