use super::*;

#[test]
fn connected_timeline_reserves_the_compact_view_for_file_readings() {
    use crate::{CapturePhase, CleanupPhase, UiStatus};
    let f = Fixture::new();
    let ui = &f.ui;
    let panel = ui.global::<PlaybackPanel>();
    ui.set_native_active(true);
    ui.set_native_status_key(UiStatus::NativeConnectedNeedsProbe);
    ui.set_disconnect_available(true);
    // Without a recording the ordinary session is still present.
    assert!(!ui.get_offline_playback());
    assert!(ui.get_workbench_connection_open());
    panel.invoke_request(PlaybackAction::Example, 0);
    panel.invoke_request(PlaybackAction::Seek, 7500);
    assert_eq!(panel.get_elapsed(), "00:42.000");
    assert_eq!(panel.get_plot().traces.row_count(), 4);
    assert!(ui.get_disconnect_available() && !ui.get_cancel_available());
    assert!(!ui.get_offline_playback());
    assert!(
        !ui.get_workbench_connection_open(),
        "A disabled connection form takes the space needed for the file readings"
    );
    for status in [
        UiStatus::NativeProbeComplete,
        UiStatus::NativeReadComplete,
        UiStatus::NativeConnectedNeedsProbe,
    ] {
        ui.set_native_status_key(status);
        assert!(!ui.get_workbench_connection_open());
    }
    for phase in [
        CapturePhase::Recording,
        CapturePhase::Stopped,
        CapturePhase::Interrupted,
        CapturePhase::LimitReached,
    ] {
        ui.set_capture_phase(phase);
        assert!(ui.get_workbench_connection_open());
    }
    ui.set_capture_phase(CapturePhase::Idle);
    ui.set_capture_denied(true);
    assert!(ui.get_workbench_connection_open());
    ui.set_capture_denied(false);
    ui.set_cleanup_phase(CleanupPhase::Disconnecting);
    assert!(ui.get_workbench_connection_open());
    ui.set_cleanup_phase(CleanupPhase::None);
    assert!(!ui.get_workbench_connection_open());
    ui.set_disconnect_available(false);
    ui.set_cancel_available(true);
    ui.set_native_status_key(UiStatus::NativeReading);
    assert!(ui.get_workbench_connection_open() && ui.get_cancel_available());
    ui.set_native_status_key(UiStatus::NativeOperationFailed);
    ui.set_disconnect_available(true);
    ui.set_cancel_available(false);
    assert!(ui.get_workbench_connection_open());
    ui.set_native_status_key(UiStatus::NativeReadComplete);
    assert!(!ui.get_workbench_connection_open());
    assert_eq!(panel.get_elapsed(), "00:42.000");
    ui.set_timeline_open(false);
    assert!(ui.get_workbench_connection_open());
    assert!(!panel.get_playing());
    assert!(ui.get_disconnect_available());
}

#[test]
fn inspecting_a_recording_does_not_change_the_other_pages_connection_preference() {
    let f = Fixture::new();
    let ui = &f.ui;
    let panel = ui.global::<PlaybackPanel>();
    let dir = Directory::new("recording-connection");
    let source = dir.0.join("session.json");
    fs::write(&source, serde_json::to_vec(&document()).unwrap()).unwrap();
    for already_open in [true, false] {
        ui.invoke_prepare_visual_evidence(5, 1, already_open, true, false);
        ui.set_native_active(true);
        ui.set_native_status_key(crate::UiStatus::NativeProbeComplete);
        ui.set_disconnect_available(true);
        ui.set_probe_available(true);
        assert_eq!(ui.get_workbench_connection_open(), already_open);
        panel.invoke_request(PlaybackAction::Example, 0);
        panel.invoke_request(PlaybackAction::Seek, 7500);
        assert!(ui.get_timeline_session());
        assert!(!ui.get_workbench_connection_open());
        ui.invoke_toggle_connection_panel();
        assert!(ui.get_workbench_connection_open());
        assert!(ui.get_probe_available() && ui.get_disconnect_available());
        ui.invoke_toggle_connection_panel();
        assert!(!ui.get_workbench_connection_open());
        assert_eq!(panel.get_elapsed(), "00:42.000");
        ui.invoke_toggle_connection_panel();
        // Cancelling leaves the current recording and choice intact.
        f.file(PlaybackAction::Open, None);
        assert!(ui.get_workbench_connection_open());
        assert_eq!(panel.get_elapsed(), "00:42.000");
        f.file(PlaybackAction::Open, Some(source.clone()));
        assert!(panel.get_first());
        assert!(!ui.get_workbench_connection_open());
        ui.invoke_toggle_connection_panel();
        panel.invoke_request(PlaybackAction::Next, 0);
        // A replacement may have the same kind and active connection.
        f.file(PlaybackAction::Open, Some(source.clone()));
        assert!(panel.get_first());
        assert!(!ui.get_workbench_connection_open());
        ui.invoke_toggle_connection_panel();
        panel.invoke_request(PlaybackAction::Unload, 0);
        assert!(!panel.get_connection_details());
        assert!(!panel.get_loaded() && !ui.get_timeline_session());
        assert_eq!(ui.get_workbench_connection_open(), already_open);
    }
}

