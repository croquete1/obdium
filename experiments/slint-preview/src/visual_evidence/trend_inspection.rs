use super::*;
use crate::test_window::{click_at, headless_window, press_key};
use slint::platform::WindowEvent;

fn trend_window(recorded: bool) -> PreviewWindow {
    trend_fixture(recorded, populate_recorded_chart)
}

fn trend_fixture(
    recorded: bool,
    populate: impl FnOnce(&PreviewWindow) -> io::Result<()>,
) -> PreviewWindow {
    prepare_trend_window(headless_window(), recorded, populate)
}

fn prepare_trend_window(
    ui: PreviewWindow,
    recorded: bool,
    populate: impl FnOnce(&PreviewWindow) -> io::Result<()>,
) -> PreviewWindow {
    crate::configure_measurements(&ui);
    apply_ui_language(&ui, UiLanguage::English).unwrap();
    ui.invoke_prepare_visual_evidence(if recorded { 5 } else { 1 }, 1, false, false, true);
    if recorded {
        populate(&ui).unwrap();
    } else {
        populate_chart(&ui).unwrap();
    }
    ui.window().set_size(LogicalSize::new(960., 540.));
    ui.show().unwrap();
    ui.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    slint::platform::update_timers_and_animations();
    ui.window().take_snapshot().unwrap();
    if recorded {
        ui.invoke_show_recorded_chart_evidence();
    } else {
        ui.invoke_show_live_chart_evidence();
    }
    slint::platform::update_timers_and_animations();
    ui.window().take_snapshot().unwrap();
    verify_viewport(&ui).unwrap();
    ui
}

// Locate the chart on the actual rendered page. Neither text metrics nor the
// number of rows above the trace are the same on every desktop.
fn plot_middle(ui: &PreviewWindow) -> f32 {
    let snapshot = ui.window().take_snapshot().unwrap();
    let stride = snapshot.width() as usize * 4;
    let rows = snapshot
        .as_bytes()
        .chunks_exact(stride)
        .enumerate()
        .filter_map(|(y, row)| {
            let white = row
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|&&px| px == [255, 255, 255, 255])
                .count();
            (white > 700).then_some(y)
        })
        .collect::<Vec<_>>();
    let plot = rows
        .chunk_by(|a, b| *b <= *a + 4)
        .max_by_key(|r| r.len())
        .unwrap();
    assert!(
        plot.len() > 100,
        "expected a chart, found {} rows",
        plot.len()
    );
    plot[plot.len() / 2] as f32
}

fn has_guide(ui: &PreviewWindow, x: usize) -> bool {
    let snapshot = ui.window().take_snapshot().unwrap();
    let stride = snapshot.width() as usize * 4;
    (x - 4..=x + 4).any(|column| {
        snapshot
            .as_bytes()
            .chunks_exact(stride)
            .filter(|row| row[4 * column..4 * column + 4] == [0x87, 0x55, 0x1d, 255])
            .count()
            > 100
    })
}

// A selected index has a contrasting, filled label directly under
// the guide, including when there was no measurement at that slot.
fn has_index_pin(ui: &PreviewWindow, x: usize) -> bool {
    let image = ui.window().take_snapshot().unwrap();
    let stride = image.width() as usize * 4;
    let rows = image.as_bytes().chunks_exact(stride);
    let Some(end) = rows
        .clone()
        .rposition(|row| (x - 3..=x + 3).any(|i| row[i * 4..i * 4 + 4] == [0x87, 0x55, 0x1d, 255]))
    else {
        return false;
    };
    rows.skip(end + 1)
        .take(24)
        .filter(|row| {
            row[(x - 11) * 4..(x + 12) * 4]
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|px| **px == [37, 50, 58, 255])
                .count()
                >= 12
        })
        .count()
        >= 8
}

#[test]
fn trend_inspection_visits_a_live_gap_without_converting_it_to_zero() {
    let ui = trend_window(false);
    let y = plot_middle(&ui);
    assert!(!has_guide(&ui, 501));
    assert!(!has_index_pin(&ui, 501));
    click_at(&ui, 501., y);
    assert!(has_index_pin(&ui, 501));
    assert!(
        has_guide(&ui, 501),
        "the selected live gap needs a vertical guide"
    );
    press_key(&ui, "b".into());
    assert_eq!((ui.get_live_anchor(), ui.get_live_inspection()), (2, 4));
    ui.hide().unwrap();
}

#[test]
fn trend_inspection_selects_a_recorded_response_on_the_rendered_trace() {
    let ui = trend_window(true);
    let y = plot_middle(&ui);
    // Eight responses, position five is four sevenths of the plot width.
    assert!(!has_guide(&ui, 557));
    assert!(!has_index_pin(&ui, 557));
    click_at(&ui, 557., y);
    assert!(has_index_pin(&ui, 557));
    assert!(
        has_guide(&ui, 557),
        "the recorded response needs a vertical guide"
    );
    ui.hide().unwrap();
}

fn caption(ui: &PreviewWindow, recorded: bool) -> slint::SharedString {
    let (position, marks, unit) = if recorded {
        let row = ui.get_recorded_history().charts.row_data(0).unwrap();
        (ui.get_recorded_inspection(), row.marks, row.unit)
    } else {
        let row = ui.get_live_trends().row_data(0).unwrap();
        (ui.get_live_inspection(), row.marks, row.unit)
    };
    ui.invoke_trend_reading(position, marks, unit, recorded)
}

