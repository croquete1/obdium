use super::*;
use crate::{session_recording, ReportStatus, WatchFormat};
use std::fs;
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::mpsc::sync_channel;
use std::time::Duration;

impl Fixture {
    pub(super) fn simulated(steps: u64) -> Self {
        let (session, worker, _) = new_failure_session();
        let fixture = Self::new(setup(session), worker);
        fixture.ui.set_demo_active(true);
        assert!(fixture.demo.borrow_mut().start());
        let start = fixture.clock.get();
        fixture.controller.tick(&fixture.ui, start, true);
        let panel = fixture.ui.global::<WatchPanel>();
        panel.invoke_control(WatchAction::All, 0, 0);
        panel.invoke_control(WatchAction::Start, 0, 0);
        for i in 0..steps {
            fixture.clock.set(start + Duration::from_secs(i * 2));
            fixture
                .controller
                .tick(&fixture.ui, fixture.clock.get(), false);
        }
        panel.invoke_control(WatchAction::Pause, 0, 0);
        assert_eq!(panel.get_completed(), (6 * steps).to_string().as_str());
        fixture
    }

    fn target(&self, path: Option<PathBuf>) {
        let now = Rc::clone(&self.clock);
        let simulated = self.demo.borrow().is_active();
        self.controller.use_test_picker(
            &self.ui,
            move || now.get(),
            move |_, _, demo| {
                assert_eq!(demo, simulated);
                let path = path.clone();
                move || path
            },
        );
    }

    fn finish(&self, expected: ReportStatus) {
        assert_eq!(self.ui.get_monitor_export_status(), ReportStatus::Choosing);
        assert!(self.export.borrow().busy());
        let outcome = self.export.borrow_mut().outcome_for_test();
        session_recording::finish(&self.ui, &mut self.session.borrow_mut(), outcome);
        self.controller.tick(&self.ui, self.clock.get(), false);
        assert_eq!(self.ui.get_monitor_export_status(), expected);
        assert_eq!(self.ui.get_report_status(), ReportStatus::Idle);
        assert_eq!(self.ui.get_capture_save_status(), ReportStatus::Idle);
        assert!(!self.export.borrow().busy());
        assert!(!self.ui.global::<WatchPanel>().get_busy());
    }

    pub(super) fn save(&self, path: PathBuf, format: WatchFormat, visible: bool) -> Vec<u8> {
        self.target(Some(path.clone()));
        let panel = self.ui.global::<WatchPanel>();
        assert!(panel.get_export_available());
        panel.invoke_save(format, visible);
        self.finish(ReportStatus::Saved);
        assert_eq!(
            self.ui.get_monitor_export_message(),
            "Exportação do monitor guardada e verificada."
        );
        let bytes = fs::read(&path).unwrap();
        fs::remove_file(path).unwrap();
        bytes
    }
}

pub(super) fn directory(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("obdium-monitor-{name}-{}", std::process::id()));
    fs::create_dir(&path).unwrap();
    path
}

