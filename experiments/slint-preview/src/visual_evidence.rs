//! Isolated, opt-in window capture: no runtime paths, services or vehicle access.
use super::{apply_ui_language, PreviewWindow, UiLanguage};
use obdium::live_data::{EcuLiveReading, LivePid, LiveRead};
use obdium::live_history::LiveHistory;
use obdium::pid_support::EcuSource;
use obdium::scalar::{Scalar, Unit, UnitPreferences};
use slint::{ComponentHandle, LogicalSize, Model, ModelRc, Timer, VecModel};
use std::cell::RefCell;
use std::ffi::OsString;
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

#[cfg(test)]
mod panel_guide;
mod rendered_chart;
#[cfg(test)]
mod trend_inspection;

const LIVE_CHART_PARITY_TRACE: &str =
    include_str!("../../../scripts/benchmarks/fixtures/live-chart-parity.csv");
const LIVE_CHART_CAPACITY_TRACE: &str =
    include_str!("../../../scripts/benchmarks/fixtures/live-chart-capacity.csv");

#[derive(Clone, Copy)]
struct ParitySample {
    elapsed_ms: u64,
    rpm: Option<f32>,
}

fn parse_live_chart_trace(
    text: &str,
    expected_rows: usize,
    expected_samples: usize,
    expected_gaps: usize,
) -> io::Result<Vec<ParitySample>> {
    let mut lines = text.lines();
    if lines.next() != Some("sequence,elapsed_ms,source,status,value,unit") {
        return Err(io::Error::other(
            "Unexpected shared live chart trace header",
        ));
    }

    let mut samples = Vec::new();
    for (index, line) in lines.enumerate() {
        let fields: Vec<_> = line.split(',').collect();
        if fields.len() != 6
            || fields[0].parse::<usize>().ok() != Some(index + 1)
            || fields[2] != "7E8"
        {
            return Err(io::Error::other("Invalid shared live chart trace row"));
        }
        let elapsed_ms = fields[1]
            .parse::<u64>()
            .map_err(|_| io::Error::other("Invalid shared live chart timestamp"))?;
        if samples
            .last()
            .is_some_and(|previous: &ParitySample| elapsed_ms <= previous.elapsed_ms)
        {
            return Err(io::Error::other(
                "Shared live chart timestamps are not increasing",
            ));
        }
        let rpm = match (fields[3], fields[4], fields[5]) {
            ("observed", value, "RPM") => {
                let value = value
                    .parse::<f32>()
                    .map_err(|_| io::Error::other("Invalid observed RPM sample"))?;
                if !value.is_finite() || value < 0.0 {
                    return Err(io::Error::other("Invalid observed RPM range"));
                }
                Some(value)
            }
            ("no-data", "", "NO DATA") => None,
            _ => return Err(io::Error::other("Invalid shared live chart outcome")),
        };
        samples.push(ParitySample { elapsed_ms, rpm });
    }
    if samples.len() != expected_rows
        || samples.iter().filter(|sample| sample.rpm.is_some()).count() != expected_samples
        || samples.iter().filter(|sample| sample.rpm.is_none()).count() != expected_gaps
    {
        return Err(io::Error::other("Unexpected shared live chart workload"));
    }
    Ok(samples)
}

fn shared_live_chart_trace() -> io::Result<Vec<ParitySample>> {
    parse_live_chart_trace(LIVE_CHART_PARITY_TRACE, 9, 7, 2)
}

fn shared_live_chart_capacity_trace() -> io::Result<Vec<ParitySample>> {
    let trace = parse_live_chart_trace(
        LIVE_CHART_CAPACITY_TRACE,
        obdium::live_history::MAX_LIVE_HISTORY_SAMPLES_PER_SERIES + 1,
        obdium::live_history::MAX_LIVE_HISTORY_SAMPLES_PER_SERIES + 1,
        0,
    )?;
    if trace.first().and_then(|sample| sample.rpm) != Some(0.0) {
        return Err(io::Error::other(
            "Chart capacity trace does not preserve a valid zero",
        ));
    }
    Ok(trace)
}