#[test]
fn unavailable_trend_actions_keep_their_ink_and_edges_in_both_schemes() {
    use slint::platform::Key;

    let ui = trend_window(false);
    let y = plot_middle(&ui);
    for (scheme, fill, ink, edge) in [
        (
            1,
            [225, 233, 237, 255],
            [73, 93, 104, 255],
            [99, 124, 135, 255],
        ),
        (
            2,
            [38, 52, 60, 255],
            [181, 197, 206, 255],
            [130, 154, 164, 255],
        ),
    ] {
        ui.invoke_prepare_visual_evidence(1, scheme, false, false, true);
        ui.invoke_show_live_chart_evidence();
        slint::platform::update_timers_and_animations();
        click_at(&ui, 501., y);
        press_key(&ui, Key::Home.into());
        assert_eq!(ui.get_live_inspection(), 1);
        let snapshot = ui.window().take_snapshot().unwrap();
        let stride = snapshot.width() as usize * 4;
        // The first stepper is 36px wide and sits on the leading edge of
        // the cursor row. Sample inside it, excluding rounded corners.
        let rows: Vec<_> = snapshot
            .as_bytes()
            .chunks_exact(stride)
            .skip(y as usize)
            .map(|r| &r.as_chunks::<4>().0[34..58])
            .collect();
        let top = rows
            .iter()
            .position(|row| row.iter().all(|p| *p == fill))
            .expect("unavailable step must have an opaque fill");
        assert!(top > 0 && rows[top - 1].iter().all(|p| *p == edge));
        let button = &rows[top..top + 32];
        assert!(
            button
                .iter()
                .filter(|row| row.iter().all(|p| *p == fill))
                .count()
                >= 26
        );
        assert!(
            button
                .iter()
                .any(|row| row.iter().filter(|p| **p == ink).count() >= 4),
            "minus sign lost contrast in scheme {scheme}"
        );
        click_at(&ui, 46., (y as usize + top + 16) as f32);
        assert_eq!(ui.get_live_inspection(), 1);
    }
    ui.hide().unwrap();
}

fn overview_geometry(ui: &PreviewWindow, expected_fraction: f32) -> (f32, f32, f32) {
    // Locate the framed overview independently of translated text widths.
    let image = ui.window().take_snapshot().unwrap();
    let stride = image.width() as usize * 4;
    let grid = [0x82, 0x93, 0x9b, 255];
    let span = [0x51, 0x45, 0xac, 255];
    let rows = image
        .as_bytes()
        .chunks_exact(stride)
        .map(|scan| scan.as_chunks::<4>().0)
        .collect::<Vec<_>>();
    for (top, row) in rows.iter().enumerate() {
        let Some(left) = row
            .windows(180)
            .position(|run| run.iter().all(|p| *p == grid))
        else {
            continue;
        };
        if left <= row.len() / 2 {
            continue;
        }
        let width = row[left..].iter().take_while(|p| **p == grid).count();
        let bottom = top + 35;
        if bottom >= rows.len() || !rows[bottom][left..left + width].iter().all(|p| *p == grid) {
            continue;
        }
        let extent = rows[top + 1..bottom]
            .iter()
            .map(|pixels| {
                pixels[left..left + width]
                    .iter()
                    .filter(|p| **p == span)
                    .count()
            })
            .max()
            .unwrap();
        assert!(
            (extent as f32 - width as f32 * expected_fraction).abs() <= 4.0,
            "selection spans {extent} of {width} px"
        );
        return (left as f32, (top + 18) as f32, width as f32);
    }
    panic!("expected the entire overview and its selection");
}

#[test]
fn zoom_overview_live_keeps_the_reference_when_selecting_a_gap_or_boundary() {
    assert_zoom_overview(false);
}

#[test]
fn zoom_overview_recorded_preserves_reverse_selection_and_scope() {
    assert_zoom_overview(true);
}

fn assert_zoom_overview(recorded: bool) {
    use slint::platform::Key;
    let ui = trend_window(recorded);
    ui.on_read_live(|_| panic!("the overview cannot request a reading"));
    let y = plot_middle(&ui);
    if recorded {
        click_at(&ui, 557., y);
        press_key(&ui, "a".into());
        press_key(&ui, Key::PageUp.into());
        press_key(&ui, Key::LeftArrow.into());
    } else {
        click_at(&ui, 501., y);
        press_key(&ui, "b".into());
    }
    press_key(&ui, "z".into());
    let (count, slots) = if recorded { (8, 3) } else { (5, 2) };
    let fraction = 0.96 * slots as f32 / (count - 1) as f32;
    let (x, y, width) = overview_geometry(&ui, fraction);
    if recorded {
        let trend = ui.get_recorded_history().charts.row_data(0).unwrap();
        let header = ui.invoke_recorded_trend_heading(trend.clone());
        assert!(
            header.starts_with("Full series") && header.ends_with("Measurements: 6 · Gaps: 2"),
            "{header}"
        );
        let summary = ui.invoke_recorded_trend_summary(trend);
        assert!(
            summary.starts_with("Full series · Minimum 0 · Maximum 60"),
            "{summary}"
        );
    }
    let move_to = |slot: i32| {
        let at = 0.02 + 0.96 * (slot - 1) as f32 / (count - 1) as f32;
        click_at(&ui, x + width * at, y);
        slint::platform::update_timers_and_animations();
        ui.window().take_snapshot().unwrap();
    };
    move_to(3);
    assert!(caption(&ui, recorded).contains("No sample"));
    assert_eq!(overview_geometry(&ui, fraction), (x, y, width));
    press_key(&ui, Key::RightArrow.into());
    assert!(!caption(&ui, recorded).contains("No sample"));
    move_to(1);
    assert!(caption(&ui, recorded).contains("#1/"));
    if recorded {
        assert_eq!(ui.get_recorded_anchor(), 5);
        assert_eq!(ui.get_recorded_inspection(), 1);
    } else {
        assert_eq!(ui.get_live_anchor(), 2);
        assert_eq!(ui.get_live_inspection(), 1);
    }
    press_key(&ui, Key::Escape.into());
    assert_eq!((ui.get_recorded_anchor(), ui.get_live_anchor()), (0, 0));
    if recorded {
        let trend = ui.get_recorded_history().charts.row_data(0).unwrap();
        assert!(!ui
            .invoke_recorded_trend_heading(trend)
            .contains("Full series"));
    }
    ui.hide().unwrap();
}