#[test]
fn files_preserve_origin_gaps_and_zeros_even_with_a_filtered_page() {
    let fixture = Fixture::simulated(7);
    let dir = directory("formats");
    let panel = fixture.ui.global::<WatchPanel>();
    panel.invoke_control(WatchAction::Filter, 2, 0);
    assert_eq!(panel.get_traces().row_count(), 1);
    let json = fixture.save(dir.join("all.json"), WatchFormat::Json, false);
    let data: serde_json::Value = serde_json::from_slice(&json).unwrap();
    assert_eq!(data["schema"], "obdium.monitor.v1");
    assert_eq!(data["origin"], "simulated");
    assert_eq!(data["scope"], "retained");
    assert_eq!(data["series"].as_array().unwrap().len(), 7);
    assert_eq!(data["completed_reads_in_run"], 42);
    assert!(data["selected_utc"].as_str().unwrap().ends_with('Z'));
    let rpm = &data["series"][0];
    assert_eq!(rpm["pid"], "010C");
    assert_eq!(rpm["samples"][0]["age_ns"], 12_000_000_000u64);
    assert_eq!(rpm["samples"][0]["value"], 810.25);
    assert_eq!(rpm["samples"][6]["age_ns"], 0);
    assert_eq!(rpm["samples"][6]["value"], 2320.25);
    assert_eq!(data["series"][1]["samples"][0]["value"], 0.0);
    let missing = &data["series"][2];
    assert_eq!(missing["ecu"], "CAN 7E9");
    assert_eq!(missing["latest_status"], "missing");
    assert_eq!(missing["last_read_age_ns"], 0);
    assert_eq!(missing["samples"].as_array().unwrap().len(), 6);
    assert_eq!(missing["samples"][5]["gap_after"], true);

    let csv =
        String::from_utf8(fixture.save(dir.join("página.CSV"), WatchFormat::Csv, true)).unwrap();
    assert!(csv.ends_with("\r\n"));
    assert_eq!(csv.lines().count(), 8);
    assert!(csv.lines().all(|l| l.split(',').count() == 13));
    assert!(!csv.contains("CAN 7E8"));
    assert!(csv.contains(
        "\"chart\",42,\"PID 010D\",\"CAN 7E9\",\"km/h\",2,12000000000,\"observed\",0,false\r\n"
    ));
    assert!(csv.ends_with("2,0,\"missing\",,\r\n"));

    let log =
        String::from_utf8(fixture.save(dir.join("scope.txt"), WatchFormat::Txt, true)).unwrap();
    assert!(log.starts_with("obdium.monitor.v1 · simulated · chart\n"));
    assert!(log.contains(
        "age_ns=2000000000 | CAN 7E9 | PID 010D | target=2s | observed 39 km/h | gap_after\n"
    ));
    assert!(log.ends_with("age_ns=0 | CAN 7E9 | PID 010D | target=2s | missing | unit=km/h\n"));
    assert_eq!(fixture.worker.borrow().submitted_requests, 0);
    fs::remove_dir(dir).unwrap();
}

#[test]
fn a_paused_chart_exports_only_the_selected_window_and_isolated_signal() {
    let f = Fixture::simulated(75);
    let root = directory("scope");
    let panel = f.ui.global::<WatchPanel>();
    panel.invoke_control(WatchAction::Mode, 1, 0);
    panel.invoke_control(WatchAction::Isolate, 2, 0);
    panel.invoke_control(WatchAction::Window, 0, 0);
    let file = f.save(root.join("selected.json"), WatchFormat::Json, true);
    let data: serde_json::Value = serde_json::from_slice(&file).unwrap();
    assert_eq!(data["series"].as_array().unwrap().len(), 1);
    assert_eq!(data["series"][0]["pid"], "010D");
    assert_eq!(data["series"][0]["ecu"], "CAN 7E8");
    let samples = data["series"][0]["samples"].as_array().unwrap();
    assert_eq!(samples.len(), 15);
    assert_eq!(samples[0]["age_ns"], 28_000_000_000u64);
    assert_eq!(samples[14]["age_ns"], 0);
    let all = f.save(root.join("all.json"), WatchFormat::Json, false);
    let data: serde_json::Value = serde_json::from_slice(&all).unwrap();
    assert!(data["series"]
        .as_array()
        .unwrap()
        .iter()
        .all(|s| s["samples"].as_array().unwrap().len() == 60));
    fs::remove_dir(root).unwrap();
}

