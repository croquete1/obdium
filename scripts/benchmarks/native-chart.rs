//! Build only in a disposable copy using native_chart.py.
use tauri::{Emitter, Manager};

#[tauri::command]
fn sample(window: tauri::WebviewWindow, value: Option<u16>, sequence: u16) -> Result<(), ()> {
    if !(1..=115).contains(&sequence) || value.is_some_and(|rpm| rpm > 1500) {
        return Err(());
    }
    let payload = serde_json::json!({
        "sessionId": "2",
        "name": "RPM",
        "value": value,
        "unit": if value.is_some() { "RPM" } else { "NO DATA" }
    });
    window.emit("update-graphs", payload).map_err(|_| ())?;
    // The WebView handles these events in order. Never infer delivery from invoke().
    window.emit("benchmark-delivered", sequence).map_err(|_| ())
}

#[tauri::command]
fn finish(window: tauri::WebviewWindow, report: serde_json::Value) {
    let line = report.to_string();
    if line.len() <= 4096 {
        println!("OBDIUM_CHART_BENCHMARK {line}");
    }
    window.app_handle().exit(i32::from(
        !report.is_object() || report.get("error").is_some(),
    ));
}

fn main() -> tauri::Result<()> {
    let scale = match std::env::args().nth(1).as_deref() {
        Some("100") => 1.0,
        Some("150") => 1.5,
        _ => return Err(std::io::Error::other("Expected scale 100 or 150").into()),
    };
    tauri::Builder::default()
        .setup(move |app| {
            let window = app
                .get_webview_window("main")
                .ok_or_else(|| std::io::Error::other("No chart window"))?;
            window.set_size(tauri::PhysicalSize::new(
                (960.0 * scale) as u32,
                (540.0 * scale) as u32,
            ))?;
            window.set_zoom(scale / window.scale_factor()?)?;
            Ok(())
        })
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .invoke_handler(tauri::generate_handler![sample, finish])
        .run(tauri::generate_context!())
}