#[test]
fn zoom_live_keeps_absolute_positions_gaps_and_reference_without_polling() {
    use slint::platform::Key;
    let ui = trend_window(false);
    ui.on_read_live(|_| panic!("zoom must not read the sensor"));
    let y = plot_middle(&ui);
    click_at(&ui, 501., y);
    press_key(&ui, "b".into());
    assert_eq!((ui.get_live_anchor(), ui.get_live_inspection()), (2, 4));
    press_key(&ui, "z".into());
    click_at(&ui, 115., y);
    assert_eq!(caption(&ui, false), "#2/5 · +1 s · 1000 RPM");
    click_at(&ui, 501., y);
    assert_eq!(caption(&ui, false), "#3/5 · No sample");
    click_at(&ui, 900., y);
    assert_eq!(ui.get_live_inspection(), 4);
    press_key(&ui, "h".into());
    ui.window().take_snapshot().unwrap();
    press_key(&ui, Key::Escape.into());
    assert_eq!((ui.get_live_anchor(), ui.get_live_inspection()), (2, 4));
    // The first Escape leaves the zoom intact.
    overview_geometry(&ui, 0.48);
    press_key(&ui, Key::Escape.into());
    assert_eq!((ui.get_live_anchor(), ui.get_live_inspection()), (2, 4));
    click_at(&ui, 115., y);
    assert_eq!(caption(&ui, false), "#1/5 · +0 s · 0 RPM");
    press_key(&ui, Key::Escape.into());
    assert_eq!((ui.get_live_anchor(), ui.get_live_inspection()), (0, 0));
    ui.hide().unwrap();
}

#[test]
fn zoom_recording_respects_reverse_selection_and_restores_the_full_file_on_exit() {
    use slint::platform::Key;
    let ui = trend_window(true);
    let y = plot_middle(&ui);
    click_at(&ui, 557., y);
    press_key(&ui, "a".into());
    press_key(&ui, Key::PageUp.into());
    press_key(&ui, Key::LeftArrow.into());
    assert_eq!(
        (ui.get_recorded_anchor(), ui.get_recorded_inspection()),
        (5, 2)
    );
    press_key(&ui, "z".into());
    click_at(&ui, 900., y);
    assert_eq!(ui.get_recorded_inspection(), 5);
    click_at(&ui, 115., y);
    assert_eq!(ui.get_recorded_inspection(), 2);
    press_key(&ui, Key::RightArrow.into());
    assert!(caption(&ui, true).contains("No sample"));
    press_key(&ui, Key::End.into());
    assert_eq!(ui.get_recorded_inspection(), 8);
    click_at(&ui, 115., y);
    assert_eq!(ui.get_recorded_inspection(), 1);
    assert_eq!(ui.get_recorded_anchor(), 5);
    ui.hide().unwrap();
}

#[test]
fn live_cursor_steps_to_a_zero_and_latest_then_closes_without_requesting_data() {
    use slint::platform::Key;

    let ui = trend_window(false);
    let submitted = Rc::new(std::cell::Cell::new(false));
    let observed = submitted.clone();
    ui.on_read_live(move |_| observed.set(true));
    let y = plot_middle(&ui);
    click_at(&ui, 501., y);
    assert_eq!(caption(&ui, false), "#3/5 · No sample");
    press_key(&ui, Key::LeftArrow.into());
    assert_eq!(caption(&ui, false), "#2/5 · +1 s · 1000 RPM");
    press_key(&ui, Key::Home.into());
    assert_eq!(caption(&ui, false), "#1/5 · +0 s · 0 RPM");
    press_key(&ui, Key::LeftArrow.into());
    assert_eq!(ui.get_live_inspection(), 1);
    press_key(&ui, Key::End.into());
    assert_eq!(caption(&ui, false), "#5/5 · +4 s · 750 RPM");
    assert!(has_guide(&ui, 894));
    press_key(&ui, Key::Escape.into());
    assert_eq!(ui.get_live_inspection(), 0);
    assert!(!has_guide(&ui, 894));
    press_key(&ui, " ".into());
    assert_eq!(ui.get_live_inspection(), 5);
    assert!(!submitted.get());
    populate_chart(&ui).unwrap();
    slint::platform::update_timers_and_animations();
    ui.window().take_snapshot().unwrap();
    assert_eq!(ui.get_live_inspection(), 0);
    assert!(!has_guide(&ui, 894));
}

#[test]
fn file_position_is_localized_and_clears_on_replacement_even_at_the_same_length() {
    use slint::platform::Key;

    let ui = trend_window(true);
    let y = plot_middle(&ui);
    click_at(&ui, 557., y);
    assert_eq!(caption(&ui, true), "#5/8 · Entry 11 · 50 km/h");
    apply_ui_language(&ui, UiLanguage::PortuguesePortugal).unwrap();
    press_key(&ui, Key::RightArrow.into());
    assert_eq!(caption(&ui, true), "#6/8 · Registo 12 · 24 km/h");
    press_key(&ui, Key::RightArrow.into());
    assert_eq!(caption(&ui, true), "#7/8 · Registo 14 · Sem amostra");
    press_key(&ui, Key::Home.into());
    assert_eq!(caption(&ui, true), "#1/8 · Registo 1 · 0 km/h");
    assert_eq!(ui.get_recorded_history().positions, "8");
    populate_recorded_chart(&ui).unwrap();
    slint::platform::update_timers_and_animations();
    ui.window().take_snapshot().unwrap();
    assert_eq!(ui.get_recorded_inspection(), 0);
    assert_eq!(caption(&ui, true), "Selecione um ponto no gráfico");
}

#[test]
fn dragging_the_recorded_curve_visits_a_gap_and_a_real_zero() {
    use slint::platform::PointerEventButton;
    let ui = trend_window(true);
    let y = plot_middle(&ui);
    let button = PointerEventButton::Left;
    let position = slint::LogicalPosition::new(557., y);
    ui.window()
        .dispatch_event(WindowEvent::PointerPressed { position, button });
    let position = slint::LogicalPosition::new(780., y);
    ui.window()
        .dispatch_event(WindowEvent::PointerMoved { position });
    assert_eq!(caption(&ui, true), "#7/8 · Entry 14 · No sample");
    let position = slint::LogicalPosition::new(103., y);
    ui.window()
        .dispatch_event(WindowEvent::PointerMoved { position });
    ui.window()
        .dispatch_event(WindowEvent::PointerReleased { position, button });
    assert_eq!(caption(&ui, true), "#1/8 · Entry 1 · 0 km/h");
    ui.hide().unwrap();
}

