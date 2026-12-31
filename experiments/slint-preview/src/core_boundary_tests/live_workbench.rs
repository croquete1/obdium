//! Exercise the real Slint callbacks, session and models with a fake worker.
mod active;
mod comparison;
mod custom;
mod dashboard;
mod exports;

use super::*;
use crate::live_workbench::{Controller, Inputs};
use crate::report_export::Export;
use slint::Model;

struct Fixture {
    ui: PreviewWindow,
    controller: Rc<Controller>,
    export: Rc<RefCell<Export>>,
    session: Rc<RefCell<DiagnosticSession>>,
    demo: Rc<RefCell<PreviewSession>>,
    clock: Rc<Cell<Instant>>,
    worker: Rc<RefCell<FailureSessionWorkerState>>,
}

impl Fixture {
    fn new(inputs: Inputs, worker: Rc<RefCell<FailureSessionWorkerState>>) -> Self {
        let ui = window();
        let demo = Rc::clone(&inputs.demo);
        let session = Rc::clone(&inputs.session);
        let export = Rc::clone(&inputs.export);
        let clock = Rc::new(Cell::new(Instant::now()));
        let at = Rc::clone(&clock);
        let controller = Controller::attach_with_clock(&ui, inputs, move || at.get());
        Self {
            ui,
            controller,
            export,
            session,
            demo,
            clock,
            worker,
        }
    }
}

fn setup(session: DiagnosticSession) -> Inputs {
    Inputs {
        session: Rc::new(RefCell::new(session)),
        demo: Rc::default(),
        custom: Rc::default(),
        export: Rc::default(),
        scan: Rc::default(),
        units: Rc::default(),
        smoke: false,
    }
}

fn probe(reply: &str) -> (Inputs, Rc<RefCell<FailureSessionWorkerState>>) {
    let (mut session, worker, target) = new_failure_session();
    session.connect(target).unwrap();
    queue_session_result(&worker, DiagnosticResult::Connect(Ok(())));
    assert!(session.poll());
    session.probe().unwrap();
    let snapshot = CapabilitySnapshot::from_offline_automatic_probe("A6", reply).unwrap();
    queue_session_result(&worker, DiagnosticResult::Probe(Ok(snapshot)));
    assert!(session.poll());
    (setup(session), worker)
}

fn window() -> PreviewWindow {
    let ui = headless_window();
    configure_measurements(&ui);
    apply_ui_language(&ui, UiLanguage::PortuguesePortugal).unwrap();
    ui.set_monitor_open(true);
    assert!(ui.get_monitor_visible());
    ui
}