fn verify_live_chart_capacity(ui: &PreviewWindow) -> io::Result<serde_json::Value> {
    let trace = shared_live_chart_capacity_trace()?;
    let capacity = obdium::live_history::MAX_LIVE_HISTORY_SAMPLES_PER_SERIES;
    let start = Instant::now();
    let mut history = LiveHistory::default();
    for sample in &trace {
        let now = start
            .checked_add(Duration::from_millis(sample.elapsed_ms))
            .ok_or_else(|| io::Error::other("Synthetic capacity timestamp overflow"))?;
        let Some(value) = sample.rpm else {
            return Err(io::Error::other(
                "Unexpected gap in the chart capacity trace",
            ));
        };
        history.record(
            &LiveRead {
                pid: LivePid::EngineSpeed,
                readings: vec![EcuLiveReading {
                    source: EcuSource::Can11(0x7E8),
                    value: Scalar::new(value, Unit::RPM, None),
                    payload: Vec::new(),
                }],
                missing_sources: Vec::new(),
            },
            now,
        );
    }
    let Some(history_series) = history.series_for(LivePid::EngineSpeed).next() else {
        return Err(io::Error::other("Missing Slint chart capacity series"));
    };
    if history.series_for(LivePid::EngineSpeed).count() != 1 {
        return Err(io::Error::other(
            "Unexpected Slint chart capacity series count",
        ));
    }
    let positions: Vec<_> = history_series.positions().collect();
    let retained = &trace[trace.len() - capacity..];
    if positions.len() != capacity {
        return Err(io::Error::other(
            "Slint chart history did not enforce its sample capacity",
        ));
    }
    for (position, expected) in positions.iter().zip(retained) {
        let Some(actual) = position else {
            return Err(io::Error::other(
                "Unexpected gap in the retained Slint chart window",
            ));
        };
        if actual.observed_at
            != start
                .checked_add(Duration::from_millis(expected.elapsed_ms))
                .ok_or_else(|| io::Error::other("Synthetic capacity timestamp overflow"))?
            || Some(actual.value.to_bits()) != expected.rpm.map(f32::to_bits)
            || actual.unit != Unit::RPM
        {
            return Err(io::Error::other(
                "Slint chart capacity window differs from the shared trace",
            ));
        }
    }

    let now = start
        .checked_add(Duration::from_millis(
            trace
                .last()
                .ok_or_else(|| io::Error::other("Empty chart capacity trace"))?
                .elapsed_ms,
        ))
        .ok_or_else(|| io::Error::other("Synthetic capacity timestamp overflow"))?;
    let chart = super::diagnostic_view::observed_live_chart(
        &history,
        Some(LivePid::EngineSpeed),
        now,
        UnitPreferences::default(),
    );
    let [series] = chart.series.as_slice() else {
        return Err(io::Error::other("Expected one retained Slint chart series"));
    };
    let values: Vec<_> = retained.iter().filter_map(|sample| sample.rpm).collect();
    let Some(first) = values.first().copied() else {
        return Err(io::Error::other("Empty retained chart capacity window"));
    };
    let minimum = values.iter().copied().fold(first, f32::min);
    let maximum = values.iter().copied().fold(first, f32::max);
    let latest = *values
        .last()
        .ok_or_else(|| io::Error::other("Empty retained chart capacity window"))?;
    let expected_plot =
        super::diagnostic_view::chart_slots(retained.iter().map(|sample| sample.rpm))
            .ok_or_else(|| io::Error::other("Expected a retained capacity chart plot"))?;
    if series.source != "CAN 7E8"
        || series.sample_count != capacity.to_string()
        || series.gap_count != 0
        || series.unit != Unit::RPM.as_str()
        || series.minimum != super::diagnostic_view::chart_number(minimum, Unit::RPM)
        || series.maximum != super::diagnostic_view::chart_number(maximum, Unit::RPM)
        || series.latest != super::diagnostic_view::chart_number(latest, Unit::RPM)
        || series.elapsed_span_value != "59.000"
        || series.elapsed_span_unit != "s"
        || series.commands != expected_plot.commands
        || series.ticks != expected_plot.ticks
    {
        return Err(io::Error::other(
            "Slint UI capacity model differs from the retained trace",
        ));
    }
    super::native_ages::set_trends(ui, Some(LivePid::EngineSpeed), chart.series);
    let Some(displayed) = ui.get_live_trends().row_data(0) else {
        return Err(io::Error::other("Missing retained Slint UI capacity row"));
    };
    if ui.get_live_trends().row_count() != 1
        || displayed.sample_count.as_str() != capacity.to_string()
        || displayed.elapsed_span_value.as_str() != "59.000"
        || displayed.elapsed_span_unit.as_str() != "s"
        || displayed.commands.as_str() != expected_plot.commands
    {
        return Err(io::Error::other(
            "Slint UI capacity row differs from the retained trace",
        ));
    }
    ui.invoke_show_live_chart_evidence();
    let pixels = ui
        .window()
        .take_snapshot()
        .map_err(|error| io::Error::other(error.to_string()))?;
    rendered_chart::observe(ui, &pixels, 0)?;
    Ok(serde_json::json!({
        "inputRows": trace.len(),
        "retainedRows": positions.len(),
        "oldestRetainedValue": first,
        "latestRetainedValue": latest,
        "visibleSnapshotVerified": true
    }))
}

fn percentile_ms(samples: &[f64], percentile: f64) -> io::Result<f64> {
    if samples.is_empty() || !(0.0..=1.0).contains(&percentile) {
        return Err(io::Error::other("Invalid chart benchmark sample set"));
    }
    let mut ordered = samples.to_vec();
    ordered.sort_by(f64::total_cmp);
    let index = ((ordered.len() - 1) as f64 * percentile).ceil() as usize;
    ordered
        .get(index)
        .copied()
        .ok_or_else(|| io::Error::other("Missing chart benchmark percentile"))
}

