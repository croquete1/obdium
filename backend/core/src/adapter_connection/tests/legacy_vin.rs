//! Scripted adapter traffic with synthetic identifiers only.
use super::*;
use crate::vin_transaction::VinRequest;

#[test]
fn legacy_vin_verifies_the_three_steps_for_automatic_and_manual_selection() {
    for (number, probe, support, count, value) in [
(1,b"41 6B 10 41 00 80 00 00 00 A9\r>".as_slice(),b"41 6B 10 49 00 01 C0 00 00 00 55\r>".as_slice(),b"41 6B 10 49 01 05 94\r>".as_slice(),b"41 6B 10 49 02 01 00 00 00 58 4E\r41 6B 10 49 02 02 31 32 33 34 34\r41 6B 10 49 02 03 35 36 37 38 A7\r41 6B 10 49 02 04 39 41 42 43 60\r41 6B 10 49 02 05 44 45 46 47 E1\r>".as_slice()),
(2,b"48 6B 10 41 00 80 00 00 00 C3\r>".as_slice(),b"48 6B 10 49 00 01 C0 00 00 00 13\r>".as_slice(),b"48 6B 10 49 01 05 D8\r>".as_slice(),b"48 6B 10 49 02 01 00 00 00 58 08\r48 6B 10 49 02 02 31 32 33 34 72\r48 6B 10 49 02 03 35 36 37 38 E1\r48 6B 10 49 02 04 39 41 42 43 26\r48 6B 10 49 02 05 44 45 46 47 A7\r>".as_slice()),
(3,b"48 6B 10 41 00 80 00 00 00 84\r>".as_slice(),b"48 6B 10 49 00 01 C0 00 00 00 CD\r>".as_slice(),b"48 6B 10 49 01 05 12\r>".as_slice(),b"48 6B 10 49 02 01 00 00 00 58 67\r48 6B 10 49 02 02 31 32 33 34 DA\r48 6B 10 49 02 03 35 36 37 38 EB\r48 6B 10 49 02 04 39 41 42 43 11\r48 6B 10 49 02 05 44 45 46 47 29\r>".as_slice()),
(4,b"86 F1 10 41 00 80 00 00 00 48\r>".as_slice(),b"87 F1 10 49 00 01 C0 00 00 00 92\r>".as_slice(),b"83 F1 10 49 01 05 D3\r>".as_slice(),b"87 F1 10 49 02 01 00 00 00 58 2C\r87 F1 10 49 02 02 31 32 33 34 9F\r87 F1 10 49 02 03 35 36 37 38 B0\r87 F1 10 49 02 04 39 41 42 43 D6\r87 F1 10 49 02 05 44 45 46 47 EE\r>".as_slice()),
(5,b"86 F1 10 41 00 80 00 00 00 48\r>".as_slice(),b"87 F1 10 49 00 01 C0 00 00 00 92\r>".as_slice(),b"83 F1 10 49 01 05 D3\r>".as_slice(),b"87 F1 10 49 02 01 00 00 00 58 2C\r87 F1 10 49 02 02 31 32 33 34 9F\r87 F1 10 49 02 03 35 36 37 38 B0\r87 F1 10 49 02 04 39 41 42 43 D6\r87 F1 10 49 02 05 44 45 46 47 EE\r>".as_slice()),
    ] {
        for selected in [0, number] {
            let dpn = format!("{}{number}\r>", if selected == 0 { "A" } else { "" });
            let report = dpn.as_bytes();
            let mut adapter = NativeAdapter::new();
            let writes = adapter.obd.attach_scripted_protocol(selected, &[probe,report,support,report,count,report,value,report]);
            assert!(matches!(adapter.read_vin(|| true), Err(NativeReadError::ProbeRequired)));
            adapter.probe_capabilities().unwrap();
            assert!(matches!(adapter.read_can_vin(), Err(NativeReadError::UnsupportedProtocol)));
            let read = adapter.read_vin(|| true).unwrap();
            assert_eq!(read.status(), VinReadStatus::Observed);
            assert_eq!(read.last_request(), VinRequest::Value);
            assert_eq!(read.replies().len(), 1);
            let reply = &read.replies()[0];
            assert_eq!(reply.source(), EcuSource::Legacy(0x10));
            let expected = ["X", "1234", "5678", "9ABC", "DEFG"].concat();
            assert!(reply.vin().as_str() == expected);
            assert!(!format!("{read:?}").contains(&expected));
            assert!(format!("{read:?}").contains("[redacted VIN]"));
            assert!(read.missing_sources().is_empty());
            assert!(read.unsupported_sources().is_empty());
            assert!(matches!(adapter.read_vin(|| true), Err(NativeReadError::ProbeRequired)));
            assert_eq!(writes(),format!("ATZ\rATE0\rATL0\rATH1\rATSP{selected}\r0100\rAT DPN\r0900\rAT DPN\r0901\rAT DPN\r0902\rAT DPN\r").as_bytes());
        }
    }
}