#[test]
fn parameter_title_toggles_the_pid_and_tab_edits_only_its_period() {
    use crate::core_boundary_tests::click_at;
    use crate::test_window::press_key;
    use slint::platform::{Key, WindowEvent};
    let (session, worker, _) = new_failure_session();
    let f = Fixture::new(setup(session), worker);
    let ui = &f.ui;
    ui.invoke_prepare_visual_evidence(1, 1, false, false, false);
    ui.set_monitor_open(true);
    ui.set_demo_active(true);
    assert!(f.demo.borrow_mut().start());
    f.controller.tick(ui, f.clock.get(), true);
    ui.window().set_size(slint::LogicalSize::new(960., 540.));
    ui.show().unwrap();
    ui.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    let panel = ui.global::<WatchPanel>();
    panel.invoke_control(WatchAction::All, 0, 0);
    if panel.get_selected() > 0 {
        panel.invoke_control(WatchAction::All, 0, 0);
    }
    assert_eq!(panel.get_selected(), 0);
    slint::platform::update_timers_and_animations();
    let img = ui.window().take_snapshot().unwrap();
    let top = img
        .as_bytes()
        .chunks_exact(img.width() as usize * 4)
        .position(|row| {
            row.as_chunks::<4>().0[36..340]
                .iter()
                .filter(|pixel| **pixel == [0xe7, 0xee, 0xf0, 255])
                .count()
                > 270
        })
        .expect("visible first sensor");
    // The disabled period needs its own surface and outline, even on a
    // sensor card with the same background as the rest of the picker.
    let period_rows = |bytes: &[u8], color: [u8; 4]| {
        bytes
            .chunks_exact(img.width() as usize * 4)
            .skip(top)
            .take(80)
            .filter(|row| {
                row.as_chunks::<4>().0[340..480]
                    .iter()
                    .filter(|&&p| p == color)
                    .count()
                    >= 56
            })
            .count()
    };
    let inactive = [225, 233, 237, 255];
    let border = [99, 124, 135, 255];
    assert!(
        period_rows(img.as_bytes(), inactive) >= 20,
        "period blends into its card"
    );
    assert!(period_rows(img.as_bytes(), border) >= 2);
    let row = || panel.get_choices().row_data(0).unwrap();
    let first = row();
    click_at(ui, 165., top as f32 + 34.);
    assert_eq!(
        panel.get_selected(),
        1,
        "the parameter title is part of the target"
    );
    assert!(row().selected);
    let active = ui.window().take_snapshot().unwrap();
    assert_eq!(period_rows(active.as_bytes(), inactive), 0);
    assert!(period_rows(active.as_bytes(), [255; 4]) >= 20);
    assert!(period_rows(active.as_bytes(), border) >= 2);
    press_key(ui, " ".into());
    assert_eq!(panel.get_selected(), 0);
    press_key(ui, " ".into());
    assert_eq!(panel.get_selected(), 1);
    press_key(ui, Key::Tab.into());
    press_key(ui, Key::DownArrow.into());
    assert_eq!((row().pid, row().period), (first.pid, first.period + 1));
    assert!(row().selected);
    assert!(!f.controller.active());
    assert_eq!(f.worker.borrow().submitted_requests, 0);
    ui.hide().unwrap();
}

