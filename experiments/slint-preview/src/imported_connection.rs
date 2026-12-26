//! Reuse only the imported communication parameters. The selected port and
//! the validated connection target always belong to the current inventory.

use crate::{apply_ui_language, ports, PreferenceSummary, PreviewWindow, UiLanguage, UiStatus};
use slint::{ModelRc, SharedString, VecModel};
use std::io;

pub(crate) fn configure(ui: &PreviewWindow) {
    let labels: Vec<SharedString> = ports::BAUD_RATES
        .iter()
        .map(|rate| rate.to_string().into())
        .collect();
    ui.set_baud_choices(ModelRc::new(VecModel::from(labels)));
}

pub(super) fn synthetic_preferences() -> io::Result<crate::preferences::ExportedPreferences> {
    crate::preferences::ExportedPreferences::parse(br#"{
        "format":"obdium-legacy-preferences",
        "version":1,
        "settings":{
            "saveDtcs":true, "autoCheckCodes":false, "autoConnect":true,
            "hideNotifications":false, "showPartialVin":false, "deleteLogsOnExit":false,
            "connectionConfig":{"protocol":5,"baudRate":"115200","serialPort":"hidden-fixture-port"},
            "unitPreferences":{
                "speed":"MilesPerHour","distance":"Miles","temperature":"Fahrenheit",
                "torque":"FootPounds","pressure":"PSI","flowRate":"GallonsPerHour"
            }
        }
    }"#).map_err(|_| io::Error::other("Invalid synthetic preference export"))
}

fn verify_guard(
    ui: &PreviewWindow,
    loaded: bool,
    baud_index: i32,
    protocol_index: i32,
) -> io::Result<()> {
    ui.set_preference_summary(PreferenceSummary {
        loaded,
        baud_index,
        protocol_index,
        ..Default::default()
    });
    ui.invoke_apply_imported_connection();
    if ui.get_can_apply_imported_connection()
        || ui.get_baud_index() != 1
        || ui.get_protocol_index() != 3
        || !ui.get_connection_ready()
        || ui.get_selection_host() != "fixture"
        || ui.get_port_index() != -1
    {
        return Err(io::Error::other(
            "Unavailable imported settings changed the selection",
        ));
    }
    Ok(())
}

/// Exercise the actual selector bindings and invalidation callback without
/// enumerating ports, preparing a target or submitting a connection request.
pub(crate) fn verify_window(ui: &PreviewWindow) -> io::Result<()> {
    let original = UiLanguage::from_index(ui.get_language_index())
        .ok_or_else(|| io::Error::other("Invalid display language"))?;
    ui.set_port_index(-1);
    ui.set_baud_index(1);
    ui.set_protocol_index(3);
    ui.set_connection_ready(true);
    ui.set_selection_host("fixture".into());
    ui.set_selection_available(false);
    verify_guard(ui, true, 2, 5)?;
    ui.set_selection_available(true);
    ui.set_native_active(true);
    verify_guard(ui, true, 2, 5)?;
    ui.set_native_active(false);
    ui.set_demo_active(true);
    verify_guard(ui, true, 2, 5)?;
    ui.set_demo_active(false);
    for (baud, protocol) in [(-1, 0), (0, -1), (6, 5), (1, 10)] {
        verify_guard(ui, true, baud, protocol)?;
        if ui.get_has_imported_connection() || ui.get_imported_connection().is_empty() {
            return Err(io::Error::other(
                "Invalid imported settings appeared usable",
            ));
        }
    }
    for (language, text) in [
        (UiLanguage::English, "The imported connection settings are unavailable. Choose the baud rate and protocol manually."),
        (UiLanguage::PortuguesePortugal, "As definições de ligação importadas estão indisponíveis. Escolha manualmente a velocidade da porta série e o protocolo."),
    ] {
        apply_ui_language(ui, language).map_err(io::Error::other)?;
        if ui.get_imported_connection() != text {
            return Err(io::Error::other("Unavailable connection settings translation mismatch"));
        }
    }
    verify_guard(ui, false, 0, 0)?;
    if !ui.get_imported_connection().is_empty() {
        return Err(io::Error::other("Stale imported connection settings"));
    }
    ui.set_preference_summary(synthetic_preferences()?.summary());
    for (language, label) in [
        (
            UiLanguage::English,
            "Imported settings · 115200 Bd · KWP · fast init",
        ),
        (
            UiLanguage::PortuguesePortugal,
            "Definições importadas · 115200 Bd · KWP · início rápido",
        ),
    ] {
        apply_ui_language(ui, language).map_err(io::Error::other)?;
        if !ui.get_can_apply_imported_connection()
            || ui.get_imported_connection() != label
            || ui.get_preferences_detail().contains("hidden-fixture-port")
            || ui.get_baud_index() != 1
            || ui.get_protocol_index() != 3
        {
            return Err(io::Error::other(
                "Imported connection preview or manual selection changed",
            ));
        }
    }
    ui.invoke_apply_imported_connection();
    apply_ui_language(ui, original).map_err(io::Error::other)?;
    if ui.get_baud_index() != 2
        || ui.get_protocol_index() != 5
        || ui.get_port_index() != -1
        || ui.get_connection_ready()
        || !ui.get_selection_host().is_empty()
        || ui.get_selection_status_key() != UiStatus::SelectionChanged
    {
        return Err(io::Error::other(
            "Imported settings did not invalidate the previous target",
        ));
    }
    ui.set_preference_summary(PreferenceSummary::default());
    ui.set_selection_available(false);
    ui.set_selection_status_key(UiStatus::SelectionNone);
    ui.set_baud_index(0);
    ui.set_protocol_index(0);
    Ok(())
}
