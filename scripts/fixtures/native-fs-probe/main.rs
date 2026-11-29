//! Disposable CI-only binary. No OBD initialization or vehicle access.
use serde::Serialize;
use std::{env, fs, path::PathBuf};
use tauri::{AppHandle, Manager};
use tauri_plugin_fs::FsExt;

const AUTO_JSON: &str = "{\n  \"source\": \"synthetic — automático\"\n}";
const SELECTED_JSON: &str = "{\n  \"source\": \"synthetic — manual\"\n}";

#[derive(Serialize)]
struct Paths {
    selected: String,
    unrelated: String,
    phase: String,
}

fn root() -> Result<PathBuf, String> {
    env::var_os("OBDIUM_PROBE_ROOT")
        .map(PathBuf::from)
        .ok_or_else(|| "Missing isolated probe root".into())
}

fn phase() -> Result<String, String> {
    let value = env::var("OBDIUM_PROBE_PHASE").map_err(|e| e.to_string())?;
    if value == "initial" || value == "restart" {
        Ok(value)
    } else {
        Err("Invalid phase".into())
    }
}

fn selected() -> Result<PathBuf, String> {
    Ok(root()?.join("external/selected.json"))
}

#[tauri::command]
fn probe_paths() -> Result<Paths, String> {
    Ok(Paths {
        selected: selected()?.to_string_lossy().into_owned(),
        unrelated: root()?.join("external/unselected.json").to_string_lossy().into_owned(),
        phase: phase()?,
    })
}

// Models the dynamic scope grant used by the dialog plugin, not a real picker.
// No arbitrary path parameter; only the synthetic selected file.
#[tauri::command]
fn grant_selected(app: AppHandle) -> Result<(), String> {
    if phase()? != "initial" {
        return Err("Grant forbidden after restart".into());
    }
    app.fs_scope().allow_file(selected()?).map_err(|e| e.to_string())
}

fn verify_disk(app: &AppHandle) -> Result<(), String> {
    let data = app.path().app_data_dir().map_err(|e| e.to_string())?;
    if fs::read_to_string(data.join("dtc_log.json")).map_err(|e| e.to_string())? != AUTO_JSON {
        return Err("Automatic content mismatch".into());
    }
    if fs::read_to_string(selected()?).map_err(|e| e.to_string())? != SELECTED_JSON {
        return Err("Selected content mismatch".into());
    }
    if data.join("unselected.json").exists() || root()?.join("external/unselected.json").exists() {
        return Err("Unexpected unrelated file".into());
    }
    Ok(())
}

#[tauri::command]
fn probe_finish(app: AppHandle, passed: bool, message: String) {
    let result = if passed {
        verify_disk(&app).and_then(|()| {
            fs::write(root()?.join(format!("result-{}", phase()?)), "PASS")
                .map_err(|e| e.to_string())
        })
    } else {
        Err(message)
    };
    match result {
        Ok(()) => {
            println!("Native fixture passed");
            app.exit(0);
        }
        Err(error) => {
            eprintln!("Native fixture failed: {error}");
            app.exit(1);
        }
    }
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_shell::init())
        .invoke_handler(tauri::generate_handler![probe_paths, grant_selected, probe_finish])
        .setup(|app| {
            let data = app.path().app_data_dir()?;
            let expected_id = env::var("OBDIUM_PROBE_ID")?;
            if !expected_id.starts_with("com.obdium.fsprobe.r")
                || data.file_name().and_then(|name| name.to_str()) != Some(expected_id.as_str())
            {
                return Err(std::io::Error::other("Unexpected fixture app-data root").into());
            }
            fs::create_dir_all(&data)?;
            if env::var("OBDIUM_PROBE_PHASE")? == "initial"
                && (data.join("dtc_log.json").exists() || data.join("unselected.json").exists())
            {
                return Err(std::io::Error::other("Fixture data is not fresh").into());
            }
            // Confirm the app-data directory is writable via the OS independently.
            let control = data.join("os-control");
            fs::write(&control, "control")?;
            fs::remove_file(control)?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("run disposable native fixture");
}