#[test]
fn expanded_panel_and_distribution_export_only_the_requested_ecu() {
    let f = Fixture::simulated(29);
    let root = directory("expanded-panel");
    let panel = f.ui.global::<WatchPanel>();
    for mode in [0, 2] {
        panel.invoke_control(WatchAction::Mode, mode, 0);
        panel.invoke_control(WatchAction::Detail, 3, 0);
        assert_eq!(panel.get_isolated(), 3);
        for invalid in [-1, 5, i32::MAX] {
            panel.invoke_control(WatchAction::Detail, invalid, 0);
        }
        panel.invoke_control(WatchAction::Isolate, 0, 0);
        assert_eq!(panel.get_isolated(), 3);
        let json = f.save(
            root.join(format!("third-{mode}.json")),
            WatchFormat::Json,
            true,
        );
        let doc: serde_json::Value = serde_json::from_slice(&json).unwrap();
        let series = doc["series"].as_array().unwrap();
        assert_eq!(series.len(), 1);
        assert_eq!(series[0]["pid"], "010D");
        assert_eq!(series[0]["ecu"], "CAN 7E9");
        assert_eq!(series[0]["samples"].as_array().unwrap().len(), 27);
        let png = f.save(
            root.join(format!("third-{mode}.png")),
            WatchFormat::Png,
            false,
        );
        let info = png::Decoder::new(Cursor::new(&png)).read_info().unwrap();
        assert_eq!(info.info().height, 714 + 192);
        panel.invoke_control(WatchAction::Detail, 0, 0);
        assert_eq!(panel.get_isolated(), 0);
        let grid = f.save(
            root.join(format!("grid-{mode}.json")),
            WatchFormat::Json,
            true,
        );
        let doc: serde_json::Value = serde_json::from_slice(&grid).unwrap();
        assert_eq!(doc["series"].as_array().unwrap().len(), 4);
    }
    panel.invoke_control(WatchAction::Detail, 2, 0);
    panel.invoke_control(WatchAction::Next, 0, 0);
    assert_eq!(panel.get_isolated(), 0);
    assert_eq!(panel.get_page(), 1);
    assert_eq!(f.worker.borrow().submitted_requests, 0);
    fs::remove_dir(root).unwrap();
}

#[test]
fn selecting_a_slot_pauses_the_live_plot_without_turning_gaps_into_readings() {
    let f = Fixture::simulated(29);
    let panel = f.ui.global::<WatchPanel>();
    panel.invoke_control(WatchAction::Resume, 0, 0);
    assert_eq!(panel.get_state(), WatchState::Running);
    panel.invoke_control(WatchAction::Detail, 3, 0);
    // Resuming marks a deliberate interruption after the last reading.
    assert_eq!(panel.get_max_cursor(), 29);
    for invalid in [i32::MIN, -1, 30, i32::MAX] {
        panel.invoke_control(WatchAction::SampleAt, invalid, 0);
    }
    assert_eq!(panel.get_state(), WatchState::Running);
    assert_eq!(panel.get_cursor(), 0);
    panel.invoke_control(WatchAction::SampleAt, 23, 0);
    assert_eq!(panel.get_state(), WatchState::Paused);
    assert_eq!(panel.get_cursor(), 23);
    let third = || panel.get_traces().row_data(2).unwrap();
    assert!(third().cursor.is_empty());
    assert!(!third().marks.cursor_present);
    panel.invoke_control(WatchAction::Cursor, 1, 0);
    assert_eq!(third().cursor, "39");
    assert!(third().marks.cursor_present);
    panel.invoke_control(WatchAction::Detail, 0, 0);
    assert_eq!(panel.get_cursor(), 24);
    assert_eq!(third().cursor, "39");
    panel.invoke_control(WatchAction::Detail, 3, 0);
    assert_eq!(panel.get_cursor(), 24);
    panel.invoke_control(WatchAction::Resume, 0, 0);
    assert_eq!(panel.get_cursor(), 0);
    panel.invoke_control(WatchAction::SampleAt, 0, 0);
    assert_eq!(panel.get_state(), WatchState::Paused);
    assert!(!third().marks.cursor_present);
    panel.invoke_control(WatchAction::Resume, 0, 0);
    panel.invoke_control(WatchAction::Mode, 2, 0);
    panel.invoke_control(WatchAction::SampleAt, 3, 0);
    assert_eq!(panel.get_state(), WatchState::Running);
    assert_eq!(panel.get_cursor(), 0);
    panel.invoke_control(WatchAction::Cursor, 1, 0);
    assert_eq!(panel.get_state(), WatchState::Paused);
    assert_ne!(third().cursor_bin, 0);
    panel.invoke_control(WatchAction::Resume, 0, 0);
    panel.invoke_control(WatchAction::HistoryAt, 30, 0);
    assert_eq!(panel.get_state(), WatchState::Running);
    panel.invoke_control(WatchAction::HistoryAt, 3, 0);
    assert_eq!(panel.get_state(), WatchState::Paused);
    assert_eq!(panel.get_cursor(), 3);
    assert_eq!(f.worker.borrow().submitted_requests, 0);
}

