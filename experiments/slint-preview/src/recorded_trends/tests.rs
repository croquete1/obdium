use super::*;
use crate::{recording::tests::TemporaryRecording, ReplayKind};
use obdium::{
    replay::{RecordedLiveReply, RecordedLiveValue},
    OBD,
};
use slint::Model;

const SPEED: LivePid = LivePid::VehicleSpeed;

fn next(
    core: &mut OBD,
    history: &mut History,
    pid: LivePid,
) -> Result<Vec<ReplayRow>, ReplayError> {
    history.receive(pid, core.next_ordered_live_read(pid))
}

#[test]
fn recorded_trends_keep_sources_request_order_and_gaps() {
    let file = TemporaryRecording::new(br#"[
        {"request":"010D","request_type":"PIDCommand","response":"7E8 03 41 0D 00\r7E9 03 41 0D 20"},
        {"request":"010C","request_type":"PIDCommand","response":"7E8 04 41 0C 1A F9"},
        {"request":"010D","request_type":"PIDCommand","response":"7E8 03 41 0D 2A\r7E9 03 7F 01 22"},
        {"request":"010D","request_type":"PIDCommand","response":"NO DATA"},
        {"request":"010D","request_type":"PIDCommand","response":"7E8 03 41 0D 64\r7E9 03 41 0D 21"}
    ]"#);
    let mut core = OBD::new();
    crate::recording::start_replay(&mut core, &file.0).unwrap();
    let mut history = History::default();
    let mut units = UnitPreferences::default();
    let rows = next(&mut core, &mut history, SPEED).unwrap();
    assert_eq!(rows[0].sample.value, "0");
    assert_eq!(rows[1].sample.value, "32");
    next(&mut core, &mut history, LivePid::EngineSpeed).unwrap();
    let rows = next(&mut core, &mut history, SPEED).unwrap();
    assert_eq!(rows[1].kind, ReplayKind::Negative);
    assert_eq!(rows[1].nrc, "22");
    let rows = next(&mut core, &mut history, SPEED).unwrap();
    assert_eq!(rows[0].kind, ReplayKind::NoData);
    let window = history.display(SPEED, units);
    let prior = window.charts.row_data(1).unwrap();
    assert_eq!(prior.latest, "32");
    assert_eq!(prior.latest_entry, "1");
    assert_eq!(prior.gaps, "2");
    let rows = next(&mut core, &mut history, SPEED).unwrap();
    let window = history.display(SPEED, units);
    assert_eq!(window.first_entry, "1");
    assert_eq!(window.last_entry, "5");
    assert_eq!(window.positions, "4");
    assert_eq!(window.charts.row_count(), 2);
    let primary = window.charts.row_data(0).unwrap();
    assert_eq!(primary.source, "CAN 7E8");
    assert_eq!(primary.sample_count, "3");
    assert_eq!(primary.gaps, "1");
    assert_eq!(primary.minimum, "0");
    assert_eq!(primary.maximum, "100");
    assert_eq!(primary.latest, "100");
    assert_eq!(primary.latest_entry, "5");
    assert_eq!(
        primary.commands,
        "M 2.00 91.82 L 34.00 56.69 M 96.50 8.18 L 99.50 8.18 M 98.00 6.68 L 98.00 9.68"
    );
    let other = window.charts.row_data(1).unwrap();
    assert_eq!(other.source, "CAN 7E9");
    assert_eq!(other.gaps, "2");
    assert_eq!(other.sample_count, "2");
    assert_eq!(other.minimum, "32");
    assert_eq!(other.latest, "33");
    assert_eq!(other.commands.matches("M ").count(), 4);
    // The second file entry is RPM. Both speed traces must address the
    // remaining entries by their real file numbers, even where an ECU is absent.
    for readings in [&primary.marks.readings, &other.marks.readings] {
        assert_eq!(
            readings
                .iter()
                .map(|r| r.reference.to_string())
                .collect::<Vec<_>>(),
            ["1", "3", "4", "5"]
        );
    }
    assert_eq!(primary.marks.readings.row_data(0).unwrap().value, "0");
    assert_eq!(primary.marks.readings.row_data(1).unwrap().value, "42");
    assert!(other.marks.readings.row_data(1).unwrap().value.is_empty());
    assert!(primary.marks.readings.row_data(2).unwrap().value.is_empty());
    assert_eq!(other.marks.readings.row_data(3).unwrap().value, "33");
    units.set_speed(Unit::MilesPerHour);
    let changed = history.display(SPEED, units).charts.row_data(0).unwrap();
    assert_eq!(changed.latest, "62.14");
    assert_eq!(changed.latest, rows[0].sample.alternate_value);
    assert_eq!(changed.unit, "mph");
    assert_eq!(changed.marks.readings.row_data(3).unwrap().value, "62.14");
    assert_eq!(changed.commands, primary.commands);
    assert!(matches!(
        next(&mut core, &mut history, SPEED),
        Err(ReplayError::EndOfRequestStream)
    ));
    assert_eq!(history.display(SPEED, units).charts.row_count(), 2);
    let rpm = history.display(LivePid::EngineSpeed, units);
    assert_eq!(rpm.first_entry, "2");
    assert_eq!(rpm.positions, "1");
    assert_eq!(rpm.charts.row_data(0).unwrap().latest, "1726.25");
}

