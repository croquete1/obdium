//! Isolated, opt-in window capture: no runtime paths, services or vehicle access.
use super::{apply_ui_language, PreviewWindow, UiLanguage};
use obdium::live_data::{EcuLiveReading, LivePid, LiveRead};
use obdium::live_history::LiveHistory;
use obdium::pid_support::EcuSource;
use obdium::scalar::{Scalar, Unit, UnitPreferences};
use slint::{ComponentHandle, LogicalSize, ModelRc, Timer, VecModel};
use std::cell::RefCell;
use std::ffi::OsString;
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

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
        || !matches!((width, height), (960, 540) | (1440, 880))
        || !matches!(panels.as_str(), "open" | "closed")
        || !matches!(
            fixture.as_str(),
            "default"
                | "chart"
                | "recorded-chart"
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
    super::vehicle_frame::refresh_choices(&ui);
    ui.set_demo_available(true);
    ui.set_demo_status_key(super::UiStatus::DemoStopped);
    let open = panels == "open";
    let chart_fixture = matches!(fixture.as_str(), "chart" | "recorded-chart");
    ui.invoke_prepare_visual_evidence(page, appearance, open, open, chart_fixture);
    // Show an explicitly identified synthetic sample only on the demo page.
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
    let result = Rc::new(RefCell::new(None));
    let completed = Rc::clone(&result);
    let weak = ui.as_weak();
    Timer::single_shot(Duration::from_millis(300), move || {
        let capture_result = weak
            .upgrade()
            .ok_or_else(|| io::Error::other("visual evidence window was dropped"))
            .and_then(|ui| capture(&ui, &path));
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
