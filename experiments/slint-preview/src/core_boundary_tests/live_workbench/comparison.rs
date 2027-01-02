//! Check the comparison controls and the PNGs produced by the real export path.
use super::exports::directory;
use super::*;
use crate::core_boundary_tests::click_at;
use crate::WatchFormat;
use std::fs;
use std::io::Cursor;

fn decoded_plot(bytes: &[u8]) -> (usize, Vec<u8>) {
    let mut reader = png::Decoder::new(Cursor::new(bytes)).read_info().unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let frame = reader.next_frame(&mut pixels).unwrap();
    assert_eq!(frame.color_type, png::ColorType::Rgba);
    (frame.width as usize, pixels)
}

#[test]
fn png_keeps_the_comparison_cursor_and_the_isolated_signal_key() {
    let f = Fixture::simulated(29);
    let root = directory("comparison");
    let panel = f.ui.global::<WatchPanel>();
    panel.invoke_control(WatchAction::Mode, 1, 0);
    panel.invoke_control(WatchAction::Cursor, 1, 0);
    panel.invoke_control(WatchAction::CursorAt, 23, 0);
    assert_eq!(panel.get_cursor_time(), "12");
    assert_eq!(panel.get_traces().row_data(1).unwrap().cursor, "54");
    assert_eq!(panel.get_traces().row_data(2).unwrap().cursor, "");
    let all = f.save(root.join("comparison.png"), WatchFormat::Png, true);
    let (width, pixels) = decoded_plot(&all);
    // 24 px sheet margin, 8 px plot inset, 2% padding each side.
    // The exported cursor must reach the same 12 s on the 56 s axis.
    let x = 32 + ((width - 64) * (2 * 56 + 96 * 12)) / (100 * 56);
    let foreground = [0x25, 0x32, 0x3a, 0xff];
    let extent = |pixels: &[u8]| {
        pixels
            .chunks_exact(4 * width)
            .filter(|row| {
                row[4 * (x - 1)..4 * (x + 2)]
                    .as_chunks::<4>()
                    .0
                    .contains(&foreground)
            })
            .count()
    };
    assert!(extent(&pixels) > 200, "missing 12 s cursor");
    panel.invoke_control(WatchAction::Cursor, 0, 0);
    let closed = f.save(root.join("closed.png"), WatchFormat::Png, true);
    assert!(
        extent(&decoded_plot(&closed).1) < 80,
        "cursor still visible"
    );

    panel.invoke_control(WatchAction::Isolate, 3, 0);
    panel.invoke_control(WatchAction::Cursor, 1, 0);
    panel.invoke_control(WatchAction::CursorAt, 22, 0);
    assert_eq!(panel.get_cursor_time(), "10");
    assert_eq!(panel.get_traces().row_data(2).unwrap().cursor, "39");
    let isolated = f.save(root.join("isolated.png"), WatchFormat::Png, true);
    let (width, single) = decoded_plot(&isolated);
    assert_eq!(single.len(), width * (598 + 192) * 4);
    let ink = |color: [u8; 4]| {
        single
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| **p == color)
            .count()
    };
    // Third series stays green. The hidden violet and magenta traces
    // must not be redrawn in the isolated chart.
    assert!(ink([0x24, 0x61, 0x3d, 0xff]) > 300);
    assert_eq!(ink([0x51, 0x45, 0xac, 0xff]), 0);
    assert_eq!(ink([0x92, 0x23, 0x7f, 0xff]), 0);
    let json = f.save(root.join("isolated.json"), WatchFormat::Json, true);
    let file: serde_json::Value = serde_json::from_slice(&json).unwrap();
    assert_eq!(file["series"].as_array().unwrap().len(), 1);
    assert_eq!(file["series"][0]["ecu"], "CAN 7E9");
    assert_eq!(file["series"][0]["samples"].as_array().unwrap().len(), 27);
    assert_eq!(f.worker.borrow().submitted_requests, 0);
    fs::remove_dir(root).unwrap();
}

#[test]
fn separated_traces_preserve_the_inspected_values_and_the_png_time_axis() {
    let f = Fixture::simulated(29);
    let root = directory("comparison-lanes");
    let panel = f.ui.global::<WatchPanel>();
    let action = |kind, value| panel.invoke_control(kind, value, 0);
    action(WatchAction::Stack, 1);
    action(WatchAction::Mode, 1);
    action(WatchAction::Cursor, 1);
    action(WatchAction::CursorAt, 23);
    let before = panel.get_plot();
    assert!(!before.stacked);
    assert_eq!(before.cursor_time, "12");
    action(WatchAction::Stack, 1);
    action(WatchAction::Stack, -1);
    action(WatchAction::Stack, 2);
    let lanes = panel.get_plot();
    assert!(lanes.stacked);
    assert_eq!(lanes.traces.row_count(), 6);
    assert_eq!(lanes.cursor_time, before.cursor_time);
    assert_eq!(lanes.cursor_x, before.cursor_x);
    assert!(lanes
        .cursor_positions
        .iter()
        .eq(before.cursor_positions.iter()));
    for (row, old) in lanes.traces.iter().zip(before.traces.iter()) {
        assert_eq!(row.overlay, old.overlay);
        assert!(row.ticks.iter().eq(old.ticks.iter()));
        assert_eq!(
            (row.source, row.code, row.unit),
            (old.source, old.code, old.unit)
        );
        assert_eq!(row.cursor, old.cursor);
        assert!(!row.has_marker);
    }
    let speed = lanes.traces.row_data(1).unwrap();
    let interrupted = lanes.traces.row_data(2).unwrap();
    assert_eq!(speed.cursor, "54");
    assert_eq!(speed.breaks.row_count(), 0);
    assert_eq!(interrupted.cursor, "");
    assert!(interrupted
        .breaks
        .iter()
        .any(|gap| gap.left < lanes.cursor_x && lanes.cursor_x < gap.right));

    let png = f.save(root.join("lanes.png"), WatchFormat::Png, true);
    let (width, pixels) = decoded_plot(&png);
    assert_eq!(pixels.len(), width * (738 + 632) * 4);
    // The exported ruler starts after the page margin and lane labels.
    let x = 24 + 244 + ((width - 48 - 244 - 8) * (2 * 56 + 96 * 12)) / (100 * 56);
    // Restrict colour matching to the original chart, excluding coverage ticks.
    let rows = pixels[..738 * width * 4].chunks_exact(4 * width);
    let ruler = rows
        .clone()
        .filter(|row| {
            row[4 * (x - 1)..4 * (x + 2)]
                .as_chunks::<4>()
                .0
                .contains(&[0x25, 0x32, 0x3a, 0xff])
        })
        .count();
    assert!(ruler > 245, "missing common cursor at 12 s ({ruler} rows)");
    // Check trace ink inside the plot, away from the badges and axis.
    let colors = [
        [0x16, 0x66, 0x75],
        [0x87, 0x55, 0x1d],
        [0x24, 0x61, 0x3d],
        [0xa4, 0x38, 0x38],
        [0x51, 0x45, 0xac],
        [0x92, 0x23, 0x7f],
    ];
    let centers = colors.map(|color| {
        let mut ys = Vec::new();
        for (y, line) in rows.clone().enumerate() {
            for pixel in &line.as_chunks::<4>().0[330..width - 60] {
                if pixel[..3] == color {
                    ys.push(y);
                }
            }
        }
        assert!(ys.len() > 350, "missing line {color:?}");
        ys[ys.len() / 2]
    });
    assert!(
        centers.windows(2).all(|pair| pair[0] + 15 < pair[1]),
        "overlapping lanes {centers:?}"
    );
    action(WatchAction::CursorAt, lanes.max_cursor);
    assert_eq!(panel.get_traces().row_data(2).unwrap().cursor, "0");
    action(WatchAction::Isolate, 3);
    action(WatchAction::Stack, 0);
    assert!(!panel.get_stacked());
    assert_eq!(panel.get_isolated(), 3);
    action(WatchAction::Isolate, 0);
    assert!(panel.get_stacked());
    action(WatchAction::Stack, 0);
    assert!(!panel.get_stacked());
    assert_eq!(panel.get_state(), WatchState::Paused);
    assert_eq!(f.worker.borrow().submitted_requests, 0);
    fs::remove_dir(root).unwrap();
}

