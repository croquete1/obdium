use super::table::quoted;
use super::*;
use obdium::diagnostic_session::live_monitor::Period;
use obdium::live_data::{EcuLiveReading, LivePid, LiveRead};
use obdium::pid_support::EcuSource;
use obdium::scalar::{Scalar, Unit};
use std::time::Duration;

#[test]
fn text_cells_escape_separators_and_refuse_formula_or_control_prefixes() {
    for unsafe_label in [
        "",
        "=SUM(A1)",
        "@x",
        "+1",
        "-2",
        " x",
        "\nZ",
        "\rM",
        "\u{a0}=1",
        "\u{feff}=2",
        "\t3",
        "４\n1",
        "＝5",
        "＠A",
        "＋x",
        "－5",
    ] {
        assert!(quoted(unsafe_label).is_none());
    }
    assert!(quoted(&"x".repeat(97)).is_none());
    assert_eq!(quoted("Coolant, \"A\"").unwrap(), "\"Coolant, \"\"A\"\"\"");
    assert_eq!(quoted("°C").unwrap(), "\"°C\"");
}

pub(super) fn full_history() -> Snapshot {
    let count = MAX_LIVE_HISTORY_SERIES;
    let start = Instant::now();
    let mut history = LiveHistory::default();
    let pid = LivePid::CoolantTemperature;
    let source = |i| EcuSource::Can29(0x18DAF100 + i as u32);
    let at = |step| start + Duration::from_secs(step);
    for step in 0..=60 {
        let series = LiveRead {
            pid,
            missing_sources: Vec::new(),
            readings: (0..count)
                .map(|i| EcuLiveReading {
                    source: source(i),
                    value: Scalar::new(step as f32 - 40., Unit::Celsius, None),
                    payload: Vec::new(),
                })
                .collect(),
        };
        history.record(&series, at(step));
        history.break_trends();
    }
    Snapshot {
        now: at(61),
        selected_utc: "2026-12-28T15:00:00Z".into(),
        completed: 61,
        simulated: false,
        visible_only: false,
        view: View::default(),
        lanes: (0..count)
            .map(|i| Lane {
                pid,
                source: source(i),
                period: Period::Two,
                at: Some(at(60)),
                latency: Some(Duration::from_millis(32)),
            })
            .collect(),
        history,
    }
}

#[test]
fn full_capacity_keeps_all_valid_points_and_does_not_inflate_pauses() {
    let input = full_history();
    let csv = String::from_utf8(input.encode(WatchFormat::Csv, None).unwrap()).unwrap();
    let txt = String::from_utf8(input.encode(WatchFormat::Txt, None).unwrap()).unwrap();
    let json = input.encode(WatchFormat::Json, None).unwrap();
    assert_eq!(csv.lines().count(), 7681);
    assert_eq!(txt.lines().count(), 7683);
    assert_eq!(csv.matches(",true\r\n").count(), 7680);
    assert!(csv
        .lines()
        .nth(1)
        .unwrap()
        .ends_with("\"CAN 18DAF100\",\"°C\",2,60000000000,\"observed\",-39,true"));
    assert!(csv
        .lines()
        .last()
        .unwrap()
        .ends_with("\"CAN 18DAF17F\",\"°C\",2,1000000000,\"observed\",20,true"));
    let data: serde_json::Value = serde_json::from_slice(&json).unwrap();
    assert_eq!(data["series"].as_array().unwrap().len(), 128);
    for s in data["series"].as_array().unwrap() {
        assert_eq!(s["samples"].as_array().unwrap().len(), 60);
        assert_eq!(s["samples"][0]["value"], -39.0);
        assert_eq!(s["samples"][59]["value"], 20.0);
        assert_eq!(s["last_read_latency_ns"], 32_000_000);
    }
}

#[test]
fn no_export_when_a_clock_precedes_a_measurement() {
    let mut input = full_history();
    input.now -= Duration::from_secs(2);
    assert!(Document::from_snapshot(&input).is_none());
}

#[test]
fn visible_exports_refuse_a_selection_that_no_longer_exists() {
    use super::super::demo;
    let mut board = Board {
        choices: demo::choices(),
        ..Board::default()
    };
    let (mut readings, now) = demo::Demo::example(&board.choices, Instant::now()).unwrap();
    readings.state = MonitorState::Paused;
    board.install(Run::Demo(readings));
    board.view.mode = 1;
    let (mut lanes, _, _) = board.run.as_ref().unwrap().data();
    assert_eq!(board.view.page_of(&mut lanes, &board.sources).len(), 5);
    board.view.isolated = 3;
    let expected = Snapshot::capture(&board, now, true).unwrap();
    assert_eq!(expected.lanes.len(), 1);
    assert_eq!(expected.lanes[0].source, EcuSource::Can11(0x7E9));

    let selected = board.view;
    for stale in [
        View {
            filter: board.sources.len() + 1,
            ..selected
        },
        View {
            page: 1,
            ..selected
        },
        View {
            isolated: 6,
            ..selected
        },
        View {
            page_len: 6,
            ..selected
        },
    ] {
        board.view = stale;
        assert!(Snapshot::capture(&board, now, true).is_none());
    }
    // A separate full export still explicitly selects every retained lane.
    assert_eq!(
        Snapshot::capture(&board, now, false).unwrap().lanes.len(),
        5
    );
}
