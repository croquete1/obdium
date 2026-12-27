//! End-to-end native reads from the same probed ELM session.
use super::*;
use crate::custom_pid::CustomPidEcuStatus;
use crate::isotp::IsoTpError;
use crate::scalar::Unit;

const FIRST: EcuSource = EcuSource::Can29(0x18DA_F110);
const SECOND: EcuSource = EcuSource::Can29(0x18DA_F111);
const THIRD: EcuSource = EcuSource::Can29(0x18DA_F112);
const PROBE: &[u8] = b"18 DA F1 10 06 41 00 80 10 00 00\r\
                        18 DA F1 11 06 41 00 80 10 00 00\r\
                        18 DA F1 12 06 41 00 00 00 00 00\r>";
const START: &[u8] = b"ATZ\rATE0\rATL0\rATH1\rATSP0\r0100\rAT DPN\r";

fn check_read(command: &[u8], reply: &[u8], check: impl Fn(&mut NativeAdapter)) {
    for (report, protocol) in [
        (b"A7\r>", ObdProtocol::Can29At500),
        (b"A9\r>", ObdProtocol::Can29At250),
    ] {
        let mut adapter = NativeAdapter::new();
        let writes = adapter.obd.attach_scripted_port(&[PROBE, report, reply]);
        let inventory = adapter.probe_capabilities().unwrap();
        assert_eq!(inventory.protocol(), protocol);
        assert_eq!(inventory.ecus().len(), 3);
        check(&mut adapter);
        assert_eq!(writes(), [START, command].concat());
    }
}

#[test]
fn live_keeps_the_responding_ecu_and_only_missing_supported_peers() {
    check_read(b"010C\r", b"18 DA F1 11 04 41 0C 0F A0\r>", |adapter| {
        let read = adapter.read_can_live(LivePid::EngineSpeed).unwrap();
        assert_eq!(read.readings.len(), 1);
        assert_eq!(read.readings[0].source, SECOND);
        assert_eq!(read.readings[0].value.value, 1000.0);
        assert_eq!(read.readings[0].value.unit, Unit::RPM);
        assert_eq!(read.missing_sources, [FIRST]);
    });
}

#[test]
fn readiness_distinguishes_unsupported_missing_and_observed() {
    check_read(
        b"0101\r",
        b"18 DA F1 10 06 41 01 82 01 01 00\r>",
        |adapter| {
            let read = adapter.read_can_readiness().unwrap();
            assert_eq!(read.replies.len(), 1);
            assert_eq!(read.replies[0].source, FIRST);
            assert!(read.replies[0].mil_on);
            assert_eq!(read.replies[0].reported_dtc_count, 2);
            assert_eq!(read.missing_sources, [SECOND]);
            assert_eq!(read.unsupported_sources, [THIRD]);
        },
    );
}

#[test]
fn dtcs_keep_interleaved_frames_and_zero_count_separate() {
    let reply = b"18 DA F1 10 10 08 43 03 14 3C 03 00\r\
                  18 DA F1 11 02 43 00\r\
                  18 DA F1 10 21 43 4A\r>";
    check_read(b"03\r", reply, |adapter| {
        let read = adapter.read_can_dtcs(DtcService::Confirmed).unwrap();
        let [first, second] = read.replies.as_slice() else {
            panic!("expected two ECU replies")
        };
        assert_eq!(first.ecu, FIRST);
        let codes: Vec<_> = first.codes.iter().map(|dtc| dtc.code.as_str()).collect();
        assert_eq!(codes, ["P143C", "P0300", "C034A"]);
        assert_eq!(second.ecu, SECOND);
        assert!(second.codes.is_empty());
        assert_eq!(read.missing_sources, [THIRD]);
    });
}

#[test]
fn custom_pid_retains_real_zero_and_a_negative_response() {
    let reply = b"18 DA F1 10 04 62 F4 0D 28\r18 DA F1 11 03 7F 22 31\r>";
    check_read(b"22F40D\r", reply, |adapter| {
        let read = adapter.read_can_custom_pid(&oil_temperature_pid()).unwrap();
        assert_eq!(read.replies.len(), 2);
        assert_eq!(read.replies[0].source, FIRST);
        assert!(matches!(
            &read.replies[0].status,
            CustomPidEcuStatus::Value(value) if value.value == 0.0 && value.unit == Unit::Celsius
        ));
        assert_eq!(read.replies[1].source, SECOND);
        assert!(matches!(
            read.replies[1].status,
            CustomPidEcuStatus::NegativeResponse { code: 0x31 }
        ));
        assert_eq!(read.missing_sources, [THIRD]);
    });
}