#[test]
fn replay_preserves_text_but_never_infers_missing_sources_or_scaling() {
    let file = TemporaryRecording::new(
        br#"[
        {"request":"010D","request_type":"PIDCommand","response":"41 0D 2A"},
        {"request":"010D","request_type":"PIDCommand","response":""},
        {"request":"010D","request_type":"PIDCommand","response":"7E8 03 41 0D 2B"},
        {"request":"010B","request_type":"PIDCommand","response":"7E8 03 41 0B 64"},
        {"request":"010D","request_type":"PIDCommand","response":"7E8 03 41 0C 02"},
        {"request":"010D","request_type":"PIDCommand","response":"7E8 03 41 0D 2C"}
    ]"#,
    );
    let mut core = OBD::new();
    crate::recording::start_replay(&mut core, &file.0).unwrap();
    let mut history = History::default();
    let units = UnitPreferences::default();
    let rows = next(&mut core, &mut history, SPEED).unwrap();
    assert_eq!(rows[0].sample.value, "42");
    let first = history.display(SPEED, units);
    assert!(first.anonymous);
    assert_eq!(first.charts.row_count(), 0);
    assert_eq!(
        next(&mut core, &mut history, SPEED).unwrap()[0].kind,
        ReplayKind::Empty
    );
    next(&mut core, &mut history, SPEED).unwrap();
    let chart = history.display(SPEED, units).charts.row_data(0).unwrap();
    assert_eq!(chart.gaps, "2");
    assert_eq!(chart.minimum, "43");
    let map = LivePid::ManifoldAbsolutePressure;
    let raw = next(&mut core, &mut history, map).unwrap();
    assert_eq!(raw[0].kind, ReplayKind::ScaleRequired);
    assert_eq!(raw[0].payload, "41 0B 64");
    assert_eq!(history.display(map, units).charts.row_count(), 0);
    assert!(matches!(
        next(&mut core, &mut history, SPEED),
        Err(ReplayError::InvalidResponse)
    ));
    assert_eq!(history.display(SPEED, units).charts.row_count(), 0);
    next(&mut core, &mut history, SPEED).unwrap();
    let restarted = history.display(SPEED, units);
    assert_eq!(restarted.first_entry, "6");
    assert_eq!(restarted.positions, "1");
    assert!(!restarted.anonymous);
}