#[test]
fn portable_chart_is_a_real_png_rendered_by_the_plot_components() {
    let f = Fixture::simulated(28);
    let root = directory("png");
    let panel = f.ui.global::<WatchPanel>();
    let mut previous = Vec::new();
    for mode in [0, 1, 2] {
        panel.invoke_control(WatchAction::Mode, mode, 0);
        let bytes = f.save(root.join("page.png"), WatchFormat::Png, false);
        assert_ne!(bytes, previous);
        let mut reader = png::Decoder::new(Cursor::new(&bytes)).read_info().unwrap();
        assert_eq!(reader.info().width, 1560);
        assert_eq!(
            reader.info().height,
            if mode == 1 { 738 + 632 } else { 714 + 456 }
        );
        let metadata = &reader.info().uncompressed_latin1_text;
        assert!(metadata
            .iter()
            .any(|c| c.keyword == "Origin" && c.text == "simulated"));
        assert!(metadata
            .iter()
            .any(|c| c.keyword == "SelectedUTC" && c.text.ends_with('Z')));
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        let frame = reader.next_frame(&mut pixels).unwrap();
        assert_eq!(frame.color_type, png::ColorType::Rgba);
        let ink = pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|pixel| **pixel == [0x16, 0x66, 0x75, 0xff])
            .count();
        assert!(
            ink > 300,
            "no plotted values for mode {mode} ({ink} accent pixels)"
        );
        let page_height = if mode == 1 { 738 } else { 714 };
        let rows = if mode == 1 { 6 } else { 4 };
        let scan = |y: usize| &pixels[y * 1560 * 4..(y + 1) * 1560 * 4];
        // The caption must never be painted on top of the new header.
        for y in page_height + 48..page_height + 88 {
            assert!(!scan(y)
                .as_chunks::<4>()
                .0
                .contains(&[0x25, 0x32, 0x3a, 0xff]));
        }
        let mut saw_gap = false;
        for row in 0..rows {
            let y = page_height + 88 + row * 88;
            // Engine speed rises, then falls. Each bar starts on its
            // own side of the zero line even in the overlay export.
            if row == 0 {
                let up = scan(y + 59).as_chunks::<4>().0;
                let down = scan(y + 65).as_chunks::<4>().0;
                assert!(up[255..1524].contains(&[0x16, 0x66, 0x75, 0xff]));
                assert!(down[255..1524].contains(&[0x87, 0x55, 0x1d, 0xff]));
            }
            let underline = scan(y + 33).as_chunks::<4>().0;
            let marks = scan(y + 20).as_chunks::<4>().0;
            // The strip ends at 1560 - 24 outer margin - 12 cell padding.
            // Count real reading centres under the line, independent of raster rounding.
            let mut selected = Vec::new();
            for slot in 0..28 {
                let x = 1098 + (2 * slot + 1) * 426 / 56;
                if underline[x] == [0x25, 0x32, 0x3a, 0xff] {
                    assert_eq!(marks[x], [0x16, 0x66, 0x75, 0xff]);
                    selected.push(slot);
                }
            }
            assert_eq!(selected.len(), 2, "mode {mode} row {row}");
            assert_eq!(selected[1], selected[0] + 1);
            let strip = &marks[1100..1524];
            assert!(strip.contains(&[0x16, 0x66, 0x75, 0xff]));
            let tall = scan(y + 10).as_chunks::<4>().0;
            assert!(!tall[1100..1524].contains(&[0x16, 0x66, 0x75, 0xff]));
            saw_gap |= tall[1100..1524].contains(&[0x87, 0x55, 0x1d, 0xff]);
        }
        assert!(saw_gap, "the demo contains a missing response");
        previous = bytes;
        assert_eq!(f.ui.get_language_index(), 1);
    }
    fs::remove_dir(root).unwrap();
}