fn measure_live_chart(ui: &PreviewWindow) -> io::Result<serde_json::Value> {
    const WARMUP_CYCLES: usize = 1;
    const MEASURED_CYCLES: usize = 5;

    let trace = shared_live_chart_trace()?;
    let source = EcuSource::Can11(0x7E8);
    let mut updates_ms = Vec::with_capacity(MEASURED_CYCLES * trace.len());
    let mut snapshots_ms = Vec::with_capacity(MEASURED_CYCLES * trace.len());
    let mut total_ms = Vec::with_capacity(MEASURED_CYCLES * trace.len());
    let mut visible_digests = std::collections::BTreeSet::new();
    let mut measured_masks = std::collections::BTreeSet::new();
    let mut warmup = Vec::with_capacity(trace.len());

    ui.set_benchmark_live_chart(true);
    ui.set_live_chart_instruction_key(super::LiveChartInstructionKind::TrendAvailable);
    for cycle in 0..(WARMUP_CYCLES + MEASURED_CYCLES) {
        let start = Instant::now();
        let mut history = LiveHistory::default();
        for (index, sample) in trace.iter().enumerate() {
            let now = start
                .checked_add(Duration::from_millis(sample.elapsed_ms))
                .ok_or_else(|| io::Error::other("Synthetic chart timestamp overflow"))?;
            let (readings, missing_sources) = match sample.rpm {
                Some(value) => (
                    vec![EcuLiveReading {
                        source,
                        value: Scalar::new(value, Unit::RPM, None),
                        payload: Vec::new(),
                    }],
                    Vec::new(),
                ),
                None => (Vec::new(), vec![source]),
            };
            let update_started = Instant::now();
            history.record(
                &LiveRead {
                    pid: LivePid::EngineSpeed,
                    readings,
                    missing_sources,
                },
                now,
            );
            let chart = super::diagnostic_view::observed_live_chart(
                &history,
                Some(LivePid::EngineSpeed),
                now,
                UnitPreferences::default(),
            );
            super::native_ages::set_trends(ui, Some(LivePid::EngineSpeed), chart.series);
            let update_elapsed_ms = update_started.elapsed().as_secs_f64() * 1000.0;

            let expected_samples = trace[..=index]
                .iter()
                .filter(|entry| entry.rpm.is_some())
                .count();
            let expected_gaps = index + 1 - expected_samples;
            let mut observed = trace[..=index].iter().filter_map(|entry| entry.rpm);
            let Some(first) = observed.next() else {
                return Err(io::Error::other("Expected an observed RPM sample"));
            };
            let (expected_minimum, expected_maximum, expected_latest) = observed
                .fold((first, first, first), |(minimum, maximum, _), value| {
                    (minimum.min(value), maximum.max(value), value)
                });
            let expected_sample_count = expected_samples.to_string();
            let expected_gap_count = expected_gaps.to_string();
            let expected_minimum =
                super::diagnostic_view::chart_number(expected_minimum, Unit::RPM);
            let expected_maximum =
                super::diagnostic_view::chart_number(expected_maximum, Unit::RPM);
            let expected_latest = super::diagnostic_view::chart_number(expected_latest, Unit::RPM);
            let Some(trend) = ui.get_live_trends().row_data(0) else {
                return Err(io::Error::other("Missing Slint chart model row"));
            };
            if ui.get_live_trends().row_count() != 1
                || trend.source.as_str() != "CAN 7E8"
                || trend.sample_count.as_str() != expected_sample_count
                || trend.gap_count.as_str() != expected_gap_count
                || trend.ends_in_gap != sample.rpm.is_none()
                || trend.unit.as_str() != Unit::RPM.as_str()
                || trend.minimum.as_str() != expected_minimum
                || trend.maximum.as_str() != expected_maximum
                || trend.latest.as_str() != expected_latest
            {
                return Err(io::Error::other(
                    "Slint UI model no longer matches the shared trace",
                ));
            }
            let expected_plot =
                super::diagnostic_view::chart_slots(trace[..=index].iter().map(|entry| entry.rpm))
                    .ok_or_else(|| io::Error::other("Expected a chart for the synthetic trace"))?;
            if trend.commands.as_str() != expected_plot.commands
                || trend.tick_top.as_str() != expected_plot.ticks[0]
                || trend.tick_middle.as_str() != expected_plot.ticks[1]
                || trend.tick_bottom.as_str() != expected_plot.ticks[2]
            {
                return Err(io::Error::other(
                    "Slint rendered plot differs from the shared trace",
                ));
            }

            let Some(history_series) = history.series_for(LivePid::EngineSpeed).next() else {
                return Err(io::Error::other("Missing synthetic ECU history"));
            };
            if history.series_for(LivePid::EngineSpeed).count() != 1 {
                return Err(io::Error::other("Unexpected synthetic ECU history count"));
            }
            let history_positions: Vec<_> = history_series.positions().collect();
            if history_positions.len() != index + 1 {
                return Err(io::Error::other(
                    "Slint history position count differs from trace",
                ));
            }
            for (position, expected) in history_positions.iter().zip(&trace[..=index]) {
                let matches = match (position, expected.rpm) {
                    (Some(actual), Some(value)) => {
                        actual.observed_at
                            == start
                                .checked_add(Duration::from_millis(expected.elapsed_ms))
                                .ok_or_else(|| {
                                    io::Error::other("Synthetic chart timestamp overflow")
                                })?
                            && actual.value.to_bits() == value.to_bits()
                            && actual.unit == Unit::RPM
                    }
                    (None, None) => true,
                    _ => false,
                };
                if !matches {
                    return Err(io::Error::other(
                        "Slint history values, timestamps or gaps differ from trace",
                    ));
                }
            }

            // The initially empty model has no plot to scroll to. Let the
            // warm-up establish the card's position before measuring it.
            if cycle == 0 && index == 0 {
                slint::platform::update_timers_and_animations();
                ui.window()
                    .take_snapshot()
                    .map_err(|error| io::Error::other(error.to_string()))?;
                ui.invoke_show_live_chart_evidence();
            }
            let render_started = Instant::now();
            let pixels = ui
                .window()
                .take_snapshot()
                .map_err(|error| io::Error::other(error.to_string()))?;
            let render_elapsed_ms = render_started.elapsed().as_secs_f64() * 1000.0;
            let evidence =
                rendered_chart::observe(ui, &pixels, expected_gaps).map_err(|error| {
                    io::Error::other(format!("Cycle {cycle}, update {}: {error}", index + 1))
                })?;
            if cycle < WARMUP_CYCLES {
                warmup.push(evidence);
                continue;
            }
            if warmup.get(index) != Some(&evidence) {
                return Err(io::Error::other(format!(
                    "Chart pixels changed for the same trace at update {}",
                    index + 1
                )));
            }
            updates_ms.push(update_elapsed_ms);
            snapshots_ms.push(render_elapsed_ms);
            total_ms.push(update_elapsed_ms + render_elapsed_ms);
            visible_digests.insert(evidence.card);
            measured_masks.insert(evidence.trace);
        }
    }
    if visible_digests.len() != trace.len() || measured_masks.len() != trace.len() {
        return Err(io::Error::other(
            "Missing distinct chart states in the measured trace",
        ));
    }
    let capacity_verification = verify_live_chart_capacity(ui)?;

    let size = ui.window().size();
    let report = serde_json::json!({
        "renderer": "Slint software renderer via Window::take_snapshot; not compositor presentation",
        "platform": std::env::consts::OS,
        "architecture": std::env::consts::ARCH,
        "windowPixels": [size.width, size.height],
        "scaleFactor": ui.window().scale_factor(),
        "traceRowsPerCycle": trace.len(),
        "warmupCycles": WARMUP_CYCLES,
        "measuredCycles": MEASURED_CYCLES,
        "measuredUpdates": updates_ms.len(),
        "capacityVerification": capacity_verification,
        "distinctRenderedPixelDigests": visible_digests.len(),
        "distinctTraceMasks": measured_masks.len(),
        "verifiedTraceUpdates": total_ms.len(),
        "modelUpdateMs": {
            "median": percentile_ms(&updates_ms, 0.5)?,
            "p95": percentile_ms(&updates_ms, 0.95)?
        },
        "wholeWindowSnapshotMs": {
            "median": percentile_ms(&snapshots_ms, 0.5)?,
            "p95": percentile_ms(&snapshots_ms, 0.95)?
        },
        "updatePlusSnapshotMs": {
            "median": percentile_ms(&total_ms, 0.5)?,
            "p95": percentile_ms(&total_ms, 0.95)?
        }
    });
    Ok(report)
}