fn speed(entry: usize, source: CanId, value: u8) -> RecordedLiveRead {
    RecordedLiveRead {
        entry,
        pid: SPEED,
        outcome: RecordedLiveOutcome::Replies(vec![RecordedLiveReply {
            source: Some(source),
            payload: vec![0x41, 0x0d, value],
            value: RecordedLiveValue::Measurement(Scalar {
                value: f32::from(value),
                unit: Unit::KilometersPerHour,
            }),
        }]),
    }
}

#[test]
fn replay_bounds_history_and_rejects_repeated_positions() {
    let mut history = History::default();
    let source = CanId::Standard(0x7E8);
    let units = UnitPreferences::default();
    for index in 1..=61_u8 {
        history
            .receive(SPEED, Ok(speed(usize::from(index), source, index)))
            .unwrap();
    }
    let limited = history.display(SPEED, units);
    assert!(limited.truncated);
    assert_eq!(limited.first_entry, "2");
    assert_eq!(limited.last_entry, "61");
    assert_eq!(limited.positions, "60");
    let readings = limited.charts.row_data(0).unwrap().marks.readings;
    assert_eq!(readings.row_count(), 60);
    assert_eq!(readings.row_data(0).unwrap().reference, "2");
    assert_eq!(readings.row_data(59).unwrap().reference, "61");
    assert!(readings.row_data(60).is_none());
    assert_eq!(limited.charts.row_data(0).unwrap().minimum, "2");
    assert!(matches!(
        history.receive(SPEED, Ok(speed(61, source, 0))),
        Err(ReplayError::InvalidResponse)
    ));
    assert_eq!(history.display(SPEED, units).charts.row_count(), 0);
    for address in 0..=32_u8 {
        let id = CanId::Extended(0x18DAF100 + u32::from(address));
        history
            .receive(SPEED, Ok(speed(usize::from(address) + 1, id, 42)))
            .unwrap();
    }
    let too_many = history.display(SPEED, units);
    assert!(too_many.too_many_sources);
    assert_eq!(too_many.charts.row_count(), 0);
    assert!(chart_slots([None, None].into_iter()).is_none());
    assert!(chart_slots([Some(5.0), Some(f32::NAN)].into_iter()).is_none());
}

#[test]
fn configured_maf_retains_the_verified_scale_through_the_native_replay_chart() {
    let file = TemporaryRecording::new(br#"[
        {"request":"0100","request_type":"PIDCommand","response":"7E8 06 41 00 00 01 00 01\r","transaction_id":77},
        {"request":"AT DPN","request_type":"ATCommand","response":"A6\r","transaction_id":77},
        {"request":"0120","request_type":"PIDCommand","response":"7E8 06 41 20 00 00 00 01\r","transaction_id":77},
        {"request":"0140","request_type":"PIDCommand","response":"7E8 06 41 40 00 01 00 00\r","transaction_id":77},
        {"request":"AT DPN","request_type":"ATCommand","response":"A6\r","transaction_id":77},
        {"request":"0150","request_type":"PIDCommand","response":"7E8 06 41 50 64 00 00 00\r","transaction_id":77},
        {"request":"0110","request_type":"PIDCommand","response":"7E8 04 41 10 FF FF\r","transaction_id":77}
    ]"#);
    let mut core = OBD::new();
    crate::recording::start_replay(&mut core, &file.0).unwrap();
    let mut history = History::default();
    let pid = LivePid::MassAirFlow;
    let rows = history
        .receive(pid, core.next_ordered_configured_live_read(pid))
        .unwrap();
    assert_eq!(rows[0].kind, ReplayKind::ConfiguredMeasurement);
    assert_eq!(rows[0].sample.value, "1000");
    let display = history.display(pid, UnitPreferences::default());
    assert!(!display.conversion_failed);
    let chart = display.charts.row_data(0).expect("verified MAF trend");
    assert_eq!(chart.source, "CAN 7E8");
    assert_eq!(chart.latest_entry, "7");
    assert_eq!(chart.latest, "1000");
    assert_eq!(chart.unit, "g/s");
}