#[test]
fn paused_native_export_preserves_partial_answers_without_reissuing_a_single_read() {
    let (inputs, worker) = probe("7E8 06 41 00 00 08 00 00\r7E9 06 41 00 00 08 00 00");
    let f = Fixture::new(inputs, worker);
    let root = directory("native");
    let panel = f.ui.global::<WatchPanel>();
    f.controller.tick(&f.ui, f.clock.get(), true);
    panel.invoke_control(WatchAction::All, 0, 0);
    panel.invoke_control(WatchAction::Start, 0, 0);
    f.controller.tick(&f.ui, f.clock.get(), false);
    assert!(panel.get_pending());
    let file = root.join("readings.json");
    f.target(Some(file.clone()));
    panel.set_export_available(true);
    panel.invoke_save(WatchFormat::Json, false);
    assert_eq!(f.ui.get_monitor_export_status(), ReportStatus::Expired);
    assert!(!f.export.borrow().busy());
    assert!(!file.exists());
    queue_session_result(
        &f.worker,
        DiagnosticResult::Live(Ok(diagnostic_view::synthetic_diagnostic_preview())),
    );
    assert!(f.session.borrow_mut().poll());
    f.clock.set(Instant::now());
    f.controller.tick(&f.ui, f.clock.get(), true);
    panel.invoke_control(WatchAction::Pause, 0, 0);
    let bytes = f.save(file.clone(), WatchFormat::Json, false);
    let data: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(data["origin"], "diagnostic_session");
    assert_eq!(data["series"][0]["samples"][0]["value"], 0.0);
    assert_eq!(data["series"][0]["latest_status"], "observed");
    assert!(data["series"][0]["last_read_latency_ns"].is_number());
    assert_eq!(data["series"][1]["ecu"], "CAN 7E9");
    assert_eq!(data["series"][1]["latest_status"], "missing");
    assert_eq!(data["series"][1]["samples"], serde_json::json!([]));
    assert_eq!(
        data["series"][0]["last_read_age_ns"],
        data["series"][1]["last_read_age_ns"]
    );
    for key in ["payload", "vin", "port", "request", "adapter", "path", "id"] {
        assert!(!String::from_utf8_lossy(&bytes).contains(&format!("\"{key}\"")));
    }
    assert_eq!(f.worker.borrow().submitted_requests, 3);
    panel.invoke_control(WatchAction::Filter, 2, 0);
    assert!(!panel.get_chart_available());
    panel.invoke_save(WatchFormat::Png, false);
    assert!(!f.export.borrow().busy());
    assert_eq!(f.ui.get_monitor_export_status(), ReportStatus::Expired);
    let (entered, wait) = sync_channel(1);
    let (release, receiver) = sync_channel(1);
    let once = RefCell::new(Some((entered, receiver, file.clone())));
    f.controller
        .use_test_picker(&f.ui, Instant::now, move |_, format, simulated| {
            assert!(!simulated);
            assert_eq!(format, WatchFormat::Json);
            let (entered, delay, path) = once.borrow_mut().take().unwrap();
            move || {
                entered.send(()).unwrap();
                delay.recv_timeout(Duration::from_secs(10)).unwrap();
                Some(path)
            }
        });
    panel.invoke_save(WatchFormat::Json, false);
    wait.recv_timeout(Duration::from_secs(10)).unwrap();
    panel.invoke_save(WatchFormat::Json, false);
    panel.invoke_control(WatchAction::Resume, 0, 0);
    assert_eq!(panel.get_state(), WatchState::Paused);
    assert_eq!(f.worker.borrow().submitted_requests, 3);
    f.session.borrow_mut().disconnect().unwrap();
    release.send(()).unwrap();
    f.finish(ReportStatus::Expired);
    assert!(!file.exists());
    assert_eq!(f.worker.borrow().submitted_requests, 4);
    fs::remove_dir(root).unwrap();
}

