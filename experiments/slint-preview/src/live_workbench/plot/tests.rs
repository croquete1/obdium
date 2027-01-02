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
fn export_peak_keeps_signed_latest_tie_and_never_crosses_missing_readings() {
    let start = Instant::now();
    let point = |second, value| {
        Some(LiveHistorySample {
            observed_at: start + Duration::from_secs(second),
            value,
            unit: Unit::KilometersPerHour,
        })
    };
    let points = [
        point(0, 0.),
        point(1, 4.),
        None,
        point(6, 100.),
        point(9, 96.),
    ];
    let mut row = WatchTrace::default();
    let (peak, levels) = export_changes(&points).unwrap();
    assert_eq!(levels, [1., 0., 0., -1.]);
    export_peak(&mut row, peak);
    assert_eq!(row.export_pair, 4);
    assert_eq!(row.export_delta, "-4");
    assert_eq!(row.export_elapsed, "3");
    assert!(peak_change(&points[1..4]).is_none());
    let flat = peak_change(&[point(1, 0.), point(3, 0.), point(4, 0.)]).unwrap();
    assert_eq!(
        (flat.index, flat.delta, flat.elapsed),
        (1, 0., Duration::from_secs(1))
    );
}

#[test]
fn card_changes_compare_amplitudes_without_sharing_peak_selection_or_filling_gaps() {
    let start = Instant::now();
    let end = start + Duration::from_secs(2);
    let series = |ecu, unit, values: [Option<f32>; 3]| {
        let points = values
            .into_iter()
            .enumerate()
            .map(|(i, v)| {
                v.map(|value| LiveHistorySample {
                    observed_at: start + Duration::from_secs(i as u64),
                    unit,
                    value,
                })
            })
            .collect();
        prepare_card(
            &Lane {
                source: EcuSource::Can11(ecu),
                ..lane(end)
            },
            Some(points),
            end,
            true,
            None,
            Some(0),
        )
    };
    let km = Unit::KilometersPerHour;
    let mut drafts = [
        series(0x7E8, km, [Some(8.), Some(6.), Some(7.)]),
        series(0x7E9, km, [Some(2.), Some(2.), Some(10.)]),
        series(0x7EA, km, [Some(0.), None, Some(120.)]),
        series(0x7EB, Unit::MilesPerHour, [Some(0.), Some(50.), None]),
    ];
    align_cards(&mut drafts);
    let [a, b, gap, miles] = drafts.map(|draft| draft.card);
    assert!(a.shared_changes && b.shared_changes);
    assert_eq!((a.peak_back, b.peak_back), (2, 1));
    assert_eq!(a.change_scale, "8");
    assert_eq!(a.peak_delta, "-2");
    assert_eq!(b.peak_delta, "8");
    assert!(gap.peak_delta.is_empty());
    assert_eq!(a.changes.row_data(0).unwrap().level, -0.25);
    assert_eq!(b.changes.row_data(1).unwrap().level, 1.);
    assert!(!gap.shared_changes && gap.change_scale.is_empty());
    assert!(!miles.shared_changes);
    assert_eq!(miles.change_scale, "50");
}

#[test]
fn card_bars_use_signed_changes_not_elapsed_rates_and_preserve_unpaired_slots() {
    let start = Instant::now();
    let at = start + Duration::from_secs(8);
    let sample = |value, offset| {
        Some(LiveHistorySample {
            observed_at: start + Duration::from_secs(offset),
            value,
            unit: Unit::KilometersPerHour,
        })
    };
    let points = [
        sample(0., 0),
        sample(4., 4),
        sample(2., 5),
        None,
        sample(0., 7),
        sample(0., 8),
    ];
    let row = card(&lane(at), Some(&points), at, true, None, Some(0));
    assert_eq!((row.peak_back, row.rise_back, row.fall_back), (5, 5, 4));
    assert_eq!(
        row.changes.row_data(0).unwrap().detail,
        "0 → 4 km/h · Δ 4 · 4 s"
    );
    assert_eq!(
        row.changes.row_data(1).unwrap().detail,
        "4 → 2 km/h · Δ -2 · 1 s"
    );
    assert!(row.changes.row_data(2).unwrap().detail.is_empty());
    assert_eq!(row.changes.row_data(1).unwrap().interval, "4–5");
    assert!(row.changes.row_data(2).unwrap().interval.is_empty());
    let file = card(
        &lane(at),
        Some(&points),
        at,
        false,
        Some(start - Duration::from_secs(60)),
        Some(0),
    );
    assert_eq!(file.changes.row_data(1).unwrap().interval, "64–65");
    assert_eq!(
        row.changes.row_data(4).unwrap().detail,
        "0 → 0 km/h · Δ 0 · 1 s"
    );
    let running = card(&lane(at), Some(&points), at, true, None, None);
    assert!(running
        .changes
        .iter()
        .all(|bar| bar.detail.is_empty() && bar.interval.is_empty()));
    assert_eq!((row.rises, row.falls, row.unchanged), (1, 1, 1));
    assert_eq!(row.change_scale, "4");
    assert_eq!(
        row.changes
            .iter()
            .map(|b| b.paired.then_some(b.level))
            .collect::<Vec<_>>(),
        [Some(1.), Some(-0.5), None, None, Some(0.)]
    );
    let flat = card(
        &lane(at),
        Some(&points[4..]),
        at,
        false,
        Some(start),
        Some(0),
    );
    assert!(flat.flat);
    assert_eq!(
        (flat.axis_start.as_str(), flat.axis_end.as_str()),
        ("7", "8")
    );
    assert!(!running.flat);
    assert_eq!(
        (running.axis_start.as_str(), running.axis_end.as_str()),
        ("0", "8")
    );
    let single = card(&lane(at), Some(&points[5..]), at, false, Some(start), None);
    assert_eq!(
        (single.axis_start.as_str(), single.axis_end.as_str()),
        ("8", "8")
    );
    assert!(single.flat);
    assert_eq!(flat.unchanged, 1);
    assert_eq!(flat.change_scale, "0");
    assert_eq!(flat.changes.row_data(0).unwrap().level, 0.);
    let disconnected = card(&lane(at), Some(&points[2..5]), at, true, None, None);
    assert_eq!(disconnected.changes.row_count(), 0);
    assert!(disconnected.change_scale.is_empty());
}