#[test]
fn start_is_explicit_results_stay_per_ecu_and_disconnect_retires_the_display() {
    let ui = window();
    let (inputs, worker) = probe("7E8 06 41 00 00 18 00 00\r7E9 06 41 00 00 08 00 00");
    let session = Rc::clone(&inputs.session);
    let custom = Rc::clone(&inputs.custom);
    let controller = Controller::attach(&ui, inputs);
    let panel = ui.global::<WatchPanel>();
    controller.tick(&ui, Instant::now(), true);
    assert_eq!(panel.get_choices().row_count(), 2);
    assert_eq!(panel.get_selected(), 0);
    assert!(!panel.get_start_available());
    panel.invoke_control(WatchAction::Start, 0, 0);
    assert!(!controller.active());
    for id in [-1, 0x0B, 0x10, 0x100D, i32::MAX] {
        panel.invoke_control(WatchAction::Toggle, id, 1);
    }
    assert_eq!(panel.get_selected(), 0);
    panel.invoke_control(WatchAction::Toggle, 0x0D, 1);
    panel.invoke_control(WatchAction::Period, 0x0D, 0);
    panel.invoke_control(WatchAction::Period, 0x0D, i32::MIN);
    assert_eq!(
        panel
            .get_choices()
            .iter()
            .find(|c| c.selected)
            .unwrap()
            .period,
        0
    );
    assert_eq!(worker.borrow().submitted_requests, 2);
    custom
        .borrow_mut()
        .add(
            CustomPidDefinition::new("Sample", "0100", 1, "A", "RPM", "synthetic fixture").unwrap(),
        )
        .unwrap();
    custom.borrow_mut().start(Instant::now());
    // The enabled appearance before a tick cannot authorize a conflicting start.
    panel.invoke_control(WatchAction::Start, 0, 0);
    assert!(!controller.active());
    assert!(panel.get_busy());
    custom.borrow_mut().stop();
    controller.tick(&ui, Instant::now(), false);
    assert!(panel.get_start_available());
    panel.invoke_control(WatchAction::Start, 0, 0);
    assert!(controller.active());
    assert_eq!(worker.borrow().submitted_requests, 2);
    assert!(controller.tick(&ui, Instant::now(), false));
    assert!(panel.get_pending());
    assert_eq!(
        panel.get_traces().row_data(0).unwrap().status,
        ReadingState::Waiting
    );
    assert!(matches!(
        worker.borrow().last_request,
        Some(DiagnosticRequest::ReadLive(LivePid::VehicleSpeed))
    ));
    queue_session_result(
        &worker,
        DiagnosticResult::Live(Ok(diagnostic_view::synthetic_diagnostic_preview())),
    );
    assert!(session.borrow_mut().poll());
    controller.tick(&ui, Instant::now(), true);
    let rows = panel.get_traces();
    assert_eq!(rows.row_count(), 2);
    let a = rows.row_data(0).unwrap();
    let b = rows.row_data(1).unwrap();
    assert_eq!(a.source, "CAN 7E8");
    assert_eq!(a.status, ReadingState::Observed);
    assert_eq!(a.value, "0");
    assert_eq!(a.mean, "0");
    assert_eq!(a.count, 1);
    assert!(!a.commands.is_empty());
    assert_eq!(b.source, "CAN 7E9");
    assert_eq!(b.status, ReadingState::Missing);
    assert!(b.value.is_empty() && b.mean.is_empty() && b.commands.is_empty());
    assert_eq!(panel.get_completed(), "1");
    assert!(!panel.get_pending());
    panel.invoke_control(WatchAction::Filter, 2, 0);
    assert_eq!(panel.get_traces().row_count(), 1);
    assert_eq!(panel.get_traces().row_data(0).unwrap().source, "CAN 7E9");
    panel.invoke_control(WatchAction::Pause, 0, 0);
    controller.tick(&ui, Instant::now() + Duration::from_secs(60), false);
    assert_eq!(worker.borrow().submitted_requests, 3);
    assert_eq!(panel.get_state(), WatchState::Paused);
    session.borrow_mut().disconnect().unwrap();
    controller.tick(&ui, Instant::now() + Duration::from_secs(61), true);
    assert_eq!(panel.get_state(), WatchState::Disconnected);
    assert_eq!(panel.get_traces().row_count(), 0);
    assert_eq!(panel.get_choices().row_count(), 0);
    assert!(!controller.active());
}

#[test]
fn verified_scale_reaches_the_ui_and_no_data_does_not_start_a_new_cycle() {
    for success in [true, false] {
        // Reuse a single platform on this test thread.
        let ui = if success {
            window()
        } else {
            PreviewWindow::new().unwrap()
        };
        ui.set_monitor_open(true);
        configure_measurements(&ui);
        let (inputs, worker) = probe("7E8 06 41 00 00 23 80 00");
        let session = Rc::clone(&inputs.session);
        let controller = Controller::attach(&ui, inputs);
        let panel = ui.global::<WatchPanel>();
        controller.tick(&ui, Instant::now(), true);
        panel.invoke_control(WatchAction::Toggle, 0x10, 1);
        panel.invoke_control(WatchAction::Start, 0, 0);
        controller.tick(&ui, Instant::now(), false);
        assert!(matches!(
            worker.borrow().last_request,
            Some(DiagnosticRequest::ReadConfiguredLive(LivePid::MassAirFlow))
        ));
        let result = if success {
            Ok(ConfiguredLiveRead::test_fixture(LivePid::MassAirFlow).unwrap())
        } else {
            Err(NativeReadError::Live(LiveReadError::NoData))
        };
        queue_session_result(&worker, DiagnosticResult::ConfiguredLive(result));
        assert!(session.borrow_mut().poll());
        controller.tick(&ui, Instant::now(), true);
        if success {
            let item = panel.get_traces().row_data(0).unwrap();
            assert_eq!(item.value, "10");
            assert_eq!(item.unit, "g/s");
            assert!(!item.commands.is_empty());
        } else {
            assert_eq!(panel.get_state(), WatchState::NoData);
            assert!(!panel.get_has_run());
            assert_eq!(panel.get_traces().row_count(), 0);
            let submitted = worker.borrow().submitted_requests;
            controller.tick(&ui, Instant::now() + Duration::from_secs(100), false);
            assert_eq!(worker.borrow().submitted_requests, submitted);
        }
    }
}

