use super::{PreviewWindow, Rc};
use slint::platform::{software_renderer::MinimalSoftwareWindow, Platform, WindowAdapter};

struct Headless;

impl Platform for Headless {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(MinimalSoftwareWindow::new(Default::default()))
    }
}

pub(crate) fn headless_window() -> PreviewWindow {
    slint::platform::set_platform(Box::new(Headless)).unwrap();
    PreviewWindow::new().unwrap()
}

#[test]
fn switching_languages_preserves_diagnostic_codes_and_translates_the_mode() {
    use crate::{apply_ui_language, model_string_at, oem_profiles, refresh_recording_replay_names};
    use crate::{OemRowKind, UiLanguage};

    let ui = headless_window();
    ui.set_custom_pid_result_name("Probe 010D".into());
    ui.set_custom_pid_result_mode(22);
    ui.set_custom_pid_result_identifier("0xF123".into());
    for (language, prompt, heading, mode01_heading, conflict) in [
        (
            UiLanguage::PortuguesePortugal,
            "Selecionar um PID do modo 01 na gravação",
            "Definido pelo utilizador: Probe 010D (DID 0xF123 do modo 22)",
            "Definido pelo utilizador: Probe 010D (PID 0C do modo 01)",
            "As ECU comunicaram VIN diferentes. Apenas valores OBD genéricos.",
        ),
        (
            UiLanguage::English,
            "Select a recorded Mode 01 PID",
            "User-defined: Probe 010D (Mode 22 DID 0xF123)",
            "User-defined: Probe 010D (Mode 01 PID 0C)",
            "ECUs reported different VINs. Generic OBD values only.",
        ),
    ] {
        apply_ui_language(&ui, language).unwrap();
        refresh_recording_replay_names(&ui);
        assert_eq!(
            model_string_at(&ui.get_recording_replay_names(), 0).as_deref(),
            Some(prompt)
        );
        assert_eq!(ui.get_custom_pid_result_heading().as_str(), heading);
        ui.set_custom_pid_result_mode(1);
        ui.set_custom_pid_result_identifier("0C".into());
        assert_eq!(ui.get_custom_pid_result_heading().as_str(), mode01_heading);
        ui.set_custom_pid_result_mode(22);
        ui.set_custom_pid_result_identifier("0xF123".into());
        let row = oem_profiles::row(OemRowKind::ConflictingVin, "", "");
        assert_eq!(ui.invoke_oem_row_text(row).as_str(), conflict);
    }
}

#[test]
fn the_startup_probe_never_labels_an_active_session_as_disconnected() {
    use super::{
        apply_ui_language, diagnostic_view, native_view_options, new_failure_session,
        queue_session_result, render_native_session, CapabilitySnapshot, DiagnosticResult,
        DiagnosticSession, LivePid, UiLanguage, UiStatus, UnitPreferences,
    };
    let ui = headless_window();
    let (mut session, state, target) = new_failure_session();
    let render = |session: &DiagnosticSession| {
        render_native_session(
            &ui,
            session,
            false,
            false,
            native_view_options(&None, false, false),
            UnitPreferences::default(),
        );
    };
    apply_ui_language(&ui, UiLanguage::English).unwrap();
    render(&session);
    assert_eq!(ui.get_core_status(), "Core: initialized, disconnected");
    session.connect(target).unwrap();
    render(&session);
    assert!(ui.get_native_active());
    assert!(ui.get_core_status().is_empty(), "{}", ui.get_core_status());
    queue_session_result(&state, DiagnosticResult::Connect(Ok(())));
    assert!(session.poll());
    render(&session);
    assert!(ui
        .get_native_status()
        .contains("ECU communication is not verified"));
    apply_ui_language(&ui, UiLanguage::PortuguesePortugal).unwrap();
    assert!(ui
        .get_native_status()
        .contains("comunicação com a ECU não verificada"));
    assert!(ui.get_core_status().is_empty());
    ui.set_core_status_key(UiStatus::CoreUnexpectedConnected);
    assert_eq!(ui.get_core_status(), "Núcleo: estado ligado inesperado");
    ui.set_core_status_key(UiStatus::CoreDisconnected);
    session.probe().unwrap();
    let snapshot = CapabilitySnapshot::from_offline_automatic_probe(
        "A6",
        "7E8 06 41 00 00 08 00 00\r7E9 06 41 00 00 08 00 00",
    )
    .unwrap();
    queue_session_result(&state, DiagnosticResult::Probe(Ok(snapshot)));
    assert!(session.poll());
    session.read_live(LivePid::VehicleSpeed).unwrap();
    queue_session_result(
        &state,
        DiagnosticResult::Live(Ok(diagnostic_view::synthetic_diagnostic_preview())),
    );
    assert!(session.poll());
    render(&session);
    assert!(ui.get_live_result_present());
    assert!(ui.get_core_status().is_empty());
    session.disconnect().unwrap();
    render(&session);
    assert!(ui.get_core_status().is_empty());
    queue_session_result(&state, DiagnosticResult::Disconnected);
    assert!(session.poll());
    render(&session);
    assert!(!ui.get_native_active());
    assert!(!ui.get_live_result_present());
    assert_eq!(ui.get_core_status(), "Núcleo: inicializado, desligado");
    apply_ui_language(&ui, UiLanguage::English).unwrap();
    assert_eq!(ui.get_core_status(), "Core: initialized, disconnected");
    assert_eq!(state.borrow().submitted_requests, 4);
}
