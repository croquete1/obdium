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
    ui.set_custom_pid_result_did("0xF123".into());
    for (language, prompt, heading, conflict) in [
        (
            UiLanguage::PortuguesePortugal,
            "Selecionar um PID do modo 01 na gravação",
            "Definido pelo utilizador: Probe 010D (DID 0xF123 do modo 22)",
            "As ECU comunicaram VIN diferentes. Apenas valores OBD genéricos.",
        ),
        (
            UiLanguage::English,
            "Select a recorded Mode 01 PID",
            "User-defined: Probe 010D (Mode 22 DID 0xF123)",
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
        let row = oem_profiles::row(OemRowKind::ConflictingVin, "", "");
        assert_eq!(ui.invoke_oem_row_text(row).as_str(), conflict);
    }
}