#[test]
fn lane_reference_is_local_and_never_moves_to_a_different_time_base() {
    let f = Fixture::simulated(29);
    let panel = f.ui.global::<WatchPanel>();
    let action = |kind, value| panel.invoke_control(kind, value, 0);
    action(WatchAction::Mode, 1);
    action(WatchAction::Stack, 1);
    action(WatchAction::Cursor, 1);
    action(WatchAction::CursorAt, 23);
    action(WatchAction::IntervalTable, 1);
    assert!(!panel.get_time_pin().show_table);
    action(WatchAction::PinTime, 1);
    action(WatchAction::CursorAt, 8);
    action(WatchAction::IntervalTable, 1);
    let view = panel.get_plot();
    assert!(view.time_pin.show_table);
    let primary = view.traces.row_data(1).unwrap().selection;
    let secondary = view.traces.row_data(2).unwrap().selection;
    assert_eq!((primary.count, primary.gaps), (16, 0));
    assert_eq!(primary.mean, "28.688");
    assert_eq!((secondary.count, secondary.gaps), (15, 1));
    assert_eq!(secondary.mean, "25.267");
    assert_eq!(view.time_pin.time, "12");
    assert_eq!(view.time_pin.span, "30");
    assert_eq!(view.cursor_time, "42");
    assert_eq!(view.traces.row_data(0).unwrap().time_delta, "280");
    let left = view.traces.row_data(1).unwrap();
    let right = view.traces.row_data(2).unwrap();
    assert_eq!(left.time_delta, "-13");
    assert_eq!(left.pinned, "54");
    assert!(right.time_delta.is_empty() && right.pinned.is_empty());
    assert_eq!(right.cursor, "39");
    assert_eq!(panel.invoke_reference_delta(left), "Δ -13 km/h");
    assert_eq!(panel.invoke_reference_delta(right), "Sem par");
    let load = view.traces.row_data(4).unwrap();
    assert_eq!(load.unit, "%");
    assert_eq!(panel.invoke_inspected(load.clone()), "84 %");
    assert_eq!(panel.invoke_reference_delta(load.clone()), "Δ +22 p.p.");
    crate::apply_ui_language(&f.ui, crate::UiLanguage::English).unwrap();
    assert_eq!(panel.invoke_reference_delta(load), "Δ +22 pp");
    action(WatchAction::Isolate, 3);
    action(WatchAction::Isolate, 0);
    assert!(!panel.get_time_pin().show_table);
    assert!(panel.get_time_pin().time.is_empty());
    assert!(panel.get_cursor_time().is_empty());
    action(WatchAction::Cursor, 1);
    action(WatchAction::PinTime, 1);
    assert_eq!(panel.get_time_pin().time, "56");
    action(WatchAction::Window, 0);
    assert!(panel.get_time_pin().time.is_empty());
    assert!(panel
        .get_traces()
        .iter()
        .all(|r| r.pinned.is_empty() && r.time_delta.is_empty()));
    assert_eq!(panel.get_state(), WatchState::Paused);
    assert_eq!(f.worker.borrow().submitted_requests, 0);
}

#[test]
fn compact_interval_table_keeps_extended_addresses_pid_and_rpm_digits_distinguishable() {
    let ui = crate::test_window::headless_window();
    crate::configure_measurements(&ui);
    ui.window().set_size(slint::LogicalSize::new(960., 540.));
    ui.show().unwrap();
    let mut missing = vec![];
    for (scheme, language) in [
        (1, crate::UiLanguage::English),
        (2, crate::UiLanguage::PortuguesePortugal),
    ] {
        crate::apply_ui_language(&ui, language).unwrap();
        ui.invoke_prepare_visual_evidence(1, scheme, true, true, false);
        crate::live_workbench::visual_fixture(&ui, "monitor-session-interval").unwrap();
        let panel = ui.global::<WatchPanel>();
        let rows = panel.get_traces();
        assert_eq!(rows.row_count(), 6);
        let mut sample = rows.row_data(0).unwrap();
        sample.source = "CAN 18DAF110".into();
        sample.selection.minimum = "12222.25".into();
        sample.selection.mean = "13728.125".into();
        sample.selection.maximum = "16383.75".into();
        let render = |data: &crate::WatchTrace| {
            rows.set_row_data(0, data.clone());
            slint::platform::update_timers_and_animations();
            let frame = ui.window().take_snapshot().unwrap();
            assert_eq!(frame.width(), 960);
            // The final six rows sit below the comparison controls, to
            // the right of both sidebars. Ignore labels elsewhere.
            frame
                .as_bytes()
                .as_chunks::<{ 960 * 4 }>()
                .0
                .iter()
                .skip(298)
                .take(184)
                .flat_map(|row| row[495 * 4..944 * 4].iter().copied())
                .collect::<Vec<_>>()
        };
        let reference = render(&sample);
        assert_eq!(reference, render(&sample));
        for key in ["source", "pid", "minimum", "mean", "maximum", "unit"] {
            let mut other = sample.clone();
            match key {
                "source" => other.source = "CAN 18DAF111".into(),
                "pid" => other.code = "010D".into(),
                "minimum" => other.selection.minimum = "12222.75".into(),
                "mean" => other.selection.mean = "13728.126".into(),
                "maximum" => other.selection.maximum = "16383.25".into(),
                "unit" => other.unit = "km/h".into(),
                _ => unreachable!(),
            }
            if reference == render(&other) {
                missing.push((language, key));
            }
        }
    }
    ui.hide().unwrap();
    assert!(
        missing.is_empty(),
        "identical pixels for distinct values: {missing:?}"
    );
}

#[test]
fn lane_reference_shortcut_keeps_the_first_ruler_in_the_export() {
    use slint::platform::{Key, WindowEvent};

    let f = Fixture::simulated(29);
    let ui = &f.ui;
    ui.invoke_prepare_visual_evidence(1, 1, false, false, false);
    ui.set_monitor_open(true);
    ui.window().set_size(slint::LogicalSize::new(1440., 880.));
    ui.show().unwrap();
    ui.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    let panel = ui.global::<WatchPanel>();
    let action = |kind, value| panel.invoke_control(kind, value, 0);
    action(WatchAction::Mode, 1);
    action(WatchAction::Stack, 1);
    action(WatchAction::Cursor, 1);
    slint::platform::update_timers_and_animations();
    // Hit the last time on the actual right-hand ruler, independently of
    // the local font metrics or translated controls above the lanes.
    let image = ui.window().take_snapshot().unwrap();
    let width = image.width() as usize;
    let rows = image
        .as_bytes()
        .as_chunks::<4>()
        .0
        .chunks_exact(width)
        .collect::<Vec<_>>();
    let (x, hits) = (width * 9 / 10..width)
        .map(|x| {
            let hits = rows
                .iter()
                .enumerate()
                .filter_map(|(y, row)| (row[x] == [0x25, 0x32, 0x3a, 255]).then_some(y))
                .collect::<Vec<_>>();
            (x, hits)
        })
        .max_by_key(|(_, hits)| hits.len())
        .unwrap();
    assert!(
        hits.len() > 200,
        "expected the latest cursor at {x}, {} pixels",
        hits.len()
    );
    click_at(ui, x as f32, hits[hits.len() / 2] as f32);
    let key = |k| crate::test_window::press_key(ui, k);
    key(Key::LeftArrow.into());
    assert_eq!(panel.get_cursor_time(), "54");
    key("a".into());
    action(WatchAction::CursorAt, 23);
    assert_eq!(panel.get_cursor_time(), "12");
    let root = directory("comparison-lane-reference");
    let ruler_height = |bytes: &[u8]| {
        let (width, pixels) = decoded_plot(bytes);
        let x = 24 + 244 + ((width - 48 - 244 - 8) * (2 * 56 + 96 * 54)) / (100 * 56);
        pixels
            .chunks_exact(width * 4)
            .filter(|row| row.as_chunks::<4>().0[x - 2..=x + 2].contains(&[0x51, 0x45, 0xac, 255]))
            .count()
    };
    let pinned = f.save(root.join("pinned.png"), WatchFormat::Png, true);
    let height = ruler_height(&pinned);
    assert!(
        height > 130,
        "missing reference at 54 seconds, {height} pixels"
    );
    key("i".into());
    assert!(panel.get_time_pin().show_table);
    let interval = f.save(root.join("interval.png"), WatchFormat::Png, true);
    let (interval_width, pixels) = decoded_plot(&interval);
    let (pinned_width, original) = decoded_plot(&pinned);
    assert_eq!(pinned_width, interval_width);
    let extra_rows = pixels.len() / (interval_width * 4) - original.len() / (pinned_width * 4);
    assert_eq!(extra_rows, 14 + 7 * 32);
    assert!(ruler_height(&interval) > 130);
    assert!(
        pixels[original.len() - 632 * pinned_width * 4..pixels.len() - 632 * interval_width * 4]
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| **px == [0x51, 0x45, 0xac, 255])
            .count()
            > 25
    );
    key(Key::DownArrow.into());
    assert_eq!(panel.get_time_pin().detail, 1);
    key(Key::Return.into());
    assert_eq!(panel.get_time_pin().detail, 0);
    key(Key::Return.into());
    key(Key::DownArrow.into());
    key(Key::DownArrow.into());
    assert_eq!(panel.get_time_pin().detail, 3);
    action(WatchAction::IntervalRow, 7);
    action(WatchAction::IntervalRow, -1);
    assert_eq!(panel.get_time_pin().detail, 3);
    let focus = panel.get_traces().row_data(2).unwrap();
    assert!(focus.interval_plot.reversed && !focus.interval_plot.commands.is_empty());
    // The second ECU skips both 12 s and 44 s in this longer interval.
    let gaps: Vec<_> = focus.interval_plot.marks.iter().filter(|m| m.gap).collect();
    assert_eq!(gaps.len(), 2);
    assert_eq!(gaps[0].band.left, 2.);
    assert_eq!(gaps[1].band.left, (2. + 96. * 30. / 42.) as f32);
    assert_eq!(panel.get_time_pin().time, "54");
    assert_eq!(panel.get_cursor_time(), "12");
    // The exported document must retain every lane and the complete table.
    let detailed = f.save(root.join("detail.png"), WatchFormat::Png, true);
    let (detail_width, detail_pixels) = decoded_plot(&detailed);
    assert_eq!(
        (detail_width, detail_pixels.len()),
        (interval_width, pixels.len())
    );
    // The two actual export requests can have different UTC timestamps.
    // Check every other pixel, including the graph and its six-row key.
    for (index, (a, b)) in pixels
        .as_chunks::<4>()
        .0
        .iter()
        .zip(detail_pixels.as_chunks::<4>().0.iter())
        .enumerate()
    {
        let (x, y) = (index % interval_width, index / interval_width);
        if !(interval_width - 450..interval_width - 24).contains(&x) || !(96..129).contains(&y) {
            assert_eq!(a, b, "the inspector altered the exported image at {x},{y}");
        }
    }
    key(Key::UpArrow.into());
    assert_eq!(panel.get_time_pin().detail, 2);
    key(Key::Escape.into());
    assert_eq!(panel.get_time_pin().detail, 0);
    assert!(panel.get_time_pin().show_table);
    // Press the middle of the third data row, inside the ruler bounds.
    slint::platform::update_timers_and_animations();
    click_at(ui, width as f32 * 0.74, hits[hits.len() / 2] as f32);
    assert_eq!(panel.get_time_pin().detail, 3);
    // Inspect the samples inside the selection. The two outer rulers
    // and the offline clock must not move when changing the local point.
    slint::platform::update_timers_and_animations();
    click_at(ui, width as f32 * 0.74, hits[hits.len() / 2] as f32);
    key(Key::Home.into());
    let picture = || {
        slint::platform::update_timers_and_animations();
        ui.window().take_snapshot().unwrap()
    };
    let first = picture();
    assert_eq!(panel.get_cursor_time(), "12");
    key(Key::RightArrow.into());
    let second = picture();
    assert!(
        first.as_bytes() != second.as_bytes(),
        "the local probe must move to the next reading"
    );
    key(Key::LeftArrow.into());
    assert!(picture().as_bytes() == first.as_bytes());
    key(Key::End.into());
    assert_eq!(panel.get_time_pin().time, "54");
    assert_eq!(panel.get_cursor_time(), "12");
    key(Key::Escape.into());
    assert_eq!(panel.get_time_pin().detail, 3);
    key(Key::RightArrow.into());
    assert_eq!(panel.get_time_pin().detail, 3);
    assert!(panel.get_time_pin().show_table);
    assert_eq!(panel.get_cursor_time(), "14");
    key(Key::LeftArrow.into());
    key("I".into());
    assert!(!panel.get_time_pin().show_table);
    action(WatchAction::IntervalRow, 2);
    assert_eq!(panel.get_time_pin().detail, 0);
    key("a".into());
    let free = f.save(root.join("free.png"), WatchFormat::Png, true);
    assert!(ruler_height(&free) < 70);
    let shading = |png: &[u8], x: usize| {
        let (width, pixels) = decoded_plot(png);
        pixels
            .chunks_exact(width * 4)
            .filter(|row| row.as_chunks::<4>().0[x] == [0xe7, 0xee, 0xf0, 0xff])
            .count()
    };
    // Only the interval between the two rulers is shaded. The key
    // and time outside the selection keep their original contrast.
    assert!(
        shading(&pinned, 900) > shading(&free, 900) + 200,
        "missing 12 to 54 second interval in PNG"
    );
    assert_eq!(shading(&pinned, 366), shading(&free, 366));
    assert_eq!(panel.get_cursor_time(), "12");
    assert_eq!(panel.get_state(), WatchState::Paused);
    assert_eq!(f.worker.borrow().submitted_requests, 0);
    ui.hide().unwrap();
    fs::remove_dir(root).unwrap();
}

