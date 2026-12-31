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

fn assert_edge_contrast(line: &[u8], outside: &[u8], inside: &[u8], scheme: i32) {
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
    for bg in [outside, inside] {
        let (a, b) = (luminance(line), luminance(bg));
        let contrast = (a.max(b) + 0.05) / (a.min(b) + 0.05);
        assert!(
            contrast >= 3.,
            "theme {scheme}, {line:?} against {bg:?} = {contrast:.3}:1"
        );
    }
}

#[test]
fn editable_fields_keep_an_outline_without_losing_native_text_entry() {
    use slint::platform::{PointerEventButton, WindowEvent};
    use slint::ComponentHandle;

    let ui = headless_window();
    ui.window().set_size(slint::LogicalSize::new(960., 540.));
    ui.show().unwrap();
    ui.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    for scheme in [1, 2] {
        ui.window().dispatch_event(WindowEvent::PointerExited);
        ui.set_dtc_search_input("".into());
        ui.invoke_prepare_visual_evidence(2, scheme, false, false, false);
        slint::platform::update_timers_and_animations();
        ui.window().take_snapshot().unwrap();
        let top = ui.get_lookup_top().round() as usize;
        let x = ui.get_lookup_center_x().round() as usize;
        assert!(top > 1 && top + 18 < 540 && x > 0 && x < 960);
        let edge = |focused: bool| {
            slint::platform::update_timers_and_animations();
            let image = ui.window().take_snapshot().unwrap();
            let row = |y: usize| &image.as_bytes()[4 * (y * image.width() as usize + x)..][..4];
            let line = row(top);
            assert_edge_contrast(line, row(top - 1), row(top + 3), scheme);
            assert_eq!(
                row(top + 1) == line,
                focused,
                "only the focus ring is two pixels"
            );
        };
        edge(false);
        let position = slint::LogicalPosition::new(x as f32, top as f32 + 15.);
        let button = PointerEventButton::Left;
        ui.window()
            .dispatch_event(WindowEvent::PointerMoved { position });
        edge(false);
        ui.window()
            .dispatch_event(WindowEvent::PointerPressed { position, button });
        ui.window()
            .dispatch_event(WindowEvent::PointerReleased { position, button });
        edge(true);
        for c in "P0300".chars() {
            let text = slint::SharedString::from(c.to_string());
            ui.window()
                .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
            ui.window()
                .dispatch_event(WindowEvent::KeyReleased { text });
        }
        assert_eq!(ui.get_dtc_search_input(), "P0300");
    }
}