#[test]
fn pinned_recording_compares_real_endpoints_and_resets_on_replacement() {
    use slint::platform::Key;
    let ui = trend_window(true);
    let comparison = || {
        let row = ui.get_recorded_history().charts.row_data(0).unwrap();
        ui.invoke_trend_comparison(
            row.marks,
            ui.get_recorded_anchor(),
            ui.get_recorded_inspection(),
            row.unit,
        )
    };
    click_at(&ui, 557., plot_middle(&ui));
    press_key(&ui, "a".into());
    assert_eq!(comparison(), "Δ 0 km/h");
    press_key(&ui, Key::RightArrow.into());
    assert_eq!(comparison(), "Δ -26 km/h");
    press_key(&ui, Key::RightArrow.into());
    assert_eq!(comparison(), "Δ No sample");
    press_key(&ui, "a".into());
    press_key(&ui, "a".into());
    assert_eq!(
        ui.get_recorded_anchor(),
        0,
        "a gap cannot become a reference"
    );
    press_key(&ui, Key::Home.into());
    press_key(&ui, "a".into());
    press_key(&ui, Key::End.into());
    assert_eq!(comparison(), "Δ +60 km/h");
    populate_recorded_chart(&ui).unwrap();
    slint::platform::update_timers_and_animations();
    ui.window().take_snapshot().unwrap();
    assert_eq!(ui.get_recorded_anchor(), 0);
    assert!(comparison().is_empty());
    ui.hide().unwrap();
}

#[test]
fn live_reference_clears_on_escape_and_cannot_follow_a_different_ecu() {
    let ui = trend_window(false);
    click_at(&ui, 501., plot_middle(&ui));
    press_key(&ui, slint::platform::Key::Home.into());
    press_key(&ui, "a".into());
    assert_eq!(ui.get_live_anchor(), 1);
    press_key(&ui, slint::platform::Key::Escape.into());
    assert_eq!(ui.get_live_anchor(), 0);
    press_key(&ui, slint::platform::Key::End.into());
    press_key(&ui, "a".into());
    assert_eq!(ui.get_live_anchor(), 5);
    ui.invoke_inspect_live("another ECU".into(), 2);
    assert_eq!(ui.get_live_anchor(), 0);
    ui.hide().unwrap();
}

#[test]
fn interval_follows_the_cursor_in_both_directions_and_keeps_real_zero() {
    use slint::platform::Key;
    let ui = trend_window(true);
    click_at(&ui, 557., plot_middle(&ui));
    press_key(&ui, "a".into());
    let row = ui.get_recorded_history().charts.row_data(0).unwrap();
    let interval = || {
        ui.invoke_trend_interval(
            row.marks.clone(),
            ui.get_recorded_anchor(),
            ui.get_recorded_inspection(),
        )
    };
    press_key(&ui, Key::PageUp.into());
    assert_eq!(ui.get_recorded_inspection(), 3);
    assert_eq!(interval().gaps, 1);
    press_key(&ui, Key::PageDown.into());
    assert_eq!(ui.get_recorded_inspection(), 7);
    press_key(&ui, Key::PageDown.into());
    assert_eq!(ui.get_recorded_inspection(), 7);
    press_key(&ui, Key::Home.into());
    let data = interval();
    assert_eq!(
        (data.samples, data.gaps, data.low_at, data.high_at),
        (4, 1, 1, 5)
    );
    assert_eq!(data.low, "0");
    assert_eq!(data.high, "50");
    // (0 + 42 + 31 + 50) / 4. File entry 4 has no reading.
    assert_eq!(data.mean, "30.75");
    assert_eq!(
        (data.q1.as_str(), data.median.as_str(), data.q3.as_str()),
        ("23.25", "36.5", "44")
    );
    let forward = ui.invoke_trend_interval(row.marks.clone(), 1, 5);
    assert_eq!(forward.median, data.median);
    assert_eq!(data.membership.iter().collect::<Vec<_>>(), [1, 5, 0, 4, 5]);
    assert_eq!(
        forward.membership.iter().collect::<Vec<_>>(),
        [1, 5, 0, 4, 5]
    );
    assert_eq!(
        data.edges
            .iter()
            .map(|edge| edge.to_string())
            .collect::<Vec<_>>(),
        ["0", "10", "20", "30", "40", "50"]
    );
    for range in [&data, &forward] {
        let runs = ui.invoke_band_runs(range.membership.clone(), 5, 1);
        assert_eq!(
            runs.iter().map(|r| (r.first, r.last)).collect::<Vec<_>>(),
            [(2, 2), (5, 5)]
        );
        assert_eq!(
            ui.invoke_band_runs(range.membership.clone(), 0, 1)
                .row_count(),
            0
        );
    }
    let slots = slint::ModelRc::new(slint::VecModel::from(vec![5, 5, 0, 5, 2, 5, 5]));
    assert_eq!(
        ui.invoke_band_runs(slots, 5, 7)
            .iter()
            .map(|r| (r.first, r.last))
            .collect::<Vec<_>>(),
        [(7, 8), (10, 10), (12, 13)]
    );
    for range in [&data, &forward] {
        assert_eq!(
            range.first_bands.iter().collect::<Vec<_>>(),
            [1, 0, 0, 0, 1]
        );
        assert_eq!(range.early_mean, "21");
        assert_eq!(range.late_mean, "40.5");
        assert_eq!(range.mean_change, "19.5");
        assert_eq!((range.first_gaps, range.gaps, range.split_peak), (1, 1, 1));
    }
    assert_eq!(data.bands.iter().collect::<Vec<_>>(), [1, 0, 0, 1, 2]);
    assert_eq!(forward.bands.iter().collect::<Vec<_>>(), [1, 0, 0, 1, 2]);
    assert_eq!(
        (data.cursor_band, forward.cursor_band, forward.peak),
        (1, 5, 2)
    );
    let gap = ui.invoke_trend_interval(row.marks.clone(), 1, 3);
    assert_eq!(gap.early_mean, "21");
    assert!(gap.late_mean.is_empty() && gap.mean_change.is_empty());
    assert_eq!(gap.cursor_band, 0);
    assert_eq!(gap.bands.iter().sum::<i32>(), 2);
    let single = ui.invoke_trend_interval(row.marks.clone(), 1, 1);
    assert_eq!(single.bands.iter().collect::<Vec<_>>(), [1]);
    assert!(data.q1_y > data.median_y && data.median_y > data.q3_y);
    assert!(ui
        .invoke_trend_interval(row.marks.clone(), 1, 4)
        .median
        .is_empty());
    assert_eq!((data.below, data.above), (1, 3));
    let expected_y = [0, 1, 3, 4]
        .map(|i| row.marks.readings.row_data(i).unwrap().y)
        .iter()
        .sum::<f32>()
        / 4.;
    assert!((data.mean_y - expected_y).abs() < 0.001);
    ui.window().dispatch_event(WindowEvent::KeyPressed {
        text: Key::Shift.into(),
    });
    press_key(&ui, Key::UpArrow.into());
    assert_eq!(ui.get_recorded_inspection(), 5);
    assert_eq!(interval().samples, 1);
    press_key(&ui, Key::Home.into());
    press_key(&ui, Key::DownArrow.into());
    assert_eq!(ui.get_recorded_inspection(), 1);
    ui.window().dispatch_event(WindowEvent::KeyReleased {
        text: Key::Shift.into(),
    });
    apply_ui_language(&ui, UiLanguage::PortuguesePortugal).unwrap();
    assert!(ui
        .invoke_distribution_summary(data.clone(), row.unit.clone())
        .contains("36,5"));
    assert!(ui.invoke_interval_summary(data, row.unit).contains("30,75"));
    press_key(&ui, Key::Escape.into());
    assert_eq!(interval().samples, 0);
    ui.hide().unwrap();
}