fn benchmark_live_chart(ui: &PreviewWindow) -> io::Result<()> {
    println!("{}", measure_live_chart(ui)?);
    Ok(())
}

#[test]
fn live_chart_benchmark_counts_each_rendered_trace_without_the_capacity_probe() {
    let ui = crate::test_window::headless_window();
    super::configure_measurements(&ui);
    super::imported_connection::configure(&ui);
    apply_ui_language(&ui, UiLanguage::English).unwrap();
    ui.invoke_prepare_visual_evidence(1, 2, false, false, true);
    ui.window().set_size(LogicalSize::new(960.0, 540.0));
    ui.show().unwrap();
    ui.invoke_show_live_chart_evidence();
    slint::platform::update_timers_and_animations();
    ui.window().take_snapshot().unwrap();
    let report = measure_live_chart(&ui).unwrap();
    assert_eq!(report["measuredUpdates"], 45);
    assert_eq!(report["capacityVerification"]["retainedRows"], 60);
    assert_eq!(report["distinctRenderedPixelDigests"], 9);
    assert_eq!(report["verifiedTraceUpdates"], 45);
    assert_eq!(report["distinctTraceMasks"], 9);
    ui.hide().unwrap();
}

pub(super) fn benchmark() -> Result<(), Box<dyn std::error::Error>> {
    let ui = PreviewWindow::new()?;
    super::configure_measurements(&ui);
    super::imported_connection::configure(&ui);
    apply_ui_language(&ui, UiLanguage::English)?;
    ui.invoke_prepare_visual_evidence(1, 2, false, false, true);
    ui.window().set_size(LogicalSize::new(960.0, 540.0));
    ui.show()?;
    ui.invoke_show_live_chart_evidence();

    let result = Rc::new(RefCell::new(None));
    let completed = Rc::clone(&result);
    let weak = ui.as_weak();
    Timer::single_shot(Duration::from_millis(300), move || {
        let benchmark_result = weak
            .upgrade()
            .ok_or_else(|| io::Error::other("chart benchmark window was dropped"))
            .and_then(|ui| benchmark_live_chart(&ui));
        *completed.borrow_mut() = Some(benchmark_result);
        if let Err(error) = slint::quit_event_loop() {
            *completed.borrow_mut() = Some(Err(io::Error::other(error.to_string())));
        }
    });
    slint::run_event_loop()?;
    ui.hide()?;
    result
        .borrow_mut()
        .take()
        .ok_or_else(|| io::Error::other("chart benchmark did not complete"))??;
    Ok(())
}

// Resolve the target against the rendered, translated layout. Cursor controls
// and filtered response rows can change the scroll range after show().
fn position_evidence(ui: &PreviewWindow, fixture: &str) {
    if fixture == "chart" {
        ui.invoke_show_live_chart_evidence();
    } else if fixture == "recorded-chart" {
        ui.invoke_show_recorded_chart_evidence();
    } else if fixture == "frame" {
        ui.invoke_show_frame_evidence();
    }
    if ui.get_visual_evidence_catalogue() {
        ui.invoke_show_catalogue_evidence();
    }
    if ui.get_visual_evidence_import() {
        ui.invoke_show_imported_settings_evidence();
    }
}

fn argument(args: &mut impl Iterator<Item = OsString>) -> io::Result<String> {
    args.next()
        .and_then(|value| value.into_string().ok())
        .ok_or_else(|| io::Error::other("missing or non-UTF-8 visual evidence argument"))
}

fn number(args: &mut impl Iterator<Item = OsString>) -> io::Result<i32> {
    argument(args)?
        .parse()
        .map_err(|_| io::Error::other("invalid visual evidence number"))
}

#[test]
fn session_evidence_ignores_back_only_during_synthetic_capture() {
    let ui = crate::test_window::headless_window();
    ui.invoke_prepare_visual_evidence(1, 1, false, false, false);
    super::live_workbench::visual_fixture(&ui, "monitor-session-lanes").unwrap();
    assert!(ui.get_monitor_visible());
    ui.invoke_leave_monitor();
    assert!(ui.get_monitor_visible());
    ui.set_visual_evidence_monitor(false);
    ui.invoke_leave_monitor();
    assert!(!ui.get_monitor_visible());
}

