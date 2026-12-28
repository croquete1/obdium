// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod blocking;
mod bridge;
mod poll_schedule;
mod stats;

use bridge::events::{
    do_send_connection_status, listen_connect_elm, listen_decode_vin, listen_send_ports,
};
use obdium::{
    vin::{prepare_vpic_database, VpicPreparation, APP_DATA_DIR},
    RuntimePaths, OBD,
};

use std::{
    io::Error,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};
use tauri::{
    async_runtime::{spawn, RuntimeHandle},
    Emitter, Listener, Manager, WebviewWindow,
};
use tokio::time::sleep;

use crate::bridge::{events::listen_track_custom_pid, FrontendNotification};

async fn run_on_blocking_executor<T, F>(runtime: RuntimeHandle, work: F) -> tauri::Result<T>
where
    F: FnOnce() -> T + Send + 'static,
    T: Send + 'static,
{
    runtime.spawn_blocking(work).await
}

/// Loads the `vpic.sqlite` file by decoding the
/// `vpic.sqlite.xz` file.
///
/// This alternative was created to avoid having to break the bank
/// paying for Git LFS to store a single, static 1.3GB file.
///
/// The VPIC sqlite database is critical for receiving information from a VIN
/// in the VIN decoder.
fn try_load_vpic_database(
    window: &Arc<WebviewWindow>,
    db_path: PathBuf,
    xz_path: PathBuf,
) -> Result<(), Error> {
    let result = prepare_vpic_database(&xz_path, &db_path);
    let description = match &result {
        Ok(VpicPreparation::AlreadyPresent) => return Ok(()),
        Ok(VpicPreparation::Installed) => "Local VIN database prepared successfully.",
        Err(_) => "Local VIN database preparation failed. Any invalid files were kept with an .invalid suffix; restart the app to retry.",
    };
    let _ = window.emit(
        "display-notification",
        FrontendNotification {
            title: "VIN Decoder Database",
            description,
        },
    );
    result.map(|_| ())
}

fn connect_obd(
    window: &WebviewWindow,
    port: String,
    baud_rate: u32,
    protocol: u8,
    runtime_paths: RuntimePaths,
) -> Option<OBD> {
    // Try to connect obd
    let mut obd = OBD::new_with_runtime_paths(runtime_paths);

    match obd.connect(&port, baud_rate, protocol) {
        Ok(()) => Some(obd),
        Err(error) => {
            do_send_connection_status(
                window,
                &obd,
                format!("Failed to connect. Error: {error}"),
                false,
                None,
            );

            None
        }
    }
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_shell::init())
        .setup(|app| {
            let window = Arc::new(
                app.get_webview_window("main")
                    .ok_or_else(|| Error::other("main application window unavailable"))?,
            );

            let app_data_dir = app.path().app_data_dir()?;
            let resource_archive = app
                .path()
                .resolve("data/vpic.sqlite.xz", tauri::path::BaseDirectory::Resource)?;
            let resource_data_dir = resource_archive
                .parent()
                .ok_or_else(|| Error::other("resolved VPIC archive has no parent directory"))?
                .to_path_buf();
            let runtime_paths = RuntimePaths::new(resource_data_dir, app_data_dir.clone())?;
            runtime_paths.ensure_app_data_dir()?;
            APP_DATA_DIR.get_or_init(|| app_data_dir.clone());
            let db_path = runtime_paths.vpic_database();
            let xz_path = resource_archive;

            // Make every request handler available before acknowledging a page.
            // A reload only changes the page identity, never the number of listeners.
            let connecting = Arc::new(Mutex::new(()));
            listen_send_ports(&window);
            listen_track_custom_pid(&window);
            listen_decode_vin(&window, runtime_paths.clone());
            listen_connect_elm(&window, runtime_paths, Arc::clone(&connecting));

            let target = Arc::clone(&window);
            let preparation_started = AtomicBool::new(false);
            window.listen("frontend-loaded", move |event| {
                let attempt = connecting.try_lock();
                let Some(ready) =
                    bridge::CUSTOM_PIDS_TRACKED
                        .try_lock()
                        .ok()
                        .and_then(|mut registry| {
                            registry.page_loaded(
                                event.payload(),
                                attempt.is_err(),
                                std::time::Instant::now(),
                            )
                        })
                else {
                    return;
                };
                drop(attempt);
                let _ = target.emit("frontend-ready", ready);
                if preparation_started.swap(true, Ordering::AcqRel) {
                    return;
                }
                let window_arc = Arc::clone(&target);
                let db_path = db_path.clone();
                let xz_path = xz_path.clone();
                spawn(async move {
                    sleep(Duration::from_secs(1)).await;

                    // load vpic database
                    match run_on_blocking_executor(tauri::async_runtime::handle(), move || {
                        try_load_vpic_database(&window_arc, db_path, xz_path)
                    })
                    .await
                    {
                        Ok(Ok(())) => {}
                        Ok(Err(error)) => eprintln!("[LOAD_VPIC_DATABASE] {error}"),
                        Err(error) => {
                            eprintln!("[LOAD_VPIC_DATABASE] blocking worker failed: {error}")
                        }
                    }
                });
            });

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod version_tests {
    /// BUG-013: the installer version comes from `tauri.conf.json`, the
    /// binary's from `Cargo.toml`. They must not drift apart.
    #[test]
    fn tauri_config_version_matches_cargo_package_version() {
        let config: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json"))
            .expect("tauri.conf.json is valid JSON");
        assert_eq!(
            config["version"].as_str(),
            Some(env!("CARGO_PKG_VERSION")),
            "update tauri.conf.json and Cargo.toml together"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{run_on_blocking_executor, RuntimeHandle};
    use std::{sync::mpsc, thread, time::Duration};
    use tokio::{runtime::Builder, sync::oneshot};

    #[test]
    fn blocking_vpic_work_does_not_block_single_thread_async_executor() {
        let runtime = Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("test runtime should build");
        let runtime_handle = RuntimeHandle::Tokio(runtime.handle().clone());
        let (started_tx, started_rx) = oneshot::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let (observer_tx, observer_rx) = mpsc::channel();

        let watchdog_release = release_tx.clone();
        let watchdog = thread::spawn(move || {
            let observer_ran_while_work_was_blocked =
                observer_rx.recv_timeout(Duration::from_secs(5)).is_ok();
            let _ = watchdog_release.send(());
            !observer_ran_while_work_was_blocked
        });

        let result = runtime.block_on(async move {
            let worker = tokio::spawn(async move {
                run_on_blocking_executor(runtime_handle, move || {
                    let _ = started_tx.send(());
                    let _ = release_rx.recv();
                })
                .await
            });

            started_rx
                .await
                .expect("blocking work should start on its executor");

            let observer = tokio::spawn(async move {
                observer_tx
                    .send(())
                    .expect("watchdog should still be waiting");
            });
            observer
                .await
                .expect("async executor should run the observer");

            worker
                .await
                .expect("blocking work should finish without panicking")
        });

        assert!(
            !watchdog.join().expect("watchdog should finish"),
            "blocking work prevented the async executor from progressing"
        );
        assert!(result.is_ok(), "blocking task should join successfully");
    }
}
