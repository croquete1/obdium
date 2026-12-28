//! Drive the session layout without opening a device or running a timer.
use super::super::ages::complete_at;
use super::*;
use slint::platform::{Key, WindowEvent};

fn capabilities() -> CapabilitySnapshot {
    CapabilitySnapshot::from_offline_automatic_probe(
        "A6",
        "7E8 06 41 00 00 08 00 00\r7E9 06 41 00 00 08 00 00",
    )
    .unwrap()
}

impl Fixture {
    fn connected() -> Self {
        // The session rejects future completions. Replay the entire exchange
        // in the past, without advancing the system clock or sleeping.
        let start = Instant::now() - Duration::from_secs(10);
        let (mut session, worker, target) = new_failure_session();
        session.connect(target).unwrap();
        complete_at(
            &mut session,
            &worker,
            start,
            DiagnosticResult::Connect(Ok(())),
        );
        session.probe().unwrap();
        complete_at(
            &mut session,
            &worker,
            start,
            DiagnosticResult::Probe(Ok(capabilities())),
        );
        let f = Self::new(setup(session), worker);
        f.clock.set(start);
        f.render();
        f
    }

    fn render(&self) {
        let at = self.clock.get();
        self.controller.tick(&self.ui, at, true);
        render_native_session_at(
            &self.ui,
            &self.session.borrow(),
            false,
            false,
            native_view_options(&None, false, false),
            UnitPreferences::default(),
            at,
        );
    }

    fn complete(&self, result: DiagnosticResult) {
        self.clock
            .set(self.clock.get() + Duration::from_millis(125));
        complete_at(
            &mut self.session.borrow_mut(),
            &self.worker,
            self.clock.get(),
            result,
        );
        self.render();
    }

    fn start_speed(&self) {
        let panel = self.ui.global::<WatchPanel>();
        panel.invoke_control(WatchAction::Toggle, 0x0D, 1);
        panel.invoke_control(WatchAction::Start, 0, 0);
        self.render();
        assert!(panel.get_pending());
    }
}

#[test]
fn active_monitor_prioritizes_readings_and_preserves_pending_session_actions() {
    let f = Fixture::connected();
    let ui = &f.ui;
    let panel = ui.global::<WatchPanel>();
    assert!(ui.get_native_active() && ui.get_probe_available());
    assert!(!ui.get_offline_monitor());
    assert!(
        !ui.get_workbench_connection_open(),
        "The selection needs both columns"
    );
    f.start_speed();
    assert!(ui.get_show_monitor_summary() && ui.get_workbench_connection_open());
    assert!(ui.get_cancel_available() && !ui.get_disconnect_available());
    assert_eq!(f.worker.borrow().submitted_requests, 3);
    assert_eq!(
        ui.get_displayed_session_status(),
        "Adaptador · A aguardar resposta…"
    );
    f.complete(DiagnosticResult::Live(Ok(
        diagnostic_view::synthetic_diagnostic_preview(),
    )));
    assert!(ui.get_show_monitor_summary());
    assert!(ui.get_disconnect_available() && !ui.get_cancel_available());
    assert!(!panel.get_export_available() && !panel.get_pending());
    assert_eq!(panel.get_completed(), "1");
    assert_eq!(panel.get_traces().row_data(0).unwrap().latency, "125");
    assert_eq!(
        ui.get_displayed_session_status(),
        "Adaptador · Resposta recebida"
    );
    ui.set_monitor_connection_details(true);
    assert!(ui.get_workbench_connection_open() && !ui.get_show_monitor_summary());
    ui.set_monitor_connection_details(false);
    assert!(ui.get_show_monitor_summary());

    // The next capability check is still owned by the monitor on pause.
    f.clock.set(f.clock.get() + Duration::from_secs(5));
    f.render();
    assert!(ui.get_cancel_available() && !ui.get_disconnect_available());
    assert!(ui.get_show_monitor_summary());
    panel.invoke_control(WatchAction::Pause, 0, 0);
    assert!(panel.get_pending() && !panel.get_export_available());
    assert_eq!(f.worker.borrow().submitted_requests, 4);
    f.complete(DiagnosticResult::Probe(Ok(capabilities())));
    assert!(ui.get_show_monitor_summary());
    assert!(ui.get_disconnect_available() && !ui.get_cancel_available());
    assert!(panel.get_export_available() && !panel.get_pending());
    let readings = panel.get_traces();
    assert_eq!(readings.row_data(0).unwrap().value, "0");
    assert_eq!(readings.row_data(1).unwrap().status, ReadingState::Missing);
    assert_eq!(panel.get_state(), WatchState::Paused);
    ui.set_monitor_open(false);
    assert!(!ui.get_show_monitor_summary());
    assert!(ui.get_workbench_connection_open());
    ui.set_monitor_open(true);
    assert!(ui.get_show_monitor_summary());
    assert_eq!(f.worker.borrow().submitted_requests, 4);
    assert_eq!(
        ui.get_displayed_session_status(),
        "Adaptador · Capacidades observadas"
    );
    apply_ui_language(ui, UiLanguage::English).unwrap();
    assert_eq!(
        ui.get_displayed_session_status(),
        "Adapter · Capabilities observed"
    );
}

