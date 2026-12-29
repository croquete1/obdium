use super::{headless_window, PreviewWindow, UiStatus};
use slint::platform::{Key, WindowEvent};
use slint::ComponentHandle;

pub(crate) fn press_key(ui: &PreviewWindow, text: slint::SharedString) {
    ui.window()
        .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    ui.window()
        .dispatch_event(WindowEvent::KeyReleased { text });
    slint::platform::update_timers_and_animations();
}

fn workbench() -> PreviewWindow {
    let ui = headless_window();
    ui.window().set_size(slint::LogicalSize::new(960., 540.));
    ui.show().unwrap();
    ui.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    ui
}

fn switch_to(ui: &PreviewWindow, page: i32) {
    let text = slint::SharedString::from(page.to_string());
    for event in [
        WindowEvent::KeyPressed {
            text: Key::Control.into(),
        },
        WindowEvent::KeyPressed { text: text.clone() },
        WindowEvent::KeyReleased { text },
        WindowEvent::KeyReleased {
            text: Key::Control.into(),
        },
    ] {
        ui.window().dispatch_event(event);
    }
    slint::platform::update_timers_and_animations();
    ui.window().take_snapshot().unwrap();
    assert_eq!(ui.get_workbench_page(), page);
}

#[test]
fn disconnected_pages_reclaim_space_and_remember_an_explicit_connection_choice() {
    let ui = workbench();
    assert!(ui.get_workbench_connection_open());
    for page in 2..=7 {
        switch_to(&ui, page);
        assert!(!ui.get_workbench_connection_open(), "page {page}");
    }
    ui.invoke_toggle_connection_panel();
    assert!(ui.get_workbench_connection_open());
    switch_to(&ui, 6);
    assert!(ui.get_workbench_connection_open());
    switch_to(&ui, 5);
    assert!(!ui.get_workbench_connection_open());
    switch_to(&ui, 2);
    assert!(ui.get_workbench_connection_open());
    ui.invoke_toggle_connection_panel();
    assert!(!ui.get_workbench_connection_open());
    switch_to(&ui, 1);
    assert!(ui.get_workbench_connection_open());
    ui.invoke_toggle_connection_panel();
    switch_to(&ui, 3);
    switch_to(&ui, 1);
    assert!(!ui.get_workbench_connection_open());
    ui.hide().unwrap();
}

#[test]
fn interrupted_session_keeps_full_controls_after_a_local_page() {
    let ui = workbench();
    switch_to(&ui, 6);
    assert!(!ui.get_workbench_connection_open());
    ui.set_native_status_key(UiStatus::NativeOperationFailed);
    assert!(ui.get_workbench_connection_open());
    ui.set_native_status_key(UiStatus::NativeDisconnected);
    assert!(!ui.get_workbench_connection_open());
    ui.set_cancel_available(true);
    assert!(ui.get_workbench_connection_open());
    ui.set_cancel_available(false);
    ui.set_disconnect_available(true);
    assert!(ui.get_workbench_connection_open());
    ui.set_disconnect_available(false);
    assert!(!ui.get_workbench_connection_open());
}

#[test]
fn the_compact_header_never_replaces_operational_warnings_or_an_unfinished_recording() {
    use crate::{CapturePhase, CleanupPhase, ReportStatus};

    let ui = workbench();
    assert!(ui.get_local_workspace() && ui.get_show_access_note());
    switch_to(&ui, 2);
    assert!(ui.get_local_workspace() && !ui.get_show_access_note());
    ui.invoke_toggle_connection_panel();
    assert!(ui.get_show_access_note());
    ui.invoke_toggle_connection_panel();
    switch_to(&ui, 3);
    assert!(
        ui.get_show_access_note(),
        "identification settings remain explicit"
    );
    switch_to(&ui, 6);
    let verify = |description: &str| {
        assert!(!ui.get_local_workspace(), "{description}");
        assert!(ui.get_show_access_note(), "{description}");
        assert!(ui.get_workbench_connection_open(), "{description}");
    };
    for phase in [
        CleanupPhase::Disconnecting,
        CleanupPhase::Stopping,
        CleanupPhase::Closed,
    ] {
        ui.set_cleanup_phase(phase);
        verify("cleanup");
    }
    ui.set_cleanup_phase(CleanupPhase::None);
    assert!(ui.get_local_workspace());
    for phase in [CapturePhase::Recording, CapturePhase::Interrupted] {
        ui.set_capture_phase(phase);
        verify("recording");
    }
    ui.set_capture_phase(CapturePhase::Idle);
    assert!(ui.get_local_workspace());
    ui.set_capture_exit_notice(true);
    verify("pending exit");
    ui.set_capture_exit_notice(false);
    ui.set_capture_denied(true);
    verify("capture not permitted");
    ui.set_capture_denied(false);
    ui.set_capture_save_status(ReportStatus::Choosing);
    verify("save picker");
    ui.set_capture_save_status(ReportStatus::Idle);
    ui.set_core_status_key(UiStatus::CoreUnexpectedConnected);
    verify("unexpected core state");
    ui.set_core_status_key(UiStatus::CoreDisconnected);
    assert!(ui.get_local_workspace());
    ui.set_native_active(true);
    verify("session");
    ui.set_native_active(false);
    assert!(ui.get_local_workspace());
    assert!(!ui.get_workbench_connection_open());
}