#[test]
fn compact_ranges_replace_the_readings_in_place_and_keep_the_same_selection() {
    use slint::platform::WindowEvent;
    let f = Fixture::simulated(29);
    let ui = &f.ui;
    ui.invoke_prepare_visual_evidence(1, 1, true, true, false);
    ui.set_monitor_open(true);
    ui.window().set_size(slint::LogicalSize::new(960., 540.));
    ui.show().unwrap();
    ui.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    let panel = ui.global::<WatchPanel>();
    panel.invoke_control(WatchAction::Mode, 1, 0);
    panel.invoke_control(WatchAction::Cursor, 1, 0);
    panel.invoke_control(WatchAction::CursorAt, 23, 0);
    slint::platform::update_timers_and_animations();
    assert!(ui.get_show_monitor_summary() && ui.get_workbench_connection_open());
    assert_eq!(panel.get_pages(), 2);
    // Only the values on the right of the legend use accent and warning
    // ink. Exclude the heading and numbered keys on the left.
    let values = || {
        let snapshot = ui.window().take_snapshot().unwrap();
        let stride = snapshot.width() as usize * 4;
        let has = |color: [u8; 4]| {
            snapshot
                .as_bytes()
                .chunks_exact(stride)
                .skip(110)
                .any(|row| row[4 * 330..4 * 460].as_chunks::<4>().0.contains(&color))
        };
        (has([0x16, 0x66, 0x75, 255]), has([0x87, 0x55, 0x1d, 255]))
    };
    assert_eq!(values(), (true, true));
    // The compact legend toggle stays in the heading in both states.
    click_at(ui, 420., 76.);
    assert_eq!(values(), (false, false));
    assert_eq!(panel.get_cursor_time(), "12");
    assert_eq!(panel.get_traces().row_data(2).unwrap().gaps, 2);
    click_at(ui, 420., 76.);
    assert_eq!(values(), (true, true));
    assert_eq!(panel.get_cursor_time(), "12");
    assert_eq!(panel.get_page(), 0);
    assert_eq!(f.worker.borrow().submitted_requests, 0);
    ui.hide().unwrap();
}

// Use the actual light plot background to target the chart, independent of
// the OS font metrics or the vertical position of other controls.
#[test]
fn clicking_the_chart_selects_one_instant_for_all_traces() {
    use slint::platform::WindowEvent;
    let f = Fixture::simulated(29);
    let ui = &f.ui;
    ui.invoke_prepare_visual_evidence(1, 1, false, false, false);
    ui.set_monitor_open(true);
    ui.window().set_size(slint::LogicalSize::new(1440., 880.));
    ui.show().unwrap();
    ui.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    let panel = ui.global::<WatchPanel>();
    panel.invoke_control(WatchAction::Mode, 1, 0);
    panel.invoke_control(WatchAction::Cursor, 1, 0);
    assert_eq!(panel.get_cursor_time(), "56");
    slint::platform::update_timers_and_animations();
    let snapshot = ui.window().take_snapshot().unwrap();
    let width = snapshot.width() as usize;
    let (y, row) = snapshot
        .as_bytes()
        .chunks_exact(width * 4)
        .enumerate()
        .skip(snapshot.height() as usize / 2)
        .map(|(y, row)| (y, row.as_chunks::<4>().0))
        .max_by_key(|(_, row)| row.iter().filter(|p| **p == [255; 4]).count())
        .unwrap();
    let left = row.iter().position(|p| *p == [255; 4]).unwrap();
    let right = row.iter().rposition(|p| *p == [255; 4]).unwrap();
    assert!(right - left > width * 3 / 4);
    let click = |fraction: f32| {
        let x = left as f32 + 7. + (right - left - 14) as f32 * (0.02 + 0.96 * fraction);
        click_at(ui, x, y as f32);
    };
    click(12. / 56.);
    assert_eq!(panel.get_cursor_time(), "12");
    let reading = |i| panel.invoke_inspected(panel.get_traces().row_data(i).unwrap());
    assert_eq!(reading(1), "54 km/h");
    assert_eq!(reading(2), "Sem amostra");
    use slint::platform::Key;
    let key = |k: Key| crate::test_window::press_key(ui, k.into());
    key(Key::RightArrow);
    assert_eq!(panel.get_cursor_time(), "14");
    key(Key::LeftArrow);
    assert_eq!(panel.get_cursor_time(), "12");
    key(Key::End);
    assert_eq!(panel.get_cursor_time(), "56");
    key(Key::Home);
    assert_eq!(panel.get_cursor_time(), "0");
    let button = slint::platform::PointerEventButton::Left;
    let position = slint::LogicalPosition::new(left as f32 + 10., y as f32);
    ui.window()
        .dispatch_event(WindowEvent::PointerPressed { position, button });
    let position = slint::LogicalPosition::new((left + right) as f32 / 2., y as f32);
    ui.window()
        .dispatch_event(WindowEvent::PointerMoved { position });
    assert_eq!(panel.get_cursor_time(), "28");
    ui.window()
        .dispatch_event(WindowEvent::PointerReleased { position, button });
    click(0.);
    assert_eq!(panel.get_cursor_time(), "0");
    assert_eq!(reading(2), "0 km/h");
    key(Key::Escape);
    assert!(panel.get_cursor_time().is_empty());
    click(0.5);
    assert!(panel.get_cursor_time().is_empty());
    assert_eq!(panel.get_state(), WatchState::Paused);
    assert_eq!(f.worker.borrow().submitted_requests, 0);
    ui.hide().unwrap();
}

#[test]
fn invalid_selection_cannot_expand_a_filtered_export_or_drop_the_cursor() {
    let f = Fixture::simulated(7);
    let panel = f.ui.global::<WatchPanel>();
    panel.invoke_control(WatchAction::Mode, 1, 0);
    panel.invoke_control(WatchAction::Filter, 1, 0);
    let shown = panel.get_traces().row_count() as i32;
    assert_eq!(shown, 6);
    panel.invoke_control(WatchAction::Isolate, 2, 0);
    panel.invoke_control(WatchAction::Cursor, 1, 0);
    for (action, value) in [
        (WatchAction::Isolate, shown + 1),
        (WatchAction::Filter, -1),
        (WatchAction::Filter, i32::MAX),
        (WatchAction::Mode, 3),
        (WatchAction::Next, 0),
        (WatchAction::Previous, 0),
    ] {
        panel.invoke_control(action, value, 0);
        assert_eq!(panel.get_isolated(), 2, "{action:?} {value}");
        assert_eq!(panel.get_cursor_time(), "12");
    }
    let root = directory("filtered-comparison");
    let json = f.save(root.join("shown.json"), WatchFormat::Json, true);
    let file: serde_json::Value = serde_json::from_slice(&json).unwrap();
    let rows = file["series"].as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["ecu"], "CAN 7E8");
    assert_eq!(rows[0]["pid"], "010D");

    // On the partial last page a valid global slot can still be absent.
    panel.invoke_control(WatchAction::Filter, 0, 0);
    panel.invoke_control(WatchAction::Next, 0, 0);
    assert_eq!(panel.get_traces().row_count(), 1);
    panel.invoke_control(WatchAction::Isolate, 1, 0);
    panel.invoke_control(WatchAction::Cursor, 1, 0);
    panel.invoke_control(WatchAction::Isolate, 2, 0);
    assert_eq!(panel.get_isolated(), 1);
    assert_eq!(panel.get_cursor_time(), "12");
    fs::remove_dir(root).unwrap();
}