#[test]
fn the_offline_controls_cover_six_traces_windows_languages_and_restart_without_adapter_io() {
    let ui = window();
    let (session, worker, _) = new_failure_session();
    let inputs = setup(session);
    let demo = Rc::clone(&inputs.demo);
    let epoch = Instant::now();
    let at = Rc::new(std::cell::Cell::new(epoch));
    let clock = Rc::clone(&at);
    let controller = Controller::attach_with_clock(&ui, inputs, move || clock.get());
    let panel = ui.global::<WatchPanel>();
    // A forged view flag does not enable simulated acquisition.
    ui.set_demo_active(true);
    controller.tick(&ui, epoch, true);
    assert!(!ui.get_offline_selection());
    assert!(ui.get_workbench_connection_open());
    panel.invoke_control(WatchAction::Start, 0, 0);
    assert!(!controller.active());
    assert!(demo.borrow_mut().start());
    controller.tick(&ui, epoch, false);
    assert_eq!(panel.get_choices().row_count(), 6);
    assert_eq!(panel.get_selected(), 4);
    assert!(ui.get_offline_selection());
    assert!(!ui.get_workbench_connection_open());
    ui.set_cancel_available(true);
    assert!(!ui.get_offline_selection());
    assert!(ui.get_workbench_connection_open());
    ui.set_cancel_available(false);
    assert!(ui.get_offline_selection());
    panel.invoke_control(WatchAction::All, 0, 0);
    assert_eq!(panel.get_selected(), 6);
    panel.invoke_control(WatchAction::Start, 0, 0);
    assert!(controller.active());
    assert!(!ui.get_offline_selection());
    assert!(ui.get_workbench_connection_open());
    assert!(ui.get_show_monitor_summary());
    for step in 0..=6 {
        let now = epoch + Duration::from_secs(2 * step);
        controller.tick(&ui, now, false);
    }
    assert_eq!(panel.get_completed(), "42");
    let missing = panel.get_traces().row_data(2).unwrap();
    assert_eq!(missing.status, ReadingState::Missing);
    assert!(missing.value.is_empty());
    assert_eq!(missing.gaps, 1);
    assert_eq!(missing.count, 6);
    for step in 7..=18 {
        controller.tick(&ui, epoch + Duration::from_secs(2 * step), false);
    }
    assert_eq!(panel.get_traces().row_count(), 4);
    assert_eq!(panel.get_pages(), 2);
    assert_eq!(
        panel.get_traces().row_data(0).unwrap().title,
        "Rotação do motor"
    );
    assert_eq!(panel.invoke_number("1.25".into()), "1,25");
    at.set(epoch + Duration::from_secs(36));
    panel.invoke_control(WatchAction::Mode, 1, 0);
    controller.tick(&ui, epoch + Duration::from_secs(36), true);
    assert_eq!(panel.get_traces().row_count(), 6);
    assert_eq!(panel.get_legend().row_count(), 7);
    assert!(panel.get_traces().iter().all(|row| !row.overlay.is_empty()));
    assert_eq!(panel.get_span(), "36");
    panel.invoke_control(WatchAction::Isolate, 3, 0);
    assert_eq!(panel.get_isolated(), 3);
    panel.invoke_control(WatchAction::Next, 0, 0);
    assert_eq!(panel.get_isolated(), 0);
    assert_eq!(panel.get_traces().row_count(), 1);
    panel.invoke_control(WatchAction::Mode, 2, 0);
    panel.invoke_control(WatchAction::Window, 0, 0);
    controller.tick(&ui, epoch + Duration::from_secs(36), true);
    for row in panel.get_traces().iter() {
        assert_eq!(row.count, 15);
        assert_eq!(row.bins.iter().sum::<i32>(), row.count);
    }
    assert_eq!(panel.get_max_cursor(), 15);
    panel.invoke_control(WatchAction::Cursor, 1, 0);
    assert_eq!(panel.get_cursor(), 1);
    panel.invoke_control(WatchAction::Filter, 2, 0);
    assert_eq!(panel.get_pages(), 1);
    assert_eq!(panel.get_traces().row_count(), 1);
    assert_eq!(panel.get_cursor(), 0);
    apply_ui_language(&ui, UiLanguage::English).unwrap();
    controller.tick(&ui, epoch + Duration::from_secs(36), false);
    assert_eq!(
        panel.get_traces().row_data(0).unwrap().title,
        "Vehicle speed"
    );
    assert_eq!(panel.get_traces().row_data(0).unwrap().source, "CAN 7E9");
    assert_eq!(panel.invoke_number("1.25".into()), "1.25");
    ui.set_monitor_open(false);
    controller.tick(&ui, epoch + Duration::from_secs(90), false);
    assert_eq!(panel.get_state(), WatchState::Paused);
    assert_eq!(panel.get_completed(), "114");
    panel.invoke_control(WatchAction::Resume, 0, 0);
    assert_eq!(panel.get_state(), WatchState::Paused);
    ui.set_monitor_open(true);
    assert!(demo.borrow_mut().start());
    controller.tick(&ui, epoch + Duration::from_secs(100), false);
    assert_eq!(panel.get_traces().row_count(), 0);
    assert_eq!(panel.get_state(), WatchState::Idle);
    assert_eq!(worker.borrow().submitted_requests, 0);
}