const START: &[u8] = b"ATZ\rATE0\rATL0\rATH1\rATSP0\r0100\rAT DPN\r";
const SUPPORT_READ: &[u8] = b"0900\rAT DPN\r";
const COUNT_READ: &[u8] = b"0901\rAT DPN\r";
const VIN_READ: &[u8] = b"0902\rAT DPN\r";
const FIRST: EcuSource = EcuSource::Legacy(0x10);
const SECOND: EcuSource = EcuSource::Legacy(0x11);
const A3: &[u8] = b"A3\r>";
const PROBE: &[u8] = b"48 6B 10 41 00 80 00 00 00 84\r>";
const TWO: &[u8] = b"48 6B 10 41 00 80 00 00 00 84\r48 6B 11 41 00 80 00 00 00 85\r>";
const SUPPORT: &[u8] = b"48 6B 10 49 00 01 C0 00 00 00 CD\r>";
const SUPPORT_BOTH: &[u8] =
    b"48 6B 11 49 00 01 C0 00 00 00 CE\r48 6B 10 49 00 01 C0 00 00 00 CD\r>";
const SUPPORT_FIRST: &[u8] =
    b"48 6B 10 49 00 01 C0 00 00 00 CD\r48 6B 11 49 00 01 20 00 00 00 2E\r>";
const COUNT: &[u8] = b"48 6B 10 49 01 05 12\r>";
const COUNT_BOTH: &[u8] = b"48 6B 10 49 01 05 12\r48 6B 11 49 01 05 13\r>";
const VALUE: &[u8] = b"48 6B 10 49 02 01 00 00 00 58 67\r48 6B 10 49 02 02 31 32 33 34 DA\r48 6B 10 49 02 03 35 36 37 38 EB\r48 6B 10 49 02 04 39 41 42 43 11\r48 6B 10 49 02 05 44 45 46 47 29\r>";
const INTERLEAVED: &[u8] = b"48 6B 11 49 02 01 00 00 00 59 69\r48 6B 10 49 02 01 00 00 00 58 67\r48 6B 11 49 02 02 31 32 33 34 DB\r48 6B 10 49 02 02 31 32 33 34 DA\r48 6B 11 49 02 03 35 36 37 38 EC\r48 6B 10 49 02 03 35 36 37 38 EB\r48 6B 11 49 02 04 39 41 42 43 12\r48 6B 10 49 02 04 39 41 42 43 11\r48 6B 11 49 02 05 44 45 46 47 2A\r48 6B 10 49 02 05 44 45 46 47 29\r>";
const REFUSALS: &[u8] = b"48 6B 11 7F 09 12 5E\r48 6B 10 7F 09 78 C3\r>";

fn request(transcript: &[&[u8]]) -> (Result<VinRead, NativeReadError>, Vec<u8>) {
    let mut adapter = NativeAdapter::new();
    let writes = adapter.obd.attach_scripted_port(transcript);
    adapter.probe_capabilities().unwrap();
    let read = adapter.read_vin(|| true);
    (read, writes())
}

#[test]
fn legacy_vin_does_not_combine_peers_or_report_support_as_a_vin() {
    for (support, count, values, missing, unsupported) in [
        (SUPPORT_BOTH, COUNT_BOTH, INTERLEAVED, vec![], vec![]),
        (SUPPORT_BOTH, COUNT_BOTH, VALUE, vec![SECOND], vec![]),
        (SUPPORT_FIRST, COUNT, VALUE, vec![], vec![SECOND]),
    ] {
        let (result, writes) = request(&[TWO, A3, support, A3, count, A3, values, A3]);
        let read = result.unwrap();
        assert_eq!(read.status(), VinReadStatus::Observed);
        assert_eq!(read.last_request(), VinRequest::Value);
        assert_eq!(read.missing_sources(), missing);
        assert_eq!(read.unsupported_sources(), unsupported);
        assert_eq!(
            read.replies().len(),
            if values == INTERLEAVED { 2 } else { 1 }
        );
        for (reply, (source, initial)) in read.replies().iter().zip([(FIRST, "X"), (SECOND, "Y")]) {
            assert_eq!(reply.source(), source);
            assert!(reply.vin().as_str() == [initial, "1234", "5678", "9ABC", "DEFG"].concat());
        }
        assert_eq!(writes, [START, SUPPORT_READ, COUNT_READ, VIN_READ].concat());
    }
}