#[test]
fn recorded_values_keep_their_own_position_when_the_playhead_moves() {
    let f = Fixture::new();
    let ui = &f.ui;
    let panel = ui.global::<PlaybackPanel>();
    let watch = ui.global::<WatchPanel>();
    let row = |i| panel.get_plot().traces.row_data(i).unwrap();
    panel.invoke_request(PlaybackAction::Example, 0);
    assert_eq!(row(1).value, "0");
    assert_eq!(watch.invoke_file_label(row(1)), "Read at 0 s");
    panel.invoke_request(PlaybackAction::Seek, 7500);
    for _ in 0..3 {
        panel.invoke_navigate(WatchAction::Cursor, 1);
    }
    assert_eq!(row(0).file_time, "42");
    assert_eq!(row(0).cursor_file_time, "36");
    assert_eq!(row(0).cursor_age, "6");
    assert_eq!(
        watch.invoke_cursor_caption(row(0), true),
        "Cursor at 36 s · 1340.25 RPM"
    );
    assert_eq!(
        watch.invoke_cursor_caption(row(0), false),
        "Cursor · 1340.25 RPM · 6 s ago"
    );
    panel.invoke_navigate(WatchAction::Mode, 2);
    panel.invoke_navigate(WatchAction::Filter, 2);
    panel.invoke_navigate(WatchAction::Cursor, 1);
    let speed = row(0);
    assert_eq!(speed.cursor_bin, 3);
    assert_eq!(watch.invoke_file_label(speed.clone()), "Read at 42 s");
    assert_eq!(
        watch.invoke_cursor_caption(speed, true),
        "Cursor at 40 s · 26 km/h"
    );
    panel.invoke_request(PlaybackAction::Seek, 2000);
    // 11.2 s has no new event. Preserve the time on the last actual reading.
    assert_eq!(panel.get_elapsed(), "00:11.200");
    assert_eq!(row(0).value, "39");
    assert_eq!(row(0).file_time, "10");
    panel.invoke_request(PlaybackAction::Next, 0);
    assert_eq!(row(0).status, ReadingState::Missing);
    assert_eq!(row(0).file_time, "");
    assert_eq!(watch.invoke_file_label(row(0)), "No reply");
    panel.invoke_navigate(WatchAction::Cursor, 1);
    assert_eq!(row(0).cursor_file_time, "10");
    panel.invoke_request(PlaybackAction::Next, 0);
    panel.invoke_navigate(WatchAction::Cursor, 1);
    assert_eq!(row(0).file_time, "14");
    assert_eq!(row(0).cursor_file_time, "");
    assert_eq!(
        watch.invoke_cursor_caption(row(0), true),
        "Cursor · No sample"
    );
}

#[test]
fn file_time_survives_paging_zoom_and_isolation_without_filling_gaps() {
    let f = Fixture::new();
    let panel = f.ui.global::<PlaybackPanel>();
    let row = |i| panel.get_plot().traces.row_data(i).unwrap();
    panel.invoke_request(PlaybackAction::Example, 0);
    panel.invoke_request(PlaybackAction::Seek, 10000);
    panel.invoke_navigate(WatchAction::Next, 0);
    assert_eq!(panel.get_plot().page, 1);
    assert_eq!(row(0).file_time, "56");
    panel.invoke_navigate(WatchAction::Mode, 1);
    panel.invoke_navigate(WatchAction::Window, 0);
    panel.invoke_navigate(WatchAction::Isolate, 3);
    panel.invoke_navigate(WatchAction::Cursor, 1);
    panel.invoke_navigate(WatchAction::CursorAt, 15);
    assert_eq!(row(2).file_time, "56");
    assert_eq!(row(2).cursor_file_time, "26");
    assert_eq!(row(2).cursor, "23");
    panel.invoke_navigate(WatchAction::Isolate, 0);
    panel.invoke_request(PlaybackAction::Seek, 2500);
    panel.invoke_navigate(WatchAction::Cursor, 1);
    panel.invoke_navigate(WatchAction::CursorAt, 2);
    assert_eq!(panel.get_plot().cursor_time, "12");
    assert_eq!(row(1).cursor_file_time, "12");
    assert_eq!(row(2).cursor_file_time, "");
    assert_eq!(row(2).file_time, "14");
    assert_eq!(row(2).cursor, "");
}

