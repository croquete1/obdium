use super::*;
use obdium::diagnostic_session::live_monitor::Period;
use obdium::live_data::{EcuLiveReading, LivePid, LiveRead};
use obdium::pid_support::EcuSource;
use obdium::scalar::{Scalar, Unit};
use slint::Model;

fn lane(at: Instant) -> Lane {
    Lane {
        pid: LivePid::VehicleSpeed,
        source: EcuSource::Can11(0x7E8),
        period: Period::Five,
        at: Some(at),
        latency: Some(Duration::from_millis(42)),
    }
}

fn history(start: Instant, values: &[Option<f32>]) -> LiveHistory {
    let source = lane(start).source;
    let mut history = LiveHistory::default();
    for (i, speed) in values.iter().copied().enumerate() {
        let read = LiveRead {
            pid: LivePid::VehicleSpeed,
            readings: speed
                .map(|value| EcuLiveReading {
                    source,
                    value: Scalar::new(value, Unit::KilometersPerHour, None),
                    payload: vec![],
                })
                .into_iter()
                .collect(),
            missing_sources: if speed.is_none() {
                vec![source]
            } else {
                Vec::new()
            },
        };
        history.record(&read, start + Duration::from_secs(i as u64));
    }
    history
}

#[test]
fn histogram_includes_both_extremes_and_omits_gaps_without_rewriting_history() {
    let start = Instant::now();
    let data = history(
        start,
        &[
            Some(0.),
            Some(5.),
            None,
            Some(10.),
            Some(15.),
            Some(20.),
            Some(25.),
            Some(30.),
        ],
    );
    let at = start + Duration::from_secs(7);
    let view = View {
        mode: 2,
        cursor: 5,
        ..View::default()
    };
    let (rows, span) = project(
        &[lane(at)],
        &data,
        UnitPreferences::default(),
        &view,
        at,
        true,
    );
    let row = &rows[0];
    assert_eq!(span.span, "7");
    assert_eq!(
        span.ticks.iter().map(|t| t.to_string()).collect::<Vec<_>>(),
        ["0", "1.75", "3.5", "5.25", "7"]
    );
    assert_eq!(row.count, 7);
    assert_eq!(row.gaps, 1);
    assert_eq!(row.minimum, "0");
    assert_eq!(row.maximum, "30");
    assert_eq!(row.mean, "15");
    assert_eq!(row.latency, "42");
    assert_eq!(row.bin_width, "5");
    assert_eq!(row.peak, 2);
    assert_eq!(
        row.edges
            .iter()
            .map(|value| value.to_string())
            .collect::<Vec<_>>(),
        ["0", "5", "10", "15", "20", "25", "30"]
    );
    assert!(row.cursor.is_empty());
    assert_eq!(row.bins.iter().collect::<Vec<_>>(), [1, 1, 1, 1, 1, 2]);
    let mut prefs = UnitPreferences::default();
    prefs.set_speed(Unit::MilesPerHour);
    let (rows, _) = project(&[lane(at)], &data, prefs, &view, at, false);
    assert_eq!(rows[0].unit, "mph");
    assert_eq!(rows[0].maximum, "18.641");
    assert_eq!(rows[0].status, ReadingState::Historical);
    let saved = data.series_for(LivePid::VehicleSpeed).next().unwrap();
    assert_eq!(
        saved.samples().last().unwrap().unit,
        Unit::KilometersPerHour
    );
    assert_eq!(saved.samples().last().unwrap().value, 30.0);
}

#[test]
fn stale_missing_and_real_zero_remain_distinct_on_the_same_series() {
    let start = Instant::now();
    let first = history(start, &[Some(0.)]);
    let view = View {
        mode: 2,
        ..View::default()
    };
    let (observed, _) = project(
        &[lane(start)],
        &first,
        Default::default(),
        &view,
        start,
        true,
    );
    assert_eq!(observed[0].status, ReadingState::Observed);
    assert_eq!(observed[0].value, "0");
    assert_eq!(observed[0].bins.iter().collect::<Vec<_>>(), [1]);
    let now = start + Duration::from_secs(5);
    let (stale, _) = project(&[lane(start)], &first, Default::default(), &view, now, true);
    assert_eq!(stale[0].status, ReadingState::Stale);
    assert_eq!(stale[0].age, "5");
    let last = history(start, &[Some(0.), None]);
    let (missing, _) = project(
        &[lane(start + Duration::from_secs(1))],
        &last,
        Default::default(),
        &view,
        now,
        true,
    );
    assert_eq!(missing[0].status, ReadingState::Missing);
    assert!(missing[0].value.is_empty());
    assert_eq!(missing[0].mean, "0");
    assert_eq!(missing[0].gaps, 1);
    let (invalid, _) = project(&[lane(now)], &last, Default::default(), &view, start, true);
    assert_eq!(invalid[0].status, ReadingState::Invalid);
    assert!(invalid[0].value.is_empty());
}