#[test]
fn legacy_vin_incomplete_or_unadvertised_prerequisites_stop_before_value() {
    for raw in [
        b"48 6B 10 49 00 01 00 00 00 00 0D\r>",
        b"48 6B 10 49 00 01 80 00 00 00 8D\r>",
        b"48 6B 10 49 00 01 40 00 00 00 4D\r>",
    ] {
        let (result, writes) = request(&[PROBE, A3, raw, A3]);
        let read = result.unwrap();
        assert_eq!(read.status(), VinReadStatus::Unsupported);
        assert_eq!(read.last_request(), VinRequest::Support);
        assert_eq!(read.unsupported_sources(), [FIRST]);
        assert!(read.missing_sources().is_empty());
        assert!(read.replies().is_empty());
        assert_eq!(writes, [START, SUPPORT_READ].concat());
    }
    for (responses, last) in [
        (vec![TWO, A3, SUPPORT, A3], VinRequest::Support),
        (
            vec![TWO, A3, SUPPORT_BOTH, A3, COUNT, A3],
            VinRequest::Count,
        ),
    ] {
        let (result, writes) = request(&responses);
        let read = result.unwrap();
        assert_eq!(read.status(), VinReadStatus::Incomplete);
        assert_eq!(read.last_request(), last);
        assert_eq!(read.missing_sources(), [SECOND]);
        assert!(read.unsupported_sources().is_empty());
        assert!(read.replies().is_empty());
        let count = if last == VinRequest::Count {
            COUNT_READ
        } else {
            b""
        };
        assert_eq!(writes, [START, SUPPORT_READ, count].concat());
    }
}

#[test]
fn legacy_vin_no_data_keeps_the_request_and_eligible_sources() {
    let none = b"SEARCHING...\rNO DATA\r>".as_slice();
    for (responses, last, tail) in [
        (
            vec![PROBE, A3, none],
            VinRequest::Support,
            b"0900\r".as_slice(),
        ),
        (
            vec![TWO, A3, SUPPORT_FIRST, A3, none],
            VinRequest::Count,
            b"0900\rAT DPN\r0901\r",
        ),
        (
            vec![TWO, A3, SUPPORT_FIRST, A3, COUNT, A3, none],
            VinRequest::Value,
            b"0900\rAT DPN\r0901\rAT DPN\r0902\r",
        ),
    ] {
        let (result, writes) = request(&responses);
        let read = result.unwrap();
        assert_eq!(read.status(), VinReadStatus::NoData);
        assert_eq!(read.last_request(), last);
        assert_eq!(read.missing_sources(), [FIRST]);
        let unsupported = if last == VinRequest::Support {
            vec![]
        } else {
            vec![SECOND]
        };
        assert_eq!(read.unsupported_sources(), unsupported);
        assert!(read.replies().is_empty());
        assert_eq!(writes, [START, tail].concat());
    }
}

#[test]
fn legacy_vin_checkpoints_reject_bad_count_duplicates_and_unannounced_sources() {
    for frame in [
        b"48 6B 10 49 00 00 C0 00 00 00 CC\r>".as_slice(),
        b"48 6B 10 49 00 C0 00 00 00 CC\r>",
        b"48 6B 10 49 00 01 C0 00 00 00 CD\r48 6B 10 49 00 01 C0 00 00 00 CD\r>",
        b"48 6B 10 49 01 01 C0 00 00 00 CE\r>",
        b"48 6B 10 7F 01 78 BB\r>",
        b"48 6B 10 7F 09 78 C3\r48 6B 11 49 00 01 C0 00 00 00 CE\r>",
    ] {
        let (result, writes) = request(&[PROBE, A3, frame]);
        assert!(matches!(
            result,
            Err(NativeReadError::Vin(
                VinTransactionError::InvalidMessage(FIRST)
                    | VinTransactionError::UnexpectedSource(SECOND)
            ))
        ));
        assert_eq!(writes, [START, b"0900\r"].concat());
    }
    for frame in [
        b"48 6B 10 49 01 04 11\r>".as_slice(),
        b"48 6B 10 49 01 06 13\r>",
        b"48 6B 10 49 01 05 00 12\r>",
        b"48 6B 10 49 02 05 13\r>",
        b"48 6B 10 49 01 05 12\r48 6B 10 49 01 05 12\r>",
        b"48 6B 11 49 01 05 13\r>",
    ] {
        let (result, writes) = request(&[TWO, A3, SUPPORT_FIRST, A3, frame]);
        assert!(matches!(
            result,
            Err(NativeReadError::Vin(
                VinTransactionError::InvalidMessage(FIRST)
                    | VinTransactionError::UnexpectedSource(SECOND)
            ))
        ));
        assert_eq!(writes, [START, SUPPORT_READ, b"0901\r"].concat());
    }
}