#[test]
fn keyboard_starts_pauses_and_stops_the_monitor_in_the_slint_window() {
    use slint::platform::{Key, WindowEvent};
    let ui = headless_window();
    configure_measurements(&ui);
    let (session, worker, _) = new_failure_session();
    let inputs = setup(session);
    assert!(inputs.demo.borrow_mut().start());
    ui.set_demo_active(true);
    ui.set_demo_available(true);
    let controller = Controller::attach(&ui, inputs);
    let panel = ui.global::<WatchPanel>();
    ui.window().set_size(slint::LogicalSize::new(960., 540.));
    ui.show().unwrap();
    ui.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    ui.set_monitor_open(true);
    controller.tick(&ui, Instant::now(), true);
    let press = |text| press_key(&ui, text);
    slint::platform::update_timers_and_animations();
    assert!(panel.get_start_available());
    // On entry the first stop is Single read. Space must return to the
    // launcher; activating it again restores focus inside the new panel.
    press(" ".into());
    assert!(!ui.get_monitor_visible());
    press(" ".into());
    assert!(ui.get_monitor_visible());
    press(Key::Tab.into());
    press(" ".into());
    assert_eq!(panel.get_state(), WatchState::Running);
    controller.tick(&ui, Instant::now(), false);
    assert_eq!(panel.get_completed(), "4");
    press(" ".into());
    assert_eq!(panel.get_state(), WatchState::Paused);
    press(Key::Tab.into());
    press(" ".into());
    assert_eq!(panel.get_state(), WatchState::Stopped);
    assert_eq!(worker.borrow().submitted_requests, 0);
    ui.hide().unwrap();
}

#[test]
fn no_supported_parameters_is_an_explicit_state_with_no_dispatch() {
    let ui = window();
    let (inputs, worker) = probe("7E8 06 41 00 80 00 00 00");
    let controller = Controller::attach(&ui, inputs);
    let panel = ui.global::<WatchPanel>();
    controller.tick(&ui, Instant::now(), true);
    assert_eq!(panel.get_state(), WatchState::Unsupported);
    assert_eq!(
        panel.get_notice(),
        "Não foi indicado nenhum parâmetro suportado pelo monitor."
    );
    panel.invoke_control(WatchAction::All, 0, 0);
    panel.invoke_control(WatchAction::Start, 0, 0);
    controller.tick(&ui, Instant::now(), false);
    assert!(!panel.get_start_available());
    assert_eq!(worker.borrow().submitted_requests, 2);
}