#[test]
fn compare_uses_elapsed_time_and_never_joins_disconnected_points() {
    let start = Instant::now();
    let point = |second, value| {
        Some(LiveHistorySample {
            observed_at: start + Duration::from_secs(second),
            value,
            unit: Unit::KilometersPerHour,
        })
    };
    let series = [point(0, 0.), point(2, 5.), None, point(10, 10.)];
    let stats = statistics(&series).unwrap();
    assert_eq!(
        overlay(&series, &stats, start, Duration::from_secs(10)),
        "M 2.000 95.000 L 21.200 50.000 M 98.000 3.500 L 98.000 6.500"
    );
    assert!(statistics(&[None, None]).is_none());
    assert!(statistics(&[point(0, 1.0), point(1, f32::NAN)]).is_none());
    assert_eq!(number(0.000_1), "1.000e-4");
}

#[test]
fn zoom_counts_valid_values_and_keeps_intervening_breaks() {
    let start = Instant::now();
    let values = (0..160)
        .map(|i| (i % 2 == 0).then_some(i as f32))
        .collect::<Vec<_>>();
    let data = history(start, &values);
    let at = start + Duration::from_secs(159);
    for (window, expected) in [15, 30, 60].into_iter().enumerate() {
        let view = View {
            window,
            cursor: expected * 2 - 1,
            ..View::default()
        };
        let (rows, _) = project(&[lane(at)], &data, Default::default(), &view, at, true);
        let row = &rows[0];
        assert_eq!(row.gaps, expected as i32);
        assert_eq!(row.count, expected as i32);
        assert_eq!(row.cursor, (160 - 2 * expected).to_string());
        assert_eq!(row.cursor_age, (2 * expected - 1).to_string());
        assert_eq!(row.status, ReadingState::Missing);
    }
}

#[test]
fn histogram_cursor_uses_the_same_inclusive_end_and_exclusive_intervals_as_counts() {
    let start = Instant::now();
    let data = history(
        start,
        &[Some(0.), Some(5.), None, Some(10.), Some(30.), Some(15.)],
    );
    let at = start + Duration::from_secs(5);
    for (cursor, expected_bin) in [(0, 0), (1, 6), (2, 3), (3, 0), (4, 2), (5, 1)] {
        let view = View {
            mode: 2,
            cursor,
            ..View::default()
        };
        let (rows, _) = project(&[lane(at)], &data, Default::default(), &view, at, false);
        assert_eq!(rows[0].cursor_bin, expected_bin);
        if expected_bin > 0 {
            assert!(rows[0].bins.row_data((expected_bin - 1) as usize).unwrap() > 0);
        }
    }
    let flat = history(start, &[Some(0.), Some(0.)]);
    let view = View {
        mode: 2,
        cursor: 1,
        ..View::default()
    };
    let (rows, _) = project(&[lane(at)], &flat, Default::default(), &view, at, false);
    assert_eq!(rows[0].cursor_bin, 1);
    assert_eq!(rows[0].cursor, "0");
}

#[test]
fn numbered_overlay_uses_a_real_point_and_coincident_markers_can_be_isolated() {
    let start = Instant::now();
    let data = history(start, &[Some(0.), None, Some(10.)]);
    let at = start + Duration::from_secs(2);
    let mut view = View {
        mode: 1,
        ..View::default()
    };
    let (rows, _) = project(&[lane(at)], &data, Default::default(), &view, at, false);
    assert!(rows[0].has_marker);
    assert!(matches!(
        (rows[0].marker_x, rows[0].marker_y),
        (2.0, 95.0) | (98.0, 5.0)
    ));
    let data = history(start, &[Some(0.)]);
    let lanes = [lane(start), lane(start)];
    let (rows, _) = project(&lanes, &data, Default::default(), &view, start, false);
    assert_eq!(rows.iter().filter(|r| r.has_marker).count(), 1);
    assert!(rows.iter().all(|r| !r.overlay.is_empty()));
    view.isolated = 2;
    let (rows, _) = project(&lanes, &data, Default::default(), &view, start, false);
    assert!(rows[1].has_marker);
    assert_eq!((rows[1].marker_x, rows[1].marker_y), (50., 50.));
}