#[test]
fn largest_steps_pin_only_consecutive_observations_and_keep_existing_references() {
    use slint::platform::Key;
    let ui = trend_window(true);
    click_at(&ui, 557., plot_middle(&ui));
    let row = ui.get_recorded_history().charts.row_data(0).unwrap();
    let changes = ui.invoke_trend_changes(row.marks);
    assert_eq!(
        (changes.rise.as_str(), changes.fall.as_str()),
        ("+42", "-26")
    );
    press_key(&ui, Key::UpArrow.into());
    assert_eq!(
        (ui.get_recorded_anchor(), ui.get_recorded_inspection()),
        (1, 2)
    );
    press_key(&ui, Key::DownArrow.into());
    assert_eq!(
        (ui.get_recorded_anchor(), ui.get_recorded_inspection()),
        (1, 2)
    );
    press_key(&ui, "a".into());
    press_key(&ui, Key::DownArrow.into());
    assert_eq!(
        (ui.get_recorded_anchor(), ui.get_recorded_inspection()),
        (5, 6)
    );
    ui.hide().unwrap();
}

#[test]
fn segment_selection_stops_at_gaps_and_only_live_offsets_supply_elapsed_time() {
    use slint::platform::Key;
    let ui = trend_window(false);
    click_at(&ui, 501., plot_middle(&ui));
    press_key(&ui, "s".into());
    assert_eq!((ui.get_live_anchor(), ui.get_live_inspection()), (0, 3));
    press_key(&ui, Key::LeftArrow.into());
    press_key(&ui, "s".into());
    assert_eq!((ui.get_live_anchor(), ui.get_live_inspection()), (1, 2));
    let live = ui.get_live_trends().row_data(0).unwrap();
    let interval = ui.invoke_trend_interval(live.marks.clone(), 2, 1);
    assert_eq!(interval.elapsed, "1");
    assert_eq!(interval.low, "0");
    assert!(ui
        .invoke_trend_interval(live.marks.clone(), 1, 3)
        .elapsed
        .is_empty());
    assert_eq!(ui.invoke_trend_interval(live.marks, 1, 5).elapsed, "4");
    ui.hide().unwrap();
}