#[test]
fn legacy_vin_never_completes_an_invalid_or_foreign_sequence() {
    let original = [
        "48 6B 10 49 02 01 00 00 00 58 67",
        "48 6B 10 49 02 02 31 32 33 34 DA",
        "48 6B 10 49 02 03 35 36 37 38 EB",
        "48 6B 10 49 02 04 39 41 42 43 11",
        "48 6B 10 49 02 05 44 45 46 47 29",
    ];
    let mut invalid = vec![original[..4].to_vec(), original.repeat(2)];
    for (index, replacement) in [
        (0, "48 6B 10 49 02 01 00 00 01 58 68"),
        (0, "48 6B 10 49 02 01 00 00 00 49 58"),
        (1, "48 6B 10 49 02 02 31 32 33 A6"),
        (1, "48 6B 10 49 03 02 31 32 33 34 DB"),
        (2, original[1]),
        (2, "48 6B 10 7F 09 78 C3"),
        (3, "48 6B 11 49 02 04 39 41 42 43 12"),
        (4, "48 6B 10 49 02 05 44 45 46 00 E2"),
        (4, "48 6B 10 49 02 05 44 45 46 51 33"),
        (4, "48 6B 10 49 02 05 44 45 46 FF E1"),
        (4, "48 6B 10 49 02 05 44 45 46 47 FF"),
        (4, "NO DATA"),
    ] {
        let mut lines = original.to_vec();
        lines[index] = replacement;
        invalid.push(lines);
    }
    let mut swapped = original.to_vec();
    swapped.swap(2, 3);
    invalid.push(swapped);
    for lines in invalid {
        let raw = format!("{}\r>", lines.join("\r"));
        let (result, writes) = request(&[TWO, A3, SUPPORT_FIRST, A3, COUNT, A3, raw.as_bytes()]);
        assert!(matches!(
            result,
            Err(NativeReadError::Vin(
                VinTransactionError::InvalidMessage(FIRST)
                    | VinTransactionError::UnexpectedSource(SECOND)
                    | VinTransactionError::InvalidCharacter { ecu: FIRST, .. }
            ) | NativeReadError::Transport(Error::InvalidResponse))
        ));
        assert_eq!(
            writes,
            [START, SUPPORT_READ, COUNT_READ, b"0902\r"].concat()
        );
    }
}

#[test]
fn legacy_vin_mixed_prerequisites_keep_sources_and_prevent_further_requests() {
    let support = b"48 6B 10 7F 09 78 C3\r48 6B 11 49 00 01 C0 00 00 00 CE\r>".as_slice();
    let count = b"48 6B 10 7F 09 78 C3\r48 6B 11 49 01 05 13\r>".as_slice();
    for (responses, last, expected) in [
        (
            vec![TWO, A3, support, A3],
            VinRequest::Support,
            [START, SUPPORT_READ].concat(),
        ),
        (
            vec![TWO, A3, SUPPORT_BOTH, A3, count, A3],
            VinRequest::Count,
            [START, SUPPORT_READ, COUNT_READ].concat(),
        ),
    ] {
        let (result, writes) = request(&responses);
        assert!(matches!(result,
            Err(NativeReadError::Vin(VinTransactionError::Refusals { request, replies, positives }))
            if request == last && replies == [(FIRST,0x78)] && positives == [SECOND]));
        assert_eq!(writes, expected);
    }
}

