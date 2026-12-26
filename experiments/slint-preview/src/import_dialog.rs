//! Keep an empty native selection separate from the last successful import.
use crate::{apply_ui_language, ImportPicker, PreviewWindow, UiLanguage};
use slint::ComponentHandle;
use std::io;
use std::path::PathBuf;

pub(super) fn pick(ui: &PreviewWindow, target: ImportPicker) -> Option<PathBuf> {
    // Keep the native handle alive for the entire synchronous picker call.
    let owner = ui.window().window_handle();
    let dialog = rfd::FileDialog::new()
        .set_parent(&owner)
        .set_title(ui.invoke_import_title(target).as_str());
    let path = match target {
        ImportPicker::Preferences => dialog
            .add_filter(ui.get_preferences_filter_label().as_str(), &["json"])
            .pick_file(),
        ImportPicker::Recording => dialog
            .add_filter(ui.get_recording_filter_label().as_str(), &["json", "jsonl"])
            .pick_file(),
        ImportPicker::Profiles => dialog.pick_folder(),
        ImportPicker::None => return None,
    };
    finish(ui, target, path)
}

fn finish(ui: &PreviewWindow, target: ImportPicker, path: Option<PathBuf>) -> Option<PathBuf> {
    // rfd cannot distinguish cancellation from a missing desktop chooser.
    ui.set_empty_import(if path.is_none() {
        target
    } else {
        ImportPicker::None
    });
    path
}

pub(super) fn clear_recording_notice(ui: &PreviewWindow) {
    if matches!(
        ui.get_empty_import(),
        ImportPicker::Recording | ImportPicker::Profiles
    ) {
        ui.set_empty_import(ImportPicker::None);
    }
}

pub(super) fn verify_window(ui: &PreviewWindow) -> io::Result<()> {
    let original = UiLanguage::from_index(ui.get_language_index())
        .ok_or_else(|| io::Error::other("Missing language for import check"))?;
    let before = (
        ui.get_preferences_status_key(),
        ui.get_recording_status_key(),
        ui.get_recording_summary_present(),
        ui.get_oem_status_key(),
    );
    for (language, titles, file, folder, guidance) in [
        (
            UiLanguage::English,
            [
                "Open legacy preferences",
                "Open a request recording",
                "Choose an OEM profile folder",
            ],
            "No file selected.",
            "No folder selected.",
            "If the dialog did not open, check your system’s file chooser.",
        ),
        (
            UiLanguage::PortuguesePortugal,
            [
                "Abrir preferências da versão anterior",
                "Abrir uma gravação de pedidos",
                "Escolher uma pasta de perfis OEM",
            ],
            "Nenhum ficheiro selecionado.",
            "Nenhuma pasta selecionada.",
            "Se a janela não abriu, verifique o seletor de ficheiros do sistema.",
        ),
    ] {
        apply_ui_language(ui, language).map_err(io::Error::other)?;
        for (target, title) in [
            ImportPicker::Preferences,
            ImportPicker::Recording,
            ImportPicker::Profiles,
        ]
        .into_iter()
        .zip(titles)
        {
            let item = if target == ImportPicker::Profiles {
                folder
            } else {
                file
            };
            if finish(ui, target, None).is_some()
                || ui.get_empty_import() != target
                || ui.invoke_import_title(target) != title
                || ui.get_import_notice().as_str() != format!("{item} {guidance}")
            {
                return Err(io::Error::other("Missing native chooser outcome"));
            }
            clear_recording_notice(ui);
            if ui.get_import_notice().is_empty() != (target != ImportPicker::Preferences) {
                return Err(io::Error::other("Recording close cleared the wrong notice"));
            }
            let sample = PathBuf::from("synthetic");
            if finish(ui, target, Some(sample.clone())) != Some(sample)
                || ui.get_empty_import() != ImportPicker::None
                || !ui.get_import_notice().is_empty()
            {
                return Err(io::Error::other("Selection retained a previous notice"));
            }
        }
    }
    apply_ui_language(ui, original).map_err(io::Error::other)?;
    if before
        != (
            ui.get_preferences_status_key(),
            ui.get_recording_status_key(),
            ui.get_recording_summary_present(),
            ui.get_oem_status_key(),
        )
    {
        return Err(io::Error::other("Picker changed the previous result"));
    }
    Ok(())
}
