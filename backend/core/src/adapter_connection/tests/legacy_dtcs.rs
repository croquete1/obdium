//! Independent, synthetic ELM transcripts. Nothing opens a port.
use super::*;
use crate::diagnostics::{DtcPayloadError, DtcStatus};

const START: &[u8] = b"ATZ\rATE0\rATL0\rATH1\rATSP0\r0100\rAT DPN\r";
const PROBE: &[u8] = b"48 6B 10 41 00 80 00 00 00 84\r>";
const PROBE_TWO: &[u8] = b"48 6B 10 41 00 80 00 00 00 84\r48 6B 11 41 00 80 00 00 00 85\r>";
const A3: &[u8] = b"A3\r>";
const ONE: &[u8] = b"48 6B 10 43 80 FF 00 00 00 00 85\r>";
const FIRST: EcuSource = EcuSource::Legacy(0x10);
const SECOND: EcuSource = EcuSource::Legacy(0x11);

#[test]
fn legacy_dtcs_emit_only_the_selected_service_request() {
    for (number, probe, confirmed, pending) in [
        (
            1,
            "41 6B 10 41 00 80 00 00 00 A9",
            "41 6B 10 43 01 33 C1 23 00 00 A1",
            "41 6B 10 47 01 33 C1 23 00 00 C8",
        ),
        (
            2,
            "48 6B 10 41 00 80 00 00 00 C3",
            "48 6B 10 43 01 33 C1 23 00 00 E7",
            "48 6B 10 47 01 33 C1 23 00 00 8E",
        ),
        (
            3,
            "48 6B 10 41 00 80 00 00 00 84",
            "48 6B 10 43 01 33 C1 23 00 00 1E",
            "48 6B 10 47 01 33 C1 23 00 00 22",
        ),
        (
            4,
            "86 F1 10 41 00 80 00 00 00 48",
            "87 F1 10 43 01 33 C1 23 00 00 E3",
            "87 F1 10 47 01 33 C1 23 00 00 E7",
        ),
        (
            5,
            "86 F1 10 41 00 80 00 00 00 48",
            "87 F1 10 43 01 33 C1 23 00 00 E3",
            "87 F1 10 47 01 33 C1 23 00 00 E7",
        ),
    ] {
        for selected in [0, number] {
            for (service, raw, status, commands) in [
                (
                    DtcService::Confirmed,
                    confirmed,
                    DtcStatus::Confirmed,
                    "03\rAT DPN\r",
                ),
                (
                    DtcService::Pending,
                    pending,
                    DtcStatus::Pending,
                    "07\rAT DPN\r",
                ),
            ] {
                let report = format!("{}{number}\r>", if selected == 0 { "A" } else { "" });
                let probe = format!("{probe}\r>");
                let raw = format!("{raw}\r>");
                let mut responses = vec![probe.as_bytes(), report.as_bytes()];
                responses.extend([raw.as_bytes(), report.as_bytes()]);
                let mut adapter = NativeAdapter::new();
                let writes = adapter.obd.attach_scripted_protocol(selected, &responses);
                adapter.probe_capabilities().unwrap();
                assert!(matches!(
                    adapter.read_can_dtcs(service),
                    Err(NativeReadError::UnsupportedProtocol)
                ));
                assert!(matches!(
                    adapter.read_dtcs(DtcService::Permanent, || true),
                    Err(NativeReadError::UnsupportedProtocol)
                ));
                let read = adapter.read_dtcs(service, || true).unwrap();
                assert_eq!(read.service, service);
                assert!(read.missing_sources.is_empty());
                assert_eq!(read.replies.len(), 1);
                let reply = &read.replies[0];
                assert_eq!(reply.ecu, FIRST);
                assert_eq!(reply.codes.len(), 2);
                assert_eq!(reply.codes[0].code, "P0133");
                assert_eq!(reply.codes[1].code, "U0123");
                assert!(reply.codes.iter().all(|code| code.status == status));
                assert_eq!(
                    reply.payload,
                    [service.response(), 1, 0x33, 0xC1, 0x23, 0, 0]
                );
                assert!(matches!(
                    adapter.read_dtcs(service, || true),
                    Err(NativeReadError::ProbeRequired)
                ));
                assert_eq!(
                    writes(),
                    format!("ATZ\rATE0\rATL0\rATH1\rATSP{selected}\r0100\rAT DPN\r{commands}")
                        .as_bytes()
                );
            }
        }
    }
}