#[test]
fn failed_or_closing_sessions_always_restore_the_full_status() {
    let f = Fixture::connected();
    f.start_speed();
    f.complete(DiagnosticResult::Live(Ok(
        diagnostic_view::synthetic_diagnostic_preview(),
    )));
    let ui = &f.ui;
    let panel = ui.global::<WatchPanel>();
    assert!(ui.get_session_monitor());
    assert!(ui.get_show_monitor_summary());
    ui.set_cleanup_phase(CleanupPhase::Disconnecting);
    assert!(!ui.get_session_monitor());
    assert_eq!(ui.get_displayed_session_status(), ui.get_native_status());
    ui.set_cleanup_phase(CleanupPhase::None);
    ui.set_native_status_key(UiStatus::NativeOperationFailed);
    assert!(!ui.get_session_monitor());
    assert!(!ui.get_show_monitor_summary());
    assert_eq!(ui.get_displayed_session_status(), ui.get_native_status());
    f.session.borrow_mut().disconnect().unwrap();
    f.render();
    assert!(!ui.get_show_monitor_summary());
    assert!(ui.get_workbench_connection_open());
    assert_eq!(panel.get_state(), WatchState::Disconnected);
    assert_eq!(panel.get_traces().row_count(), 0);
}

#[test]
fn keyboard_keeps_focus_on_pause_across_the_session_sidebar_change() {
    let f = Fixture::connected();
    let ui = &f.ui;
    let panel = ui.global::<WatchPanel>();
    ui.set_monitor_open(false);
    ui.window().set_size(slint::LogicalSize::new(960., 540.));
    ui.show().unwrap();
    ui.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    ui.set_monitor_open(true);
    f.render();
    panel.invoke_control(WatchAction::Toggle, 0x0D, 1);
    slint::platform::update_timers_and_animations();
    // Single read → Probe → Start. No capability request on focus.
    press_key(ui, Key::Tab.into());
    press_key(ui, Key::Tab.into());
    press_key(ui, " ".into());
    assert_eq!(panel.get_state(), WatchState::Running);
    assert_eq!(f.worker.borrow().submitted_requests, 2);
    f.render();
    assert!(panel.get_pending() && ui.get_cancel_available());
    press_key(ui, " ".into());
    assert_eq!(panel.get_state(), WatchState::Paused);
    assert!(ui.get_show_monitor_summary());
    assert!(ui.get_monitor_sidebar_fits());
    f.complete(DiagnosticResult::Live(Ok(
        diagnostic_view::synthetic_diagnostic_preview(),
    )));
    assert_eq!(
        panel.get_completed(),
        "0",
        "Do not collect a reply paused in flight"
    );
    assert!(!panel.get_export_available());
    assert!(ui.get_disconnect_available() && !ui.get_cancel_available());
    press_key(ui, Key::Tab.into());
    press_key(ui, " ".into());
    assert_eq!(panel.get_state(), WatchState::Stopped);
    assert_eq!(f.worker.borrow().submitted_requests, 3);
    ui.hide().unwrap();
}

#[test]
fn cancelling_a_pending_monitor_restores_session_status_and_removes_readings() {
    let f = Fixture::connected();
    f.start_speed();
    assert!(f.ui.get_show_monitor_summary() && f.ui.get_cancel_available());
    f.session.borrow_mut().cancel().unwrap();
    f.render();
    let panel = f.ui.global::<WatchPanel>();
    assert!(!f.ui.get_session_monitor() && !f.ui.get_show_monitor_summary());
    assert_eq!(
        f.ui.get_displayed_session_status(),
        f.ui.get_native_status()
    );
    assert_eq!(panel.get_traces().row_count(), 0);
    assert!(!panel.get_export_available());
    assert_eq!(f.worker.borrow().submitted_requests, 3);
}
