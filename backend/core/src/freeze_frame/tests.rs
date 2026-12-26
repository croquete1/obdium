use super::*;
use crate::scalar::Unit;
use Observation::{Missing, Negative, NoData, NotRequested, Unsupported, Value};

const FIRST: EcuSource = EcuSource::Can11(0x7E8);
const SECOND: EcuSource = EcuSource::Can11(0x7E9);
// Deliberately unrelated Mode 01 support. One ECU reports every bit, the other none.
const PAIR: &str = "7E8 06 41 00 FF FF FF FF\r7E9 06 41 00 00 00 00 00";
const SINGLE: &str = "7E8 06 41 00 00 00 00 00";
const SPEED: &str = "7E8 07 42 00 00 40 08 00 00";
const BOTH: &str = "7E8 07 42 00 00 40 08 00 00\r7E9 07 42 00 00 40 08 00 00";
const CODE: &str = "7E8 05 42 02 00 01 23";

fn begin(probe: &str, pid: Option<LivePid>) -> FrameRequest {
    let inventory = Pid00Inventory::from_offline_automatic_probe("A6", probe).unwrap();
    let request = FrameRequest::from_probe(&inventory, pid).unwrap();
    assert_eq!(request.command(), "020000");
    request
}

fn next(request: FrameRequest, raw: &str, command: &str) -> FrameRequest {
    let FrameStep::Next(request) = request.advance(raw).unwrap() else {
        panic!("lost a verified continuation");
    };
    assert_eq!(request.command(), command);
    request
}

fn finish(request: FrameRequest, raw: &str) -> FrameRead {
    let FrameStep::Complete(read) = request.advance(raw).unwrap() else {
        panic!("unexpected continuation");
    };
    read
}

#[test]
fn only_mode_02_support_and_a_stored_code_enable_a_measurement() {
    let request = begin(PAIR, Some(LivePid::VehicleSpeed));
    let identity = next(
        request,
        "7E9 07 42 00 00 40 08 00 00\r7E8 07 42 00 00 00 00 00 00",
        "020200",
    );
    let sample = next(identity, "7E9 05 42 02 00 C1 23", "020D00");
    let report = finish(sample, "7E9 04 42 0D 00 00");
    assert_eq!(report.protocol(), ObdProtocol::Can11At500);
    assert_eq!(report.requested(), Some(LivePid::VehicleSpeed));
    assert_eq!(report.sources().len(), 2);
    assert!(matches!(report.sources[&FIRST].identity, Unsupported));
    assert!(matches!(report.sources[&FIRST].measurement, Unsupported));
    let row = &report.sources[&SECOND];
    let Value(map) = &row.availability else {
        panic!("no support")
    };
    assert_eq!(map.payload(), &[0x42, 0, 0, 0x40, 0x08, 0, 0]);
    assert_eq!(map.support(0x0C), PidSupport::ReportedUnsupported);
    assert_eq!(map.support(0x21), PidSupport::Unknown);
    let Value(id) = &row.identity else {
        panic!("no identity")
    };
    assert_eq!(id.code.as_deref(), Some("U0123"));
    assert_eq!(id.frame, Some(0));
    assert_eq!(id.payload, [0x42, 2, 0, 0xC1, 0x23]);
    let Value(sample) = &row.measurement else {
        panic!("no speed")
    };
    assert_eq!(sample.ecu, id.ecu);
    assert_eq!(sample.payload, [0x42, 0x0D, 0, 0]);
    assert_eq!(sample.value.value, 0.0);
    assert_eq!(sample.value.unit, Unit::KilometersPerHour);
}

#[test]
fn absent_code_or_unrequested_or_unreported_value_stops_after_identity() {
    for (pid, code) in [
        (Some(LivePid::VehicleSpeed), "00 00"),
        (None, "03 00"),
        (Some(LivePid::EngineSpeed), "03 00"),
    ] {
        let identity = next(begin(SINGLE, pid), SPEED, "020200");
        let read = finish(identity, &format!("7E8 05 42 02 00 {code}"));
        let row = &read.sources[&FIRST];
        let Value(id) = &row.identity else {
            panic!("no DTC observation")
        };
        assert_eq!(id.code.as_deref(), (code != "00 00").then_some("P0300"));
        if pid == Some(LivePid::EngineSpeed) {
            assert!(matches!(row.measurement, Unsupported));
        } else {
            assert!(matches!(row.measurement, NotRequested));
        }
    }
    let report = finish(
        begin(SINGLE, Some(LivePid::VehicleSpeed)),
        "7E8 07 42 00 00 00 08 00 00",
    );
    assert!(matches!(report.sources[&FIRST].identity, Unsupported));
    assert!(matches!(report.sources[&FIRST].measurement, NotRequested));
}