#[test]
fn legacy_dtcs_group_interleaved_messages_and_never_treat_silence_as_zero() {
    for silent in [true, false] {
        let middle = if silent {
            ""
        } else {
            "48 6B 11 43 00 00 00 00 00 00 07\r"
        };
        let raw = format!(
            "48 6B 10 43 01 33 C1 23 43 21 82\r{middle}48 6B 10 43 80 FF 00 00 00 00 85\r>"
        );
        let mut adapter = NativeAdapter::new();
        let writes = adapter
            .obd
            .attach_scripted_port(&[PROBE_TWO, A3, raw.as_bytes(), A3]);
        adapter.probe_capabilities().unwrap();
        let read = adapter.read_dtcs(DtcService::Confirmed, || true).unwrap();
        let first = &read.replies[0];
        assert_eq!(first.ecu, FIRST);
        assert_eq!(
            first.payload,
            [0x43, 1, 0x33, 0xC1, 0x23, 0x43, 0x21, 0x43, 0x80, 0xFF, 0, 0, 0, 0]
        );
        assert_eq!(
            first
                .codes
                .iter()
                .map(|code| code.code.as_str())
                .collect::<Vec<_>>(),
            ["P0133", "U0123", "C0321", "B00FF"]
        );
        if silent {
            assert_eq!(read.replies.len(), 1);
            assert_eq!(read.missing_sources, [SECOND]);
        } else {
            assert_eq!(read.replies.len(), 2);
            assert!(read.missing_sources.is_empty());
            assert_eq!(read.replies[1].ecu, SECOND);
            assert!(read.replies[1].codes.is_empty());
        }
        assert_eq!(writes(), [START, b"03\rAT DPN\r"].concat());
    }
}

#[test]
fn confirmed_dtc_reads_do_not_require_pid01_and_keep_a_real_zero_count() {
    let mut adapter = NativeAdapter::new();
    let writes = adapter.obd.attach_scripted_port(&[
        b"48 6B 10 41 00 00 00 00 00 04\r>",
        A3,
        b"48 6B 10 43 01 33 C1 23 00 00 1E\r>",
        A3,
    ]);
    adapter.probe_capabilities().unwrap();
    let read = adapter.read_dtcs(DtcService::Confirmed, || true).unwrap();
    assert_eq!(read.replies[0].ecu, FIRST);
    assert_eq!(read.replies[0].codes.len(), 2);
    assert_eq!(writes(), [START, b"03\rAT DPN\r"].concat());

    let mut adapter = NativeAdapter::new();
    let writes = adapter.obd.attach_scripted_port(&[
        b"48 6B 10 41 00 00 00 00 00 04\r>",
        A3,
        b"48 6B 10 43 00 00 00 00 00 00 06\r>",
        A3,
    ]);
    adapter.probe_capabilities().unwrap();
    let read = adapter.read_dtcs(DtcService::Confirmed, || true).unwrap();
    assert_eq!(read.replies.len(), 1);
    assert_eq!(read.replies[0].ecu, FIRST);
    assert!(read.replies[0].codes.is_empty());
    assert!(read.missing_sources.is_empty());
    assert_eq!(writes(), [START, b"03\rAT DPN\r"].concat());
}

#[test]
fn legacy_dtc_service_byte_inside_code_pairs_is_not_split_as_a_new_reply() {
    let mut adapter = NativeAdapter::new();
    let writes = adapter.obd.attach_scripted_port(&[
        b"48 6B 10 41 00 00 00 00 00 04\r>",
        A3,
        b"48 6B 10 43 14 3C 01 43 00 00 9A\r>",
        A3,
    ]);
    adapter.probe_capabilities().unwrap();
    let read = adapter.read_dtcs(DtcService::Confirmed, || true).unwrap();
    let codes: Vec<_> = read.replies[0]
        .codes
        .iter()
        .map(|code| code.code.as_str())
        .collect();
    assert_eq!(codes, ["P143C", "P0143"]);
    assert_eq!(writes(), [START, b"03\rAT DPN\r"].concat());
}