// The sixth colour also occurs on the plot. A key is only evidence
// below the time axis, away from the session banner and plot itself.
// Return visibility of key six, an actual reading and a missing sample.
fn compact_legend(ui: &PreviewWindow) -> (bool, bool, bool) {
    slint::platform::update_timers_and_animations();
    let image = ui.window().take_snapshot().unwrap();
    let stride = image.width() as usize * 4;
    let (bottom, _) = image
        .as_bytes()
        .chunks_exact(stride)
        .enumerate()
        .rfind(|(_, row)| {
            row.as_chunks::<4>()
                .0
                .iter()
                .filter(|pixel| **pixel == [255; 4])
                .count()
                > 780
        })
        .expect("full-width light comparison plot");
    // The first and second outlines use the same colours as
    // measurements and warnings. Only count text inside the value columns.
    let has = |start: usize, end: usize, color: [u8; 4]| {
        image
            .as_bytes()
            .chunks_exact(stride)
            .skip(bottom + 25)
            .filter(|row| row[4 * start..4 * end].as_chunks::<4>().0.contains(&color))
            .count()
            >= 6
    };
    (
        has(0, 960, [0x92, 0x23, 0x7f, 255]),
        has(125, 313, [0x16, 0x66, 0x75, 255]),
        has(768, 940, [0x87, 0x55, 0x1d, 255]),
    )
}

#[test]
fn closing_the_sidebars_keeps_the_last_live_key_and_the_gap_below_the_plot() {
    use slint::platform::WindowEvent;
    let f = Fixture::simulated(29);
    let ui = &f.ui;
    ui.invoke_prepare_visual_evidence(1, 1, false, false, false);
    ui.set_monitor_open(true);
    ui.window().set_size(slint::LogicalSize::new(960., 540.));
    ui.show().unwrap();
    ui.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    let panel = ui.global::<WatchPanel>();
    panel.invoke_control(WatchAction::Mode, 1, 0);
    panel.invoke_control(WatchAction::Cursor, 1, 0);
    panel.invoke_control(WatchAction::CursorAt, 23, 0);
    assert_eq!(panel.get_traces().row_count(), 6);
    assert_eq!(panel.get_pages(), 2);
    assert_eq!(panel.get_cursor_time(), "12");
    assert_eq!(panel.get_traces().row_data(2).unwrap().cursor, "");
    assert_eq!(
        compact_legend(ui),
        (true, true, true),
        "need key six, a reading and a missing sample"
    );
    panel.invoke_control(WatchAction::CursorAt, 22, 0);
    assert_eq!(panel.get_cursor_time(), "14");
    assert_eq!(panel.get_traces().row_data(2).unwrap().cursor, "58");
    assert_eq!(
        compact_legend(ui),
        (true, true, false),
        "both speeds have samples"
    );
    panel.invoke_control(WatchAction::Isolate, 6, 0);
    assert_eq!(panel.get_isolated(), 6);
    // Isolation changes the time axis. Re-enter inspection explicitly.
    assert_eq!(panel.get_cursor_time(), "");
    assert_eq!(panel.get_traces().row_data(5).unwrap().value, "8");
    panel.invoke_control(WatchAction::Cursor, 1, 0);
    assert_eq!(panel.get_cursor_time(), "56");
    assert_eq!(panel.get_traces().row_data(5).unwrap().cursor, "8");
    assert_eq!(
        compact_legend(ui),
        (true, true, false),
        "an isolated key keeps its number"
    );
    panel.invoke_control(WatchAction::Next, 0, 0);
    assert_eq!(panel.get_page(), 1);
    assert_eq!(panel.get_traces().row_count(), 1);
    assert!(
        !compact_legend(ui).0,
        "last page must not keep the previous sixth trace"
    );
    assert!(!ui.get_workbench_connection_open());
    assert_eq!(f.worker.borrow().submitted_requests, 0);
    ui.hide().unwrap();
}

#[test]
fn the_fourth_trace_stays_interactive_after_resizing_with_both_sidebars_open() {
    use slint::platform::WindowEvent;
    let f = Fixture::simulated(29);
    let ui = &f.ui;
    ui.invoke_prepare_visual_evidence(1, 1, true, true, false);
    ui.set_monitor_open(true);
    ui.show().unwrap();
    ui.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    let panel = ui.global::<WatchPanel>();
    // Exercise both menu widths on either side of the old desktop cutoff.
    for width in [1440., 1420., 1440.] {
        let size = slint::LogicalSize::new(width, 880.);
        ui.window().set_size(size);
        ui.window().dispatch_event(WindowEvent::Resized { size });
        panel.invoke_control(WatchAction::SampleAt, 3, 0);
        slint::platform::update_timers_and_animations();
        assert_eq!(panel.get_cursor(), 3);
        assert!(ui.get_workbench_connection_open());
        let image = ui.window().take_snapshot().unwrap();
        let stride = image.width() as usize;
        // Only trace four uses this ink. Follow its rightmost point,
        // ignoring the numbered key and any text in the readings list.
        let (x, y) = image
            .as_bytes()
            .chunks_exact(stride * 4)
            .enumerate()
            .skip(image.height() as usize / 2)
            .filter_map(|(y, row)| {
                let x = row
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .rposition(|p| *p == [0xa4, 0x38, 0x38, 0xff])?;
                (x > stride * 3 / 4).then_some((x, y))
            })
            .max_by_key(|&(x, _)| x)
            .expect("fourth curve visible in the lower right without scrolling");
        click_at(ui, x as f32, y as f32);
        assert_eq!(panel.get_cursor(), 0, "last observation at {width}");
        assert_eq!(panel.get_state(), WatchState::Paused);
    }
    assert_eq!(f.worker.borrow().submitted_requests, 0);
    ui.hide().unwrap();
}

// Find the two horizontal chart borders before interacting with the
// native TouchArea. Do not rely on a fixed font or toolbar height.
// The workspace alone uses the grid token. With the native theme the
// plot has a stronger frame. Measure a continuous edge in either theme,
// never the combined width of unrelated controls on the same scanline.
fn chart_edge(row: &[[u8; 4]]) -> Option<(usize, usize)> {
    let mut x = 0;
    row.chunk_by(|a, b| a == b)
        .filter_map(|run| {
            let left = x;
            x += run.len();
            matches!(run[0], [0x82, 0x93, 0x9b, 255] | [0x63, 0x7c, 0x87, 255])
                .then_some((left, x - 1))
        })
        .max_by_key(|(left, right)| right - left)
}

#[test]
fn the_expanded_panel_inspects_a_gap_and_a_real_zero_at_the_rendered_positions() {
    use slint::platform::WindowEvent;
    let f = Fixture::simulated(29);
    let ui = &f.ui;
    ui.invoke_prepare_visual_evidence(1, 1, false, false, false);
    ui.set_monitor_open(true);
    ui.window().set_size(slint::LogicalSize::new(1440., 880.));
    ui.show().unwrap();
    ui.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    let panel = ui.global::<WatchPanel>();
    panel.invoke_control(WatchAction::Detail, 3, 0);
    slint::platform::update_timers_and_animations();
    let snapshot = ui.window().take_snapshot().unwrap();
    let width = snapshot.width() as usize;
    let rows = snapshot
        .as_bytes()
        .chunks_exact(width * 4)
        .enumerate()
        .filter_map(|(y, row)| {
            let row = row.as_chunks::<4>().0;
            let (left, right) = chart_edge(row)?;
            (right + 1 - left > width * 3 / 4).then_some((y, left, right))
        })
        .collect::<Vec<_>>();
    let &(top, left, right) = rows.first().expect("visible plot");
    let bottom = rows.last().unwrap().0;
    assert!(bottom - top > 210);
    let click = |index: f32| {
        let plot = left as f32 + 64.;
        let fraction = 0.02 + 0.96 * index / 28.;
        click_at(
            ui,
            plot + (right as f32 - 8. - plot) * fraction,
            ((top + bottom) / 2) as f32,
        );
    };
    let third = || panel.get_traces().row_data(2).unwrap();
    click(6.);
    assert_eq!(panel.get_cursor(), 22);
    assert_eq!(panel.invoke_inspected(third()), "Sem amostra");
    assert!(!third().marks.cursor_present);
    use slint::platform::Key;
    let key = |k: Key| crate::test_window::press_key(ui, k.into());
    key(Key::PageDown);
    assert_eq!(panel.get_cursor(), 6);
    assert_eq!(panel.invoke_inspected(third()), "Sem amostra");
    key(Key::PageUp);
    assert_eq!(panel.get_cursor(), 22);
    key(Key::Home);
    assert_eq!(panel.invoke_inspected(third()), "0 km/h");
    key(Key::End);
    assert!(panel.get_inspecting());
    assert_eq!(panel.get_cursor(), 0);
    key(Key::LeftArrow);
    assert_eq!(panel.get_cursor(), 1);
    key(Key::Escape);
    assert!(!panel.get_inspecting());
    click(0.);
    assert_eq!(panel.get_cursor(), 28);
    assert_eq!(panel.invoke_inspected(third()), "0 km/h");
    assert!(third().marks.cursor_present);
    click(28.);
    assert_eq!(panel.get_cursor(), 0);
    assert_eq!(third().value, "29");
    assert_eq!(panel.get_state(), WatchState::Paused);
    assert_eq!(f.worker.borrow().submitted_requests, 0);
    ui.hide().unwrap();
}

