//! Read-only companion to the private installer tests. Run before the
//! ordinary disconnected window smoke resets its language and preferences.
use super::{
    apply_ui_language, display_preferences, imported_connection, recording, render_preferences,
    PreferencesStore, PreviewWindow, RuntimePaths, UiLanguage, UiStatus, UnitStatus, OBD,
};
use std::io;

type Check = Result<(), Box<dyn std::error::Error>>;

fn check_roots(paths: &RuntimePaths) -> Check {
    let home = std::env::current_dir()?.join("test home");
    let config = home.join(".config");
    let (key, data) = if cfg!(windows) {
        ("APPDATA", config.clone())
    } else {
        ("XDG_CONFIG_HOME", home.join(".local/share"))
    };
    let root = std::env::current_dir()?.canonicalize()?.join("test home");
    let app = data.join("com.obdium.app");
    if std::env::var_os(key).as_deref() != Some(config.as_os_str())
        || paths.app_data_dir() != app
        || config.join("obdium").canonicalize()? != root.join(".config/obdium")
        || app.canonicalize()? != root.join(app.strip_prefix(&home)?)
    {
        return Err(io::Error::other("Expected an isolated installation test home").into());
    }
    Ok(())
}

fn check_preferences(ui: &PreviewWindow) -> Check {
    let store = PreferencesStore::for_current_user()?;
    let Some(language @ UiLanguage::PortuguesePortugal) = store.load_ui_language()? else {
        return Err(io::Error::other("Missing test language").into());
    };
    apply_ui_language(ui, language)?;
    let units = display_preferences::State::default();
    render_preferences(ui, Some(&store), false, &units);
    let expected = imported_connection::synthetic_preferences()?.summary();
    let mut previous = expected.clone();
    previous.auto_connect = false;
    if ui.get_preferences_status_key() != UiStatus::PreferencesSnapshotLoaded
        || ui.get_preference_summary() != expected
        || !ui.get_preferences_backup_available()
        || store.read_backup()?.summary() != previous
        || ui.get_port_index() != -1
        || ui.get_connection_ready()
        || ui.get_can_apply_imported_connection()
    {
        return Err(io::Error::other("Unexpected test preferences or connection state").into());
    }
    // Local v1 overrides must still win for speed and temperature. The
    // other four choices must continue to come from the imported snapshot.
    if ui.get_unit_status() != UnitStatus::Loaded
        || ui.get_saved_speed_index() != 1
        || ui.get_saved_temperature_index() != 1
        || ui.get_recorded_speed_unit() != "km/h"
        || ui.get_recorded_temperature_unit() != "°C"
        || ui.get_extra_units()
            != "Distância mi · Binário ft·lbf · Pressão PSI · Caudal de combustível gal EUA/h"
    {
        return Err(io::Error::other("Unexpected test display units").into());
    }
    Ok(())
}

fn check_recording(paths: &RuntimePaths) -> Check {
    let mut core = OBD::new_with_runtime_paths(paths.clone());
    let summary = recording::start_replay(&mut core, &paths.requests_log())?;
    let entries = core.complete_ordered_entries();
    if summary.incomplete_final_entry
        || summary.non_empty_response_count != 1
        || summary.empty_response_count != 1
        || !matches!(entries.as_deref(), Some([first, second])
             if first.request == "010D" && first.response == "41 0D 2A"
                 && second.request == "010C" && second.response.is_empty())
    {
        return Err(io::Error::other("Unexpected test recording").into());
    }
    Ok(())
}

pub(super) fn verify(ui: &PreviewWindow, paths: &RuntimePaths) -> Check {
    check_roots(paths)?;
    // Check that the installed build can query this volume, even when it
    // has too little space to install. Never extract data during a smoke test.
    super::catalogue_space::available_bytes(paths.app_data_dir())?;
    check_preferences(ui)?;
    check_recording(paths)
}