#[test]
fn recorded_segment_selection_keeps_file_entries_separate_from_elapsed_time() {
    use slint::platform::Key;
    let ui = prepare_trend_window(
        crate::test_window::fixed_frame_window(),
        true,
        populate_recorded_chart,
    );
    click_at(&ui, 557., plot_middle(&ui));
    press_key(&ui, "s".into());
    assert_eq!(
        (ui.get_recorded_anchor(), ui.get_recorded_inspection()),
        (4, 6)
    );
    let row = ui.get_recorded_history().charts.row_data(0).unwrap();
    let interval = ui.invoke_trend_interval(row.marks.clone(), 4, 6);
    assert_eq!((interval.samples, interval.gaps), (3, 0));
    assert!(interval.elapsed.is_empty());
    press_key(&ui, "a".into());
    ui.window().dispatch_event(WindowEvent::KeyPressed {
        text: Key::Shift.into(),
    });
    press_key(&ui, "S".into());
    ui.window().dispatch_event(WindowEvent::KeyReleased {
        text: Key::Shift.into(),
    });
    assert_eq!(
        (ui.get_recorded_anchor(), ui.get_recorded_inspection()),
        (1, 8)
    );
    let full = ui.invoke_trend_interval(row.marks.clone(), 1, 8);
    assert_eq!((full.samples, full.gaps), (6, 2));
    assert!(full.elapsed.is_empty());
    let line = ui.window().take_snapshot().unwrap();
    // Three readings either side of the mean, none equal. Adjacent
    // green and violet have almost identical light-theme luminance.
    assert_eq!((full.below, full.above), (3, 3));
    let line_stride = line.width() as usize * 4;
    let violet = [81, 69, 172, 255];
    let green = [36, 97, 61, 255];
    let white = [255; 4];
    let boundary = [violet, white, white, green];
    assert!(
        line.as_bytes().chunks_exact(line_stride).any(|row| {
            row.as_chunks::<4>()
                .0
                .windows(4)
                .any(|pixels| pixels == boundary)
        }),
        "mean comparison needs a visible separator"
    );
    press_key(&ui, "h".into());
    let bars = ui.window().take_snapshot().unwrap();
    assert!(line.as_bytes() != bars.as_bytes());
    assert_eq!(full.first_bands.iter().collect::<Vec<_>>(), [1, 0, 1, 1, 0]);
    assert_eq!((full.first_gaps, full.gaps, full.split_peak), (1, 2, 2));
    press_key(&ui, "c".into());
    let halves = ui.window().take_snapshot().unwrap();
    verify_viewport(&ui).unwrap();
    let filled = |image: &[u8]| {
        image
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| **p == [81, 69, 172, 255])
            .count()
    };
    // In the last bin two readings become a hollow second-half bar.
    assert!(filled(halves.as_bytes()) < filled(bars.as_bytes()));
    press_key(&ui, "p".into());
    let shares = ui.window().take_snapshot().unwrap();
    // Two of the three observed readings in the second half are in the
    // top band. On a fixed 0–100% axis its outline must shrink.
    assert!(filled(shares.as_bytes()) < filled(halves.as_bytes()));
    press_key(&ui, "d".into());
    let changes = ui.window().take_snapshot().unwrap();
    // The last band gained two of three readings. Its positive bar
    // becomes solid while the middle band stays at zero.
    assert!(filled(changes.as_bytes()) > filled(shares.as_bytes()));
    verify_viewport(&ui).unwrap();
    press_key(&ui, "d".into());
    assert_eq!(
        filled(ui.window().take_snapshot().unwrap().as_bytes()),
        filled(shares.as_bytes())
    );
    verify_viewport(&ui).unwrap();
    press_key(&ui, "p".into());
    assert_eq!(
        filled(ui.window().take_snapshot().unwrap().as_bytes()),
        filled(halves.as_bytes())
    );
    assert_eq!(
        (ui.get_recorded_anchor(), ui.get_recorded_inspection()),
        (1, 8)
    );
    press_key(&ui, "c".into());
    assert_eq!(
        filled(ui.window().take_snapshot().unwrap().as_bytes()),
        filled(bars.as_bytes())
    );
    // Escape closes the distribution before it dismisses the cursor.
    press_key(&ui, Key::Escape.into());
    assert_eq!(
        (ui.get_recorded_anchor(), ui.get_recorded_inspection()),
        (1, 8)
    );
    let line_ink = filled(line.as_bytes());
    assert_eq!(
        filled(ui.window().take_snapshot().unwrap().as_bytes()),
        line_ink
    );
    press_key(&ui, "h".into());
    press_key(&ui, Key::Home.into());
    slint::platform::update_timers_and_animations();
    ui.window().take_snapshot().unwrap();
    press_key(&ui, Key::End.into());
    assert_eq!(
        filled(ui.window().take_snapshot().unwrap().as_bytes()),
        line_ink
    );
    press_key(&ui, "h".into());
    assert_eq!(
        filled(ui.window().take_snapshot().unwrap().as_bytes()),
        filled(bars.as_bytes())
    );
    // Find the tallest selected bar independently of font metrics. Its count
    // must occupy a separate strip above the fill, inside the card border.
    let stride = bars.width() as usize * 4;
    let (top, left) = bars
        .as_bytes()
        .chunks_exact(stride)
        .enumerate()
        .find_map(|(y, row)| {
            let pixels = row.as_chunks::<4>().0;
            let x = pixels.iter().position(|p| *p == [81, 69, 172, 255])?;
            (pixels[x..]
                .iter()
                .take_while(|p| **p == [81, 69, 172, 255])
                .count()
                > 100)
                .then_some((y, x))
        })
        .expect("selected histogram column");
    let ink = bars
        .as_bytes()
        .chunks_exact(stride)
        .skip(top - 20)
        .take(18)
        .flat_map(|row| row.as_chunks::<4>().0[left + 42..left + 82].iter())
        .filter(|p| p[0] < 130 && p[1] < 130 && p[2] < 130)
        .count();
    assert!(ink > 5, "selected count is obscured");
    // An empty band has no target. Compare the plot itself, excluding unrelated
    // animated controls and the blinking caret elsewhere in the window.
    assert_eq!(full.bands.row_data(1), Some(0));
    press_key(&ui, "2".into());
    let unchanged = ui.window().take_snapshot().unwrap();
    let plot = (top - 20) * stride..(top + 60) * stride;
    assert!(unchanged.as_bytes()[plot.clone()] == bars.as_bytes()[plot]);
    assert_eq!(
        (ui.get_recorded_anchor(), ui.get_recorded_inspection()),
        (1, 8)
    );
    click_at(&ui, (left + 20) as f32, (top + 10) as f32);
    let highlighted = ui.window().take_snapshot().unwrap();
    // The lower strip changes from mean proportions to run positions.
    // Count only the plot above the controls in this 960 x 540 fixture.
    let plot_end = stride * line.height() as usize * 3 / 4;
    let violet = |bytes: &[u8]| {
        bytes[..plot_end]
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| **p == [81, 69, 172, 255])
            .count()
    };
    assert!(violet(highlighted.as_bytes()) > violet(line.as_bytes()) + 50);
    assert!(violet(highlighted.as_bytes()) < violet(bars.as_bytes()));
    press_key(&ui, Key::Escape.into());
    assert_eq!(
        violet(ui.window().take_snapshot().unwrap().as_bytes()),
        violet(bars.as_bytes())
    );
    press_key(&ui, "5".into());
    let via_key = ui.window().take_snapshot().unwrap();
    assert_eq!(violet(via_key.as_bytes()), violet(highlighted.as_bytes()));
    let runs = ui.invoke_band_runs(full.membership, 5, 1);
    assert_eq!(runs.row_count(), 2);
    assert_eq!(
        ui.invoke_run_reference(row.marks.clone(), runs.row_data(0).unwrap(), true),
        "Entry 11"
    );
    assert_eq!(
        ui.invoke_run_reference(row.marks, runs.row_data(1).unwrap(), true),
        "Entry 17"
    );
    press_key(&ui, Key::DownArrow.into());
    let next = ui.window().take_snapshot().unwrap();
    assert!(next.as_bytes()[..plot_end] != via_key.as_bytes()[..plot_end]);
    assert!(violet(next.as_bytes()) > violet(line.as_bytes()) + 50);
    assert_eq!(
        (ui.get_recorded_anchor(), ui.get_recorded_inspection()),
        (1, 8)
    );
    press_key(&ui, Key::UpArrow.into());
    ui.window().dispatch_event(WindowEvent::KeyPressed {
        text: Key::Shift.into(),
    });
    for (key, expected) in [
        (Key::RightArrow, &next),
        (Key::RightArrow, &next),
        (Key::LeftArrow, &via_key),
    ] {
        press_key(&ui, key.into());
        let image = ui.window().take_snapshot().unwrap();
        for (observed, reference) in image
            .as_bytes()
            .chunks_exact(stride)
            .zip(expected.as_bytes().chunks_exact(stride))
            .skip(240)
            .take(160)
        {
            assert!(observed[28 * 4..918 * 4] == reference[28 * 4..918 * 4]);
        }
        assert_eq!(
            (ui.get_recorded_anchor(), ui.get_recorded_inspection()),
            (1, 8)
        );
    }
    ui.window().dispatch_event(WindowEvent::KeyReleased {
        text: Key::Shift.into(),
    });
    verify_viewport(&ui).unwrap();
    press_key(&ui, "h".into());
    verify_viewport(&ui).unwrap();
    press_key(&ui, "h".into());
    assert_eq!(
        (ui.get_recorded_anchor(), ui.get_recorded_inspection()),
        (1, 8)
    );
    verify_viewport(&ui).unwrap();
    ui.hide().unwrap();
}

