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

#[test]
fn enabled_choice_has_a_distinct_edge_at_rest_on_hover_and_on_focus() {
    use slint::platform::{PointerEventButton, WindowEvent};
    use slint::ComponentHandle;

    fn luminance(rgba: &[u8]) -> f64 {
        let linear = |v: u8| {
            let channel = f64::from(v) / 255.0;
            if channel <= 0.04045 {
                channel / 12.92
            } else {
                ((channel + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(rgba[0]) + 0.7152 * linear(rgba[1]) + 0.0722 * linear(rgba[2])
    }

    let ui = headless_window();
    ui.window().set_size(slint::LogicalSize::new(960., 540.));
    ui.show().unwrap();
    ui.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    for (scheme, field, panel) in [
        (1, [255, 255, 255, 255], [231, 238, 240, 255]),
        (2, [22, 29, 33, 255], [36, 46, 52, 255]),
    ] {
        ui.window().dispatch_event(WindowEvent::PointerExited);
        ui.invoke_prepare_visual_evidence(6, scheme, false, false, false);
        let snapshot = || {
            slint::platform::update_timers_and_animations();
            ui.window().take_snapshot().unwrap()
        };
        let idle = snapshot();
        let stride = idle.width() as usize * 4;
        // Locate the top of the enabled appearance selector by its fill.
        // Leave room for translated labels, other fields and native scroll bars.
        let top = idle
            .as_bytes()
            .chunks_exact(stride)
            .enumerate()
            .skip(100)
            .find_map(|(y, row)| {
                row[4 * 60..4 * 240]
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|&pixel| pixel == field)
                    .then_some(y)
            })
            .expect("appearance selector");
        let x = 172;
        let edge = |pixels: &[u8], expected: [u8; 4], thickness: usize| {
            let at = |y: usize| &pixels[y * stride + 4 * x..][..4];
            let line = at(top - 1);
            assert_eq!(at(top + 2), expected, "selector background at {top}");
            if thickness == 2 {
                assert_eq!(at(top), line, "focus ring must be two pixels thick");
            } else {
                assert_eq!(at(top), expected);
            }
            for bg in [at(top - 2), at(top + 2)] {
                let (a, b) = (luminance(line), luminance(bg));
                let contrast = (a.max(b) + 0.05) / (a.min(b) + 0.05);
                assert!(
                    contrast >= 3.,
                    "theme {scheme}, {line:?} against {bg:?} = {contrast:.3}:1"
                );
            }
        };
        let position = slint::LogicalPosition::new(x as f32, top as f32 + 13.);
        ui.window()
            .dispatch_event(WindowEvent::PointerMoved { position });
        let hovered = snapshot();
        edge(hovered.as_bytes(), panel, 1);
        edge(idle.as_bytes(), field, 1);
        let button = PointerEventButton::Left;
        ui.window()
            .dispatch_event(WindowEvent::PointerPressed { position, button });
        ui.window()
            .dispatch_event(WindowEvent::PointerReleased { position, button });
        for event in [
            WindowEvent::KeyPressed {
                text: slint::platform::Key::Escape.into(),
            },
            WindowEvent::KeyReleased {
                text: slint::platform::Key::Escape.into(),
            },
        ] {
            ui.window().dispatch_event(event);
        }
        ui.window().dispatch_event(WindowEvent::PointerExited);
        edge(snapshot().as_bytes(), field, 2);
    }
}

#[test]
fn console_shortcuts_only_edit_the_current_field_and_keep_the_real_gate() {
    use super::{
        console, new_failure_session, queue_session_result, ConsoleGate, DiagnosticResult,
    };
    use slint::{ComponentHandle, Model};
    let ui = headless_window();
    let (mut session, worker, target) = new_failure_session();
    session.connect(target).unwrap();
    queue_session_result(&worker, DiagnosticResult::Connect(Ok(())));
    assert!(session.poll());
    let weak = ui.as_weak();
    ui.on_edit_console(move |code| console::edit(&weak.upgrade().unwrap(), &session, code));
    ui.on_submit_console(|| panic!("a shortcut must never dispatch a read"));
    ui.invoke_prepare_visual_evidence(7, 1, true, true, false);
    let options = ui.get_console_options();
    let codes = [
        "0100", "ATI", "0104", "0105", "010C", "010D", "010F", "0111", "0101", "0902", "03", "07",
        "0A",
    ];
    assert_eq!(options.row_count(), codes.len());
    for (option, code) in options.iter().zip(codes) {
        assert_eq!(option.code, code);
        assert!(!option.label.is_empty());
        ui.invoke_choose_console_code(option.code);
        assert_eq!(ui.get_console_code(), code);
        assert_eq!(
            ui.get_console_available(),
            matches!(code, "0100" | "ATI"),
            "{code}"
        );
        assert_ne!(ui.get_console_gate(), ConsoleGate::Invalid);
    }
    ui.invoke_choose_console_code("04".into());
    assert_eq!(ui.get_console_gate(), ConsoleGate::Invalid);
    assert!(!ui.get_console_available());
    ui.invoke_choose_console_code("0100 04".into());
    assert!(ui.get_console_code().is_empty());
    ui.set_demo_active(true);
    ui.invoke_choose_console_code("ATI".into());
    assert!(ui.get_console_code().is_empty());
    ui.set_demo_active(false);
    ui.invoke_prepare_visual_evidence(1, 1, true, true, false);
    ui.invoke_choose_console_code("0100".into());
    assert!(ui.get_console_code().is_empty());
    assert_eq!(
        worker.borrow().submitted_requests,
        1,
        "only the synthetic connection"
    );
}