#[test]
fn comparing_sources_matches_the_pid_before_paging_and_preserves_a_missing_reply() {
    let f = Fixture::simulated(29);
    let panel = f.ui.global::<WatchPanel>();
    let root = directory("peers");
    let names = || {
        panel
            .get_layouts()
            .names
            .iter()
            .map(|name| name.to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(&names()[3..], ["010D por ECU", "Cartões"]);
    assert_eq!(panel.get_layouts().pids.iter().collect::<Vec<_>>(), [13]);
    panel.invoke_control(WatchAction::Next, 0, 0);
    assert_eq!(panel.get_page(), 1);
    panel.invoke_control(WatchAction::CompareSources, 13, 0);
    assert_eq!(panel.get_page(), 0);
    assert_eq!(panel.get_layout_index(), 3);
    assert_eq!(panel.get_mode(), 1);
    assert_eq!(panel.get_traces().row_count(), 2);
    assert_eq!(
        panel
            .get_common_ticks()
            .iter()
            .map(|label| label.to_string())
            .collect::<Vec<_>>(),
        ["60", "30", "0"]
    );
    panel.invoke_control(WatchAction::Cursor, 1, 0);
    panel.invoke_control(WatchAction::CursorAt, 23, 0);
    let reading = |i| panel.invoke_inspected(panel.get_traces().row_data(i).unwrap());
    assert_eq!(reading(0), "54 km/h");
    assert_eq!(reading(1), "Sem amostra");
    for invalid in [i32::MIN, -1, 0, 0x0c, 0x010d, i32::MAX] {
        panel.invoke_control(WatchAction::CompareSources, invalid, 0);
        assert_eq!(panel.get_layout_index(), 3);
        assert_eq!(panel.get_cursor_time(), "12");
    }
    let bytes = f.save(root.join("paired.json"), WatchFormat::Json, true);
    let report: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let rows = report["series"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["pid"], "010D");
    assert_eq!(rows[0]["ecu"], "CAN 7E8");
    assert_eq!(rows[1]["pid"], "010D");
    assert_eq!(rows[1]["ecu"], "CAN 7E9");
    assert_eq!(rows[1]["samples"].as_array().unwrap().len(), 27);
    let bytes = f.save(root.join("paired.png"), WatchFormat::Png, false);
    let (width, pixels) = decoded_plot(&bytes);
    assert_eq!(pixels.len(), width * (626 + 280) * 4);
    let pixels = pixels.as_chunks::<4>().0;
    for color in [[0x16, 0x66, 0x75, 0xff], [0x87, 0x55, 0x1d, 0xff]] {
        assert!(pixels.iter().filter(|p| **p == color).count() > 300);
    }
    assert!(!pixels.contains(&[0x24, 0x61, 0x3d, 0xff]));
    panel.invoke_control(WatchAction::Isolate, 2, 0);
    let bytes = f.save(root.join("source.json"), WatchFormat::Json, true);
    let report: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(report["series"].as_array().unwrap().len(), 1);
    assert_eq!(report["series"][0]["ecu"], "CAN 7E9");
    let bytes = f.save(root.join("all.json"), WatchFormat::Json, false);
    let report: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert!(report["series"].as_array().unwrap().len() > 2);
    panel.invoke_control(WatchAction::Mode, 1, 0);
    assert_eq!(panel.get_layout_index(), 1);
    assert_eq!(panel.get_traces().row_count(), 6);
    assert_eq!(panel.get_isolated(), 0);
    assert_eq!(panel.get_common_ticks().row_count(), 0);
    assert_eq!(f.worker.borrow().submitted_requests, 0);
    fs::remove_dir(root).unwrap();
}

#[test]
fn paired_difference_in_the_monitor_distinguishes_a_missing_speed_from_zero() {
    let f = Fixture::simulated(29);
    let panel = f.ui.global::<WatchPanel>();
    let action = |kind, value| panel.invoke_control(kind, value, 0);
    action(WatchAction::CompareSources, 13);
    assert!(!panel.get_pair().applicable);
    action(WatchAction::Cursor, 1);
    action(WatchAction::CursorAt, 8);
    assert_eq!(panel.get_cursor_time(), "42");
    let pair = panel.get_pair();
    assert!(pair.applicable);
    assert_eq!(pair.difference, "2");
    assert_eq!(pair.unit, "km/h");
    assert_eq!(
        (pair.points.row_count(), pair.matched, pair.equal),
        (29, 27, 4)
    );
    assert_eq!((pair.earlier, pair.later), (23, 7));
    action(WatchAction::CursorAt, pair.later);
    assert_eq!(panel.get_cursor_time(), "44");
    let missing = panel.get_pair();
    assert!(missing.difference.is_empty());
    assert_eq!((missing.earlier, missing.later), (23, 0));
    action(WatchAction::CursorAt, missing.earlier);
    assert_eq!(panel.get_cursor_time(), "12");
    assert!(panel.get_pair().applicable);
    assert!(panel.get_pair().difference.is_empty());
    action(WatchAction::CursorAt, 29);
    assert_eq!(panel.get_cursor_time(), "0");
    assert_eq!(panel.get_pair().difference, "0");
    action(WatchAction::Isolate, 1);
    assert!(!panel.get_pair().applicable);
    action(WatchAction::Cursor, 1);
    assert!(!panel.get_pair().applicable);
    action(WatchAction::Mode, 1);
    assert!(!panel.get_pair().applicable);
    assert_eq!(f.worker.borrow().submitted_requests, 0);
}

#[test]
fn chart_area_keyboard_expands_the_measurement_and_restores_the_original_view() {
    use crate::core_boundary_tests::press_key;
    use slint::platform::{Key, WindowEvent};

    let f = Fixture::simulated(29);
    let ui = &f.ui;
    ui.invoke_prepare_visual_evidence(1, 1, true, true, false);
    ui.set_monitor_open(true);
    ui.window().set_size(slint::LogicalSize::new(960., 540.));
    ui.show().unwrap();
    ui.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    let panel = ui.global::<WatchPanel>();
    panel.invoke_control(WatchAction::Detail, 3, 0);
    panel.invoke_control(WatchAction::SampleAt, 22, 0);
    let dimensions = || {
        slint::platform::update_timers_and_animations();
        ui.window().take_snapshot().unwrap();
        let image = ui.window().take_snapshot().unwrap();
        let mut heights = vec![0; image.width() as usize];
        let mut width = 0;
        for row in image.as_bytes().chunks_exact(image.width() as usize * 4) {
            let pixels = row.as_chunks::<4>().0;
            if let Some((left, right)) = chart_edge(pixels) {
                width = width.max(right + 1 - left);
            }
            for (height, &pixel) in heights.iter_mut().zip(pixels) {
                if pixel == [0x87, 0x55, 0x1d, 255] {
                    *height += 1;
                }
            }
        }
        (width, heights.into_iter().max().unwrap())
    };
    let before = dimensions();
    assert!(before.1 > 64, "visible cursor {before:?}");
    press_key(ui, Key::F11.into());
    let large = dimensions();
    assert!(
        large.0 > before.0 + 120 && large.1 > before.1 + 64,
        "before {before:?}, focused {large:?}"
    );
    assert!(ui.get_workbench_connection_open());
    assert_eq!(panel.get_cursor(), 22);
    assert_eq!(panel.get_isolated(), 3);
    assert_eq!(panel.get_state(), WatchState::Paused);
    press_key(ui, Key::F11.into());
    assert_eq!(dimensions(), before);
    assert_eq!(panel.get_cursor(), 22);
    assert_eq!(f.worker.borrow().submitted_requests, 0);
    ui.hide().unwrap();
}

#[test]
fn the_difference_plot_visits_real_unpaired_instants_and_equal_values() {
    use crate::core_boundary_tests::press_key;
    use slint::platform::{Key, WindowEvent};

    let f = Fixture::simulated(29);
    let ui = &f.ui;
    ui.invoke_prepare_visual_evidence(1, 1, true, true, false);
    ui.set_monitor_open(true);
    ui.window().set_size(slint::LogicalSize::new(960., 540.));
    ui.show().unwrap();
    ui.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    let panel = ui.global::<WatchPanel>();
    let action = |kind, value| panel.invoke_control(kind, value, 0);
    action(WatchAction::CompareSources, 13);
    action(WatchAction::Cursor, 1);
    action(WatchAction::CursorAt, 8);
    press_key(ui, Key::F11.into());
    assert!(ui.get_wide_chart());
    let snapshot = || {
        slint::platform::update_timers_and_animations();
        ui.window().take_snapshot().unwrap()
    };
    // Font metrics change the header height across platforms.
    let plot_bounds = |image: &slint::SharedPixelBuffer<slint::Rgba8Pixel>, coverage: bool| {
        let rows: Vec<_> = image
            .as_bytes()
            .chunks_exact(image.width() as usize * 4)
            .map(|r| &r.as_chunks::<4>().0[..260])
            .collect();
        let borders: Vec<_> = rows
            .iter()
            .enumerate()
            .filter_map(|(i, row)| {
                (row.iter()
                    .filter(|&&pixel| pixel == [0x82, 0x93, 0x9b, 255])
                    .count()
                    > 190)
                    .then_some(i)
            })
            .collect();
        let (top, bottom) = match (coverage, borders.as_slice()) {
            (false, &[top, bottom]) => (top, bottom),
            (true, &[top, divider, bottom]) => {
                // Coverage has one equally sized lane per ECU.
                assert_eq!(divider, (top + bottom).div_ceil(2));
                (top, bottom)
            }
            _ => panic!("Unexpected paired plot borders (coverage={coverage}): {borders:?}"),
        };
        // Preserve the time labels, 36 px jump targets and the pane inset,
        // including fonts with a taller line box on Windows.
        assert!(
            bottom >= top + 95 && bottom + 76 <= rows.len(),
            "plot {top}..{bottom} in {} rows",
            rows.len()
        );
        (top, bottom)
    };
    snapshot();
    let initial = snapshot();
    let (top, _) = plot_bounds(&initial, false);
    // The mean labels can wrap. Locate the ECU button's bottom border above them.
    let toggle_y = initial
        .as_bytes()
        .as_chunks::<{ 960 * 4 }>()
        .0
        .iter()
        .take(top)
        .enumerate()
        .rev()
        .find(|(_, row)| {
            row[200 * 4..234 * 4]
                .as_chunks::<4>()
                .0
                .iter()
                .all(|&pixel| pixel == [99, 124, 135, 255])
        })
        .expect("ECU button above the difference plot")
        .0 as f32
        - 12.;
    click_at(ui, 221., toggle_y);
    action(WatchAction::CursorAt, 7);
    let coverage = snapshot();
    assert_eq!(panel.get_cursor_time(), "44");
    assert!(panel.get_pair().difference.is_empty());
    // Second ECU markers in the coverage chart are violet, even across a gap.
    let (top, bottom) = plot_bounds(&coverage, true);
    assert!(coverage
        .as_bytes()
        .as_chunks::<{ 960 * 4 }>()
        .0
        .iter()
        .skip(top)
        .take(bottom - top)
        .any(|row| row[..250 * 4]
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|&&p| p == [0x51, 0x45, 0xac, 255])
            .count()
            > 30));
    // Only the second ECU has gaps. Its control wraps and skips valid samples.
    let controls_y = bottom as f32 + 36.;
    click_at(ui, 65., controls_y);
    assert_eq!(panel.get_cursor_time(), "44");
    click_at(ui, 186., controls_y);
    assert_eq!(panel.get_cursor_time(), "12");
    snapshot();
    click_at(ui, 186., controls_y);
    assert_eq!(panel.get_cursor_time(), "44");
    assert!(panel.get_pair().difference.is_empty());
    click_at(ui, 115., top as f32 + 60.);
    press_key(ui, Key::Home.into());
    assert_eq!(panel.get_cursor_time(), "0");
    press_key(ui, Key::DownArrow.into());
    assert_eq!(panel.get_cursor_time(), "4");
    action(WatchAction::CursorAt, 7);
    snapshot();
    click_at(ui, 221., toggle_y);
    action(WatchAction::CursorAt, 8);
    let plot = || {
        slint::platform::update_timers_and_animations();
        ui.window().take_snapshot().unwrap();
        let image = ui.window().take_snapshot().unwrap();
        let (_, bottom) = plot_bounds(&image, false);
        let rows: Vec<_> = image
            .as_bytes()
            .chunks_exact(image.width() as usize * 4)
            .map(|r| &r.as_chunks::<4>().0[..260])
            .collect();
        // Locate both crosses in the non-numeric band. These deliberately
        // do not share the data bar or equality marker at the zero line.
        let crosses: Vec<_> = (0..260)
            .filter(|&x| {
                rows[bottom - 19..bottom].iter().any(|row| {
                    let [r, g, b, _] = row[x];
                    r < 200 && r > g && g > b && g < 145 && b < 100
                })
            })
            .collect();
        let left = *crosses.first().expect("earlier missing observation") as f32;
        let right = *crosses.last().expect("later missing observation") as f32;
        assert!(
            right - left > 100.,
            "Both missing positions must be visible"
        );
        let midpoint = (left + right) / 2.;
        let centre = |earlier| {
            let group: Vec<_> = crosses
                .iter()
                .map(|&x| x as f32)
                .filter(|&x| (x < midpoint) == earlier)
                .collect();
            (group.first().unwrap() + group.last().unwrap()) / 2.
        };
        (centre(true), centre(false), bottom as f32)
    };
    let (a, b, y) = plot();
    click_at(ui, a, y - 12.);
    assert_eq!(panel.get_cursor_time(), "12");
    assert!(panel.get_pair().difference.is_empty());
    crate::test_window::press_key(ui, slint::platform::Key::RightArrow.into());
    assert_eq!(panel.get_cursor_time(), "14");
    crate::test_window::press_key(ui, slint::platform::Key::LeftArrow.into());
    assert_eq!(panel.get_cursor_time(), "12");
    crate::test_window::press_key(ui, slint::platform::Key::DownArrow.into());
    assert_eq!(panel.get_cursor_time(), "14");
    crate::test_window::press_key(ui, slint::platform::Key::UpArrow.into());
    assert!(panel.get_cursor_time().parse::<f64>().unwrap() < 12.);
    crate::test_window::press_key(ui, slint::platform::Key::DownArrow.into());
    assert_eq!(panel.get_cursor_time(), "14");
    crate::test_window::press_key(ui, slint::platform::Key::LeftArrow.into());
    assert_eq!(panel.get_cursor_time(), "12");
    let (_, _, bottom) = plot();
    click_at(ui, 182., bottom + 42.);
    assert_eq!(panel.get_cursor_time(), "44");
    assert!(panel.get_pair().difference.is_empty());
    let (_, _, bottom) = plot();
    // Two crosses 32 s apart define the same linear time axis as
    // the overlay. At t=0 both sources reported a genuine zero.
    click_at(ui, a - (b - a) * 12. / 32., bottom - 60.);
    assert_eq!(panel.get_cursor_time(), "0");
    assert_eq!(panel.get_pair().difference, "0");
    ui.window().dispatch_event(WindowEvent::KeyPressed {
        text: Key::Shift.into(),
    });
    // No negative difference in this fixture. Do not silently jump to the next run.
    crate::test_window::press_key(ui, Key::DownArrow.into());
    assert_eq!(panel.get_cursor_time(), "0");
    crate::test_window::press_key(ui, Key::UpArrow.into());
    ui.window().dispatch_event(WindowEvent::KeyReleased {
        text: Key::Shift.into(),
    });
    assert_eq!(panel.get_cursor_time(), "4");
    assert_eq!(panel.get_pair().difference, "2");
    assert_eq!(panel.get_state(), WatchState::Paused);
    assert_eq!(f.worker.borrow().submitted_requests, 0);
    ui.hide().unwrap();
}

#[test]
fn histogram_click_and_keyboard_visit_actual_samples_in_the_chosen_interval() {
    check_histogram_at(1440., 880., false);
}

#[test]
fn compact_histogram_keeps_the_hit_target_in_place_with_both_sidebars() {
    check_histogram_at(960., 540., true);
}

#[test]
fn compact_histogram_keeps_the_table_beside_the_bars_without_the_readings_pane() {
    check_histogram_at(960., 540., false);
}

#[test]
fn compact_cumulative_step_ends_at_full_share_without_changing_the_cursor() {
    use slint::platform::WindowEvent;
    let f = Fixture::simulated(29);
    let ui = &f.ui;
    ui.invoke_prepare_visual_evidence(1, 1, true, true, false);
    ui.set_monitor_open(true);
    ui.window().set_size(slint::LogicalSize::new(960., 540.));
    ui.show().unwrap();
    ui.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    let panel = ui.global::<WatchPanel>();
    panel.invoke_control(WatchAction::Mode, 2, 0);
    panel.invoke_control(WatchAction::Detail, 1, 0);
    // The newest observation in the first interval is 11 slots back.
    panel.invoke_control(WatchAction::BinAt, 11, 0);
    assert_eq!(panel.get_cursor(), 11);
    slint::platform::update_timers_and_animations();
    let steps = || {
        let snapshot = ui.window().take_snapshot().unwrap();
        let mut heights = Vec::new();
        for (y, row) in snapshot
            .as_bytes()
            .as_chunks::<{ 960 * 4 }>()
            .0
            .iter()
            .enumerate()
        {
            if row[530 * 4..910 * 4]
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|p| **p == [0x51, 0x45, 0xac, 255])
                .count()
                > 35
            {
                heights.push(y);
            }
        }
        heights
    };
    assert!(steps().is_empty());
    click_at(ui, 530., 499.);
    let levels = steps();
    assert!(levels.len() >= 12, "missing cumulative steps: {levels:?}");
    assert_eq!(panel.get_cursor(), 11);
    let trace = panel.get_traces().row_data(0).unwrap();
    assert_eq!(trace.cumulative.row_data(5), Some(trace.count));
    click_at(ui, 530., 499.);
    assert!(steps().is_empty());
    assert_eq!(panel.get_cursor(), 11);
    assert_eq!(f.worker.borrow().submitted_requests, 0);
    ui.hide().unwrap();
}