#[test]
fn legacy_vin_keeps_each_refusal_at_the_right_step_and_does_not_retry() {
    for (responses, last) in [
        (vec![TWO, A3, REFUSALS, A3], VinRequest::Support),
        (
            vec![TWO, A3, SUPPORT_BOTH, A3, REFUSALS, A3],
            VinRequest::Count,
        ),
        (
            vec![TWO, A3, SUPPORT_BOTH, A3, COUNT_BOTH, A3, REFUSALS, A3],
            VinRequest::Value,
        ),
    ] {
        let (result, writes) = request(&responses);
        assert!(matches!(result,
            Err(NativeReadError::Vin(VinTransactionError::Refusals { request, replies, positives }))
            if request == last && replies == [(FIRST,0x78),(SECOND,0x12)] && positives.is_empty()));
        let mut expected = [START, SUPPORT_READ].concat();
        if last != VinRequest::Support {
            expected.extend(COUNT_READ);
        }
        if last == VinRequest::Value {
            expected.extend(VIN_READ);
        }
        assert_eq!(writes, expected);
    }
    let negative = b"48 6B 11 7F 09 78 C4\r48 6B 10 49 02 01 00 00 00 58 67\r48 6B 10 49 02 02 31 32 33 34 DA\r48 6B 10 49 02 03 35 36 37 38 EB\r48 6B 10 49 02 04 39 41 42 43 11\r48 6B 10 49 02 05 44 45 46 47 29\r>";
    let (result, _) = request(&[TWO, A3, SUPPORT_BOTH, A3, COUNT_BOTH, A3, negative, A3]);
    assert!(matches!(result,
        Err(NativeReadError::Vin(VinTransactionError::Refusals { request:VinRequest::Value, replies, positives }))
        if replies == [(SECOND,0x78)] && positives == [FIRST]));
    let broken_peer = b"48 6B 10 7F 09 78 C3\r48 6B 11 49 02 01 00 00 00 59 69\r>";
    let (result, _) = request(&[TWO, A3, SUPPORT_BOTH, A3, COUNT_BOTH, A3, broken_peer]);
    assert!(matches!(
        result,
        Err(NativeReadError::Vin(VinTransactionError::InvalidMessage(
            SECOND
        )))
    ));
}

#[test]
fn legacy_vin_verifies_protocol_selection_even_for_a_refusal() {
    for changed in [b"3\r>".as_slice(), b"A4\r>", b"A6\r>"] {
        for (sequence, expected) in [
            (vec![PROBE, A3, SUPPORT, changed], vec![START, SUPPORT_READ]),
            (
                vec![PROBE, A3, SUPPORT, A3, COUNT, changed],
                vec![START, SUPPORT_READ, COUNT_READ],
            ),
            (
                vec![PROBE, A3, SUPPORT, A3, COUNT, A3, VALUE, changed],
                vec![START, SUPPORT_READ, COUNT_READ, VIN_READ],
            ),
            (vec![TWO, A3, REFUSALS, changed], vec![START, SUPPORT_READ]),
        ] {
            let (result, writes) = request(&sequence);
            assert!(matches!(
                result,
                Err(NativeReadError::Transport(Error::InvalidResponse))
            ));
            assert_eq!(writes, expected.concat());
        }
    }
}

#[test]
fn legacy_vin_expiry_and_cancellation_stop_before_each_command() {
    use std::cell::Cell;
    for available in 0..6 {
        let expected = [
            START,
            b"0900\r",
            b"AT DPN\r",
            b"0901\r",
            b"AT DPN\r",
            b"0902\r",
            b"AT DPN\r",
        ][..=available]
            .concat();
        for cancel in [false, true] {
            let shutdown = Arc::new(AtomicBool::new(false));
            let mut adapter = NativeAdapter::with_shutdown(Arc::clone(&shutdown));
            let writes = adapter
                .obd
                .attach_scripted_port(&[PROBE, A3, SUPPORT, A3, COUNT, A3, VALUE, A3]);
            adapter.probe_capabilities().unwrap();
            let at = Cell::new(0);
            let result = adapter.read_vin(|| {
                let step = at.get();
                at.set(step + 1);
                if cancel && step == available {
                    shutdown.store(true, std::sync::atomic::Ordering::Release);
                }
                cancel || step < available
            });
            if cancel {
                assert!(matches!(
                    result,
                    Err(NativeReadError::Transport(Error::Cancelled))
                ));
            } else {
                assert!(matches!(
                    result,
                    Err(NativeReadError::Transport(Error::ReplyDeadlineExceeded))
                ));
                assert!(matches!(
                    adapter.read_vin(|| true),
                    Err(NativeReadError::ProbeRequired)
                ));
            }
            assert_eq!(writes(), expected);
        }
    }
}