#[test]
fn enabled_choice_has_a_distinct_edge_at_rest_on_hover_and_on_focus() {
    use slint::platform::{PointerEventButton, WindowEvent};
    use slint::ComponentHandle;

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
        // Use the rendered control. In a combined build the monitor toolbar
        // also contains white rectangles, including a disabled action.
        let top = ui.get_appearance_top().round() as usize + 1;
        let x = ui.get_appearance_center_x().round() as usize;
        assert!(top >= 2 && top + 16 < idle.height() as usize);
        assert!(x > 0 && x < idle.width() as usize);
        let edge = |pixels: &[u8], expected: [u8; 4], thickness: usize| {
            let at = |y: usize| &pixels[y * stride + 4 * x..][..4];
            let line = at(top - 1);
            assert_eq!(at(top + 3), expected, "selector background at {top}");
            if thickness == 2 {
                assert_eq!(at(top + 1), expected);
                assert_edge_contrast(at(top + 2), at(top + 1), at(top + 3), scheme);
                assert_eq!(at(top), line, "focus ring must be two pixels thick");
            } else {
                assert_eq!(at(top), expected);
            }
            assert_edge_contrast(line, at(top - 2), at(top + 1), scheme);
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
fn vin_summary_separates_sources_and_follows_the_completed_command() {
    use slint::{Model, ModelRc, VecModel};
    let ui = headless_window();
    ui.set_vin_result_present(true);
    assert!(ui.get_vin_summary().is_empty());
    ui.set_vin_last_command("0902".into());
    ui.set_vin_replies(ModelRc::new(VecModel::from(vec![crate::EcuVinRow {
        source: "CAN 7E8".into(),
        value: "private".into(),
    }])));
    ui.set_vin_missing_sources(ModelRc::new(VecModel::from(vec![
        "CAN 7E9".into(),
        "CAN 7EA".into(),
    ])));
    ui.set_vin_unsupported_sources(ModelRc::new(VecModel::from(vec!["CAN 7EB".into()])));
    assert_eq!(ui.get_vin_counts().iter().collect::<Vec<_>>(), [1, 2, 1]);
    assert!(!ui.get_vin_summary().is_empty());
    assert!(!ui.get_vin_summary().contains("private"));
    for code in ["0902", "0901", "0900"] {
        ui.set_vin_last_command(code.into());
        ui.set_console_reply_code(code.into());
        assert!(ui.get_console_vin_result());
        assert_eq!(
            ui.get_vin_counts().row_data(0),
            Some(i32::from(code == "0902"))
        );
        ui.set_console_reply_code("010D".into());
        assert!(!ui.get_console_vin_result());
    }
    ui.set_console_reply_code("0902".into());
    assert!(!ui.get_console_vin_result());
    ui.set_vin_result_present(false);
    assert!(ui.get_vin_summary().is_empty());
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

#[test]
fn navigation_centres_icons_and_accepts_the_whole_row_at_both_sizes() {
    use slint::platform::{PointerEventButton, WindowEvent};
    use slint::ComponentHandle;

    let ui = headless_window();
    ui.show().unwrap();
    for (width, height) in [(960., 540.), (1440., 880.)] {
        ui.window().set_size(slint::LogicalSize::new(width, height));
        // The previous click leaves a one-pixel hover outline on row two.
        ui.window().dispatch_event(WindowEvent::PointerExited);
        ui.invoke_prepare_visual_evidence(1, 1, true, true, false);
        ui.window()
            .dispatch_event(WindowEvent::WindowActiveChanged(true));
        slint::platform::update_timers_and_animations();
        let image = ui.window().take_snapshot().unwrap();
        let stride = image.width() as usize * 4;
        let pixel = |x: usize, y: usize| &image.as_bytes()[y * stride + 4 * x..][..3];
        // The focus ring and its inset each occupy two pixels.
        let fill: Vec<_> = (0..image.height() as usize)
            .filter(|&y| pixel(190, y) == [22, 102, 117] && pixel(45, y) == [22, 102, 117])
            .collect();
        let top = fill[0] - 4;
        let bottom = *fill.last().unwrap() + 4;
        let target_height = bottom - top + 1;
        assert!(target_height >= 32);
        assert_eq!(fill.len() + 8, target_height);
        for edge in [top, top + 1, bottom - 1, bottom] {
            assert_eq!(pixel(190, edge), [37, 50, 58]);
        }
        let ink: Vec<_> = (top + 4..=bottom - 4)
            .filter(|&y| (24..44).any(|x| pixel(x, y)[0] > 145))
            .collect();
        assert!(ink.len() >= 10);
        assert!(
            (ink[0] + ink.last().unwrap()).abs_diff(top + bottom) <= 4,
            "gauge at {ink:?}, selected row {top}..{bottom}"
        );
        if height > 540. {
            assert_eq!(
                target_height, 46,
                "use the full target height on tall windows"
            );
        }
        // Click the warning icon in the next row, outside the label.
        let position = slint::LogicalPosition::new(29., (bottom + 8 + target_height / 2) as f32);
        let button = PointerEventButton::Left;
        assert!(!ui.get_native_frame_panel_active());
        for event in [
            WindowEvent::PointerMoved { position },
            WindowEvent::PointerPressed { position, button },
            WindowEvent::PointerReleased { position, button },
        ] {
            ui.window().dispatch_event(event);
        }
        assert!(ui.get_native_frame_panel_active());
    }
}

mod sections;