#[test]
fn legacy_dtcs_reject_invalid_groups_and_preserve_partial_replies() {
    let mut adapter = NativeAdapter::new();
    let writes =
        adapter
            .obd
            .attach_scripted_port(&[PROBE, A3, b"48 6B 10 43 01 33 01 33 00 00 6E\r>", A3]);
    adapter.probe_capabilities().unwrap();
    assert!(matches!(adapter.read_dtcs(DtcService::Confirmed, || true),
        Err(NativeReadError::LegacyDtc(DtcTransactionError::Payload { ecu, source: DtcPayloadError::InvalidLegacyGroup })) if ecu == FIRST));
    assert!(matches!(
        adapter.read_dtcs(DtcService::Confirmed, || true),
        Err(NativeReadError::ProbeRequired)
    ));
    assert_eq!(writes(), [START, b"03\r"].concat());

    let mut adapter = NativeAdapter::new();
    let writes = adapter.obd.attach_scripted_port(&[PROBE_TWO, A3, ONE, A3]);
    adapter.probe_capabilities().unwrap();
    let read = adapter.read_dtcs(DtcService::Confirmed, || true).unwrap();
    assert_eq!(read.replies.len(), 1);
    assert_eq!(read.replies[0].ecu, FIRST);
    assert_eq!(read.missing_sources, [SECOND]);
    assert_eq!(writes(), [START, b"03\rAT DPN\r"].concat());
}

#[test]
fn legacy_dtcs_validate_every_group_before_accepting_a_code_or_an_nrc() {
    for invalid in [
        "48 6B 10 43 01 33 3A",
        "48 6B 10 43 01 33 01 33 00 00 6E",
        "48 6B 10 43 00 00 01 33 00 00 3A",
        "48 6B 10 43 80 FF 00 00 00 00 86",
        "48 6B 10 43 80 FF 00 00 00 00 85\r48 6B 10 43 01 33 C1 23 43 21 82",
        "48 6B 10 43 01 33 C1 23 43 21 82\r48 6B 10 43 00 00 00 00 00 00 06",
        "48 6B 10 43 01 33 C1 23 43 21 82\r48 6B 10 43 01 33 C1 23 43 21 82",
        "48 6B 10 47 01 33 00 00 00 00 3E",
        "48 6B 11 43 80 FF 00 00 00 00 86",
        "48 6B 10 7F 07 78 C1",
        "48 6B 10 7F 03 78 BD\r48 6B 10 43 80 FF 00 00 00 00 85",
        "48 6B 10 7F 03 78 BD\r48 6B 11 43 80 FF 00 00 00 00 86",
    ] {
        let mut adapter = NativeAdapter::new();
        let writes =
            adapter
                .obd
                .attach_scripted_port(&[PROBE, A3, format!("{invalid}\r>").as_bytes(), A3]);
        adapter.probe_capabilities().unwrap();
        let error = adapter
            .read_dtcs(DtcService::Confirmed, || true)
            .unwrap_err();
        assert!(!matches!(
            error,
            NativeReadError::LegacyDtc(
                DtcTransactionError::NegativeResponse { .. }
                    | DtcTransactionError::MultipleResponses { .. }
            )
        ));
        assert_eq!(writes(), [START, b"03\r"].concat(), "{invalid}");
    }
}

#[test]
fn legacy_dtcs_recheck_the_report_for_pending_codes_and_refusals() {
    for (raw, after) in [
        ("48 6B 10 7F 07 78 C1", "A3"),
        ("48 6B 10 7F 07 78 C1", "A4"),
        ("48 6B 10 47 01 33 00 00 00 00 3E", "3"),
    ] {
        let mut adapter = NativeAdapter::new();
        let writes = adapter.obd.attach_scripted_port(&[
            PROBE,
            A3,
            format!("{raw}\r>").as_bytes(),
            format!("{after}\r>").as_bytes(),
        ]);
        adapter.probe_capabilities().unwrap();
        let error = adapter.read_dtcs(DtcService::Pending, || true).unwrap_err();
        if after == "A3" {
            assert!(matches!(
                error,
                NativeReadError::LegacyDtc(DtcTransactionError::NegativeResponse {
                    ecu: FIRST,
                    service: 7,
                    code: 0x78
                })
            ));
        } else {
            assert!(matches!(
                error,
                NativeReadError::Transport(Error::InvalidResponse)
            ));
        }
        assert_eq!(writes(), [START, b"07\rAT DPN\r"].concat());
    }
    let mut adapter = NativeAdapter::new();
    let writes = adapter
        .obd
        .attach_scripted_port(&[PROBE, A3, b"NO DATA\r>"]);
    adapter.probe_capabilities().unwrap();
    assert!(matches!(
        adapter.read_dtcs(DtcService::Pending, || true),
        Err(NativeReadError::NoDtcData)
    ));
    assert_eq!(writes(), [START, b"07\r"].concat());
}

