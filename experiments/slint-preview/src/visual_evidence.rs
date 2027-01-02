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

fn verify_live_chart_capacity(ui: &PreviewWindow) -> io::Result<(serde_json::Value, u64)> {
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
    ui.set_live_trends(super::native_ages::trends(chart.series));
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
    if !ui.window().is_visible() {
        return Err(io::Error::other(
            "Slint capacity chart is not visible in the benchmark window",
        ));
    }
    let pixels = ui
        .window()
        .take_snapshot()
        .map_err(|error| io::Error::other(error.to_string()))?;
    let size = ui.window().size();
    if pixels.width() != size.width || pixels.height() != size.height {
        return Err(io::Error::other(
            "Slint capacity snapshot differs from the benchmark window",
        ));
    }
    if !ui.get_live_chart_fits() {
        return Err(io::Error::other(
            "Slint capacity chart is outside the visible benchmark viewport",
        ));
    }
    let digest = pixel_digest(pixels.as_slice());
    Ok((
        serde_json::json!({
            "inputRows": trace.len(),
            "retainedRows": positions.len(),
            "oldestRetainedValue": first,
            "latestRetainedValue": latest,
            "visibleSnapshotVerified": true
        }),
        digest,
    ))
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

fn pixel_digest(pixels: &[slint::Rgba8Pixel]) -> u64 {
    pixels
        .iter()
        .step_by(1024)
        .fold(14_695_981_039_346_656_037, |hash, pixel| {
            [pixel.r, pixel.g, pixel.b, pixel.a]
                .into_iter()
                .fold(hash, |value, channel| {
                    value.wrapping_mul(1_099_511_628_211) ^ u64::from(channel)
                })
        })
}

fn benchmark_live_chart(ui: &PreviewWindow) -> io::Result<()> {
    const WARMUP_CYCLES: usize = 1;
    const MEASURED_CYCLES: usize = 5;

    let trace = shared_live_chart_trace()?;
    let source = EcuSource::Can11(0x7E8);
    let mut updates_ms = Vec::with_capacity(MEASURED_CYCLES * trace.len());
    let mut snapshots_ms = Vec::with_capacity(MEASURED_CYCLES * trace.len());
    let mut total_ms = Vec::with_capacity(MEASURED_CYCLES * trace.len());
    let mut visible_digests = std::collections::BTreeSet::new();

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
            ui.set_live_trends(super::native_ages::trends(chart.series));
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

            let render_started = Instant::now();
            let pixels = ui
                .window()
                .take_snapshot()
                .map_err(|error| io::Error::other(error.to_string()))?;
            let render_elapsed_ms = render_started.elapsed().as_secs_f64() * 1000.0;
            let size = ui.window().size();
            if pixels.width() != size.width
                || pixels.height() != size.height
                || pixels.as_slice().is_empty()
            {
                return Err(io::Error::other(
                    "Slint snapshot does not match the visible window",
                ));
            }

            if cycle >= WARMUP_CYCLES {
                updates_ms.push(update_elapsed_ms);
                snapshots_ms.push(render_elapsed_ms);
                total_ms.push(update_elapsed_ms + render_elapsed_ms);
                visible_digests.insert(pixel_digest(pixels.as_slice()));
            }
        }
    }
    let (capacity_verification, capacity_digest) = verify_live_chart_capacity(ui)?;
    visible_digests.insert(capacity_digest);
    if visible_digests.len() < 2 {
        return Err(io::Error::other(
            "The live chart did not change rendered pixels",
        ));
    }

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
    println!("{report}");
    Ok(())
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