#[test]
fn compact_histogram_inspects_reading_order_without_losing_the_selection() {
    let f = Fixture::simulated(29);
    let ui = &f.ui;
    ui.invoke_prepare_visual_evidence(1, 1, true, true, false);
    ui.set_monitor_open(true);
    ui.window().set_size(slint::LogicalSize::new(960., 540.));
    ui.show().unwrap();
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::WindowActiveChanged(true));
    let panel = ui.global::<WatchPanel>();
    panel.invoke_control(WatchAction::Mode, 2, 0);
    panel.invoke_control(WatchAction::Detail, 1, 0);
    panel.invoke_control(WatchAction::BinAt, 11, 0);
    slint::platform::update_timers_and_animations();
    ui.window().take_snapshot().unwrap();
    click_at(ui, 900., 499.);
    assert_eq!(panel.get_cursor(), 11);
    ui.window().take_snapshot().unwrap();
    // The largest adjacent rise is 870 RPM. First visit its start, then its end.
    let trace = panel.get_traces().row_data(0).unwrap();
    assert_eq!(trace.change_value, "870");
    assert_eq!(trace.change_seconds, "2");
    click_at(ui, 575., 382.);
    assert_eq!(panel.get_cursor(), trace.change_start);
    ui.window().take_snapshot().unwrap();
    click_at(ui, 575., 382.);
    assert_eq!(panel.get_cursor(), trace.change_start - 1);
    ui.window().take_snapshot().unwrap();
    click_at(ui, 575., 356.);
    ui.window().take_snapshot().unwrap();
    assert_eq!(trace.change_scale, "870");
    assert!(trace.fall_start > 0);
    for (y, expected) in [
        (456., trace.fall_start),
        (456., trace.fall_start - 1),
        (424., trace.rise_start),
        (424., trace.rise_start - 1),
    ] {
        click_at(ui, 575., y);
        ui.window().take_snapshot().unwrap();
        assert_eq!(panel.get_cursor(), expected);
    }
    let changes = ui.window().take_snapshot().unwrap();
    // Negative changes form filled violet columns below the zero axis.
    let falling = changes
        .as_bytes()
        .chunks_exact(changes.width() as usize * 4)
        .skip(425)
        .take(43)
        .flat_map(|row| row[657 * 4..925 * 4].as_chunks::<4>().0.iter())
        .filter(|&&px| px == [0x51, 0x45, 0xac, 255])
        .count();
    assert!(falling > 80, "negative bars: {falling}");
    assert_eq!(panel.get_cursor(), trace.change_start - 1);
    // The navigation column changes width with its labels. Locate the
    // rendered zero line, then select the middle of all 29 time slots.
    let axis = changes
        .as_bytes()
        .chunks_exact(changes.width() as usize * 4)
        .enumerate()
        .find_map(|(y, row)| {
            let pixels = &row.as_chunks::<4>().0[625..932];
            let line = [37, 50, 58, 255];
            if pixels.iter().filter(|&&p| p == line).count() < 150 {
                return None;
            }
            // The adjacent focused button uses the same ink for its
            // two-pixel border. Require a horizontal run at both ends.
            let stroke = [line; 6];
            let left = pixels.windows(stroke.len()).position(|run| run == stroke)?;
            let right = pixels
                .windows(stroke.len())
                .rposition(|run| run == stroke)?
                + stroke.len();
            (right - left > 245).then_some((625 + (left + right) / 2, y))
        })
        .expect("expected the zero line across the signed histogram");
    click_at(ui, axis.0 as f32, axis.1 as f32);
    assert_eq!(panel.get_cursor(), 14);
    click_at(ui, 575., 356.);
    assert_eq!(panel.get_cursor(), 14);
    click_at(ui, 900., 499.);
    assert_eq!(panel.get_cursor(), 14);
    assert_eq!(panel.get_mode(), 2);
    assert_eq!(f.worker.borrow().submitted_requests, 0);
    ui.hide().unwrap();
}