#[test]
fn stop_preserves_data_but_cancel_wrong_extension_and_existing_file_never_claim_success() {
    let f = Fixture::simulated(2);
    let root = directory("picker");
    let panel = f.ui.global::<WatchPanel>();
    panel.invoke_control(WatchAction::Stop, 0, 0);
    let file = root.join("readings.json");
    fs::write(&file, b"retained").unwrap();
    for (path, status) in [
        (None, ReportStatus::Cancelled),
        (Some(root.join("wrong.csv")), ReportStatus::Invalid),
        (Some(file.clone()), ReportStatus::Occupied),
    ] {
        f.target(path);
        panel.invoke_save(WatchFormat::Json, false);
        f.finish(status);
        assert!(!f.ui.get_monitor_export_message().is_empty());
        assert_eq!(fs::read(&file).unwrap(), b"retained");
        assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
    }
    fs::remove_file(file).unwrap();
    let bytes = f.save(root.join("again.json"), WatchFormat::Json, false);
    assert!(bytes.windows(9).any(|s| s == b"simulated"));
    apply_ui_language(&f.ui, UiLanguage::English).unwrap();
    assert_eq!(
        f.ui.get_monitor_export_message(),
        "Monitor export saved and verified."
    );
    panel.invoke_control(WatchAction::Reset, 0, 0);
    assert_eq!(f.ui.get_monitor_export_status(), ReportStatus::Idle);
    fs::remove_dir(root).unwrap();
}

#[test]
fn ending_and_restarting_the_demo_while_choosing_rejects_the_snapshot() {
    let f = Fixture::simulated(2);
    let root = directory("restart");
    let file = root.join("series.csv");
    let panel = f.ui.global::<WatchPanel>();
    let (entered, wait) = sync_channel(1);
    let (release, ready) = sync_channel(1);
    let once = RefCell::new(Some((entered, ready, file.clone())));
    let now = f.clock.get();
    f.controller.use_test_picker(
        &f.ui,
        move || now,
        move |_, _, simulated| {
            assert!(simulated);
            let (entered, ready, file) = once.borrow_mut().take().unwrap();
            move || {
                entered.send(()).unwrap();
                ready.recv_timeout(Duration::from_secs(10)).unwrap();
                Some(file)
            }
        },
    );
    panel.invoke_save(WatchFormat::Csv, false);
    wait.recv_timeout(Duration::from_secs(10)).unwrap();
    assert!(f.demo.borrow_mut().start());
    release.send(()).unwrap();
    f.finish(ReportStatus::Expired);
    assert!(!file.exists());
    assert_eq!(panel.get_state(), WatchState::Idle);
    assert_eq!(f.worker.borrow().submitted_requests, 0);
    fs::remove_dir(root).unwrap();
}

#[test]
fn keyboard_saves_filtered_data_from_the_paused_native_window() {
    use slint::platform::{Key, WindowEvent};
    let f = Fixture::simulated(18);
    let ui = &f.ui;
    let panel = ui.global::<WatchPanel>();
    let root = directory("keyboard");
    let file = root.join("keyboard.csv");
    f.target(Some(file.clone()));
    ui.set_monitor_open(false);
    ui.window().set_size(slint::LogicalSize::new(960., 540.));
    ui.show().unwrap();
    ui.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    ui.set_monitor_open(true);
    f.controller.tick(ui, f.clock.get(), true);
    panel.invoke_control(WatchAction::Filter, 2, 0);
    let press = |text| press_key(ui, text);
    slint::platform::update_timers_and_animations();
    // Single read → Resume → Stop → Format → Current chart only.
    for _ in 0..4 {
        press(Key::Tab.into());
    }
    press(" ".into());
    press(Key::Tab.into());
    press(" ".into());
    f.finish(ReportStatus::Saved);
    let csv = fs::read_to_string(&file).unwrap();
    assert!(csv.contains("\"chart\",108,\"PID 010D\",\"CAN 7E9\""));
    assert!(!csv.contains("CAN 7E8"));
    assert_eq!(f.worker.borrow().submitted_requests, 0);
    ui.hide().unwrap();
    fs::remove_file(file).unwrap();
    fs::remove_dir(root).unwrap();
}

