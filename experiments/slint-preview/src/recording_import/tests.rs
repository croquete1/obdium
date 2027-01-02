use super::*;
use crate::{core_boundary_tests::headless_window, recording::tests::TemporaryRecording};
use obdium::live_data::LivePid;
use slint::Model;
use std::sync::Arc;
use std::time::{Duration, Instant};

const SPEED: &[u8] = br#"[
    {"request":"010D","request_type":"PIDCommand","response":"7E8 03 41 0D 00"},
    {"request":"010D","request_type":"PIDCommand","response":"7E8 03 41 0D 2A"}
]"#;

fn session(ui: &PreviewWindow) -> Rc<Imports> {
    let imports = Imports::attach(ui, Rc::default(), Rc::default(), true);
    imports.poll(ui, UnitPreferences::default());
    imports
}

fn drain(ui: &PreviewWindow, imports: &Imports) {
    let until = Instant::now() + Duration::from_secs(5);
    while !ui.get_recording_import_available() || ui.get_recording_replay_pending() {
        imports.poll(ui, UnitPreferences::default());
        assert!(Instant::now() < until, "file replay did not settle");
        std::thread::yield_now();
    }
}

fn open(ui: &PreviewWindow, imports: &Imports, path: PathBuf) {
    imports.choose(ui, || Some(path));
    assert!(!ui.get_recording_import_available());
    drain(ui, imports);
}

fn next_speed(ui: &PreviewWindow, imports: &Imports, hex: &str, position: &str) {
    imports
        .active
        .borrow_mut()
        .as_mut()
        .unwrap()
        .submit_next(LivePid::VehicleSpeed)
        .unwrap();
    ui.set_recording_replay_pending(true);
    imports.choose(ui, || panic!("a read is pending"));
    drain(ui, imports);
    assert_eq!(
        ui.get_recording_replay_status_key(),
        UiStatus::RecordingReplayResponse
    );
    let rows = ui.get_recording_replay_rows();
    assert_eq!(rows.row_count(), 1);
    let row = rows.row_data(0).unwrap();
    assert_eq!(row.payload.as_str(), hex);
    assert_eq!(row.sample.entry.as_str(), position);
    assert_eq!(ui.get_recorded_history().positions.as_str(), position);
}