fn verify_viewport(ui: &PreviewWindow) -> io::Result<()> {
    if ui.get_visual_evidence_monitor() && !ui.get_monitor_visible() {
        return Err(io::Error::other(
            "Session monitor closed before visual capture",
        ));
    }
    if (ui.get_monitor_visible() || ui.get_timeline_visible()) && ui.get_chart_overflow() > 0.5 {
        return Err(io::Error::other(format!(
            "Chart controls require horizontal scrolling by {} px",
            ui.get_chart_overflow()
        )));
    }
    if ui.get_custom_chart_overflow() > 0.5 {
        return Err(io::Error::other("Custom PID chart exceeds its viewport"));
    }
    if ui.get_recording_picker_overflow() > 0.5 {
        return Err(io::Error::other(format!(
            "Recording selection requires horizontal scrolling by {} px",
            ui.get_recording_picker_overflow()
        )));
    }
    if ui.get_monitor_actions_overflow() > 0.5 {
        return Err(io::Error::other(format!(
            "Session actions exceed the window by {} px",
            ui.get_monitor_actions_overflow()
        )));
    }
    if !ui.get_monitor_sidebar_fits() {
        return Err(io::Error::other(
            "Session selector overlaps monitor readings",
        ));
    }
    if !ui.get_monitor_menu_fits() {
        return Err(io::Error::other("Monitor navigation shortcuts are clipped"));
    }
    if ui.get_visual_evidence_import() && !ui.get_imported_panel_fits() {
        return Err(io::Error::other(
            "Imported connection controls require horizontal scrolling",
        ));
    }
    if ui.get_visual_evidence_catalogue() && !ui.get_catalogue_panel_fits() {
        return Err(io::Error::other(
            "Catalogue controls require horizontal scrolling",
        ));
    }
    if ui.get_visual_evidence_capture() && !ui.get_capture_panel_fits() {
        return Err(io::Error::other(
            "Session recording requires horizontal scrolling",
        ));
    }
    if ui.get_visual_evidence_frame() && !ui.get_frame_results_fit() {
        return Err(io::Error::other(
            "Frame results outside the expected viewport",
        ));
    }
    if ui.get_live_trend_count() > 0 && !ui.get_live_chart_fits() {
        return Err(io::Error::other("Live chart outside the expected viewport"));
    }
    if !ui.get_recorded_history().positions.is_empty() && !ui.get_recorded_chart_fits() {
        return Err(io::Error::other(
            "Recorded chart outside the expected viewport",
        ));
    }
    if !ui.window().is_visible() {
        return Err(io::Error::other("visual evidence window is not visible"));
    }
    Ok(())
}

fn capture(ui: &PreviewWindow, path: &Path) -> io::Result<()> {
    verify_viewport(ui)?;
    let pixels = ui
        .window()
        .take_snapshot()
        .map_err(|error| io::Error::other(error.to_string()))?;
    let size = ui.window().size();
    if pixels.width() != size.width || pixels.height() != size.height {
        return Err(io::Error::other(
            "snapshot size differs from actual window size",
        ));
    }
    let file = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path)?;
    let mut writer = BufWriter::new(file);
    write!(writer, "P6\n{} {}\n255\n", size.width, size.height)?;
    for pixel in pixels.as_slice() {
        writer.write_all(&[pixel.r, pixel.g, pixel.b])?;
    }
    writer.flush()?;
    println!(
        "Visual evidence: {}x{}, Slint scale {}",
        size.width,
        size.height,
        ui.window().scale_factor()
    );
    Ok(())
}

// Run the actual chart model on a fixed, in-memory fixture, with no adapter or worker.
fn populate_chart(ui: &PreviewWindow) -> io::Result<()> {
    let source = EcuSource::Can11(0x7E8);
    let mut now = Instant::now();
    let mut history = LiveHistory::default();
    for rpm in [Some(0_u16), Some(1000), None, Some(500), Some(750)] {
        now = now
            .checked_add(Duration::from_secs(1))
            .ok_or_else(|| io::Error::other("Synthetic chart timestamp overflow"))?;
        let (readings, missing_sources) = match rpm {
            Some(value) => {
                let [high, low] = (value * 4).to_be_bytes();
                (
                    vec![EcuLiveReading {
                        source,
                        value: Scalar::new(f32::from(value), Unit::RPM, None),
                        payload: vec![0x41, 0x0C, high, low],
                    }],
                    Vec::new(),
                )
            }
            None => (Vec::new(), vec![source]),
        };
        history.record(
            &LiveRead {
                pid: LivePid::EngineSpeed,
                readings,
                missing_sources,
            },
            now,
        );
    }
    let chart = super::diagnostic_view::observed_live_chart(
        &history,
        Some(LivePid::EngineSpeed),
        now,
        UnitPreferences::default(),
    );
    let [trend] = chart.series.as_slice() else {
        return Err(io::Error::other("Expected one synthetic live trend"));
    };
    if trend.sample_count != "4"
        || trend.gap_count != 1
        || trend.ends_in_gap
        || trend.commands.matches("M ").count() != 2
        || trend.commands.matches("L ").count() != 2
    {
        return Err(io::Error::other("Incomplete synthetic live trend"));
    }
    ui.set_live_chart_instruction_key(super::LiveChartInstructionKind::TrendAvailable);
    super::native_ages::set_trends(ui, Some(LivePid::EngineSpeed), chart.series);
    Ok(())
}