#[test]
fn offline_monitor_never_announces_an_inflight_vehicle_request() {
    let f = Fixture::simulated(2);
    let panel = f.ui.global::<WatchPanel>();
    assert_eq!(panel.get_state(), WatchState::Paused);
    assert!(!panel.get_pending());
    assert_eq!(panel.get_notice(), "Em pausa");
    panel.invoke_control(WatchAction::Stop, 0, 0);
    assert_eq!(panel.get_state(), WatchState::Stopped);
    assert_eq!(panel.get_notice(), "Monitorização parada");
    apply_ui_language(&f.ui, UiLanguage::English).unwrap();
    assert_eq!(panel.get_notice(), "Stopped");
    assert_eq!(f.worker.borrow().submitted_requests, 0);
}

#[test]
fn offline_summary_releases_the_sidebar_on_every_real_session_or_cleanup_state() {
    let f = Fixture::simulated(2);
    let ui = &f.ui;
    assert!(ui.get_offline_monitor());
    assert!(ui.get_show_monitor_summary());
    ui.set_native_active(true);
    assert!(!ui.get_offline_monitor());
    ui.set_native_active(false);
    ui.set_cancel_available(true);
    assert!(!ui.get_offline_monitor());
    ui.set_cancel_available(false);
    ui.set_disconnect_available(true);
    assert!(!ui.get_offline_monitor());
    ui.set_disconnect_available(false);
    ui.set_cleanup_phase(CleanupPhase::Disconnecting);
    assert!(!ui.get_offline_monitor());
    ui.set_cleanup_phase(CleanupPhase::None);
    ui.set_native_status_key(UiStatus::NativeFailureDisconnected);
    assert!(!ui.get_offline_monitor());
    ui.set_native_status_key(UiStatus::NativeDisconnected);
    assert!(ui.get_show_monitor_summary());
    ui.set_monitor_open(false);
    assert!(!ui.get_offline_monitor());
    assert!(!ui.get_show_monitor_summary());
    assert_eq!(f.worker.borrow().submitted_requests, 0);
}

#[test]
fn switching_panel_shapes_keeps_the_expanded_source_and_the_missing_reply() {
    let f = Fixture::simulated(29);
    let panel = f.ui.global::<WatchPanel>();
    let action = |kind, value| panel.invoke_control(kind, value, 0);
    let third = || panel.get_traces().row_data(2).unwrap();

    action(WatchAction::Detail, 3);
    action(WatchAction::SampleAt, 22);
    assert!(third().cursor.is_empty());
    action(WatchAction::Mode, 2);
    assert_eq!(panel.get_isolated(), 3);
    assert_eq!(panel.get_cursor(), 22);
    assert!(third().cursor.is_empty());
    assert_eq!(third().cursor_bin, 0);
    action(WatchAction::Cursor, 1);
    assert_eq!(third().cursor, "39");
    assert_ne!(third().cursor_bin, 0);
    action(WatchAction::Mode, 0);
    assert_eq!(panel.get_cursor(), 23);
    assert_eq!(third().cursor, "39");
    assert!(third().marks.cursor_present);
    assert_eq!(panel.get_state(), WatchState::Paused);
    action(WatchAction::Next, 0);
    action(WatchAction::Detail, 1);
    action(WatchAction::Cursor, 1);
    let row = || panel.get_traces().row_data(0).unwrap();
    let before = row();
    action(WatchAction::Mode, 2);
    assert_eq!(panel.get_page(), 1);
    assert_eq!(panel.get_cursor(), 1);
    assert_eq!(panel.get_isolated(), 1);
    assert_eq!(row().source, before.source);
    assert_eq!(row().code, before.code);
    assert_eq!(row().cursor, before.cursor);

    // Time comparison has a different axis and a different page size.
    action(WatchAction::Mode, 1);
    assert_eq!(panel.get_page(), 0);
    assert_eq!(panel.get_isolated(), 0);
    assert_eq!(panel.get_cursor(), 0);
    action(WatchAction::Cursor, 1);
    assert_ne!(panel.get_cursor(), 0);
    action(WatchAction::Mode, 2);
    assert_eq!(panel.get_cursor(), 0);
    assert_eq!(f.worker.borrow().submitted_requests, 0);
}