#[test]
fn imported_subsecond_times_and_missing_readings_are_unambiguous_in_portuguese() {
    let f = Fixture::new();
    let mut doc = document();
    doc["series"][0]["samples"][1]["age_ns"] = json!(4_749_999_900_u64);
    let parsed = Archive::parse(&serde_json::to_vec(&doc).unwrap()).unwrap();
    let ui = &f.ui;
    apply_ui_language(ui, UiLanguage::PortuguesePortugal).unwrap();
    f.controller
        .state
        .borrow_mut()
        .install(ui, Ok(parsed), f.origin);
    f.step(0);
    let panel = ui.global::<PlaybackPanel>();
    let watch = ui.global::<WatchPanel>();
    let row = |i| panel.get_plot().traces.row_data(i).unwrap();
    assert_eq!(row(1).status, ReadingState::Waiting);
    assert_eq!(watch.invoke_file_label(row(1)), "Sem amostra");
    assert_eq!(row(1).file_time, "");
    panel.invoke_request(PlaybackAction::Next, 0);
    assert_eq!(row(0).file_time, "0.2500001");
    assert_eq!(watch.invoke_file_label(row(0)), "Leitura aos 0,2500001 s");
    panel.invoke_request(PlaybackAction::Next, 0);
    assert!(row(0).value.is_empty() && row(0).file_time.is_empty());
    assert_eq!(row(1).file_time, "4");
    panel.invoke_navigate(WatchAction::Cursor, 1);
    assert_eq!(row(0).cursor_file_time, "0.2500001");
    assert_eq!(
        watch.invoke_cursor_caption(row(0), true),
        "Cursor aos 0,2500001 s · 100 km/h"
    );
}

#[test]
fn the_compact_file_slider_keeps_keyboard_focus_across_the_session_layouts() {
    use crate::{
        core_boundary_tests::{click_at, press_key},
        UiStatus,
    };
    use slint::platform::{Key, WindowEvent};

    let f = Fixture::new();
    let ui = &f.ui;
    let panel = ui.global::<PlaybackPanel>();
    ui.set_native_active(true);
    ui.set_native_status_key(UiStatus::NativeConnectedNeedsProbe);
    ui.set_disconnect_available(true);
    ui.show().unwrap();
    ui.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    let resize = |width, height| {
        let size = slint::LogicalSize::new(width, height);
        ui.window().set_size(size);
        ui.window().dispatch_event(WindowEvent::Resized { size });
        slint::platform::update_timers_and_animations();
    };
    resize(960., 540.);
    panel.invoke_request(PlaybackAction::Example, 0);
    panel.invoke_request(PlaybackAction::Seek, 7500);
    slint::platform::update_timers_and_animations();

    // Locate the actual slider by moving only its thumb, leaving the
    // file at 42 s. Native themes draw the track and thumb differently.
    let position = panel.get_position();
    panel.set_position(0.);
    let start = ui.window().take_snapshot().unwrap();
    panel.set_position(position);
    let at = ui.window().take_snapshot().unwrap();
    let width = at.width() as usize;
    let changed = start
        .as_slice()
        .iter()
        .zip(at.as_slice())
        .enumerate()
        .filter_map(|(i, (a, b))| (a != b).then_some((i % width, i / width)))
        .collect::<Vec<_>>();
    let x = changed
        .iter()
        .map(|(x, _)| *x)
        .max()
        .expect("visible slider");
    let y = changed[changed.len() / 2].1;
    assert!(x < width / 2, "position above readings on a short window");
    assert_eq!(panel.get_elapsed(), "00:42.000");
    click_at(ui, x as f32 - 6., y as f32);
    press_key(ui, Key::Home.into());
    assert!(panel.get_first());
    resize(1024., 768.);
    ui.window().take_snapshot().unwrap();
    press_key(ui, Key::End.into());
    assert!(panel.get_last(), "slider lost focus on expansion");
    assert_eq!(panel.get_elapsed(), "00:56.000");
    resize(960., 540.);
    ui.window().take_snapshot().unwrap();
    press_key(ui, Key::Home.into());
    assert!(panel.get_first(), "slider lost focus on return");
    assert!(!panel.get_playing());
    assert!(ui.get_disconnect_available() && !ui.get_cancel_available());
    assert!(f.targets.borrow().is_empty());
    ui.hide().unwrap();
}
