//! The session owns all captured data. The window only requests transitions.
use crate::{
    report_export::{dialog, Export, Outcome},
    CaptureAction, CapturePhase, PreviewWindow, ReportStatus,
};
use obdium::diagnostic_session::{recording::RecordingPhase, DiagnosticSession};
use slint::ComponentHandle;
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

pub(super) fn update(ui: &PreviewWindow, session: &DiagnosticSession) {
    let summary = session.recording_summary();
    let phase = match summary.phase {
        RecordingPhase::Idle => CapturePhase::Idle,
        RecordingPhase::Recording => CapturePhase::Recording,
        RecordingPhase::Stopped => CapturePhase::Stopped,
        RecordingPhase::Interrupted => CapturePhase::Interrupted,
        RecordingPhase::LimitReached => CapturePhase::LimitReached,
    };
    let available = session.can_start_recording();
    if !available {
        ui.set_capture_consent(false);
    }
    if phase != ui.get_capture_phase() {
        ui.set_capture_confirm_discard(false);
        ui.set_capture_denied(false);
    }
    ui.set_capture_start_available(available);
    ui.set_capture_phase(phase);
    // The core bounds these values to 100,000 and 16 MiB respectively.
    ui.set_capture_count(summary.entries as i32);
    ui.set_capture_bytes(summary.bytes as i32);
}

fn control<Picker: FnOnce() -> Option<PathBuf> + Send + 'static>(
    ui: &PreviewWindow,
    session: &mut DiagnosticSession,
    export: &mut Export,
    action: CaptureAction,
    new_picker: impl FnOnce(&PreviewWindow) -> Picker,
) {
    if export.busy() && action != CaptureAction::Stop {
        ui.set_capture_consent(false);
        ui.set_capture_confirm_discard(false);
        return;
    }
    let accepted = match action {
        CaptureAction::Start => ui.get_capture_consent() && session.start_recording().is_ok(),
        CaptureAction::Stop => session.stop_recording().is_ok(),
        CaptureAction::Discard => {
            ui.get_capture_confirm_discard() && session.discard_recording().is_ok()
        }
        CaptureAction::Save => {
            ui.set_capture_save_status(export.start_recording(session, new_picker(ui)));
            true
        }
    };
    if accepted && action != CaptureAction::Save {
        ui.set_capture_save_status(ReportStatus::Idle);
        ui.set_capture_exit_notice(false);
    }
    ui.set_capture_consent(false);
    ui.set_capture_confirm_discard(false);
    update(ui, session);
    ui.set_capture_denied(!accepted);
}

pub(super) fn attach(
    ui: &PreviewWindow,
    session: Rc<RefCell<DiagnosticSession>>,
    export: Rc<RefCell<Export>>,
) {
    attach_with_picker(ui, session, export, |ui| {
        let picker = dialog(ui)
            .set_title(ui.get_capture_picker_title().as_str())
            .set_file_name("obdium-requests.jsonl")
            .add_filter("JSON Lines", &["jsonl"]);
        move || picker.save_file()
    });
}

pub(super) fn attach_with_picker<Picker: FnOnce() -> Option<PathBuf> + Send + 'static>(
    ui: &PreviewWindow,
    session: Rc<RefCell<DiagnosticSession>>,
    export: Rc<RefCell<Export>>,
    new_picker: impl Fn(&PreviewWindow) -> Picker + 'static,
) {
    let weak = ui.as_weak();
    ui.on_control_capture(move |action| {
        if let Some(ui) = weak.upgrade() {
            control(
                &ui,
                &mut session.borrow_mut(),
                &mut export.borrow_mut(),
                action,
                &new_picker,
            );
        }
    });
}

pub(super) fn finish(ui: &PreviewWindow, session: &mut DiagnosticSession, outcome: Outcome) {
    match outcome {
        Outcome::Report(status) => ui.set_report_status(status),
        Outcome::Monitor(status) => ui.set_monitor_export_status(status),
        Outcome::Recording(recording, status) => {
            if status == ReportStatus::Saved {
                if !session.release_saved_recording(&recording) {
                    // An earlier save cannot confirm or clear newer data.
                    ui.set_capture_save_status(ReportStatus::Idle);
                    update(ui, session);
                    return;
                }
                ui.set_capture_exit_notice(false);
            }
            ui.set_capture_confirm_discard(false);
            ui.set_capture_save_status(status);
            update(ui, session);
        }
    }
}

/// Keep native picker parents alive. Never tear down other workers when a
/// user still needs to choose what happens to their in-memory recording.
pub(super) fn hold_close(
    ui: &PreviewWindow,
    session: &mut DiagnosticSession,
    export: &Export,
) -> bool {
    if export.busy() {
        return true;
    }
    if session.recording_summary().phase == RecordingPhase::Recording {
        if session.stop_recording().is_err() {
            return true;
        }
        update(ui, session);
    }
    if session.recording_summary().entries == 0 {
        return false;
    }
    ui.set_capture_exit_notice(true);
    ui.set_capture_confirm_discard(false);
    ui.invoke_show_session_recording();
    true
}