#[test]
fn legacy_dtcs_obey_the_deadline_without_a_pid01_preflight() {
    use std::cell::Cell;
    for (available, suffix) in [(0, ""), (1, "03\r"), (2, "03\rAT DPN\r")] {
        let mut adapter = NativeAdapter::new();
        let writes = adapter.obd.attach_scripted_port(&[PROBE, A3, ONE, A3]);
        adapter.probe_capabilities().unwrap();
        let steps = Cell::new(0);
        let read = adapter.read_dtcs(DtcService::Confirmed, || {
            let at = steps.get();
            steps.set(at + 1);
            at < available
        });
        if available < 2 {
            assert!(matches!(
                read,
                Err(NativeReadError::Transport(Error::ReplyDeadlineExceeded))
            ));
        } else {
            assert!(read.is_ok());
        }
        assert_eq!(writes(), [START, suffix.as_bytes()].concat());
        assert!(matches!(
            adapter.read_dtcs(DtcService::Pending, || true),
            Err(NativeReadError::ProbeRequired)
        ));
    }
}

#[test]
fn legacy_dtcs_cancel_before_protocol_confirmation_after_service_03() {
    use std::cell::Cell;

    let shutdown = Arc::new(AtomicBool::new(false));
    let mut adapter = NativeAdapter::with_shutdown(Arc::clone(&shutdown));
    let writes = adapter.obd.attach_scripted_port(&[PROBE, A3, ONE, A3]);
    adapter.probe_capabilities().unwrap();
    let checks = Cell::new(0);
    let result = adapter.read_dtcs(DtcService::Confirmed, || {
        let current = checks.get();
        checks.set(current + 1);
        if current == 1 {
            shutdown.store(true, std::sync::atomic::Ordering::Release);
        }
        true
    });
    assert!(matches!(
        result,
        Err(NativeReadError::Transport(Error::Cancelled))
    ));
    assert_eq!(writes(), [START, b"03\r"].concat());
}

#[test]
fn legacy_dtcs_never_reduce_multiple_refusals_to_one_ecu() {
    let mut adapter = NativeAdapter::new();
    let writes = adapter.obd.attach_scripted_port(&[
        PROBE_TWO,
        A3,
        b"48 6B 10 7F 07 78 C1\r48 6B 11 7F 07 11 5B\r>",
        A3,
    ]);
    adapter.probe_capabilities().unwrap();
    let error = adapter.read_dtcs(DtcService::Pending, || true).unwrap_err();
    assert!(matches!(error,
        NativeReadError::LegacyDtc(DtcTransactionError::MultipleResponses {service: 7, refusals, positives})
        if refusals == [(FIRST, 0x78), (SECOND, 0x11)] && positives.is_empty()
    ));
    assert_eq!(writes(), [START, b"07\rAT DPN\r"].concat());
}

#[test]
fn confirmed_no_data_without_pid01_is_not_reported_as_zero_codes() {
    let mut adapter = NativeAdapter::new();
    let writes =
        adapter
            .obd
            .attach_scripted_port(&[b"48 6B 10 41 00 00 00 00 00 04\r>", A3, b"NO DATA\r>"]);
    adapter.probe_capabilities().unwrap();
    assert!(matches!(
        adapter.read_dtcs(DtcService::Confirmed, || true),
        Err(NativeReadError::NoDtcData)
    ));
    assert_eq!(writes(), [START, b"03\r"].concat());
}

#[test]
fn legacy_dtcs_retain_positive_sources_without_publishing_partial_codes() {
    let mut adapter = NativeAdapter::new();
    let writes = adapter.obd.attach_scripted_port(&[
        PROBE_TWO,
        A3,
        b"48 6B 10 7F 07 78 C1\r48 6B 11 47 01 33 00 00 00 00 3F\r>",
        A3,
    ]);
    adapter.probe_capabilities().unwrap();
    let error = adapter.read_dtcs(DtcService::Pending, || true).unwrap_err();
    assert!(matches!(error,
        NativeReadError::LegacyDtc(DtcTransactionError::MultipleResponses {service: 7, refusals, positives})
        if refusals == [(FIRST, 0x78)] && positives == [SECOND]
    ));
    assert_eq!(writes(), [START, b"07\rAT DPN\r"].concat());
}