#[test]
fn band_steps_visit_consecutive_readings_then_cross_a_gap_and_return() {
    use slint::platform::Key;
    let ui = trend_fixture(true, |ui| {
        populate_speed_samples(
            ui,
            [
                (1, Some(0)),
                (3, Some(42)),
                (4, None),
                (9, Some(31)),
                (11, Some(50)),
                (12, Some(56)),
                (14, None),
                (17, Some(60)),
            ],
        )
    });
    let middle = plot_middle(&ui);
    click_at(&ui, 557., middle);
    let shift = |key: Key| {
        ui.window().dispatch_event(WindowEvent::KeyPressed {
            text: Key::Shift.into(),
        });
        press_key(&ui, key.into());
        ui.window().dispatch_event(WindowEvent::KeyReleased {
            text: Key::Shift.into(),
        });
    };
    ui.window().dispatch_event(WindowEvent::KeyPressed {
        text: Key::Shift.into(),
    });
    press_key(&ui, "S".into());
    ui.window().dispatch_event(WindowEvent::KeyReleased {
        text: Key::Shift.into(),
    });
    press_key(&ui, "h".into());
    press_key(&ui, "5".into());
    let plot = |active: usize| {
        let image = ui.window().take_snapshot().unwrap();
        // Anchor the crop to the rendered plot. The recording section bar
        // moves it vertically without changing the slots or their markers.
        let stride = image.width() as usize * 4;
        let pixels = image.as_bytes();
        let mut area = Vec::new();
        let mut ink = [0; 3];
        for (y, row) in pixels
            .chunks_exact(stride)
            .skip(middle as usize - 80)
            .take(160)
            .enumerate()
        {
            area.extend_from_slice(&row[28 * 4..918 * 4]);
            // All three values are in the top band. Exclude the dark #8 axis badge
            // from the marker count while retaining it in the return-trip comparison.
            if y >= 80 {
                continue;
            }
            // Entries 11, 12 and 17 occupy slots 5, 6 and 8 on this axis.
            // Only the active reading has the dark square around its ring.
            for (i, x) in [557usize, 669, 894].into_iter().enumerate() {
                ink[i] += row[(x - 13) * 4..(x + 14) * 4]
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .filter(|pixel| **pixel == [37, 50, 58, 255])
                    .count();
            }
        }
        for (i, count) in ink.into_iter().enumerate() {
            assert_eq!(
                count > 100,
                i == active,
                "marker {i} has {count} foreground pixels"
            );
        }
        area
    };
    let first = plot(0);
    shift(Key::RightArrow);
    let second = plot(1);
    assert!(first != second);
    shift(Key::RightArrow);
    let last = plot(2);
    assert!(second != last && first != last);
    shift(Key::LeftArrow);
    assert!(plot(1) == second);
    shift(Key::LeftArrow);
    assert!(plot(0) == first);
    assert_eq!(
        (ui.get_recorded_anchor(), ui.get_recorded_inspection()),
        (1, 8)
    );
    verify_viewport(&ui).unwrap();
    ui.hide().unwrap();
}

#[test]
fn turns_skip_gaps_and_visit_plateaus_once_in_both_directions() {
    use slint::platform::Key;
    let ui = trend_fixture(true, |ui| {
        populate_speed_samples(
            ui,
            [
                (1, Some(0)),
                (3, Some(50)),
                (4, Some(50)),
                (9, Some(10)),
                (11, Some(40)),
                (12, None),
                (14, Some(35)),
                (17, Some(0)),
            ],
        )
    });
    click_at(&ui, 557., plot_middle(&ui));
    let row = ui.get_recorded_history().charts.row_data(0).unwrap();
    let changes = ui.invoke_trend_changes(row.marks);
    assert_eq!(changes.turns.iter().collect::<Vec<_>>(), [2, -4]);
    press_key(&ui, Key::Home.into());
    for slot in [2, 4, 2] {
        press_key(&ui, "t".into());
        assert_eq!(ui.get_recorded_inspection(), slot);
    }
    ui.window().dispatch_event(WindowEvent::KeyPressed {
        text: Key::Shift.into(),
    });
    press_key(&ui, "T".into());
    ui.window().dispatch_event(WindowEvent::KeyReleased {
        text: Key::Shift.into(),
    });
    assert_eq!(ui.get_recorded_inspection(), 4);
    press_key(&ui, "a".into());
    press_key(&ui, "t".into());
    assert_eq!(
        (ui.get_recorded_anchor(), ui.get_recorded_inspection()),
        (4, 4)
    );
    verify_viewport(&ui).unwrap();
    ui.hide().unwrap();
}