#[test]
fn partial_or_negative_steps_preserve_evidence_without_continuation() {
    let start = || begin(PAIR, Some(LivePid::VehicleSpeed));
    let support = finish(start(), SPEED);
    assert!(matches!(support.sources[&FIRST].availability, Value(_)));
    assert!(matches!(support.sources[&FIRST].identity, NotRequested));
    assert!(matches!(support.sources[&SECOND].availability, Missing));
    let refusal = finish(start(), &format!("{SPEED}\r7E9 03 7F 02 11"));
    assert!(matches!(
        refusal.sources[&SECOND].availability,
        Negative([0x7F, 2, 0x11])
    ));
    let pending = finish(
        next(start(), BOTH, "020200"),
        &format!("7E9 03 7F 02 78\r{CODE}"),
    );
    assert!(matches!(
        pending.sources[&SECOND].identity,
        Negative([0x7F, 2, 0x78])
    ));
    assert!(matches!(pending.sources[&FIRST].identity, Value(_)));
    assert!(matches!(pending.sources[&FIRST].measurement, NotRequested));
    let sample = || {
        next(
            next(start(), BOTH, "020200"),
            &format!("{CODE}\r7E9 05 42 02 00 01 24"),
            "020D00",
        )
    };
    let mixed = finish(sample(), "7E8 04 42 0D 00 3C\r7E9 03 7F 02 22");
    let Value(speed) = &mixed.sources[&FIRST].measurement else {
        panic!("lost speed")
    };
    assert_eq!(speed.value.value, 60.0);
    assert!(matches!(
        mixed.sources[&SECOND].measurement,
        Negative([0x7F, 2, 0x22])
    ));
    let partial = finish(sample(), "7E8 04 42 0D 00 00");
    assert!(matches!(partial.sources[&SECOND].measurement, Missing));
    let missing = finish(sample(), "\rNO DATA\r");
    assert!(missing
        .sources
        .values()
        .all(|row| matches!(row.measurement, NoData)));
    let missing = finish(next(start(), BOTH, "020200"), "NODATA");
    assert!(missing
        .sources
        .values()
        .all(|row| matches!(row.identity, NoData)));
    let missing = finish(start(), "no data");
    assert!(missing
        .sources
        .values()
        .all(|row| matches!(row.availability, NoData)));
}

#[test]
fn accepts_all_six_fixed_scales_on_split_extended_can_without_changing_the_index() {
    let probe = Pid00Inventory::from_offline_automatic_probe("A7", "18DAF110 06 41 00 00 00 00 00")
        .unwrap();
    for (pid, command, len, data, value, unit) in [
        (
            LivePid::EngineLoad,
            "020400",
            "04",
            "33",
            20.0,
            Unit::Percent,
        ),
        (
            LivePid::CoolantTemperature,
            "020500",
            "04",
            "20",
            -8.0,
            Unit::Celsius,
        ),
        (
            LivePid::EngineSpeed,
            "020C00",
            "05",
            "1A F8",
            1726.0,
            Unit::RPM,
        ),
        (
            LivePid::VehicleSpeed,
            "020D00",
            "04",
            "58",
            88.0,
            Unit::KilometersPerHour,
        ),
        (
            LivePid::IntakeAirTemperature,
            "020F00",
            "04",
            "00",
            -40.0,
            Unit::Celsius,
        ),
        (
            LivePid::ThrottlePosition,
            "021100",
            "04",
            "FF",
            100.0,
            Unit::Percent,
        ),
    ] {
        let start = FrameRequest::from_probe(&probe, Some(pid)).unwrap();
        let identity = next(start, "18 DA F1 10 07 42 00 00 58 1A 80 00", "020200");
        let sample = next(identity, "18 DA F1 10 05 42 02 00 03 00", command);
        let report = finish(
            sample,
            &format!("18 DA F1 10 {len} 42 {} 00 {data}", &command[2..4]),
        );
        assert_eq!(report.protocol(), ObdProtocol::Can29At500);
        assert_eq!(report.requested(), Some(pid));
        let row = &report.sources()[&EcuSource::Can29(0x18DAF110)];
        let Value(sample) = &row.measurement else {
            panic!("no measurement")
        };
        assert_eq!(sample.value.unit, unit);
        assert!((sample.value.value - value).abs() < 0.00001);
    }
    for pid in [LivePid::MassAirFlow, LivePid::ManifoldAbsolutePressure] {
        assert!(matches!(
            FrameRequest::from_probe(&probe, Some(pid)),
            Err(FrameError::UnsupportedParameter)
        ));
    }
}