fn capture(ui: &PreviewWindow, path: &Path) -> io::Result<()> {
    if ui.get_visual_evidence_import() && !ui.get_imported_panel_fits() {
        return Err(io::Error::other(
            "Imported connection controls require horizontal scrolling",
        ));
    }
    if ui.get_visual_evidence_catalogue_empty()
        && (ui.get_catalogue_rows().row_count() != 41
            || ui.get_catalogue_results().row_count() != 0
            || !ui.get_catalogue_review().searching)
    {
        return Err(io::Error::other("Expected filtered empty catalogue"));
    }
    if ui.get_visual_evidence_catalogue() && !ui.get_catalogue_panel_fits() {
        return Err(io::Error::other(
            "Catalogue controls or synthetic results outside the viewport",
        ));
    }
    if ui.get_visual_evidence_capture() && !ui.get_capture_panel_fits() {
        return Err(io::Error::other(format!(
            "Session recording exceeds the settings viewport (bottom at {} px)",
            ui.get_capture_bottom()
        )));
    }
    if ui.get_visual_evidence_frame() && !ui.get_frame_results_fit() {
        return Err(io::Error::other(
            "Frame results outside the expected viewport",
        ));
    }
    if ui.get_visual_evidence_import()
        && (!ui.get_migration_current()
            || ui.get_migration_top() < -1.
            || ui.get_migration_overflow() > 1.)
    {
        return Err(io::Error::other(format!(
            "Migration selection or saved units outside the viewport (offset {}, overflow {})",
            ui.get_migration_misalignment(),
            ui.get_migration_overflow(),
        )));
    }
    if ui.get_review_active() {
        ui.invoke_focus_review();
        if !ui.get_preference_review_fits() {
            return Err(io::Error::other(format!(
                "Preference review or confirmation exceeds the viewport (table overflow {} px, notice overflow {} px, reference overflow {} px)",
                ui.get_review_table_overflow(),
                ui.get_review_notice_overflow(),
                ui.get_review_reference_overflow(),
            )));
        }
    }
    if ui.get_live_trend_count() > 0 && !ui.get_live_chart_fits() {
        return Err(io::Error::other("Live chart outside the expected viewport"));
    }
    if !ui.get_recorded_history().positions.is_empty() && !ui.get_recorded_chart_fits() {
        return Err(io::Error::other(
            "Recorded chart outside the expected viewport",
        ));
    }
    if !ui.get_navigation_fits() {
        return Err(io::Error::other(
            "Navigation does not fit the visible panel",
        ));
    }
    if !ui.get_page_fits() {
        return Err(io::Error::other(
            "Page controls require horizontal scrolling",
        ));
    }
    if !ui.window().is_visible() {
        return Err(io::Error::other("visual evidence window is not visible"));
    }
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

// Mirror disconnected startup without opening preferences, ports or a worker.
fn prepare_workspace(ui: &PreviewWindow) {
    let sensors = super::diagnostic_view::synthetic_sensor_choices();
    super::refresh_workspace_choices(ui, &sensors, &[]);
    super::display_preferences::State::present_preview(ui);
    ui.set_demo_available(true);
    ui.set_demo_status_key(super::UiStatus::DemoStopped);
    ui.set_port_scan_available(true);
    ui.set_recording_import_available(true);
}

fn populate_demo(ui: &PreviewWindow) -> io::Result<()> {
    let mut demo = super::PreviewSession::default();
    let now = Instant::now();
    if !demo.start() {
        return Err(io::Error::other("Synthetic session did not start"));
    }
    let ticket = demo
        .request(now)
        .ok_or_else(|| io::Error::other("Synthetic sample unavailable"))?;
    if !demo.complete(ticket, super::session::Observation::Rpm(1726.0), now) {
        return Err(io::Error::other("Synthetic sample was not accepted"));
    }
    ui.set_demo_status_key(super::UiStatus::None);
    super::render_session(ui, &demo);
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
    ui.set_live_trends(super::native_ages::trends(chart.series));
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
    use obdium::isotp::CanId;
    use obdium::replay::{
        RecordedLiveOutcome, RecordedLiveRead, RecordedLiveReply, RecordedLiveValue,
    };

    let pid = LivePid::VehicleSpeed;
    let mut history = super::recorded_trends::History::default();
    let mut rows = Vec::new();
    for (index, speed) in [
        Some(0_u8),
        Some(42),
        None,
        Some(31),
        Some(50),
        Some(24),
        None,
        Some(60),
    ]
    .into_iter()
    .enumerate()
    {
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
                    entry: index + 1,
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
    if !(1..=7).contains(&page)
        || !(0..=2).contains(&appearance)
        || !matches!((width, height), (960, 540) | (1024, 768) | (1440, 880))
        || !matches!(panels.as_str(), "open" | "closed")
        || !matches!(
            fixture.as_str(),
            "default"
                | "chart"
                | "recorded-chart"
                | "frame"
                | "console-response"
                | "capture-consent"
                | "capture-active"
                | "capture-unsaved"
                | "imported"
                | "preference-import"
                | "preference-restore"
                | "catalogue"
                | "catalogue-install"
                | "catalogue-empty"
                | "catalogue-save"
                | "catalogue-tauri"
        )
        || (fixture.starts_with("catalogue") && (page != 3 || panels != "open"))
        || (fixture.starts_with("preference-") && (page != 6 || panels != "open"))
        || (fixture == "console-response" && (page != 7 || panels != "open"))
        || (fixture.starts_with("capture-") && (page != 6 || panels != "open"))
        || (fixture == "imported" && (page != 6 || panels != "open"))
        || (fixture == "chart" && page != 1)
        || (fixture == "frame" && (page != 2 || panels != "closed"))
        || (fixture == "recorded-chart" && (page != 5 || panels != "closed"))
        || args.next().is_some()
    {
        return Err(io::Error::other("invalid visual evidence case").into());
    }
    let ui = PreviewWindow::new()?;
    super::configure_measurements(&ui);
    super::imported_connection::configure(&ui);
    apply_ui_language(&ui, language)?;
    prepare_workspace(&ui);
    let open = panels == "open";
    let chart_fixture = matches!(fixture.as_str(), "chart" | "recorded-chart");
    ui.invoke_prepare_visual_evidence(page, appearance, open, open, chart_fixture);
    // Show an explicitly identified synthetic sample only on the demo page.
    if page == 4 {
        populate_demo(&ui)?;
    }
    if fixture == "chart" {
        populate_chart(&ui)?;
    } else if fixture == "recorded-chart" {
        populate_recorded_chart(&ui)?;
    } else if fixture == "frame" {
        populate_frame(&ui)?;
    }
    if fixture.starts_with("catalogue") {
        ui.set_visual_evidence_catalogue(true);
        ui.set_visual_evidence_catalogue_empty(fixture == "catalogue-empty");
        super::vin_view::catalogue::synthetic::populate(&ui, fixture == "catalogue-install");
        if fixture == "catalogue-save" || fixture == "catalogue-tauri" {
            let count = ui.get_catalogue_match_count();
            if count != 8 || ui.get_catalogue_rows().row_count() != 41 {
                return Err(io::Error::other("expected a partial catalogue").into());
            }
            ui.set_profile_review(if fixture == "catalogue-save" {
                super::ProfileReview::WithoutVin
            } else {
                super::ProfileReview::Identified
            });
        }
    }
    if fixture == "console-response" {
        ui.set_visual_evidence_console(true);
        ui.set_console_code("010D".into());
        ui.set_console_reply_code("ATI".into());
        ui.set_console_adapter_name("Demo".into());
        ui.set_console_adapter_age("12".into());
        if !ui.get_console_other_response() || ui.get_console_available() {
            return Err(io::Error::other("Missing console response distinction").into());
        }
    }
    if fixture.starts_with("capture-") {
        ui.set_visual_evidence_capture(true);
        ui.set_port_scan_available(fixture == "capture-unsaved");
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
    if matches!(fixture.as_str(), "preference-import" | "preference-restore") {
        let candidate = super::imported_connection::synthetic_preferences()?;
        let overrides = super::preferences::display_units::DisplayUnits::from_indices(1, 1)
            .ok_or_else(|| io::Error::other("Invalid local display choices"))?;
        ui.set_preferences_import_available(true);
        ui.set_preferences_backup_available(true);
        ui.set_preference_review(super::preference_migration::impact(
            super::UnitPreferences::default(),
            &candidate,
            Some(overrides),
            fixture == "preference-restore",
        ));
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

#[cfg(all(test, feature = "test-support"))]
#[test]
fn captures_show_the_localized_choices_and_accepted_demo_without_an_adapter() {
    let ui = super::core_boundary_tests::headless_window();
    super::configure_measurements(&ui);
    for (lang, expected) in [
        (UiLanguage::English, "1726 rpm (synthetic)"),
        (UiLanguage::PortuguesePortugal, "1726 rpm (simulação)"),
    ] {
        apply_ui_language(&ui, lang).unwrap();
        prepare_workspace(&ui);
        assert!(ui.get_port_scan_available() && ui.get_recording_import_available());
        assert_eq!(ui.get_live_names().row_count(), 1);
        assert_eq!(
            ui.get_live_names().row_data(0).unwrap(),
            ui.get_live_pid_select_label()
        );
        assert_eq!(
            ui.get_recording_replay_names().row_count(),
            super::REPLAY_LIVE_PIDS.len() + 1
        );
        assert!(ui.get_sensor_names().row_count() > 1);
        assert_eq!(
            ui.get_sensor_names().row_data(0).unwrap(),
            ui.get_demo_sensor_select_label()
        );
        assert!(ui.get_unit_editable() && !ui.get_units_dirty());
        populate_demo(&ui).unwrap();
        assert!(ui.get_demo_active() && ui.get_sample_available());
        assert_eq!(ui.get_rpm_text(), expected);
        assert!(!ui.get_sample_identity().is_empty());
        assert!(ui.get_demo_live_rows().row_count() >= 2);
        assert_eq!(ui.get_demo_capability_rows().row_count(), 20);
        assert!(!ui.get_native_active() && !ui.get_live_read_available());
    }
}

#[cfg(all(test, feature = "test-support"))]
#[test]
fn compact_navigation_and_each_workspace_fit_with_both_panels_open() {
    let ui = super::core_boundary_tests::headless_window();
    super::configure_measurements(&ui);
    ui.window().set_size(LogicalSize::new(960., 540.));
    ui.show().unwrap();
    for lang in [UiLanguage::English, UiLanguage::PortuguesePortugal] {
        apply_ui_language(&ui, lang).unwrap();
        prepare_workspace(&ui);
        for page in 1..=7 {
            ui.invoke_prepare_visual_evidence(page, 1, true, true, false);
            slint::platform::update_timers_and_animations();
            ui.window().take_snapshot().unwrap();
            assert!(
                ui.get_navigation_fits(),
                "menu, {lang:?}, page {page}, extra width {} px, extra height {} px",
                ui.get_navigation_extra_width(),
                ui.get_navigation_extra_height()
            );
            assert!(ui.get_page_fits(), "content, {lang:?}, page {page}");
            // The offline timeline hides the adapter form until a session
            // requires it. Exercise both layouts, including the actual form.
            if page == 5 {
                ui.set_native_active(true);
                slint::platform::update_timers_and_animations();
                ui.window().take_snapshot().unwrap();
                assert!(ui.get_page_fits(), "connected recordings, {lang:?}");
            }
            assert!(
                ui.get_imported_panel_fits(),
                "connection, {lang:?}, page {page}"
            );
            ui.set_native_active(false);
        }
    }
    ui.hide().unwrap();
}

#[cfg(all(test, feature = "test-support"))]
#[test]
fn demo_status_tracks_pair_each_half_with_its_own_label() {
    let ui = super::core_boundary_tests::headless_window();
    super::configure_measurements(&ui);
    ui.show().unwrap();
    for (width, compact) in [(960., true), (1440., false)] {
        ui.window().set_size(LogicalSize::new(width, 880.));
        for (theme, valid, missing) in [
            (1, [0x16, 0x66, 0x75, 0xff], [0x87, 0x55, 0x1d, 0xff]),
            (2, [0x79, 0xca, 0xd2, 0xff], [0xf2, 0xbf, 0x75, 0xff]),
        ] {
            prepare_workspace(&ui);
            ui.invoke_prepare_visual_evidence(4, theme, true, true, false);
            populate_demo(&ui).unwrap();
            slint::platform::update_timers_and_animations();
            let frame = ui.window().take_snapshot().unwrap();
            let track = |ink: [u8; 4]| {
                frame
                    .as_bytes()
                    .as_chunks::<4>()
                    .0
                    .chunks_exact(frame.width() as usize)
                    .enumerate()
                    .find_map(|(y, row)| {
                        // Exclude the selected tab underline and the demo button.
                        let edge = if theme == 1 {
                            [0x63, 0x7c, 0x87, 255]
                        } else {
                            [0x82, 0x9a, 0xa4, 255]
                        };
                        let x = row[500..]
                            .windows(65)
                            .position(|run| run[0] == edge && run[1..].iter().all(|p| *p == ink))?
                            + 501;
                        let length = row[x..].iter().take_while(|p| **p == ink).count();
                        (length < 180).then_some((x, y, length))
                    })
                    .unwrap()
            };
            let (x, y, w) = track(valid);
            let (other_x, other_y, other_w) = track(missing);
            assert!(w.abs_diff(other_w) <= 2, "{width} {theme}: {w} {other_w}");
            if compact {
                assert!(x.abs_diff(other_x) <= 2 && other_y > y);
            } else {
                assert!(other_x > x + w && other_y.abs_diff(y) <= 2);
            }
        }
    }
    ui.hide().unwrap();
}

#[cfg(all(test, feature = "test-support"))]
#[test]
fn compact_demo_exposes_zero_and_no_reply_before_filters() {
    use slint::Model;
    let ui = super::core_boundary_tests::headless_window();
    super::configure_measurements(&ui);
    ui.window().set_size(LogicalSize::new(960., 540.));
    ui.show().unwrap();
    for lang in [UiLanguage::English, UiLanguage::PortuguesePortugal] {
        apply_ui_language(&ui, lang).unwrap();
        prepare_workspace(&ui);
        ui.invoke_prepare_visual_evidence(4, 1, true, true, false);
        populate_demo(&ui).unwrap();
        let readings = ui.get_demo_live_rows();
        assert_eq!(readings.row_count(), 2);
        assert!(ui
            .invoke_live_result_row_text(readings.row_data(0).unwrap())
            .contains("0 km/h"));
        assert_ne!(
            readings.row_data(0).unwrap().kind,
            readings.row_data(1).unwrap().kind
        );
        slint::platform::update_timers_and_animations();
        let frame = ui.window().take_snapshot().unwrap();
        // Two separate full-width reading backgrounds. The second one also
        // has a warning stripe. Ignore the narrow selectors and the sidebar.
        let mut rows = Vec::new();
        let mut height = 0;
        let mut caution = 0;
        for scan in frame.as_bytes().chunks_exact(frame.width() as usize * 4) {
            let pixels = &scan.as_chunks::<4>().0[500..];
            if pixels.iter().filter(|&&p| p == [255; 4]).count() > 225 {
                height += 1;
                if pixels
                    .windows(3)
                    .any(|p| p == [[0x87, 0x55, 0x1d, 0xff]; 3])
                {
                    caution += 1;
                }
            } else {
                if height >= 20 {
                    rows.push(caution >= 10);
                }
                height = 0;
                caution = 0;
            }
        }
        assert!(
            rows.windows(2).any(|pair| pair == [false, true]),
            "{lang:?}, complete reading rows {rows:?}"
        );
        assert!(ui.get_page_fits());
    }
    ui.hide().unwrap();
}

#[cfg(all(test, feature = "test-support"))]
#[test]
fn compact_console_exposes_the_first_code_without_scrolling() {
    let ui = super::core_boundary_tests::headless_window();
    super::configure_measurements(&ui);
    ui.window().set_size(LogicalSize::new(960., 540.));
    ui.show().unwrap();
    for lang in [UiLanguage::English, UiLanguage::PortuguesePortugal] {
        apply_ui_language(&ui, lang).unwrap();
        prepare_workspace(&ui);
        ui.invoke_prepare_visual_evidence(7, 1, true, true, false);
        ui.on_submit_console(|| panic!("opening the console must not send a command"));
        slint::platform::update_timers_and_animations();
        let frame = ui.window().take_snapshot().unwrap();
        // The text and rounded corners interrupt parts of the 64 px code
        // chip. Require both edges and enough height for the entire target.
        let chip = [0xca, 0xe7, 0xec, 0xff];
        let lines: Vec<_> = frame
            .as_bytes()
            .chunks_exact(frame.width() as usize * 4)
            .enumerate()
            .filter_map(|(y, scan)| {
                let pixels = &scan.as_chunks::<4>().0[500..];
                pixels
                    .split(|p| *p != chip)
                    .any(|run| (60..=64).contains(&run.len()))
                    .then_some(y)
            })
            .collect();
        assert!(
            lines.len() > 4
                && lines
                    .iter()
                    .any(|&line| (22..=28).contains(&(line - lines[0]))),
            "{lang:?}, chip scan lines {lines:?}"
        );
        assert!(ui.get_page_fits());
    }
    ui.hide().unwrap();
}

#[cfg(all(test, feature = "test-support"))]
#[test]
fn short_screen_reveals_the_connection_action_without_touching_an_adapter() {
    use super::UiStatus;
    let ui = super::core_boundary_tests::headless_window();
    ui.window().set_size(LogicalSize::new(960., 540.));
    ui.show().unwrap();
    let check = |lang, step| {
        slint::platform::update_timers_and_animations();
        ui.window().take_snapshot().unwrap();
        assert!(ui.get_imported_panel_fits(), "{lang:?}, {step}");
        let overflow = ui.get_connection_action_overflow();
        assert!(
            ui.get_connection_action_visible(),
            "{lang:?}, {step}, {overflow} px overflow"
        );
    };
    for lang in [UiLanguage::English, UiLanguage::PortuguesePortugal] {
        apply_ui_language(&ui, lang).unwrap();
        prepare_workspace(&ui);
        ui.invoke_prepare_visual_evidence(1, 1, true, true, false);
        ui.set_probe_available(false);
        ui.set_native_active(false);
        ui.set_connection_ready(false);
        ui.set_selection_status_key(UiStatus::SelectionNone);
        ui.set_selection_host("".into());
        ui.set_port_status_key(UiStatus::PortNotScanned);
        ui.set_port_index(-1);
        check(lang, "startup");
        ui.set_port_names(ModelRc::new(VecModel::from(vec!["COM4".into()])));
        ui.set_port_count(1);
        ui.set_port_status_key(UiStatus::PortScanComplete);
        ui.set_selection_available(true);
        ui.set_port_index(0);
        ui.set_selection_status_key(UiStatus::SelectionChanged);
        check(lang, "choose");
        ui.set_selection_status_key(UiStatus::SelectionValidated);
        ui.set_selection_protocol(0);
        ui.set_selection_host("COM4 · 38400 Bd".into());
        ui.set_connection_ready(true);
        check(lang, "connect");
        assert!(ui.get_selection_detail().contains("38400 Bd"));
        ui.set_native_active(true);
        ui.set_probe_available(true);
        ui.set_connection_ready(false);
        ui.set_selection_available(false);
        check(lang, "probe");
    }
    ui.hide().unwrap();
}

#[cfg(all(test, feature = "test-support"))]
#[test]
fn short_screen_keeps_the_whole_historical_result_and_the_complete_trace() {
    let ui = super::core_boundary_tests::headless_window();
    super::configure_measurements(&ui);
    ui.window().set_size(LogicalSize::new(960., 540.));
    ui.show().unwrap();
    for lang in [UiLanguage::English, UiLanguage::PortuguesePortugal] {
        apply_ui_language(&ui, lang).unwrap();
        prepare_workspace(&ui);
        for (page, fixture) in [(2, "frame"), (1, "chart"), (5, "recorded-chart")] {
            ui.invoke_prepare_visual_evidence(page, 1, false, false, page != 2);
            if page == 2 {
                populate_frame(&ui).unwrap();
                assert_eq!(ui.get_visible_native_frames().row_count(), 6);
                assert_eq!(ui.get_flagged_native().row_count(), 1);
            } else if page == 5 {
                populate_recorded_chart(&ui).unwrap();
                assert_eq!(ui.get_recorded_history().positions, "8");
                assert_eq!(ui.get_recorded_history().charts.row_count(), 1);
            } else {
                populate_chart(&ui).unwrap();
                assert_eq!(ui.get_live_trend_count(), 1);
            }
            slint::platform::update_timers_and_animations();
            ui.window().take_snapshot().unwrap();
            position_evidence(&ui, fixture);
            ui.window().take_snapshot().unwrap();
            assert!(ui.get_page_fits(), "{fixture}, {lang:?}");
            if page == 2 {
                assert!(ui.get_frame_results_fit(), "historical rows, {lang:?}");
            } else if page == 5 {
                assert!(
                    ui.get_recorded_chart_fits(),
                    "recorded trace, {lang:?}, {} px overflow",
                    ui.get_recorded_chart_extra_height()
                );
            } else {
                assert!(ui.get_live_chart_fits(), "live trace, {lang:?}");
            }
        }
    }
    ui.hide().unwrap();
}