// Feed the same decoder and presentation as the native session without starting a worker.
fn populate_frame(ui: &PreviewWindow) -> io::Result<()> {
    use obdium::freeze_frame::{FrameRequest, FrameStep};
    use obdium::pid_support::Pid00Inventory;

    let invalid = || io::Error::other("invalid synthetic Mode 02 exchange");
    let probe = Pid00Inventory::from_offline_automatic_probe(
        "A6",
        "7E8 06 41 00 00 00 00 00\r7E9 06 41 00 00 00 00 00",
    )
    .map_err(|_| invalid())?;
    let request =
        FrameRequest::from_probe(&probe, Some(LivePid::VehicleSpeed)).map_err(|_| invalid())?;
    let FrameStep::Next(identity) = request
        .advance("7E8 07 42 00 00 40 08 00 00\r7E9 07 42 00 00 40 08 00 00")
        .map_err(|_| invalid())?
    else {
        return Err(invalid());
    };
    let FrameStep::Next(measurement) = identity
        .advance("7E8 05 42 02 00 03 10\r7E9 05 42 02 00 04 56")
        .map_err(|_| invalid())?
    else {
        return Err(invalid());
    };
    let FrameStep::Complete(frame) = measurement
        .advance("7E9 03 7F 02 78\r7E8 04 42 0D 00 64")
        .map_err(|_| invalid())?
    else {
        return Err(invalid());
    };
    if super::vehicle_frame::status(&frame) != super::UiStatus::NativeFrameIncomplete {
        return Err(invalid());
    }
    let mut units = UnitPreferences::default();
    units.set_speed(Unit::MilesPerHour);
    super::apply_recorded_units(ui, units);
    ui.set_visual_evidence_frame(true);
    super::vehicle_frame::show(ui, Some(&frame));
    ui.set_native_frame_age_value("2".into());
    Ok(())
}

fn populate_recorded_chart(ui: &PreviewWindow) -> io::Result<()> {
    // Other requests in the file create holes in these entry numbers.
    // The fifth speed response is file entry 11, never entry five.
    populate_speed_samples(
        ui,
        [
            (1, Some(0_u8)),
            (3, Some(42)),
            (4, None),
            (9, Some(31)),
            (11, Some(50)),
            (12, Some(24)),
            (14, None),
            (17, Some(60)),
        ],
    )
}

fn populate_speed_samples(
    ui: &PreviewWindow,
    samples: impl IntoIterator<Item = (usize, Option<u8>)>,
) -> io::Result<()> {
    use obdium::isotp::CanId;
    use obdium::replay::{
        RecordedLiveOutcome, RecordedLiveRead, RecordedLiveReply, RecordedLiveValue,
    };

    let pid = LivePid::VehicleSpeed;
    let mut history = super::recorded_trends::History::default();
    let mut rows = Vec::new();
    for (entry, speed) in samples {
        let outcome = match speed {
            None => RecordedLiveOutcome::NoData,
            Some(speed) => RecordedLiveOutcome::Replies(vec![RecordedLiveReply {
                source: Some(CanId::Standard(0x7E8)),
                payload: vec![0x41, 0x0D, speed],
                value: RecordedLiveValue::Measurement(Scalar {
                    value: f32::from(speed),
                    unit: Unit::KilometersPerHour,
                }),
            }]),
        };
        rows = history
            .receive(
                pid,
                Ok(RecordedLiveRead {
                    entry,
                    pid,
                    outcome,
                }),
            )
            .map_err(io::Error::other)?;
    }
    super::refresh_recording_replay_names(ui);
    ui.set_recording_replay_available(true);
    ui.set_recording_response_index(super::replay_response_index(pid));
    ui.set_recording_replay_rows(ModelRc::new(VecModel::from(rows)));
    ui.set_recorded_history(history.display(pid, UnitPreferences::default()));
    Ok(())
}

// Exercise the actual range and zoom shortcuts on a single synthetic chart.
// The capture script also verifies the frame and both interval boundaries.
fn zoom_selection(ui: &PreviewWindow, recorded: bool) -> io::Result<()> {
    use slint::platform::{Key, WindowEvent};

    ui.set_focus_evidence_cursor(true);
    slint::platform::update_timers_and_animations();
    let press = |text: slint::SharedString| -> io::Result<()> {
        for event in [
            WindowEvent::KeyPressed { text: text.clone() },
            WindowEvent::KeyReleased { text },
        ] {
            ui.window()
                .dispatch_event_with_result(event)
                .map_err(|e| io::Error::other(e.to_string()))?;
        }
        slint::platform::update_timers_and_animations();
        Ok(())
    };
    let selected = if recorded {
        press("a".into())?;
        press(Key::PageUp.into())?;
        press(Key::LeftArrow.into())?;
        (ui.get_recorded_anchor(), ui.get_recorded_inspection()) == (5, 2)
    } else {
        press("b".into())?;
        (ui.get_live_anchor(), ui.get_live_inspection()) == (2, 4)
    };
    if !selected {
        return Err(io::Error::other("Chart range did not follow the keyboard"));
    }
    press("z".into())
}