#[test]
fn coverage_tracks_read_order_in_every_view_even_without_a_numeric_sample() {
    let start = Instant::now();
    let at = start + Duration::from_secs(4);
    for mode in 0..=2 {
        let view = View {
            mode,
            ..View::default()
        };
        // Live history coalesces consecutive misses after a real sample.
        let data = history(start, &[None, Some(0.), None, None, Some(1.)]);
        let (live, _) = project(
            &[lane(at)],
            &data,
            UnitPreferences::default(),
            &view,
            at,
            true,
        );
        assert_eq!(live[0].missing_positions.iter().collect::<Vec<_>>(), [1]);
        assert_eq!(live[0].count, 2);

        // Recorded windows may retain leading and consecutive gaps.
        let sample = |value, offset| {
            Some(LiveHistorySample {
                observed_at: start + Duration::from_secs(offset),
                value,
                unit: Unit::KilometersPerHour,
            })
        };
        for (samples, missing) in [
            (
                vec![None, sample(0., 1), None, None, sample(1., 4)],
                vec![0, 2, 3],
            ),
            (vec![None; 5], vec![0, 1, 2, 3, 4]),
        ] {
            let (rows, _) = project_windows(
                &[lane(at)],
                vec![Some(samples)],
                &view,
                at,
                false,
                Some(start),
            );
            assert_eq!(
                rows[0].missing_positions.iter().collect::<Vec<_>>(),
                missing
            );
            assert_eq!(rows[0].gaps as usize, missing.len());
            assert_eq!(rows[0].count + rows[0].gaps, 5);
        }
    }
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
    // 25 and 30 share a bin, but have different heights. The missing
    // slot between 5 and 10 cannot be bridged by the reading-order line.
    let levels = row.order_levels.iter().collect::<Vec<_>>();
    assert_eq!(levels.len(), 8);
    assert_eq!(levels[0], 100.);
    assert!((levels[1] - 83.3333).abs() < 0.001);
    assert_eq!(levels[7], 0.);
    assert_eq!(row.order_path.matches('M').count(), 2);
    assert!(row
        .order_path
        .contains("L 43.750 66.667 M 18.750 83.333 L 6.250 100.000"));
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
    assert_eq!(
        row.cumulative.iter().collect::<Vec<_>>(),
        [1, 2, 3, 4, 5, 7]
    );
    use slint::ComponentHandle;
    let ui = crate::test_window::headless_window();
    ui.global::<crate::WatchPanel>().on_number(|value| value);
    let panel = ui.global::<crate::WatchPanel>();
    crate::apply_ui_language(&ui, crate::UiLanguage::PortuguesePortugal).unwrap();
    assert_eq!(
        panel.invoke_distribution(row.clone(), 3),
        "Abaixo: 3 · No intervalo: 1 · Acima: 3"
    );
    crate::apply_ui_language(&ui, crate::UiLanguage::English).unwrap();
    for (index, expected) in [
        (0, "Below: 0 · In bin: 1 · Above: 6"),
        (3, "Below: 3 · In bin: 1 · Above: 3"),
        (5, "Below: 5 · In bin: 2 · Above: 0"),
        (-1, ""),
        (6, ""),
    ] {
        assert_eq!(panel.invoke_distribution(row.clone(), index), expected);
    }
    assert_eq!(panel.invoke_threshold(row.clone(), 0, false), "< 5 km/h");
    assert_eq!(panel.invoke_threshold(row.clone(), 5, false), "≤ 30 km/h");
    assert_eq!(panel.invoke_threshold(row.clone(), 5, true), "≥ 25 km/h");
    assert!(panel.invoke_threshold(row.clone(), -1, true).is_empty());
    assert!(panel.invoke_threshold(row.clone(), 6, false).is_empty());
    for (i, expected) in [7, 6, 5, 4, 3, 2].into_iter().enumerate() {
        let upper = panel.invoke_accumulated(row.clone(), i as i32, true);
        let lower = panel.invoke_accumulated(row.clone(), i as i32, false);
        assert_eq!(upper, expected);
        assert_eq!(upper + lower, row.count + row.bins.row_data(i).unwrap());
    }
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
    assert_eq!(observed[0].cumulative.iter().collect::<Vec<_>>(), [1]);
    let now = start + Duration::from_secs(5);
    let (stale, _) = project(&[lane(start)], &first, Default::default(), &view, now, true);
    assert_eq!(stale[0].status, ReadingState::Stale);
    assert_eq!(stale[0].age, "5");
    assert_eq!(stale[0].cursor_age, "5");
    assert!(stale[0].file_time.is_empty() && stale[0].cursor_file_time.is_empty());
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
        overlay(&series, stats.measured, start, Duration::from_secs(10)),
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
    assert_eq!(rows[0].bin_position, 50.);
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

#[test]
fn one_observation_has_one_time_tick_and_a_blank_chart_has_none() {
    let now = Instant::now();
    let view = View {
        mode: 1,
        ..View::default()
    };
    let (rows, axis) = project(
        &[lane(now)],
        &history(now, &[Some(0.)]),
        Default::default(),
        &view,
        now,
        false,
    );
    assert_eq!(rows[0].value, "0");
    assert_eq!(
        axis.ticks.iter().map(|t| t.to_string()).collect::<Vec<_>>(),
        ["0"]
    );
    let (_, empty) = project(
        &[lane(now)],
        &LiveHistory::default(),
        Default::default(),
        &view,
        now,
        false,
    );
    assert_eq!(empty.ticks.row_count(), 0);
}

#[test]
fn comparison_keeps_equal_speeds_level_and_uses_only_visible_peers() {
    let start = Instant::now();
    let end = start + Duration::from_secs(2);
    let line = |unit, first, last| {
        Some(vec![
            Some(LiveHistorySample {
                observed_at: start,
                value: first,
                unit,
            }),
            Some(LiveHistorySample {
                observed_at: end,
                value: last,
                unit,
            }),
        ])
    };
    let lanes = [
        lane(end),
        Lane {
            source: EcuSource::Can11(0x7E9),
            ..lane(end)
        },
        Lane {
            pid: LivePid::EngineSpeed,
            ..lane(end)
        },
    ];
    let data = vec![
        line(Unit::KilometersPerHour, 0., 40.),
        line(Unit::KilometersPerHour, 80., 40.),
        line(Unit::RPM, 800., 1600.),
    ];
    let mut view = View {
        mode: 1,
        cursor: 1,
        ..View::default()
    };
    let project = |view: &View| project_windows(&lanes, data.clone(), view, end, false, None).0;
    let rows = project(&view);
    assert_eq!(rows[0].cursor, "40");
    assert_eq!(rows[1].cursor, "40");
    assert_eq!(rows[0].cursor_y, 50.0);
    assert_eq!(rows[1].cursor_y, 50.0);
    assert_eq!(rows[0].overlay, "M 2.000 95.000 L 98.000 50.000");
    assert_eq!(rows[1].overlay, "M 2.000 5.000 L 98.000 50.000");
    assert_eq!(rows[2].overlay, "M 2.000 95.000 L 98.000 5.000");
    assert_eq!(rows[0].maximum, "40");
    assert_eq!(rows[1].minimum, "40");

    view.isolated = 1;
    let solo = project(&view);
    assert_eq!(solo[0].cursor_y, 5.);
    assert!(solo[1].overlay.is_empty());
    assert!(solo[2].overlay.is_empty());
}

#[test]
fn shared_scales_require_a_matching_pid_and_unit_and_reject_mixed_samples() {
    let start = Instant::now();
    let end = start + Duration::from_secs(2);
    let lanes = [
        Lane {
            pid: LivePid::EngineLoad,
            ..lane(end)
        },
        Lane {
            pid: LivePid::ThrottlePosition,
            ..lane(end)
        },
        lane(end),
        Lane {
            source: EcuSource::Can11(0x7E9),
            ..lane(end)
        },
        Lane {
            source: EcuSource::Can11(0x7EA),
            ..lane(end)
        },
    ];
    let point = |observed_at, unit, value| {
        Some(LiveHistorySample {
            observed_at,
            unit,
            value,
        })
    };
    let line = |unit, first, last| Some(vec![point(start, unit, first), point(end, unit, last)]);
    let windows = vec![
        line(Unit::Percent, 15., 30.),
        line(Unit::Percent, 90., 60.),
        line(Unit::KilometersPerHour, 10., 50.),
        line(Unit::MilesPerHour, 12., 3.),
        Some(vec![
            point(start, Unit::KilometersPerHour, 180.),
            point(end, Unit::MilesPerHour, 1.),
        ]),
    ];
    let view = View {
        mode: 1,
        cursor: 1,
        ..View::default()
    };
    let (rows, axis) = project_windows(&lanes, windows, &view, end, false, None);
    assert_eq!(axis.steps, 2);
    assert_eq!(
        rows.iter()
            .take(4)
            .map(|row| row.cursor_y)
            .collect::<Vec<_>>(),
        [5., 95., 5., 95.]
    );
    assert_eq!(rows[4].status, ReadingState::Invalid);
    assert!(rows[4].overlay.is_empty() && rows[4].cursor.is_empty());
}

#[test]
fn expanding_a_short_history_never_transfers_the_cursor_to_a_different_sample() {
    let start = Instant::now();
    let at = start + Duration::from_secs(2);
    let item = |t, value| {
        Some(LiveHistorySample {
            observed_at: t,
            value,
            unit: Unit::KilometersPerHour,
        })
    };
    let lanes = [
        lane(at),
        Lane {
            source: EcuSource::Can11(0x7E9),
            ..lane(at)
        },
    ];
    let data = vec![
        Some(vec![item(start, 5.), None, item(at, 16.)]),
        Some(vec![item(start, 0.), item(at, 8.)]),
    ];
    for mode in [0, 2] {
        let view = View {
            mode,
            cursor: 2,
            ..View::default()
        };
        let (grid, axis) = project_windows(&lanes, data.clone(), &view, at, false, None);
        assert_eq!(axis.steps, 2);
        assert_eq!(grid[0].cursor, "5");
        assert_eq!(grid[1].cursor, "");
        let mut detail = View {
            isolated: 2,
            ..view
        };
        let (solo, axis) = project_windows(&lanes, data.clone(), &detail, at, false, None);
        assert_eq!(axis.steps, 1);
        detail.update_limit(axis.steps);
        assert_eq!(detail.cursor, 0);
        assert_eq!(solo[1].cursor, "8");
        assert_eq!(solo[1].cursor_bin, 0);
    }
}

#[test]
fn histogram_edges_do_not_collapse_to_identical_labels_for_close_readings() {
    let start = Instant::now();
    let now = start + Duration::from_secs(1);
    let data = history(start, &[Some(10.), Some(10.0003)]);
    let view = View {
        mode: 2,
        cursor: 1,
        ..View::default()
    };
    let (rows, _) = project(
        &[lane(now)],
        &data,
        UnitPreferences::default(),
        &view,
        now,
        false,
    );
    let row = &rows[0];
    let edges: Vec<_> = row
        .edges
        .iter()
        .map(|edge| edge.parse::<f64>().unwrap())
        .collect();
    assert_eq!(edges.len(), 7);
    assert!(edges.windows(2).all(|pair| pair[0] < pair[1]), "{edges:?}");
    assert_eq!(row.cursor_bin, 1);
    assert_eq!(row.bins.iter().collect::<Vec<_>>(), [1, 0, 0, 0, 0, 1]);
    assert_ne!(row.minimum, row.maximum);
    assert_eq!(row.value, row.maximum);
}

#[test]
fn comparison_follows_distinct_times_instead_of_joining_unrelated_positions() {
    let start = Instant::now();
    let now = start + Duration::from_secs(3);
    let sample = |s, value| {
        Some(LiveHistorySample {
            observed_at: start + Duration::from_secs(s),
            value,
            unit: Unit::KilometersPerHour,
        })
    };
    let lanes = [
        lane(now),
        Lane {
            source: EcuSource::Can11(0x7E9),
            ..lane(now)
        },
    ];
    let windows = vec![
        Some(vec![
            sample(0, 0.),
            sample(1, 21.),
            sample(2, 42.),
            sample(3, 50.),
        ]),
        Some(vec![sample(0, 0.), sample(1, 19.), None, sample(3, 48.)]),
    ];
    // One step back from the newest distinct time. Never use the
    // earlier 19 or the later 48 to fill the missing observation.
    let mut view = View {
        mode: 1,
        cursor: 2,
        ..View::default()
    };
    let (rows, _) = project_windows(&lanes, windows.clone(), &view, now, false, None);
    assert_eq!(rows[0].cursor, "42");
    assert_eq!(rows[1].cursor, "");
    assert_eq!(rows[1].value, "48");
    assert_eq!(rows[1].gaps, 1);
    view.cursor = 3;
    let (earlier, _) = project_windows(&lanes, windows.clone(), &view, now, false, None);
    assert_eq!(earlier[0].cursor, "21");
    assert_eq!(earlier[1].cursor, "19");
    view.cursor = 4;
    let (first, _) = project_windows(&lanes, windows, &view, now, false, None);
    assert!(first.iter().all(|r| r.cursor == "0"));
}

#[test]
fn different_cadences_and_subsecond_observations_keep_their_own_times_and_units() {
    let epoch = Instant::now();
    let at = |ns| epoch + Duration::from_nanos(ns);
    let sample = |ns, value, unit| {
        Some(LiveHistorySample {
            observed_at: at(ns),
            value,
            unit,
        })
    };
    let lanes = [
        lane(at(250_000_100)),
        Lane {
            pid: LivePid::EngineSpeed,
            ..lane(at(250_000_200))
        },
    ];
    let windows = vec![
        Some(vec![
            sample(200_000_000, 30., Unit::KilometersPerHour),
            sample(250_000_100, 0., Unit::KilometersPerHour),
        ]),
        Some(vec![
            sample(200_000_000, 980., Unit::RPM),
            sample(250_000_000, 960., Unit::RPM),
            sample(250_000_200, 930., Unit::RPM),
        ]),
    ];
    // These are four instants, even when two of them would be drawn
    // inside one pixel and a millisecond clock prints the same time.
    for (cursor, elapsed, speed, rpm) in [
        (1, "0.2500002", "", "930"),
        (2, "0.2500001", "0", ""),
        (3, "0.25", "", "960"),
        (4, "0.2", "30", "980"),
    ] {
        let view = View {
            mode: 1,
            cursor,
            ..View::default()
        };
        let (rows, axis) = project_windows(
            &lanes,
            windows.clone(),
            &view,
            at(260_000_000),
            false,
            Some(epoch),
        );
        assert_eq!(axis.steps, 4);
        assert_eq!(axis.cursor_time, elapsed);
        assert_eq!(rows[0].cursor, speed);
        assert_eq!(rows[1].cursor, rpm);
        assert_eq!(rows[0].unit, "km/h");
        assert_eq!(rows[1].unit, "RPM");
    }
    let isolated = View {
        mode: 1,
        cursor: 1,
        isolated: 1,
        ..View::default()
    };
    let (rows, axis) = project_windows(&lanes, windows, &isolated, at(260_000_000), false, None);
    assert_eq!(axis.steps, 2);
    assert_eq!(axis.cursor_time, "0.0500001");
    assert_eq!(axis.cursor_x, 98.);
    assert_eq!(rows[0].cursor, "0");
    assert!(rows[1].overlay.is_empty() && rows[1].cursor.is_empty());
}

#[test]
fn an_invalid_lane_cannot_create_a_ghost_instant_or_change_the_axis() {
    let at = Instant::now();
    let later = at + Duration::from_secs(5);
    let lanes = [
        lane(at),
        Lane {
            source: EcuSource::Can11(0x7E9),
            ..lane(later)
        },
    ];
    let sample = |observed_at, value| {
        Some(vec![Some(LiveHistorySample {
            observed_at,
            value,
            unit: Unit::KilometersPerHour,
        })])
    };
    let view = View {
        mode: 1,
        cursor: 1,
        ..View::default()
    };
    for (now, value) in [(at, 15.), (later, f32::NAN)] {
        let windows = vec![sample(at, 0.), sample(later, value)];
        let (rows, axis) = project_windows(&lanes, windows, &view, now, false, None);
        assert_eq!(axis.steps, 1);
        assert_eq!(axis.cursor_time, "0");
        assert_eq!(axis.cursor_x, 50.);
        assert_eq!(axis.ticks.row_count(), 1);
        assert_eq!(rows[0].cursor, "0");
        assert_eq!(rows[1].status, ReadingState::Invalid);
        assert!(rows[1].cursor.is_empty() && rows[1].overlay.is_empty());
    }
}

#[test]
fn six_interleaved_sources_expose_all_360_observations_without_counting_breaks() {
    let start = Instant::now();
    let at = |i| start + Duration::from_secs(i);
    let lanes = (0..6)
        .map(|i| Lane {
            source: EcuSource::Can11(0x7E8 + i as u16),
            ..lane(at(i + 354))
        })
        .collect::<Vec<_>>();
    let windows = (0..6)
        .map(|i| {
            Some(
                (0..60)
                    .flat_map(|j| {
                        [
                            Some(LiveHistorySample {
                                observed_at: at(i + 6 * j),
                                value: (i + j) as f32,
                                unit: Unit::KilometersPerHour,
                            }),
                            None,
                        ]
                    })
                    .collect::<Vec<_>>(),
            )
        })
        .collect::<Vec<_>>();
    for (cursor, second) in [(1, 359), (2, 358), (180, 180), (360, 0)] {
        let view = View {
            mode: 1,
            cursor,
            ..View::default()
        };
        let (rows, axis) = project_windows(&lanes, windows.clone(), &view, at(360), false, None);
        assert_eq!(axis.steps, 360);
        assert_eq!(axis.positions.row_count(), 360);
        assert_eq!(axis.cursor_time.as_str(), second.to_string());
        assert_eq!(axis.positions.row_data(second), Some(axis.cursor_x));
        assert_eq!(rows.len(), 6);
        for (index, row) in rows.iter().enumerate() {
            assert_eq!(row.count, 60);
            assert_eq!(row.gaps, 60);
            if index == second % 6 {
                assert_eq!(row.cursor.as_str(), (index + second / 6).to_string());
            } else {
                assert!(row.cursor.is_empty());
            }
        }
    }
}

#[test]
fn paired_difference_requires_unambiguous_contemporaneous_peers_in_display_units() {
    let earlier = Instant::now();
    let now = earlier + Duration::from_millis(1);
    let primary = lane(now);
    let secondary = Lane {
        source: EcuSource::Can11(0x7e9),
        ..lane(now)
    };
    let view = View {
        mode: 1,
        cursor: 1,
        compare_pid: Some(LivePid::VehicleSpeed),
        ..Default::default()
    };
    let sample = |observed_at, value, unit| {
        Some(LiveHistorySample {
            observed_at,
            value,
            unit,
        })
    };
    let speed = |value| sample(now, value, Unit::KilometersPerHour);
    let pair = |lanes: &[Lane], left: Vec<Sample>, right: Vec<Sample>| {
        project_windows(
            lanes,
            vec![Some(left), Some(right)],
            &view,
            now,
            false,
            None,
        )
        .1
        .pair
    };
    let lanes = [primary, secondary];
    let actual = pair(&lanes, vec![speed(10.25)], vec![speed(11.5)]);
    assert!(actual.applicable);
    assert_eq!(actual.difference, "-1.25");
    assert_eq!(actual.spread, "M50.000 95.000 V5.000 ");
    assert!(pair(&lanes, vec![speed(10.)], vec![speed(10.)])
        .spread
        .is_empty());
    assert!(pair(&lanes, vec![speed(10.), speed(12.)], vec![speed(11.)])
        .spread
        .is_empty());
    assert_eq!(actual.unit, "km/h");
    let unequal = pair(
        &lanes,
        vec![speed(10.)],
        vec![sample(earlier, 10., Unit::KilometersPerHour)],
    );
    assert!(unequal.applicable);
    assert!(unequal.spread.is_empty());
    assert!(unequal.difference.is_empty());
    assert!(pair(&lanes, vec![speed(1.), speed(2.)], vec![speed(0.)])
        .difference
        .is_empty());
    assert!(pair(&lanes, vec![speed(f32::NAN)], vec![speed(0.)])
        .difference
        .is_empty());
    assert!(!pair(&lanes, vec![speed(0.)], vec![sample(now, 1., Unit::RPM)]).applicable);
    assert!(!pair(&[lane(now), lane(now)], vec![speed(0.)], vec![speed(0.)]).applicable);
    let different = Lane {
        pid: LivePid::EngineSpeed,
        source: EcuSource::Can11(0x7e9),
        ..lane(now)
    };
    assert!(!pair(&[lane(now), different], vec![speed(0.)], vec![speed(0.)]).applicable);
}

#[test]
fn lane_reference_uses_exact_instants_and_rejects_duplicate_or_evicted_samples() {
    let start = Instant::now();
    let at = |n| start + Duration::from_nanos(n);
    let sample = |n, value| {
        Some(LiveHistorySample {
            observed_at: at(n),
            value,
            unit: Unit::KilometersPerHour,
        })
    };
    let lanes = [
        lane(at(9)),
        Lane {
            source: EcuSource::Can11(0x7e9),
            ..lane(at(9))
        },
    ];
    let mut view = View {
        mode: 1,
        cursor: 1,
        separate_traces: true,
        page_len: 2,
        pinned_at: Some(at(1)),
        ..Default::default()
    };
    let project = |view: &View, one, two| {
        project_windows(
            &lanes,
            vec![Some(one), Some(two)],
            view,
            at(9),
            false,
            Some(start),
        )
    };
    let (rows, axis) = project(
        &view,
        vec![sample(1, 21.), sample(1, 33.), sample(9, 9.)],
        vec![sample(1, 0.), sample(2, 1.), sample(9, 0.)],
    );
    assert_eq!(axis.time_pin.time, "0.000000001");
    assert_eq!(axis.time_pin.span, "0.000000008");
    assert!(rows[0].pin_ambiguous && rows[0].pinned.is_empty() && rows[0].time_delta.is_empty());
    assert_eq!(rows[1].pinned, "0");
    assert_eq!(rows[1].time_delta, "0");
    let (rows, _) = project(
        &view,
        vec![sample(2, 1.), sample(9, 9.)],
        vec![sample(1, 42.), sample(9, 1.), sample(9, 1.)],
    );
    assert!(!rows[0].pin_ambiguous && rows[0].pinned.is_empty() && rows[0].time_delta.is_empty());
    assert!(rows[1].cursor_ambiguous && rows[1].time_delta.is_empty());
    assert_eq!(rows[1].pinned, "42");

    let (rows, axis) = project(&view, vec![sample(2, 1.)], vec![sample(9, 9.)]);
    assert!(rows
        .iter()
        .all(|r| r.pinned.is_empty() && r.time_delta.is_empty()));
    assert!(axis.time_pin.time.is_empty());
    axis.sync(&mut view);
    assert!(view.pinned_at.is_none());
}

#[test]
fn ambiguous_observations_do_not_pick_the_first_value_for_the_cursor_legend() {
    let now = Instant::now();
    let second = Lane {
        source: EcuSource::Can11(0x7e9),
        ..lane(now)
    };
    let value = |value| {
        Some(LiveHistorySample {
            observed_at: now,
            value,
            unit: Unit::KilometersPerHour,
        })
    };
    for pair in [None, Some(LivePid::VehicleSpeed)] {
        let view = View {
            mode: 1,
            cursor: 1,
            compare_pid: pair,
            ..Default::default()
        };
        let (rows, axis) = project_windows(
            &[lane(now), second.clone()],
            vec![Some(vec![value(17.), value(19.)]), Some(vec![value(0.)])],
            &view,
            now,
            false,
            None,
        );
        assert_eq!(axis.steps, 1);
        assert!(axis.pair.difference.is_empty());
        assert_eq!(rows[1].cursor, "0");
        assert_eq!(rows[0].count, 2);
        assert_eq!(rows[0].cursor, "");
    }
}

#[test]
fn the_difference_plot_tracks_signed_pairs_zeros_and_unpaired_instants_without_inventing_gap_times()
{
    let source = Instant::now();
    let at = |step| source + Duration::from_nanos(step);
    let sample = |step, value| {
        Some(LiveHistorySample {
            observed_at: at(step),
            value,
            unit: Unit::KilometersPerHour,
        })
    };
    let lanes = [
        lane(at(21)),
        Lane {
            source: EcuSource::Can11(0x7e9),
            ..lane(at(21))
        },
    ];
    let project = |cursor| {
        let view = View {
            mode: 1,
            cursor,
            compare_pid: Some(lanes[0].pid),
            ..Default::default()
        };
        project_windows(
            &lanes,
            vec![
                Some(vec![
                    sample(1, 0.),
                    None,
                    sample(6, 8.),
                    sample(7, 1.),
                    sample(8, 2.),
                    sample(8, 3.),
                    sample(20, 2.),
                ]),
                Some(vec![
                    sample(1, 0.),
                    sample(2, 8.),
                    sample(6, 6.),
                    sample(7, 5.),
                    sample(8, 1.),
                    sample(21, 2.),
                ]),
            ],
            &view,
            at(21),
            false,
            Some(source),
        )
    };
    let (_, axis) = project(5);
    assert_eq!(axis.steps, 7);
    assert_eq!(axis.cursor_time, "0.000000006");
    assert_eq!(
        axis.positions.iter().collect::<Vec<_>>(),
        vec![2., 6.8, 26., 30.8, 35.6, 93.2, 98.]
    );
    let pair = axis.pair;
    assert_eq!(pair.matched, 3);
    use crate::PairStatus::{Ambiguous, Missing, Unique};
    assert_eq!((pair.first_count, pair.second_count), (4, 6));
    assert_eq!((pair.first_missing, pair.second_missing), (2, 1));
    // The next ambiguous first reading precedes the second ECU's only gap.
    assert_eq!((pair.first_issue, pair.second_issue), (3, 2));
    let at_gap = project(2).1.pair;
    assert_eq!((at_gap.first_issue, at_gap.second_issue), (1, 0));
    let wrapped = project(1).1.pair;
    assert_eq!((wrapped.first_issue, wrapped.second_issue), (6, 2));
    assert_eq!(
        pair.points
            .iter()
            .map(|p| (p.first, p.second))
            .collect::<Vec<_>>(),
        [
            (Unique, Unique),
            (Missing, Unique),
            (Unique, Unique),
            (Unique, Unique),
            (Ambiguous, Unique),
            (Unique, Missing),
            (Missing, Unique)
        ]
    );
    assert_eq!(pair.equal, 1);
    assert_eq!(pair.extent, "4");
    // Unique differences 0, +2 and -4. Four other slots have no pair.
    assert_eq!(pair.mean, "-0.667");
    assert_eq!(pair.mean_absolute, "2");
    assert!((pair.mean_level + 1. / 6.).abs() < 1e-6);
    assert_eq!(pair.absolute_level, 0.5);
    assert_eq!((pair.reversals, pair.next_reversal), (1, 4));
    assert!(pair.points.row_data(3).unwrap().reversal);
    assert_eq!(project(1).1.pair.previous_reversal, 4);
    assert_eq!(pair.positive, 1);
    assert_eq!((pair.peak, pair.peak_value.as_str()), (4, "-4"));
    assert_eq!((pair.step_start, pair.step_value.as_str()), (5, "-6"));
    assert_eq!((pair.previous_difference, pair.next_difference), (0, 4));
    assert_eq!((pair.positive_peak, pair.positive_value.as_str()), (5, "2"));
    assert_eq!(
        (pair.negative_peak, pair.negative_value.as_str()),
        (4, "-4")
    );
    for (offset, expected) in [(pair.positive_peak, "2"), (pair.negative_peak, "-4")] {
        assert_eq!(project(offset as usize).1.pair.difference, expected);
    }
    let peak = project(pair.peak as usize).1.pair;
    assert_eq!(peak.difference, "-4");
    assert_eq!((peak.previous_difference, peak.next_difference), (5, 0));
    assert_eq!(project(6).1.pair.next_difference, 5);
    assert_eq!(pair.difference, "2");
    assert_eq!((pair.earlier, pair.later), (6, 3));
    assert_eq!(pair.points.row_count(), 7);
    let zero = pair.points.row_data(0).unwrap();
    assert!(zero.paired && zero.equal);
    for slot in [1, 4, 5, 6] {
        let p = pair.points.row_data(slot).unwrap();
        assert!(!p.paired && !p.equal);
    }
    assert_eq!(pair.points.row_data(2).unwrap().level, 0.5);
    assert_eq!(pair.points.row_data(3).unwrap().level, -1.);
    let (rows, ambiguous) = project(3);
    assert!(rows[0].cursor_ambiguous);
    assert!(!rows[1].cursor_ambiguous);
    assert!(ambiguous.pair.difference.is_empty());
    assert_eq!((ambiguous.pair.earlier, ambiguous.pair.later), (6, 2));
    assert_eq!(project(7).1.pair.earlier, 0);
    assert_eq!(project(1).1.pair.later, 0);
    for off in [0, 8] {
        let pair = project(off).1.pair;
        assert!(!pair.applicable);
        assert_eq!(pair.points.row_count(), 0);
    }
}

#[test]
fn equal_values_have_a_flat_difference_but_absent_pairs_have_no_zero() {
    let now = Instant::now();
    let lanes = [
        lane(now),
        Lane {
            source: EcuSource::Can11(0x7e9),
            ..lane(now)
        },
    ];
    let view = View {
        mode: 1,
        cursor: 1,
        compare_pid: Some(lanes[0].pid),
        ..Default::default()
    };
    let value = Some(LiveHistorySample {
        observed_at: now,
        value: 31.,
        unit: Unit::KilometersPerHour,
    });
    for other in [value, None] {
        let (_, axis) = project_windows(
            &lanes,
            vec![Some(vec![value]), Some(vec![other])],
            &view,
            now,
            false,
            None,
        );
        let point = axis.pair.points.row_data(0).unwrap();
        assert!(axis.pair.extent.is_empty());
        assert_eq!(axis.pair.peak, 0);
        assert!(axis.pair.peak_value.is_empty());
        assert_eq!((axis.pair.positive_peak, axis.pair.negative_peak), (0, 0));
        assert!(axis.pair.positive_value.is_empty() && axis.pair.negative_value.is_empty());
        let expected = if other.is_some() { "0" } else { "" };
        assert_eq!(axis.pair.mean, expected);
        assert_eq!(axis.pair.mean_absolute, expected);
        assert_eq!(axis.pair.absolute_level, 0.);
        assert_eq!(
            (axis.pair.previous_difference, axis.pair.next_difference),
            (0, 0)
        );
        assert_eq!(point.paired, other.is_some());
        assert_eq!(point.equal, other.is_some());
        assert_eq!(axis.pair.difference, if other.is_some() { "0" } else { "" });
        assert!(point.level.is_finite());
    }
}

#[test]
fn observed_percentiles_skip_gaps_keep_the_newest_tie_and_reject_other_offsets() {
    let start = Instant::now();
    let data = history(
        start,
        &[Some(0.), Some(30.), Some(10.), None, Some(20.), Some(10.)],
    );
    let at = start + Duration::from_secs(5);
    let mut view = View {
        mode: 2,
        ..Default::default()
    };
    let (rows, axis) = project(&[lane(at)], &data, Default::default(), &view, at, false);
    view.update_limit(axis.steps);
    let marks = rows[0].percentiles.iter().collect::<Vec<_>>();
    assert_eq!(
        marks
            .iter()
            .map(|m| (m.value.as_str(), m.offset))
            .collect::<Vec<_>>(),
        [("10", 0), ("10", 0), ("20", 1)]
    );
    assert!((marks[2].position - 200. / 3.).abs() < 0.001);
    for offset in [-1, 2, 3, 4, 5, 6, 1, 0] {
        let changed = view.request(crate::WatchAction::PercentileAt, offset, 1, || {
            ModelRc::new(VecModel::from(rows.clone()))
        });
        assert_eq!(changed, matches!(offset, 0 | 1));
        if changed {
            let (after, _) = project(&[lane(at)], &data, Default::default(), &view, at, false);
            assert_eq!(after[0].cursor, if offset == 0 { "10" } else { "20" });
            assert_eq!(view.inspect_latest, offset == 0);
        }
    }
    let flat = history(start, &[Some(0.); 6]);
    let (rows, _) = project(&[lane(at)], &flat, Default::default(), &view, at, false);
    assert_eq!(rows[0].percentiles.row_count(), 3);
    assert!(rows[0]
        .percentiles
        .iter()
        .all(|m| m.value == "0" && m.position == 50. && m.offset == 0));
}

#[test]
fn interval_navigation_skips_gaps_and_empty_bins_and_wraps_through_genuine_zeroes() {
    let start = Instant::now();
    let data = history(
        start,
        &[Some(0.), Some(30.), None, Some(0.), Some(10.), Some(0.)],
    );
    let at = start + Duration::from_secs(5);
    let mut view = View {
        mode: 2,
        ..View::default()
    };
    let inspect = |view: &mut View| {
        let (rows, axis) = project(&[lane(at)], &data, Default::default(), view, at, false);
        view.update_limit(axis.steps);
        rows[0].clone()
    };
    let first = inspect(&mut view);
    assert_eq!(first.bins.iter().collect::<Vec<_>>(), [3, 0, 1, 0, 0, 1]);
    assert_eq!(
        first.cumulative.iter().collect::<Vec<_>>(),
        [3, 3, 4, 4, 4, 5]
    );
    assert_eq!(first.occupied_bins.iter().collect::<Vec<_>>(), [0, 2, 5]);
    assert_eq!(
        first.bin_targets.iter().collect::<Vec<_>>(),
        [0, -1, 1, -1, -1, 4]
    );
    assert_eq!((first.cursor_bin, first.cursor_rank), (0, 0));
    let choose = |view: &mut View, row: &WatchTrace, offset| {
        view.request(crate::WatchAction::BinAt, offset, 1, || {
            ModelRc::new(VecModel::from(vec![row.clone()]))
        })
    };
    for bad in [-1, 2, 3, 5, i32::MAX] {
        assert!(!choose(&mut view, &first, bad));
        assert_eq!((view.cursor, view.inspect_latest), (0, false));
    }
    for back in [0, 2, 5, 0] {
        let row = inspect(&mut view);
        assert!(choose(&mut view, &row, back));
        let current = inspect(&mut view);
        assert_eq!(
            (view.cursor, view.inspect_latest),
            (back as usize, back == 0)
        );
        assert_eq!((current.cursor_bin, current.cursor_rank), (1, 1));
        assert_eq!(current.cursor, "0");
    }
    assert!(choose(&mut view, &first, 4));
    let top = inspect(&mut view);
    assert_eq!((top.cursor_bin, top.cursor_rank), (6, 3));
    assert_eq!(top.cursor, "30");
    view.isolated = 2;
    assert!(!choose(&mut view, &top, 1));
    view.isolated = 0;
    view.mode = 0;
    assert!(!choose(&mut view, &top, 1));
    assert_eq!(view.cursor, 4);
}

#[test]
fn isolated_extremes_use_distinct_times_and_reject_ambiguous_points() {
    let origin = Instant::now();
    let at = |i| origin + Duration::from_secs(i);
    let point = |second, value| {
        Some(LiveHistorySample {
            observed_at: at(second),
            value,
            unit: Unit::KilometersPerHour,
        })
    };
    let view = View {
        mode: 1,
        isolated: 1,
        cursor: 1,
        ..View::default()
    };
    let samples = vec![
        point(0, 0.),
        point(1, 48.),
        None,
        point(3, 0.),
        point(4, 17.),
    ];
    let show = |samples, cursor| {
        project_windows(
            &[lane(at(4))],
            vec![Some(samples)],
            &View { cursor, ..view },
            at(4),
            false,
            Some(origin),
        )
    };
    let (rows, axis) = show(samples.clone(), 1);
    assert_eq!(axis.steps, 4);
    let trace = &rows[0];
    assert_eq!((trace.min_offset, trace.max_offset), (2, 3));
    let (low, t) = show(samples.clone(), trace.min_offset as usize);
    assert_eq!(low[0].cursor, "0");
    assert_eq!(t.cursor_time, "3");
    let (high, t) = show(samples, trace.max_offset as usize);
    assert_eq!(high[0].cursor, "48");
    assert_eq!(t.cursor_time, "1");
    let (duplicates, _) = show(vec![point(0, 0.), point(1, 11.), point(1, 21.)], 1);
    assert_eq!(duplicates[0].max_offset, 0);
    assert_eq!(duplicates[0].min_offset, 2);
    let (flat, _) = show(vec![point(0, 5.), point(1, 5.)], 1);
    assert_eq!((flat[0].min_offset, flat[0].max_offset), (0, 0));
}

#[test]
fn signed_history_preserves_zero_gaps_and_both_directions() {
    let start = Instant::now();
    let at = start + Duration::from_secs(6);
    let data = history(
        start,
        &[Some(10.), Some(30.), None, Some(10.), Some(10.), Some(5.)],
    );
    for (cursor, expected) in ["-5", "0", "", "", "20", ""].into_iter().enumerate() {
        let view = View {
            mode: 2,
            isolated: 1,
            cursor,
            ..Default::default()
        };
        let (rows, _) = project(&[lane(at)], &data, Default::default(), &view, at, false);
        assert_eq!(
            rows[0].change_levels.iter().collect::<Vec<_>>(),
            [-0.25, 0., 0., 0., 1., 0.]
        );
        assert_eq!((rows[0].rises, rows[0].unchanged, rows[0].falls), (1, 1, 1));
        assert_eq!(rows[0].cursor_change, expected);
        assert_eq!(
            rows[0].cursor_elapsed,
            if expected.is_empty() { "" } else { "1" }
        );
    }
}

#[test]
fn flat_transitions_are_distinct_from_isolated_observations() {
    let start = Instant::now();
    for (values, counts) in [
        ([Some(0.), None, Some(0.)], (0, 0, 0)),
        ([Some(0.), Some(0.), Some(0.)], (0, 2, 0)),
        ([Some(1.), Some(2.), Some(3.)], (2, 0, 0)),
        ([Some(3.), Some(2.), Some(1.)], (0, 0, 2)),
    ] {
        let at = start + Duration::from_secs(3);
        let view = View {
            mode: 2,
            isolated: 1,
            ..Default::default()
        };
        let (rows, _) = project(
            &[lane(at)],
            &history(start, &values),
            Default::default(),
            &view,
            at,
            false,
        );
        assert_eq!((rows[0].rises, rows[0].unchanged, rows[0].falls), counts);
    }
}

#[test]
fn histogram_step_uses_adjacent_values_and_prefers_recent_ties() {
    let start = Instant::now();
    for (values, offset, change, directions) in [
        (
            vec![Some(0.), Some(5.), None, Some(40.), Some(35.), None],
            2,
            "-5",
            (5, 2, "5"),
        ),
        (vec![Some(0.), Some(8.), Some(5.)], 2, "8", (2, 1, "8")),
        (
            vec![Some(0.), None, Some(40.), Some(40.)],
            0,
            "",
            (0, 0, "0"),
        ),
        (vec![Some(1.), Some(2.), Some(3.)], 1, "1", (1, 0, "1")),
    ] {
        let at = start + Duration::from_secs(values.len() as u64);
        let view = View {
            mode: 2,
            isolated: 1,
            ..Default::default()
        };
        let (rows, _) = project(
            &[lane(at)],
            &history(start, &values),
            Default::default(),
            &view,
            at,
            false,
        );
        assert_eq!(
            (
                rows[0].rise_start,
                rows[0].fall_start,
                rows[0].change_scale.as_str()
            ),
            directions
        );
        assert_eq!(rows[0].change_start, offset);
        assert_eq!(rows[0].change_value, change);
        assert_eq!(rows[0].change_seconds, if offset > 0 { "1" } else { "" });
    }
}

#[test]
fn histogram_streak_uses_bins_breaks_at_gaps_and_prefers_the_latest_tie() {
    let start = Instant::now();
    for (values, expected) in [
        (
            vec![Some(0.), Some(1.), Some(2.), None, Some(0.), Some(30.)],
            (3, 3),
        ),
        (
            vec![
                Some(0.),
                Some(0.),
                None,
                None,
                None,
                Some(0.),
                Some(0.),
                None,
            ],
            (2, 1),
        ),
        (vec![Some(0.), None, Some(0.), Some(30.)], (0, 0)),
    ] {
        let at = start + Duration::from_secs(values.len() as u64);
        let view = View {
            mode: 2,
            isolated: 1,
            ..Default::default()
        };
        let (rows, _) = project(
            &[lane(at)],
            &history(start, &values),
            Default::default(),
            &view,
            at,
            false,
        );
        assert_eq!((rows[0].streak_count, rows[0].streak_end), expected);
    }
}

#[test]
fn histogram_gap_navigation_visits_runs_without_counting_a_real_zero_as_missing() {
    let start = Instant::now();
    let data = history(
        start,
        &[Some(3.), None, Some(0.), None, None, Some(1.), None],
    );
    let at = start + Duration::from_secs(6);
    let mut view = View {
        mode: 2,
        isolated: 1,
        max_cursor: 6,
        ..Default::default()
    };
    // Live history coalesces consecutive missing requests into a single marker.
    for (offset, length, next, elapsed) in
        [(0, 0, 0, ""), (0, 1, 2, ""), (2, 1, 4, "3"), (4, 1, 0, "2")]
    {
        let (rows, _) = project(&[lane(at)], &data, Default::default(), &view, at, false);
        assert_eq!(rows[0].gap_elapsed, elapsed);
        assert_eq!((rows[0].count, rows[0].gaps, rows[0].gap_runs), (3, 3, 3));
        assert_eq!(
            (rows[0].gap_offset, rows[0].gap_length, rows[0].next_gap),
            (offset, length, next)
        );
        assert_eq!(rows[0].bin_history.row_data(3), Some(1));
        assert!(view.request(crate::WatchAction::HistoryAt, next, 1, || {
            slint::ModelRc::new(slint::VecModel::from(rows))
        }));
    }
    // A replay window can instead carry multiple consecutive empty slots.
    view.clear_cursor();
    let sample = |i, value| {
        Some(LiveHistorySample {
            observed_at: start + Duration::from_secs(i),
            value,
            unit: Unit::KilometersPerHour,
        })
    };
    let slots = vec![
        sample(0, 3.),
        None,
        sample(2, 0.),
        None,
        None,
        sample(5, 1.),
        None,
    ];
    for (offset, length, next) in [(0, 0, 0), (0, 1, 2), (2, 2, 5), (5, 1, 0)] {
        let (rows, _) = project_windows(
            &[lane(at)],
            vec![Some(slots.clone())],
            &view,
            at,
            false,
            Some(start),
        );
        let trace = &rows[0];
        assert_eq!((trace.count, trace.gaps, trace.gap_runs), (3, 4, 3));
        assert_eq!(
            (trace.gap_offset, trace.gap_length, trace.next_gap),
            (offset, length, next)
        );
        assert_eq!(trace.bin_history.row_data(4), Some(1));
        assert!(view.request(crate::WatchAction::HistoryAt, next, 1, || {
            slint::ModelRc::new(slint::VecModel::from(rows))
        }));
        assert_eq!(view.cursor, next as usize);
    }
}

#[test]
fn histogram_visits_count_only_observations_in_the_selected_bin() {
    let start = Instant::now();
    let data = history(start, &[Some(0.), Some(1.), None, Some(30.), Some(0.)]);
    let at = start + Duration::from_secs(4);
    for (cursor, visit) in [(0, 0), (1, 1), (2, 0), (3, 2), (4, 3)] {
        let view = View {
            mode: 2,
            cursor,
            ..Default::default()
        };
        let (rows, _) = project(&[lane(at)], &data, Default::default(), &view, at, false);
        assert_eq!(rows[0].bin_visit, visit);
        assert_eq!(
            rows[0].bin_history.iter().collect::<Vec<_>>(),
            [1, 6, 0, 1, 1]
        );
        let mut focus = View {
            mode: 2,
            isolated: 1,
            max_cursor: 6,
            ..Default::default()
        };
        for offset in [-1, 5, 2, 4, 0] {
            let accepted = focus.request(crate::WatchAction::HistoryAt, offset, 1, || {
                slint::ModelRc::new(slint::VecModel::from(rows.clone()))
            });
            assert_eq!(accepted, (0..5).contains(&offset));
            if accepted {
                assert_eq!(focus.cursor, offset as usize);
                assert_eq!(focus.inspect_latest, offset == 0);
            }
        }
        assert_eq!(rows[0].sample_marks.matches('M').count(), 4);
        if cursor == 1 {
            assert_eq!(rows[0].bin_position, 100.);
        }
        if cursor == 3 {
            assert!((rows[0].bin_position - 100. / 30.).abs() < 0.0001);
        }
        if cursor == 4 {
            assert_eq!(rows[0].bin_position, 0.);
        }
    }
}

#[test]
fn enlarged_panel_quartiles_follow_the_trace_and_skip_gaps() {
    let start = Instant::now();
    let at = start + Duration::from_secs(5);
    let data = history(
        start,
        &[Some(0.), None, Some(10.), Some(10.), Some(20.), Some(30.)],
    );
    let mut view = View {
        isolated: 1,
        ..Default::default()
    };
    let (rows, axis) = project(&[lane(at)], &data, Default::default(), &view, at, false);
    view.update_limit(axis.steps);
    let marks = rows[0].percentiles.iter().collect::<Vec<_>>();
    assert_eq!(marks.len(), 3);
    for (mark, (value, offset, y)) in
        marks
            .iter()
            .zip([("10", 2, 63.9394), ("10", 2, 63.9394), ("20", 1, 36.0606)])
    {
        assert_eq!(mark.value, value);
        assert_eq!(mark.offset, offset);
        assert!((mark.position - y).abs() < 0.01);
    }
    for (offset, allowed) in [(4, false), (3, false), (2, true), (1, true)] {
        assert_eq!(
            view.request(
                crate::WatchAction::PercentileAt,
                offset,
                1,
                || ModelRc::new(VecModel::from(rows.clone()))
            ),
            allowed
        );
    }
    let (selected, _) = project(&[lane(at)], &data, Default::default(), &view, at, false);
    assert_eq!(selected[0].cursor, "20");
    view.isolated = 0;
    let (grid, _) = project(&[lane(at)], &data, Default::default(), &view, at, false);
    assert_eq!(grid[0].percentiles.row_count(), 0);
}

#[test]
fn panel_deviation_uses_observed_values_and_can_select_the_newest_extreme() {
    let start = Instant::now();
    let at = start + Duration::from_secs(4);
    let mut view = View::default();
    let data = history(start, &[Some(0.), None, Some(0.), Some(10.), Some(30.)]);
    let (rows, axis) = project(&[lane(at)], &data, Default::default(), &view, at, false);
    view.update_limit(axis.steps);
    let row = &rows[0];
    assert_eq!((row.above, row.below, row.count, row.gaps), (1, 2, 4, 1));
    assert_eq!(row.mean, "10");
    assert_eq!(row.deviation, "20");
    assert!((row.mean_y - 63.9394).abs() < 0.01);
    let select = |view: &mut View, index| {
        view.request(crate::WatchAction::DeviationAt, index, 1, || {
            ModelRc::new(VecModel::from(rows.clone()))
        })
    };
    assert!(!select(&mut view, 3));
    assert!(select(&mut view, 0));
    assert!(view.inspecting());
    assert_eq!(view.cursor, 0);
    view.mode = 2;
    assert!(!select(&mut view, 0));
}

#[test]
fn panel_runs_stop_at_equal_values_and_gaps_and_prefer_recent_ties() {
    let start = Instant::now();
    let at = start + Duration::from_secs(9);
    let mut view = View::default();
    let data = history(
        start,
        &[
            Some(0.),
            Some(0.),
            None,
            Some(0.),
            Some(0.),
            Some(20.),
            Some(20.),
            Some(10.),
            Some(20.),
            Some(20.),
        ],
    );
    let (rows, axis) = project(&[lane(at)], &data, Default::default(), &view, at, false);
    view.update_limit(axis.steps);
    let row = &rows[0];
    assert_eq!(row.mean, "10");
    assert_eq!((row.above_run, row.above_start), (2, 1));
    assert_eq!((row.below_run, row.below_start), (2, 6));
    let select = |view: &mut View, index| {
        view.request(crate::WatchAction::RunAt, index, 1, || {
            ModelRc::new(VecModel::from(rows.clone()))
        })
    };
    for bad in [0, 2, 7, 9] {
        assert!(!select(&mut view, bad));
    }
    for target in [1, 6] {
        assert!(select(&mut view, target));
        assert_eq!(view.cursor, target as usize);
    }
    view.mode = 1;
    assert!(!select(&mut view, 1));
}

#[test]
fn isolated_deviation_areas_split_at_the_mean_and_stop_at_missing_responses() {
    let start = Instant::now();
    let at = start + Duration::from_secs(4);
    let view = View {
        mode: 1,
        cursor: 0,
        ..View::default()
    };
    let project_values = |values: &[Option<f32>]| {
        let data = history(start, values);
        let (rows, _) = project(
            &[lane(at)],
            &data,
            UnitPreferences::default(),
            &view,
            at,
            true,
        );
        rows.into_iter().next().unwrap()
    };
    let row = project_values(&[Some(0.), Some(10.), None, Some(10.), Some(0.)]);
    assert_eq!(row.mean_y, 50.);
    assert_eq!(row.above_area.matches('Z').count(), 2);
    assert_eq!(row.below_area.matches('Z').count(), 2);
    assert!(row.above_area.contains("M14.000 50.000"));
    assert!(row.below_area.contains("M86.000 50.000"));
    assert_eq!((row.count, row.gaps), (4, 1));
    for values in [[Some(0.), None, Some(10.)], [Some(5.), Some(5.), Some(5.)]] {
        let isolated = project_values(&values);
        assert!(isolated.above_area.is_empty() && isolated.below_area.is_empty());
    }
}

#[test]
fn gap_bands_require_two_observed_boundaries_and_keep_flat_zeroes() {
    let start = Instant::now();
    let at = start + Duration::from_secs(6);
    let data = history(
        start,
        &[None, Some(0.), None, None, Some(0.), Some(0.), None],
    );
    let view = View {
        mode: 1,
        ..View::default()
    };
    let (rows, _) = project(
        &[lane(at)],
        &data,
        UnitPreferences::default(),
        &view,
        at,
        true,
    );
    let row = &rows[0];
    // Live history coalesces consecutive losses and has no leading sample.
    // The trailing gap counts, but has no right boundary to draw.
    assert_eq!((row.count, row.gaps), (3, 2));
    assert_eq!(row.breaks.row_count(), 1);
    let band = row.breaks.row_data(0).unwrap();
    assert_eq!((band.left, band.right), (2., 74.));
    assert_eq!(band.elapsed, "3");
    assert!(row.above_area.is_empty() && row.below_area.is_empty());
}

#[test]
fn coincident_pair_symbols_stagger_real_samples_without_annotating_gaps() {
    let start = Instant::now();
    let end = start + Duration::from_secs(12);
    let lanes = [
        lane(end),
        Lane {
            source: EcuSource::Can11(0x7E9),
            ..lane(end)
        },
    ];
    let samples = (0..=12)
        .map(|i| {
            (i != 4).then_some(LiveHistorySample {
                observed_at: start + Duration::from_secs(i),
                value: 0.,
                unit: Unit::KilometersPerHour,
            })
        })
        .collect::<Vec<_>>();
    let mut view = View {
        mode: 1,
        ..View::default()
    };
    let rows = |view: &View| {
        project_windows(
            &lanes,
            vec![Some(samples.clone()); 2],
            view,
            end,
            false,
            None,
        )
        .0
    };
    let pair = rows(&view);
    let positions = |row: &WatchTrace| {
        row.symbols
            .iter()
            .map(|point| {
                assert_eq!(point.y, 50.);
                point.x
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(positions(&pair[0]), [2., 18., 50., 66., 82.]);
    assert_eq!(positions(&pair[1]), [10., 26., 42., 58., 74., 90.]);
    view.isolated = 1;
    assert!(rows(&view).iter().all(|row| row.symbols.row_count() == 0));
}

#[test]
fn interval_statistics_respect_exact_times_zero_duplicate_observations_and_axis_groups() {
    let start = Instant::now();
    let at = |ns| start + Duration::from_nanos(ns);
    let point = |ns, value| {
        Some(LiveHistorySample {
            observed_at: at(ns),
            value,
            unit: Unit::KilometersPerHour,
        })
    };
    let samples = vec![
        point(0, 200.),
        None,
        point(1, 0.),
        point(2, 20.),
        None,
        None,
        point(7, 40.),
        point(7, 60.),
        point(8, 10.),
        None,
        point(9, 240.),
    ];
    let other = vec![None, point(0, 0.), None, point(9, 300.), None];
    let lanes = [
        lane(at(9)),
        Lane {
            source: EcuSource::Can11(0x7e9),
            ..lane(at(9))
        },
    ];
    let project = |a, b, row| {
        let view = View {
            mode: 1,
            page_len: 2,
            separate_traces: true,
            pinned_at: Some(at(a)),
            cursor: b,
            interval_table: true,
            interval_row: row,
            ..Default::default()
        };
        project_windows(
            &lanes,
            vec![Some(samples.clone()), Some(other.clone())],
            &view,
            at(9),
            false,
            Some(start),
        )
    };
    // Six distinct instants. Positions count back from the end of the plot.
    let (forward, axis) = project(1, 2, 1);
    assert_eq!(axis.time_pin.detail, 1);
    let focus = &forward[0].interval_plot;
    assert!(!focus.reversed && !focus.flat);
    assert_eq!(focus.minimum_x, 2.);
    assert_eq!(focus.maximum_x, (2. + 96. * 6. / 7.) as f32);
    assert_eq!(focus.mean_y, 56.);
    assert_eq!(
        focus.commands,
        "M 2.000 95.000 L 15.714 65.000 M 84.286 35.000 L 84.286 5.000 L 98.000 80.000"
    );
    assert_eq!(focus.marks.iter().filter(|m| m.gap).count(), 1);
    assert_eq!(focus.marks.row_count(), 6);
    let stop = focus.marks.row_data(2).unwrap();
    assert!(stop.gap && stop.reading.is_empty());
    assert_eq!(stop.time, "0.000000002");
    assert_eq!(stop.until, "0.000000007");
    let gap = stop.band;
    assert_eq!(gap.left, (2. + 96. / 7.) as f32);
    assert_eq!(gap.right, focus.maximum_x);
    assert!(forward[1].interval_plot.commands.is_empty());
    assert_eq!(forward[1].interval_plot.marks.row_count(), 0);
    assert!(axis.time_pin.show_table);
    assert_eq!(axis.time_pin.time, "0.000000001");
    assert_eq!(axis.cursor_time, "0.000000008");
    let range = &forward[0].selection;
    assert_eq!((range.count, range.gaps), (5, 1));
    assert_eq!(range.minimum, "0");
    assert_eq!(range.mean, "26");
    assert_eq!(range.minimum_at, "0.000000001");
    assert_eq!(range.maximum_at, "0.000000007");
    assert_eq!(range.maximum, "60");
    assert_eq!(range.low, 0.);
    assert_eq!(range.average, 26. / 300.);
    assert_eq!(range.high, 0.2);
    // The full-history rail and the sample-only counts are different measures.
    assert_eq!(forward[0].maximum, "240");
    assert_eq!(forward[0].gaps, 4);
    let missing = &forward[1].selection;
    assert_eq!((missing.count, missing.gaps), (0, 1));
    assert!(missing.minimum.is_empty() && missing.maximum.is_empty() && missing.mean.is_empty());
    let (reverse, _) = project(8, 5, 1);
    assert!(reverse[0].interval_plot.reversed);
    assert_eq!(reverse[0].interval_plot.commands, focus.commands);
    let (empty, _) = project(1, 2, 2);
    let empty_trace = &empty[1].interval_plot;
    assert!(empty_trace.commands.is_empty() && empty[1].selection.minimum_at.is_empty());
    assert_eq!(empty_trace.marks.row_count(), 1);
    let interruption = empty_trace.marks.row_data(0).unwrap();
    assert!(interruption.gap);
    let clipped = interruption.band;
    assert_eq!((clipped.left, clipped.right), (2., 98.));
    let (off_page, stale) = project(1, 2, 3);
    assert_eq!(stale.time_pin.detail, 0);
    assert!(off_page
        .iter()
        .all(|row| row.interval_plot.commands.is_empty()));
    assert_eq!(&reverse[0].selection, range);
    assert_eq!(&reverse[1].selection, missing);
    let (same, _) = project(7, 3, 1);
    let repeated = &same[0].selection;
    assert_eq!((repeated.count, repeated.gaps), (2, 0));
    assert_eq!(repeated.mean, "50");
    let readings = same[0]
        .interval_plot
        .marks
        .iter()
        .map(|m| (m.x, m.reading.to_string()))
        .collect::<Vec<_>>();
    assert_eq!(readings, [(50., "40".to_owned()), (50., "60".to_owned())]);
    assert!(same[0].pin_ambiguous && same[0].cursor_ambiguous && same[0].time_delta.is_empty());
}

#[test]
fn interval_statistics_never_display_an_invalid_series_or_guess_at_dangling_gaps() {
    let now = Instant::now();
    let earlier = now - Duration::from_secs(1);
    let sample = |observed_at, value| {
        Some(LiveHistorySample {
            observed_at,
            value,
            unit: Unit::KilometersPerHour,
        })
    };
    let lanes = [
        lane(now),
        Lane {
            source: EcuSource::Can11(0x7e9),
            ..lane(now)
        },
    ];
    let mut view = View {
        mode: 1,
        page_len: 2,
        separate_traces: true,
        pinned_at: Some(earlier),
        cursor: 1,
        interval_table: true,
        ..Default::default()
    };
    let project = |view: &View| {
        project_windows(
            &lanes,
            vec![
                Some(vec![None, sample(earlier, 0.), sample(now, 0.), None]),
                Some(vec![sample(earlier, 20.), sample(now, f32::NAN)]),
            ],
            view,
            now,
            false,
            None,
        )
    };
    let (rows, _) = project(&view);
    let flat = &rows[0].selection;
    assert_eq!((flat.count, flat.gaps), (2, 0));
    assert_eq!(flat.mean, "0");
    assert_eq!((flat.low, flat.average, flat.high), (0.5, 0.5, 0.5));
    assert_eq!(rows[1].status, ReadingState::Invalid);
    assert_eq!(rows[1].selection, crate::IntervalStats::default());
    view.pinned_at = Some(earlier - Duration::from_nanos(1));
    let (expired, axis) = project(&view);
    assert!(!axis.time_pin.show_table);
    assert!(expired
        .iter()
        .all(|r| r.selection == crate::IntervalStats::default()));
    axis.sync(&mut view);
    assert!(!view.interval_table && view.pinned_at.is_none());
}

#[test]
fn panel_axis_preserves_file_origin_zero_and_untimed_gaps() {
    let epoch = Instant::now();
    let sample = |millis, value| {
        Some(LiveHistorySample {
            observed_at: epoch + Duration::from_millis(millis),
            value,
            unit: Unit::KilometersPerHour,
        })
    };
    let end = epoch + Duration::from_secs(8);
    let inputs = vec![Some(vec![
        None,
        sample(2250, 0.),
        None,
        sample(8000, 48.),
        None,
    ])];
    let project_axis = |origin| {
        let (rows, _) = project_windows(
            &[lane(end)],
            inputs.clone(),
            &View::default(),
            end,
            false,
            origin,
        );
        rows[0]
            .axis_samples
            .iter()
            .map(|point| (point.value.to_string(), point.reference.to_string()))
            .collect::<Vec<_>>()
    };
    for (origin, first, last) in [(None, "0", "5.75"), (Some(epoch), "2.25", "8")] {
        assert_eq!(
            project_axis(origin),
            [
                Default::default(),
                ("0".into(), first.into()),
                Default::default(),
                ("48".into(), last.into()),
                Default::default(),
            ]
        );
    }
    assert!(project_axis(Some(end)).is_empty());
}