#[test]
fn support_rejects_non_can_unknown_and_ambiguous_evidence() {
    let legacy =
        Pid00Inventory::from_offline_automatic_probe("A3", "48 6B 10 41 00 00 00 00 00 04")
            .unwrap();
    assert!(matches!(
        FrameRequest::from_probe(&legacy, None),
        Err(FrameError::UnsupportedProbe)
    ));
    let probe = Pid00Inventory::from_offline_automatic_probe("A6", SINGLE).unwrap();
    let ecu = probe.ecus()[0];
    for (protocol, ecus) in [
        (probe.protocol(), vec![]),
        (probe.protocol(), vec![ecu, ecu]),
        (crate::protocol::ObdProtocol::Can29At250, vec![ecu]),
        (probe.protocol(), legacy.ecus().to_vec()),
    ] {
        assert!(matches!(
            FrameRequest::new(protocol, &ecus, None),
            Err(FrameError::UnsupportedProbe)
        ));
    }
    for raw in [
        "",
        "7E8 07 41 00 00 40 08 00 00",
        "7E8 07 42 20 00 40 08 00 00",
        "7E8 07 42 00 01 40 08 00 00",
        "7E8 06 42 00 00 40 08 00",
        "7E8 07 42 00 00 40 08 00",
        "7E8 07 42 00 00 40 08 00 GG",
        "7E8 03 7F 01 11",
        "7E8 04 7F 02 78 01",
        "7E8 03 7F 02 78\r7E8 07 42 00 00 40 08 00 00",
        "7E8 07 42 00 00 40 08 00 00\rNO DATA",
    ] {
        assert!(begin(SINGLE, None).advance(raw).is_err(), "{raw}");
    }
    assert!(begin(SINGLE, None).advance(&" ".repeat(65537)).is_err());
    let unexpected = begin(SINGLE, None).advance("7E8 03 7F 02 78\r7E9 03 7F 02 11");
    assert!(matches!(
        unexpected,
        Err(FrameError::UnexpectedSource(SECOND))
    ));
}

#[test]
fn every_step_rechecks_the_eligible_sources_frame_service_pid_and_width() {
    let request = || begin(PAIR, Some(LivePid::VehicleSpeed));
    let identity = || {
        next(
            request(),
            "7E8 07 42 00 00 40 08 00 00\r7E9 07 42 00 00 00 08 00 00",
            "020200",
        )
    };
    let wrong = identity().advance(&format!("{CODE}\r7E9 05 42 02 00 03 00"));
    assert!(matches!(wrong, Err(FrameError::UnexpectedSource(SECOND))));
    for raw in [
        "7E8 04 41 02 00 10",
        "7E8 05 42 02 01 00 10",
        "7E8 05 42 00 00 01 23",
        "7E8 04 42 02 00 05",
    ] {
        assert!(identity().advance(raw).is_err(), "{raw}");
    }
    let sample = || {
        next(
            next(request(), BOTH, "020200"),
            &format!("{CODE}\r7E9 05 42 02 00 00 00"),
            "020D00",
        )
    };
    for raw in [
        "7E8 03 41 0D 00",
        "7E8 04 42 0D 01 00",
        "7E8 04 42 0C 00 00",
        "7E8 05 42 0D 00 00 00",
        "7E8 03 7F 01 78",
    ] {
        assert!(sample().advance(raw).is_err(), "{raw}");
    }
    let wrong = sample().advance("7E8 04 42 0D 00 01\r7E9 04 42 0D 00 00");
    assert!(matches!(wrong, Err(FrameError::UnexpectedSource(SECOND))));
}

#[test]
fn the_input_limit_applies_before_recognizing_an_adapter_status() {
    let at_limit = format!(
        "{}NO DATA",
        " ".repeat(crate::isotp::MAX_ELM_REPLY_BYTES - 7)
    );
    let report = finish(begin(SINGLE, None), &at_limit);
    assert!(matches!(report.sources[&FIRST].availability, NoData));
    let too_large = format!(" {at_limit}");
    assert!(matches!(
        begin(SINGLE, None).advance(&too_large),
        Err(FrameError::InvalidReply(FreezeFrameError::Transport(
            crate::isotp::IsoTpError::ReplyTooLarge
        )))
    ));
}