#[test]
fn shift_drag_and_arrows_keep_the_first_observed_slot_across_gaps() {
    use slint::platform::{Key, PointerEventButton};
    let ui = trend_window(true);
    let y = plot_middle(&ui);
    let drag = |from, to| {
        let button = PointerEventButton::Left;
        let position = slint::LogicalPosition::new(from, y);
        ui.window()
            .dispatch_event(WindowEvent::PointerPressed { position, button });
        let position = slint::LogicalPosition::new(to, y);
        ui.window()
            .dispatch_event(WindowEvent::PointerMoved { position });
        ui.window()
            .dispatch_event(WindowEvent::PointerReleased { position, button });
    };
    let selected = || (ui.get_recorded_anchor(), ui.get_recorded_inspection());
    ui.window().dispatch_event(WindowEvent::KeyPressed {
        text: Key::Shift.into(),
    });
    drag(780., 557.);
    assert_eq!(selected(), (0, 5));
    drag(557., 103.);
    assert_eq!(selected(), (5, 1));
    drag(103., 780.);
    assert_eq!(selected(), (5, 7));
    press_key(&ui, Key::RightArrow.into());
    assert_eq!(selected(), (5, 8));
    ui.window().dispatch_event(WindowEvent::KeyReleased {
        text: Key::Shift.into(),
    });
    press_key(&ui, "a".into());
    ui.window().dispatch_event(WindowEvent::KeyPressed {
        text: Key::Shift.into(),
    });
    press_key(&ui, Key::LeftArrow.into());
    assert_eq!(selected(), (8, 7));
    press_key(&ui, Key::LeftArrow.into());
    assert_eq!(selected(), (8, 6));
    ui.window().dispatch_event(WindowEvent::KeyReleased {
        text: Key::Shift.into(),
    });
    verify_viewport(&ui).unwrap();
    ui.hide().unwrap();
}

#[test]
fn short_screen_fits_the_cursor_controls_and_the_last_chart_reading_after_layout() {
    let ui = headless_window();
    crate::configure_measurements(&ui);
    ui.invoke_prepare_visual_evidence(1, 1, false, false, true);
    populate_chart(&ui).unwrap();
    ui.window().set_size(LogicalSize::new(960., 540.));
    ui.show().unwrap();
    let series = ui.get_live_trends().row_data(0).unwrap();
    ui.invoke_inspect_live(series.source, 3);
    for lang in [UiLanguage::English, UiLanguage::PortuguesePortugal] {
        apply_ui_language(&ui, lang).unwrap();
        slint::platform::update_timers_and_animations();
        ui.window().take_snapshot().unwrap();
        position_evidence(&ui, "chart");
        ui.window().take_snapshot().unwrap();
        assert_eq!(ui.get_live_inspection(), 3);
        assert!(ui.get_live_chart_fits(), "gap cursor, {lang:?}");
        verify_viewport(&ui).unwrap();
    }
    ui.hide().unwrap();
}

#[test]
fn short_screen_expands_the_live_trend_and_restores_the_side_panels() {
    verify_wide_trend(false);
}

#[test]
fn short_screen_expands_the_recorded_trend_and_restores_the_side_panels() {
    verify_wide_trend(true);
}

fn verify_wide_trend(recorded: bool) {
    use slint::platform::Key;
    let ui = trend_window(recorded);
    ui.invoke_prepare_visual_evidence(if recorded { 5 } else { 1 }, 1, true, true, true);
    let connection = ui.get_workbench_connection_open();
    if recorded {
        ui.invoke_inspect_recorded(5);
    } else {
        ui.invoke_inspect_live(ui.get_live_trends().row_data(0).unwrap().source, 3);
    }
    apply_ui_language(&ui, UiLanguage::PortuguesePortugal).unwrap();
    slint::platform::update_timers_and_animations();
    ui.window().take_snapshot().unwrap();
    assert!(ui.get_chart_area_available());
    press_key(&ui, Key::F11.into());
    assert!(ui.get_wide_chart());
    assert!(!ui.get_workbench_connection_open());
    ui.window().take_snapshot().unwrap();
    position_evidence(&ui, if recorded { "recorded-chart" } else { "chart" });
    ui.window().take_snapshot().unwrap();
    verify_viewport(&ui).unwrap();
    press_key(&ui, Key::F11.into());
    assert!(!ui.get_wide_chart());
    assert_eq!(ui.get_workbench_connection_open(), connection);
    press_key(&ui, Key::F11.into());
    assert!(ui.get_wide_chart());
    ui.set_cancel_available(true);
    slint::platform::update_timers_and_animations();
    ui.window().take_snapshot().unwrap();
    assert!(!ui.get_wide_chart());
    assert!(!ui.get_chart_area_available());
    // A cancellable operation leaves offline playback. Its requested
    // connection controls must be visible until the session is idle.
    assert!(ui.get_workbench_connection_open());
    ui.set_cancel_available(false);
    slint::platform::update_timers_and_animations();
    ui.window().take_snapshot().unwrap();
    assert!(!ui.get_wide_chart());
    assert_eq!(ui.get_workbench_connection_open(), connection);
    if recorded {
        assert_eq!(ui.get_recorded_inspection(), 5);
    } else {
        assert_eq!(ui.get_live_inspection(), 3);
    }
    ui.hide().unwrap();
}

#[test]
fn held_trend_actions_preserve_the_anchor_but_arrows_still_repeat() {
    use slint::platform::Key;
    let ui = trend_window(false);
    click_at(&ui, 108., plot_middle(&ui));
    press_key(&ui, "a".into());
    assert_eq!(ui.get_live_anchor(), 1);
    ui.window()
        .dispatch_event(WindowEvent::KeyPressRepeated { text: "a".into() });
    assert_eq!(ui.get_live_anchor(), 1);
    ui.window().dispatch_event(WindowEvent::KeyPressRepeated {
        text: Key::RightArrow.into(),
    });
    assert_eq!(ui.get_live_inspection(), 2);
    ui.hide().unwrap();
}