fn check_histogram_at(w: f32, h: f32, sidebars: bool) {
    use slint::platform::{Key, WindowEvent};
    let f = Fixture::simulated(29);
    let ui = &f.ui;
    ui.invoke_prepare_visual_evidence(1, 1, sidebars, sidebars, false);
    ui.set_monitor_open(true);
    ui.window().set_size(slint::LogicalSize::new(w, h));
    ui.show().unwrap();
    ui.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    let panel = ui.global::<WatchPanel>();
    panel.invoke_control(WatchAction::Mode, 2, 0);
    panel.invoke_control(WatchAction::Detail, 1, 0);
    slint::platform::update_timers_and_animations();
    let snapshot = ui.window().take_snapshot().unwrap();
    let width = snapshot.width() as usize;
    let ink = [0x16, 0x66, 0x75, 0xff];
    let (x, y) = snapshot
        .as_bytes()
        .chunks_exact(width * 4)
        .enumerate()
        .find_map(|(y, row)| {
            let pixels = row.as_chunks::<4>().0;
            let mut bars = pixels
                .split(|p| *p != ink)
                .filter(|run| run.len() > if sidebars { 35 } else { 80 });
            let first = bars.next()?;
            (bars.count() == 5).then(|| {
                let left = pixels
                    .windows(first.len())
                    .position(|slice| slice == first)
                    .unwrap();
                (left + first.len() / 2, y)
            })
        })
        .expect("all six RPM bars must be visible");
    let rpm = || panel.get_traces().row_data(0).unwrap();
    assert_eq!(rpm().cursor_bin, 0);
    // The label band is outside the plot. A centred input layer used to
    // intercept clicks here and draw its focus border through the labels.
    let baseline = y + snapshot
        .as_bytes()
        .chunks_exact(width * 4)
        .skip(y)
        .take_while(|row| row.as_chunks::<4>().0[x] == ink)
        .count();
    click_at(ui, x as f32, (baseline + 7) as f32);
    assert_eq!(rpm().cursor_bin, 0, "axis labels must not select a bar");
    // In the inclusive 29-position window, the last two readings below
    // 1137 RPM are samples 17 and 16 (zero based), not neighbours of 28.
    click_at(ui, x as f32, y as f32);
    assert_eq!(panel.get_cursor(), 11);
    assert_eq!(rpm().cursor_bin, 1);
    assert_eq!(rpm().cursor, "920.25");
    assert_eq!(panel.get_state(), WatchState::Paused);
    // The first click must not push the plot down to insert a caption.
    // The same point just inside the original top edge stays in the bar.
    let top = y + 1
        - snapshot
            .as_bytes()
            .chunks_exact(width * 4)
            .take(y + 1)
            .rev()
            .take_while(|row| row.as_chunks::<4>().0[x] == ink)
            .count();
    let after = ui.window().take_snapshot().unwrap();
    let selected = [0x87, 0x55, 0x1d, 0xff];
    assert_eq!(
        after.as_bytes().as_chunks::<4>().0[(top + 5) * width + x],
        selected,
        "moving the plot breaks repeated clicks at the same position ({width} px)"
    );
    press_key(ui, " ".into());
    assert_eq!(panel.get_cursor(), 12);
    assert_eq!(rpm().cursor, "810.25");
    press_key(ui, Key::End.into());
    assert_eq!(rpm().cursor_bin, 6);
    assert_eq!(rpm().cursor, "2770.25");
    assert_eq!(panel.get_cursor(), 5);
    if !sidebars {
        // The entire last interval must already be on screen, before
        // moving focus to it can scroll the chart heading out of view.
        let (row_x, row_y, _) = selected_interval(ui, false);
        assert!(row_x > x as f32 && row_y < h - 12.);
    }
    press_key(ui, Key::Home.into());
    assert_eq!(rpm().cursor_bin, 1);
    assert_eq!(panel.get_cursor(), 11);
    press_key(ui, Key::RightArrow.into());
    assert_eq!(rpm().cursor_bin, 2);
    assert_eq!(rpm().cursor, "1340.25");
    if sidebars {
        let (row_x, row_y, _) = selected_interval(ui, true);
        let previous = rpm().bin_targets.row_data(1).unwrap();
        assert_ne!(previous, panel.get_cursor());
        click_at(ui, row_x, row_y);
        assert_eq!(
            panel.get_cursor(),
            previous,
            "repeating a row steps back in that interval"
        );
        assert_eq!(rpm().cursor_bin, 2);
        let next = rpm().bin_targets.row_data(1).unwrap();
        assert_ne!(next, previous);
        press_key(ui, " ".into());
        assert_eq!(panel.get_cursor(), next);
        press_key(ui, Key::UpArrow.into());
        assert_eq!(rpm().cursor_bin, 1);
        assert_eq!(rpm().cursor, "920.25");
    } else {
        press_key(ui, Key::Tab.into());
        press_key(ui, Key::DownArrow.into());
        assert_eq!(
            rpm().cursor_bin,
            3,
            "Tab must move from the bars to the table"
        );
        let (row_x, row_y, _) = selected_interval(ui, false);
        let previous = rpm().bin_targets.row_data(2).unwrap();
        assert_ne!(previous, panel.get_cursor());
        click_at(ui, row_x, row_y);
        assert_eq!(panel.get_cursor(), previous);
    }
    press_key(ui, Key::Escape.into());
    assert_eq!(rpm().cursor_bin, 0);
    assert_eq!(panel.get_state(), WatchState::Paused);
    // The latest actual sample remains selectable at offset zero.
    panel.invoke_control(WatchAction::BinAt, 0, 0);
    assert_eq!(rpm().cursor_bin, 4);
    assert_eq!(rpm().cursor, "1790.25");
    // Resume breaks trends. The new trailing slot is a gap and cannot
    // freeze the running monitor. The newest real RPM is now one back.
    panel.invoke_control(WatchAction::Resume, 0, 0);
    assert_eq!(rpm().cursor_bin, 0);
    assert_eq!(rpm().gaps, 1);
    assert_eq!(rpm().bin_targets.row_data(3), Some(1));
    for gap in [-1, 0] {
        panel.invoke_control(WatchAction::BinAt, gap, 0);
        assert_eq!(panel.get_state(), WatchState::Running);
    }
    panel.invoke_control(WatchAction::BinAt, 1, 0);
    assert_eq!(panel.get_state(), WatchState::Paused);
    assert_eq!(rpm().cursor_bin, 4);
    assert_eq!(rpm().cursor, "1790.25");
    panel.invoke_control(WatchAction::Resume, 0, 0);
    assert_eq!(rpm().cursor_bin, 0);
    assert_eq!(f.worker.borrow().submitted_requests, 0);
    ui.hide().unwrap();
}