#[test]
fn rejected_selection_keeps_the_loaded_bytes_plot_and_next_exact_reading() {
    let ui = headless_window();
    let imports = session(&ui);
    let old = TemporaryRecording::new(SPEED);
    open(&ui, &imports, old.0.clone());
    let saved = imports.entries.borrow().clone().unwrap();
    next_speed(&ui, &imports, "41 0D 00", "1");
    assert_eq!(ui.get_recorded_history().charts.row_count(), 1);
    // The original file can disappear. Recovery must not reopen it or reset the cursor.
    let missing = old.0.clone();
    drop(old);
    let invalid = TemporaryRecording::new(br#"{"version":"unsupported"}"#);
    let huge = TemporaryRecording::new(b"");
    std::fs::OpenOptions::new()
        .write(true)
        .open(&huge.0)
        .unwrap()
        .set_len(obdium::replay::MAX_RECORDING_BYTES + 1)
        .unwrap();
    for (path, status, english, portuguese) in [
        (
            missing,
            UiStatus::RecordingReadFailed,
            "The selected recording could not be read",
            "Não foi possível ler a gravação selecionada",
        ),
        (
            huge.0.clone(),
            UiStatus::RecordingFileTooLarge,
            "The recording exceeds the 16 MiB import limit",
            "A gravação excede o limite de importação de 16 MiB",
        ),
        (
            invalid.0.clone(),
            UiStatus::RecordingInvalid,
            "The recording is invalid or uses an unsupported format",
            "A gravação é inválida ou usa um formato não suportado",
        ),
    ] {
        open(&ui, &imports, path);
        assert!(Arc::ptr_eq(
            imports.entries.borrow().as_ref().unwrap(),
            &saved
        ));
        assert_eq!(ui.get_recording_status_key(), UiStatus::RecordingImported);
        assert_eq!(ui.get_recording_replacement_key(), status);
        crate::apply_ui_language(&ui, crate::UiLanguage::English).unwrap();
        assert_eq!(
            ui.get_recording_replacement().as_str(),
            format!("{english}. The previous recording is still open.")
        );
        crate::apply_ui_language(&ui, crate::UiLanguage::PortuguesePortugal).unwrap();
        assert_eq!(
            ui.get_recording_replacement().as_str(),
            format!("{portuguese}. A gravação anterior continua aberta.")
        );
        assert!(ui.get_recording_replay_available());
        assert_eq!(
            ui.get_recording_replay_rows()
                .row_data(0)
                .unwrap()
                .payload
                .as_str(),
            "41 0D 00"
        );
        assert_eq!(ui.get_recorded_history().positions.as_str(), "1");
        assert_eq!(ui.get_recorded_history().charts.row_count(), 1);
    }
    assert_eq!(
        std::fs::read(&invalid.0).unwrap(),
        br#"{"version":"unsupported"}"#
    );
    imports.choose(&ui, || None);
    assert!(ui.get_recording_replacement().is_empty());
    assert!(ui.get_recording_import_available());
    next_speed(&ui, &imports, "41 0D 2A", "2");
    let other = TemporaryRecording::new(br#"[{"request":"010D","response":"7E8 03 41 0D 14"}]"#);
    open(&ui, &imports, other.0.clone());
    assert!(!Arc::ptr_eq(
        imports.entries.borrow().as_ref().unwrap(),
        &saved
    ));
    assert_eq!(ui.get_recording_entry_count().as_str(), "1");
    assert_eq!(ui.get_recording_replay_rows().row_count(), 0);
    assert_eq!(ui.get_recorded_history().charts.row_count(), 0);
    assert!(ui.get_recording_replacement().is_empty());
    next_speed(&ui, &imports, "41 0D 14", "1");
}

#[test]
fn a_closed_or_stopped_recording_cannot_reappear_from_a_dialog_or_late_reader() {
    let ui = headless_window();
    let imports = session(&ui);
    let file = TemporaryRecording::new(SPEED);
    let invalid = TemporaryRecording::new(b"not json");
    open(&ui, &imports, invalid.0.clone());
    assert_eq!(ui.get_recording_status_key(), UiStatus::RecordingInvalid);
    assert!(ui.get_recording_replacement().is_empty());
    assert!(!ui.get_recording_replay_available());
    open(&ui, &imports, file.0.clone());
    imports.choose(&ui, || {
        imports.poll(&ui, UnitPreferences::default());
        imports.choose(&ui, || panic!("nested chooser"));
        ui.invoke_close_recording();
        assert!(!ui.get_recording_import_available());
        imports.choose(&ui, || panic!("a native picker is still open"));
        Some(file.0.clone())
    });
    drain(&ui, &imports);
    assert!(!ui.get_recording_summary_present());
    assert!(imports.active.borrow().is_none());
    open(&ui, &imports, file.0.clone());
    imports.choose(&ui, || Some(file.0.clone()));
    assert_eq!(
        ui.get_recording_replacement_key(),
        UiStatus::RecordingLoading
    );
    assert!(ui.get_recording_replay_pending());
    ui.invoke_close_recording();
    assert!(!ui.get_recording_import_available());
    imports.choose(&ui, || panic!("cannot queue a third reader"));
    drain(&ui, &imports);
    assert_eq!(
        ui.get_recording_status_key(),
        UiStatus::RecordingNotImported
    );
    assert!(imports.active.borrow().is_none());
    assert!(imports.entries.borrow().is_none());
    assert!(!ui.get_recording_summary_present());
    assert!(!ui.get_recording_replay_available());
    assert!(!ui.get_recording_replay_pending());
    open(&ui, &imports, file.0.clone());
    imports.choose(&ui, || Some(file.0.clone()));
    imports.stop();
    imports.poll(&ui, UnitPreferences::default());
    assert!(!ui.get_recording_import_available());
    assert!(imports.active.borrow().is_none());
    assert!(imports.entries.borrow().is_none());
}

#[test]
fn replacing_a_complete_snapshot_with_a_partial_recording_preserves_the_partial_restrictions() {
    let ui = headless_window();
    let imports = session(&ui);
    let complete = TemporaryRecording::new(SPEED);
    let partial = TemporaryRecording::new(
        br#"{"request":"010D","response":"7E8 03 41 0D 00"}
{"request":"01"#,
    );
    let invalid = TemporaryRecording::new(b"not json");
    open(&ui, &imports, complete.0.clone());
    next_speed(&ui, &imports, "41 0D 00", "1");
    open(&ui, &imports, partial.0.clone());
    assert_eq!(ui.get_recording_status_key(), UiStatus::RecordingPartial);
    assert!(ui.get_recording_incomplete());
    assert!(imports.entries.borrow().is_none());
    assert_eq!(ui.get_recording_entry_count().as_str(), "1");
    assert_eq!(ui.get_recorded_history().charts.row_count(), 0);
    assert_eq!(ui.get_recording_replay_rows().row_count(), 0);
    open(&ui, &imports, invalid.0.clone());
    assert_eq!(
        ui.get_recording_replacement_key(),
        UiStatus::RecordingInvalid
    );
    assert_eq!(ui.get_recording_status_key(), UiStatus::RecordingPartial);
    assert!(ui.get_recording_incomplete());
    assert!(imports.entries.borrow().is_none());
    open(&ui, &imports, complete.0.clone());
    assert!(!ui.get_recording_incomplete());
    assert!(imports.entries.borrow().is_some());
    assert!(ui.get_recording_replacement().is_empty());
}