pub(super) fn run(
    mut args: impl Iterator<Item = OsString>,
) -> Result<(), Box<dyn std::error::Error>> {
    let path = PathBuf::from(
        args.next()
            .ok_or_else(|| io::Error::other("missing visual evidence output path"))?,
    );
    let page = number(&mut args)?;
    let appearance = number(&mut args)?;
    let language = match argument(&mut args)?.as_str() {
        "en" => UiLanguage::English,
        "pt_PT" => UiLanguage::PortuguesePortugal,
        _ => return Err(io::Error::other("unsupported evidence language").into()),
    };
    let width = number(&mut args)?;
    let height = number(&mut args)?;
    let panels = argument(&mut args)?;
    let fixture = argument(&mut args)?;
    let wide = matches!(
        fixture.as_str(),
        "monitor-detail-wide"
            | "monitor-distribution-wide"
            | "monitor-ecu-wide"
            | "monitor-session-cursor-wide"
            | "monitor-session-lanes-wide"
            | "playback-panels-wide"
            | "playback-session-cursor-wide"
            | "playback-session-lanes-wide"
            | "playback-connected-wide"
    );
    let fixture = if wide {
        fixture.trim_end_matches("-wide").to_owned()
    } else {
        fixture
    };
    let zoom = matches!(fixture.as_str(), "chart-zoom" | "recorded-chart-zoom");
    let distribution = fixture == "recorded-chart-distribution";
    let reference = fixture == "recorded-chart-reference";
    let (fixture, inspect) = match fixture.as_str() {
        "chart-cursor" | "chart-zoom" => ("chart".to_owned(), true),
        "recorded-chart-cursor"
        | "recorded-chart-reference"
        | "recorded-chart-distribution"
        | "recorded-chart-zoom" => ("recorded-chart".to_owned(), true),
        _ => (fixture, false),
    };
    let automatic = panels == "automatic" && fixture == "default";
    // Automatic evidence opens navigation and lets the workspace decide
    // whether the secondary form belongs on the selected page.
    let panels = if automatic { "open".to_owned() } else { panels };
    if !(1..=7).contains(&page)
        || !(0..=2).contains(&appearance)
        || !matches!((width, height), (960, 540) | (1024, 768) | (1440, 880))
        || !matches!(panels.as_str(), "open" | "closed")
        || !matches!(
            fixture.as_str(),
            "default"
                | "chart"
                | "monitor-selection"
                | "monitor-panels"
                | "monitor-detail"
                | "monitor-distribution"
                | "monitor-ecu"
                | "monitor-compare"
                | "monitor-session-compare"
                | "monitor-cursor"
                | "monitor-session-cursor"
                | "monitor-lanes"
                | "monitor-session-lanes"
                | "monitor-session-pin"
                | "monitor-session-interval"
                | "monitor-session-inspect"
                | "monitor-session-cards"
                | "monitor-session-changes"
                | "monitor-histogram"
                | "monitor-export"
                | "monitor-session-selection"
                | "monitor-session-running"
                | "monitor-session-pending"
                | "monitor-session-export"
                | "recorded-chart"
                | "custom-history"
                | "custom-difference"
                | "custom-statistics"
                | "custom-quartiles"
                | "custom-gaps"
                | "custom-anchor"
                | "custom-zoom"
                | "custom-histogram"
                | "recording-picker"
                | "playback-open"
                | "playback-panels"
                | "playback-compare"
                | "playback-cursor"
                | "playback-ecu"
                | "playback-isolated"
                | "playback-shared"
                | "playback-copy"
                | "playback-connected"
                | "playback-session"
                | "playback-session-compare"
                | "playback-session-cursor"
                | "playback-session-lanes"
                | "playback-session-pin"
                | "playback-session-interval"
                | "playback-session-inspect"
                | "playback-cards"
                | "playback-session-cards"
                | "playback-session-changes"
                | "playback-connected-cards"
                | "playback-map"
                | "playback-session-map"
                | "playback-session-map-detail"
                | "playback-connected-map"
                | "playback-connected-map-detail"
                | "playback-session-pending"
                | "frame"
                | "capture-consent"
                | "capture-active"
                | "capture-unsaved"
                | "imported"
                | "catalogue"
                | "catalogue-install"
        )
        || (matches!(fixture.as_str(), "catalogue" | "catalogue-install")
            && (page != 3 || panels != "open"))
        || (fixture.starts_with("capture-") && (page != 6 || panels != "open"))
        || (fixture == "imported" && (page != 6 || panels != "open"))
        || ((fixture == "chart" || fixture.starts_with("monitor-")) && page != 1)
        || (fixture.starts_with("custom-") && page != 2)
        || (fixture == "frame" && (page != 2 || panels != "closed"))
        || ((fixture == "recording-picker" || fixture.starts_with("playback-")) && page != 5)
        || (fixture == "recorded-chart" && (page != 5 || panels != "closed"))
        || args.next().is_some()
    {
        return Err(io::Error::other("invalid visual evidence case").into());
    }
    let ui = PreviewWindow::new()?;
    super::configure_measurements(&ui);
    super::imported_connection::configure(&ui);
    apply_ui_language(&ui, language)?;
    super::vehicle_frame::refresh_choices(&ui);
    ui.set_demo_available(true);
    ui.set_demo_status_key(super::UiStatus::DemoStopped);
    let open = panels == "open";
    let chart_fixture = matches!(fixture.as_str(), "chart" | "recorded-chart");
    ui.invoke_prepare_visual_evidence(page, appearance, open, open, chart_fixture);
    if automatic {
        ui.set_local_connection_requested(false);
    }
    let cards_fixture = match fixture.as_str() {
        "monitor-session-changes" => "monitor-session-cards",
        "playback-session-changes" => "playback-session-cards",
        other => other,
    };
    ui.global::<crate::CardPanel>()
        .set_preview_changes(cards_fixture != fixture);
    if fixture.starts_with("monitor-") {
        super::live_workbench::visual_fixture(&ui, cards_fixture)?;
    }
    if fixture.starts_with("playback-") {
        super::live_workbench::playback::visual_fixture(&ui, cards_fixture, open)?;
    }
    if page == 4 {
        ui.set_demo_status_key(super::UiStatus::None);
        ui.set_demo_active(true);
        super::render_demo_reading(
            &ui,
            super::SampleDisplay::Observed(super::session::Observation::Rpm(1726.0)),
            None,
        );
    }
    if fixture == "chart" {
        populate_chart(&ui)?;
    } else if fixture == "recorded-chart" {
        populate_recorded_chart(&ui)?;
    } else if fixture == "frame" {
        populate_frame(&ui)?;
    }
    if matches!(fixture.as_str(), "catalogue" | "catalogue-install") {
        ui.set_visual_evidence_catalogue(true);
        super::vin_view::catalogue::synthetic::populate(&ui, fixture == "catalogue-install");
    }
    if fixture.starts_with("custom-") {
        super::live_workbench::configure_numbers(&ui);
        super::custom_pid_monitor::attach(&ui, &Rc::default());
        let panel = ui.global::<crate::CustomTrendPanel>();
        panel.invoke_control(crate::CustomTrendAction::Example, 0, "".into());
        panel.set_show_delta(fixture == "custom-difference");
        panel.set_statistics(matches!(
            fixture.as_str(),
            "custom-statistics" | "custom-histogram" | "custom-quartiles"
        ));
        panel.set_quartiles(fixture == "custom-quartiles");
        if fixture == "custom-histogram" {
            panel.invoke_open_histogram(2);
        }
        if fixture == "custom-anchor" || fixture == "custom-zoom" {
            panel.invoke_control(crate::CustomTrendAction::Inspect, 25, "".into());
            panel.invoke_control(crate::CustomTrendAction::Reference, 0, "".into());
        }
        let zoom = fixture == "custom-zoom";
        panel.invoke_control(
            crate::CustomTrendAction::Inspect,
            if zoom { 7 } else { 22 },
            "".into(),
        );
        if zoom {
            panel.invoke_control(crate::CustomTrendAction::Zoom, 0, "".into());
            if !panel.get_cursor().zoomed || panel.get_curve().positions.row_count() != 19 {
                return Err(io::Error::other("Missing custom interval").into());
            }
        }
        if fixture == "custom-gaps" {
            panel.invoke_inspect_gaps();
        }
        if !panel.get_example()
            || !panel.get_paired()
            || panel.get_cursor().back != if zoom { 1 } else { 22 }
        {
            return Err(io::Error::other("Missing custom PID comparison").into());
        }
    }
    if fixture == "recording-picker" {
        ui.set_native_active(true);
        ui.set_native_status_key(super::UiStatus::NativeConnectedNeedsProbe);
    }
    if fixture.starts_with("capture-") {
        ui.set_visual_evidence_capture(true);
        ui.set_native_active(true);
        ui.set_native_status_key(super::UiStatus::NativeConnectedNeedsProbe);
        ui.set_capture_start_available(fixture == "capture-consent");
        if fixture != "capture-consent" {
            let unsaved = fixture == "capture-unsaved";
            ui.set_capture_phase(if unsaved {
                super::CapturePhase::Interrupted
            } else {
                super::CapturePhase::Recording
            });
            ui.set_capture_count(100_000);
            ui.set_capture_bytes(12_000_000);
            ui.set_capture_exit_notice(unsaved);
            if unsaved {
                ui.set_native_active(false);
                ui.set_native_status_key(super::UiStatus::NativeOperationFailed);
            }
        }
    }
    if fixture == "imported" {
        let preferences = super::imported_connection::synthetic_preferences()?;
        ui.set_visual_evidence_import(true);
        ui.set_preference_summary(preferences.summary());
        ui.set_preferences_status_key(super::UiStatus::PreferencesSnapshotLoaded);
        super::display_preferences::State::default().load(
            &ui,
            None,
            preferences.native_unit_preferences(),
        );
    }
    ui.window()
        .set_size(LogicalSize::new(width as f32, height as f32));
    ui.show()?;
    let result = Rc::new(RefCell::new(None));
    let completed = Rc::clone(&result);
    let weak = ui.as_weak();
    if wide {
        if page == 5
            && !matches!(
                fixture.as_str(),
                "playback-session-cursor" | "playback-session-lanes"
            )
        {
            ui.global::<crate::PlaybackPanel>()
                .invoke_navigate(crate::WatchAction::Detail, 1);
        }
        ui.invoke_toggle_chart_area();
        if !ui.get_wide_chart() {
            return Err(io::Error::other("Wide chart not available for this fixture").into());
        }
    }
    if inspect {
        slint::platform::update_timers_and_animations();
        if fixture == "chart" {
            let trend = ui
                .get_live_trends()
                .row_data(0)
                .ok_or_else(|| io::Error::other("Missing synthetic series"))?;
            ui.invoke_inspect_live(trend.source, 3);
        } else {
            if reference || distribution {
                let anchor = if distribution { 1 } else { 2 };
                ui.invoke_inspect_recorded(anchor);
                ui.invoke_pin_recorded(anchor);
            }
            ui.invoke_inspect_recorded(5);
        }
        if zoom {
            zoom_selection(&ui, fixture == "recorded-chart")?;
        }
    }
    Timer::single_shot(Duration::from_millis(300), move || {
        let capture_result = weak
            .upgrade()
            .ok_or_else(|| io::Error::other("visual evidence window was dropped"))
            .and_then(|ui| {
                position_evidence(&ui, &fixture);
                capture(&ui, &path)
            });
        *completed.borrow_mut() = Some(capture_result);
        if let Err(error) = slint::quit_event_loop() {
            *completed.borrow_mut() = Some(Err(io::Error::other(error.to_string())));
        }
    });
    slint::run_event_loop()?;
    ui.hide()?;
    let captured = result
        .borrow_mut()
        .take()
        .ok_or_else(|| io::Error::other("visual evidence capture did not complete"))?;
    captured?;
    Ok(())
}