#[test]
fn negative_responses_require_a_known_source_for_the_whole_transaction() {
    // A compact header isolates the origin check from split-header support.
    check_read(b"0101\r", b"18DAF113 03 7F 01 12\r>", |adapter| {
        assert!(matches!(
            adapter.read_can_readiness(),
            Err(NativeReadError::UnexpectedSource(EcuSource::Can29(
                0x18DA_F113
            )))
        ));
    });
    check_read(b"0101\r", b"18 DA F1 10 03 7F 01 12\r>", |adapter| {
        assert!(matches!(
            adapter.read_can_readiness(),
            Err(NativeReadError::Readiness(
                ReadinessDecodeError::NegativeResponse {
                    ecu: CanId::Extended(0x18DA_F110),
                    code: 0x12
                }
            ))
        ));
    });
}

#[test]
fn a_negative_response_cannot_hide_a_later_unprobed_dtc_source() {
    let reply = b"18DAF110 03 7F 07 78\r18DAF113 02 47 00\r>";
    check_read(b"07\r", reply, |adapter| {
        assert!(matches!(
            adapter.read_can_dtcs(DtcService::Pending),
            Err(NativeReadError::DtcResponse { source, .. })
                if matches!(*source, NativeReadError::UnexpectedSource(EcuSource::Can29(0x18DA_F113)))
        ));
    });
}

#[test]
fn split_frames_reject_mixed_layouts_truncation_and_invalid_sequences() {
    let ecu = CanId::Extended(0x18DA_F110);
    let cases: &[(&[u8], IsoTpError)] = &[
        (
            b"18 DA F1 10 02 4A 00\r18DAF111 02 4A 00\r>",
            IsoTpError::InvalidElmLine(2),
        ),
        (
            b"18DAF110 02 4A 00\r18 DA F1 11 02 4A 00\r>",
            IsoTpError::InvalidElmLine(2),
        ),
        (
            b"18 DA F1 10 10 08 4A 03 14 3C 03 00\r>",
            IsoTpError::Incomplete(ecu),
        ),
        (
            b"18 DA F1 10 10 08 4A 03 14 3C 03 00\r18 DA F1 10 22 43 4A\r>",
            IsoTpError::Sequence(ecu),
        ),
        (
            b"18 DA F1 10 02 4A 00\rNO DATA\r>",
            IsoTpError::InvalidElmLine(2),
        ),
        (
            b"18 DA F1 10 02 4A 00\r18 DA F1 10 02 4A 00\r>",
            IsoTpError::UnexpectedFrame(ecu),
        ),
    ];
    for &(reply, expected) in cases {
        check_read(b"0A\r", reply, |adapter| {
            assert!(matches!(
                adapter.read_can_dtcs(DtcService::Permanent),
                Err(NativeReadError::DtcResponse { source, .. })
                    if matches!(*source, NativeReadError::Dtc(DtcTransactionError::Transport(error)) if error == expected)
            ));
        });
    }
}

#[test]
fn split_frames_require_the_responding_ecu_to_advertise_the_pid() {
    check_read(
        b"0101\r",
        b"18 DA F1 12 06 41 01 00 01 01 00\r>",
        |adapter| {
            assert!(matches!(
                adapter.read_can_readiness(),
                Err(NativeReadError::UnexpectedSource(THIRD))
            ));
        },
    );
}

#[test]
fn split_header_permission_follows_each_of_100_reconnections() {
    let mut adapter = NativeAdapter::new();
    for cycle in 0..100 {
        let report = [b"A7\r>", b"A8\r>", b"A9\r>", b"A6\r>"][cycle % 4];
        let extended = cycle % 2 == 0;
        let probe: &[u8] = if extended {
            b"18DAF110 06 41 00 80 10 00 00\r>"
        } else {
            b"7E8 06 41 00 80 10 00 00\r>"
        };
        let writes =
            adapter
                .obd
                .attach_scripted_port(&[probe, report, b"18 DA F1 10 04 41 0C 0F A0\r>"]);
        assert!(matches!(
            adapter.read_can_live(LivePid::EngineSpeed),
            Err(NativeReadError::ProbeRequired)
        ));
        adapter.probe_capabilities().unwrap();
        let result = adapter.read_can_live(LivePid::EngineSpeed);
        if extended {
            let read = result.unwrap();
            assert_eq!(read.readings[0].source, FIRST);
            assert_eq!(read.readings[0].value.value, 1000.0);
        } else {
            assert!(matches!(
                result,
                Err(NativeReadError::Live(LiveReadError::Framing(
                    IsoTpError::InvalidElmLine(1)
                )))
            ));
        }
        assert_eq!(writes(), [START, b"010C\r"].concat());
        adapter.disconnect();
    }
}