#[test]
fn histogram_export_marks_the_selected_bar_and_keeps_the_latest_selection_visible() {
    let f = Fixture::simulated(29);
    let root = directory("histogram-selection");
    let panel = f.ui.global::<WatchPanel>();
    panel.invoke_control(WatchAction::Mode, 2, 0);
    panel.invoke_control(WatchAction::Detail, 1, 0);
    let accent = [0x16, 0x66, 0x75, 0xff];
    let selected = [0x87, 0x55, 0x1d, 0xff];
    for (offset, expected, first, fourth) in [
        (11, "920.25", selected, accent),
        (0, "1790.25", accent, selected),
    ] {
        panel.invoke_control(WatchAction::BinAt, offset, 0);
        assert_eq!(panel.get_traces().row_data(0).unwrap().cursor, expected);
        let png = f.save(root.join("rpm.png"), WatchFormat::Png, true);
        let (width, rgba) = decoded_plot(&png);
        let pixels = rgba.as_chunks::<4>().0;
        let height = pixels.len() / width;
        assert_eq!((width, height), (1560, 714 + 192));
        // Sample well inside the two populated bars, away from grid lines,
        // and count the chosen value's ink above its timestamp.
        let row = &pixels[(height - 144) * 2 / 3 * width..];
        assert_eq!(row[width / 8], first);
        assert_eq!(row[7 * width / 12], fourth);
        let headline = pixels
            .chunks_exact(width)
            .skip(140)
            .take(27)
            .flat_map(|line| &line[3 * width / 4..width - 24])
            .filter(|pixel| **pixel == accent)
            .count();
        assert!(
            headline > 50,
            "missing selected headline at offset {offset}"
        );
    }
    assert_eq!(f.worker.borrow().submitted_requests, 0);
    fs::remove_dir(root).unwrap();
}

// Find the two horizontal edges of the selected interval. The screen also
// contains chart axes, separators and key outlines, none of which should
// be mistaken for this row.
fn selected_interval(ui: &PreviewWindow, in_sidebar: bool) -> (f32, f32, f32) {
    slint::platform::update_timers_and_animations();
    let snapshot = ui.window().take_snapshot().unwrap();
    let width = snapshot.width() as usize;
    let accent = [0x16, 0x66, 0x75, 0xff];
    let mut edges = Vec::new();
    for (y, row) in snapshot.as_bytes().chunks_exact(width * 4).enumerate() {
        // A wide bar or its focus outline may share the same horizontal
        // line and colour as the selected row. Inspect only the table.
        let range = if in_sidebar {
            0..width / 2
        } else {
            width * 3 / 4..width
        };
        let start = range.start;
        let row = &row.as_chunks::<4>().0[range];
        if let Some(run) = row.split(|p| *p != accent).find(|run| run.len() > 124) {
            let x = row
                .windows(run.len())
                .position(|slice| slice == run)
                .unwrap();
            edges.push((start + x + run.len() / 2, y));
        }
    }
    let minimum = if in_sidebar { 24 } else { 23 };
    let edges = edges
        .windows(2)
        .find(|pair| pair[0].0 == pair[1].0 && (minimum..=29).contains(&(pair[1].1 - pair[0].1)))
        .expect("both horizontal edges of the selected interval must be on screen");
    (
        edges[0].0 as f32,
        (edges[1].1 + edges[0].1) as f32 / 2.,
        (edges[1].1 - edges[0].1) as f32 + 3.,
    )
}

#[test]
fn the_interval_table_visits_real_samples_and_skips_empty_rows() {
    use slint::platform::{Key, WindowEvent};
    let f = Fixture::simulated(2);
    let ui = &f.ui;
    ui.invoke_prepare_visual_evidence(1, 1, true, true, false);
    ui.set_monitor_open(true);
    ui.window().set_size(slint::LogicalSize::new(960., 540.));
    ui.show().unwrap();
    ui.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    let panel = ui.global::<WatchPanel>();
    let rpm = || panel.get_traces().row_data(0).unwrap();
    panel.invoke_control(WatchAction::Mode, 2, 0);
    panel.invoke_control(WatchAction::Detail, 1, 0);
    panel.invoke_control(WatchAction::BinAt, 0, 0);
    assert_eq!(rpm().occupied_bins.iter().collect::<Vec<_>>(), [0, 5]);
    let first = rpm().cursor_bin;
    let (x, y, pitch) = selected_interval(ui, true);
    let direction = if first == 1 { 1. } else { -1. };
    click_at(ui, x, y + 2. * direction * pitch);
    assert_eq!(panel.get_cursor(), 0, "an empty row cannot move the cursor");
    click_at(ui, x, y + 5. * direction * pitch);
    assert_eq!(panel.get_cursor(), 1);
    assert_eq!(rpm().cursor_bin, 7 - first);
    press_key(ui, Key::Home.into());
    assert_eq!(rpm().cursor_bin, 1);
    press_key(ui, Key::DownArrow.into());
    assert_eq!(rpm().cursor_bin, 6);
    press_key(ui, Key::UpArrow.into());
    assert_eq!(rpm().cursor_bin, 1);
    press_key(ui, Key::End.into());
    assert_eq!(rpm().cursor_bin, 6);
    press_key(ui, Key::Escape.into());
    assert_eq!(rpm().cursor_bin, 0);
    assert_eq!(panel.get_state(), WatchState::Paused);
    assert_eq!(f.worker.borrow().submitted_requests, 0);
}

#[test]
fn comparison_sidebar_isolates_the_exact_ecu_and_returns_without_resuming() {
    use slint::platform::WindowEvent;
    let f = Fixture::simulated(29);
    let ui = &f.ui;
    ui.invoke_prepare_visual_evidence(1, 1, true, true, false);
    ui.set_monitor_open(true);
    ui.window().set_size(slint::LogicalSize::new(960., 540.));
    ui.show().unwrap();
    ui.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    let panel = ui.global::<WatchPanel>();
    panel.invoke_control(WatchAction::Mode, 1, 0);
    panel.invoke_control(WatchAction::Cursor, 1, 0);
    panel.invoke_control(WatchAction::CursorAt, 23, 0);
    // Find the green third key in either sidebar width. The two
    // speed traces share a PID but have different ECU addresses.
    let select_third = || {
        slint::platform::update_timers_and_animations();
        let pixels = ui.window().take_snapshot().unwrap();
        let y = pixels
            .as_bytes()
            .chunks_exact(pixels.width() as usize * 4)
            .position(|row| row.as_chunks::<4>().0[200..250].contains(&[0x24, 0x61, 0x3d, 255]))
            .expect("third key");
        click_at(ui, 295., y as f32 + 9.);
    };
    select_third();
    assert_eq!(panel.get_isolated(), 3);
    assert!(panel.get_cursor_time().is_empty());
    assert_eq!(panel.get_traces().row_data(2).unwrap().gaps, 2);
    select_third();
    assert_eq!(panel.get_isolated(), 0);
    assert_eq!(panel.get_state(), WatchState::Paused);
    assert_eq!(f.worker.borrow().submitted_requests, 0);
    ui.hide().unwrap();
}

#[test]
fn expanded_difference_switch_keeps_the_side_pane_and_visits_the_step() {
    use slint::platform::WindowEvent;
    let f = Fixture::simulated(29);
    let ui = &f.ui;
    ui.invoke_prepare_visual_evidence(1, 1, true, true, false);
    ui.set_monitor_open(true);
    ui.window().set_size(slint::LogicalSize::new(1440., 880.));
    ui.show().unwrap();
    ui.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    let panel = ui.global::<WatchPanel>();
    panel.invoke_control(WatchAction::CompareSources, 13, 0);
    panel.invoke_control(WatchAction::Cursor, 1, 0);
    panel.invoke_control(WatchAction::CursorAt, 8, 0);
    ui.invoke_toggle_chart_area();
    assert!(ui.get_wide_chart());
    let frame = || {
        slint::platform::update_timers_and_animations();
        ui.window().take_snapshot().unwrap();
        ui.window().take_snapshot().unwrap()
    };
    // The full-size differences view and its navigation remain reachable
    // with the readings pane occupying the first 310 logical pixels.
    frame();
    click_at(ui, 1152., 199.);
    frame();
    assert_eq!(panel.get_cursor_time(), "42");
    for (time, delta) in [("2", "0"), ("4", "2"), ("2", "0")] {
        click_at(ui, 990., 820.);
        frame();
        assert_eq!(panel.get_cursor_time(), time);
        assert_eq!(panel.get_pair().difference, delta);
    }
    assert_eq!(panel.get_state(), WatchState::Paused);
    assert_eq!(f.worker.borrow().submitted_requests, 0);
    ui.hide().unwrap();
}
