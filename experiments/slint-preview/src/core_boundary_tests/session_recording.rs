use super::*;
use obdium::diagnostic_session::recording::RecordingPhase;

const PROBE_RESPONSE: &str = "7E8 06 41 00 00 18 00 00\r";
const PROTOCOL: &str = "A6\r";

fn connected() -> (DiagnosticSession, Rc<RefCell<FailureSessionWorkerState>>) {
    let (mut session, state, target) = new_failure_session();
    session.connect(target).unwrap();
    queue_session_result(&state, DiagnosticResult::Connect(Ok(())));
    assert!(session.poll());
    (session, state)
}

fn deliver_probe(session: &mut DiagnosticSession, state: &Rc<RefCell<FailureSessionWorkerState>>) {
    session.probe().unwrap();
    let recorded = obdium::replay::RecordedRead::test_probe(PROBE_RESPONSE, PROTOCOL).unwrap();
    let sequence = state.borrow().sequence;
    state.borrow_mut().recorded = Some((sequence, recorded));
    let capabilities =
        CapabilitySnapshot::from_offline_automatic_probe(PROTOCOL, PROBE_RESPONSE).unwrap();
    queue_session_result(state, DiagnosticResult::Probe(Ok(capabilities)));
    assert!(session.poll());
}

#[test]
fn a_simulated_probe_reaches_the_recording_only_after_opt_in() {
    let (mut session, state) = connected();
    deliver_probe(&mut session, &state);
    assert_eq!(session.recording_summary().entries, 0);
    session.start_recording().unwrap();
    deliver_probe(&mut session, &state);
    assert_eq!(session.recording_summary().entries, 2);
    assert_eq!(session.recording_summary().phase, RecordingPhase::Recording);
}

use crate::session_recording as controls;
use crate::{CaptureAction, CapturePhase};
use std::fs;

fn start(ui: &PreviewWindow, session: &Rc<RefCell<DiagnosticSession>>) {
    controls::update(ui, &session.borrow());
    assert!(ui.get_capture_start_available());
    ui.set_capture_consent(true);
    ui.invoke_control_capture(CaptureAction::Start);
    assert_eq!(
        session.borrow().recording_summary().phase,
        RecordingPhase::Recording
    );
    assert!(!ui.get_capture_consent());
    assert_eq!(ui.get_capture_phase(), CapturePhase::Recording);
}

#[test]
fn the_window_requires_new_consent_and_explicit_discard_and_keeps_unsaved_data_on_close() {
    let ui = headless_window();
    let (session, state) = connected();
    let session = Rc::new(RefCell::new(session));
    let export = Rc::new(RefCell::new(report_export::Export::default()));
    controls::attach_with_picker(&ui, session.clone(), export.clone(), |_| {
        || panic!("unexpected picker")
    });
    controls::update(&ui, &session.borrow());
    ui.invoke_show_session_recording();
    ui.invoke_control_capture(CaptureAction::Start);
    assert!(ui.get_capture_denied());
    assert_eq!(
        session.borrow().recording_summary().phase,
        RecordingPhase::Idle
    );
    ui.set_capture_consent(true);
    ui.invoke_prepare_visual_evidence(1, 0, true, true, false);
    assert!(!ui.get_capture_consent());
    ui.invoke_show_session_recording();
    start(&ui, &session);
    assert_eq!(state.borrow().submitted_requests, 1);
    deliver_probe(&mut session.borrow_mut(), &state);
    controls::update(&ui, &session.borrow());
    assert_eq!(ui.get_capture_count(), 2);
    assert!(ui.get_capture_bytes() > 0);
    for (language, heading, title) in [
        (
            UiLanguage::English,
            "Recording · 2 · Ctrl+6",
            "Save a request recording",
        ),
        (
            UiLanguage::PortuguesePortugal,
            "A gravar · 2 · Ctrl+6",
            "Guardar uma gravação de pedidos",
        ),
    ] {
        apply_ui_language(&ui, language).unwrap();
        assert_eq!(ui.get_capture_heading().as_str(), heading);
        assert_eq!(ui.get_capture_picker_title().as_str(), title);
        assert!(ui.get_capture_summary().contains("2"));
    }
    ui.invoke_prepare_visual_evidence(2, 0, true, true, false);
    assert!(controls::hold_close(
        &ui,
        &mut session.borrow_mut(),
        &export.borrow()
    ));
    assert_eq!(ui.get_capture_phase(), CapturePhase::Stopped);
    assert!(ui.get_capture_warning().contains("antes de fechar"));
    assert!(!session.borrow().is_closing());
    ui.invoke_control_capture(CaptureAction::Discard);
    assert_eq!(session.borrow().recording_summary().entries, 2);
    ui.set_capture_confirm_discard(true);
    ui.invoke_prepare_visual_evidence(5, 0, true, true, false);
    assert!(!ui.get_capture_confirm_discard());
    ui.invoke_show_session_recording();
    ui.set_capture_confirm_discard(true);
    ui.invoke_control_capture(CaptureAction::Discard);
    assert_eq!(ui.get_capture_phase(), CapturePhase::Idle);
    assert!(!ui.get_capture_confirm_discard());
    assert!(!controls::hold_close(
        &ui,
        &mut session.borrow_mut(),
        &export.borrow()
    ));
    assert_eq!(state.borrow().submitted_requests, 2);
}

#[test]
fn a_saved_recording_reopens_in_the_offline_panel_after_cancellation_and_collision() {
    let ui = headless_window();
    let (session, state) = connected();
    let session = Rc::new(RefCell::new(session));
    let export = Rc::new(RefCell::new(report_export::Export::default()));
    let root = std::env::temp_dir().join(format!("obdium-session-save-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let occupied = root.join("existing.jsonl");
    let wrong = root.join("report.json");
    let saved = root.join("gravação.jsonl");
    fs::write(&occupied, b"preserve").unwrap();
    let paths = VecDeque::from([
        None,
        Some(wrong.clone()),
        Some(occupied.clone()),
        Some(saved.clone()),
    ]);
    let paths = RefCell::new(paths);
    let main_thread = std::thread::current().id();
    controls::attach_with_picker(&ui, session.clone(), export.clone(), move |_| {
        let path = paths.borrow_mut().pop_front().expect("unexpected picker");
        move || {
            assert_ne!(std::thread::current().id(), main_thread);
            path
        }
    });
    ui.invoke_show_session_recording();
    start(&ui, &session);
    deliver_probe(&mut session.borrow_mut(), &state);
    ui.invoke_control_capture(CaptureAction::Stop);
    assert_eq!(ui.get_capture_phase(), CapturePhase::Stopped);
    session.borrow_mut().disconnect().unwrap();
    controls::update(&ui, &session.borrow());
    assert_eq!(ui.get_capture_count(), 2);
    apply_ui_language(&ui, UiLanguage::PortuguesePortugal).unwrap();
    for status in [
        ReportStatus::Cancelled,
        ReportStatus::Invalid,
        ReportStatus::Occupied,
        ReportStatus::Saved,
    ] {
        ui.set_capture_confirm_discard(true);
        ui.invoke_control_capture(CaptureAction::Save);
        assert_eq!(ui.get_capture_save_status(), ReportStatus::Choosing);
        assert!(!ui.get_capture_confirm_discard());
        assert!(controls::hold_close(
            &ui,
            &mut session.borrow_mut(),
            &export.borrow()
        ));
        ui.invoke_control_capture(CaptureAction::Save);
        ui.set_capture_confirm_discard(true);
        ui.invoke_control_capture(CaptureAction::Discard);
        assert_eq!(session.borrow().recording_summary().entries, 2);
        let outcome = export.borrow_mut().outcome_for_test();
        controls::finish(&ui, &mut session.borrow_mut(), outcome);
        assert_eq!(ui.get_capture_save_status(), status);
        assert!(!ui.get_capture_feedback().is_empty());
        if status != ReportStatus::Saved {
            assert_eq!(ui.get_capture_count(), 2);
            assert!(!saved.exists());
        }
    }
    assert!(ui.get_capture_feedback().contains("Gravação guardada"));
    assert_eq!(ui.get_capture_count(), 0);
    assert!(!controls::hold_close(
        &ui,
        &mut session.borrow_mut(),
        &export.borrow()
    ));
    assert_eq!(fs::read(&occupied).unwrap(), b"preserve");
    assert!(!wrong.exists());
    assert_eq!(fs::read_dir(&root).unwrap().count(), 2);
    let mut core = OBD::new();
    let summary = recording::start_replay(&mut core, &saved).unwrap();
    assert_eq!(summary.entry_count, 2);
    assert!(!summary.incomplete_final_entry);
    let entries = core.complete_ordered_entries().unwrap();
    assert_eq!(entries[0].request, "0100");
    assert_eq!(entries[0].response, PROBE_RESPONSE);
    assert_eq!(entries[1].request, "AT DPN");
    assert_eq!(entries[1].response, PROTOCOL);
    assert_eq!(state.borrow().submitted_requests, 3);
    fs::remove_file(occupied).unwrap();
    fs::remove_file(saved).unwrap();
    fs::remove_dir(root).unwrap();
}

#[test]
fn an_interruption_keeps_the_prefix_and_a_revoked_picker_cannot_create_a_file() {
    use obdium::diagnostic_session::report::ReportKind;
    use std::sync::mpsc::sync_channel;
    let ui = headless_window();
    let (mut session, state) = connected();
    session.start_recording().unwrap();
    deliver_probe(&mut session, &state);
    session.probe().unwrap();
    session.cancel().unwrap();
    controls::update(&ui, &session);
    assert_eq!(ui.get_capture_count(), 2);
    assert_eq!(ui.get_capture_phase(), CapturePhase::Interrupted);
    for (language, title) in [
        (UiLanguage::English, "Recording interrupted · Ctrl+6"),
        (
            UiLanguage::PortuguesePortugal,
            "Gravação interrompida · Ctrl+6",
        ),
    ] {
        apply_ui_language(&ui, language).unwrap();
        assert_eq!(ui.get_capture_heading().as_str(), title);
    }
    let root = std::env::temp_dir().join(format!("obdium-record-revoked-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let target = root.join("revoked.jsonl");
    let (send, received) = sync_channel(1);
    let mut export = report_export::Export::default();
    let status = export.start_recording(&session, move || {
        received
            .recv_timeout(std::time::Duration::from_secs(10))
            .unwrap();
        Some(target)
    });
    assert_eq!(status, ReportStatus::Choosing);
    ui.set_capture_save_status(status);
    assert!(controls::hold_close(&ui, &mut session, &export));
    assert_eq!(
        export.start(&session, ReportKind::Dtcs, |_| panic!("duplicate picker")),
        ReportStatus::Choosing
    );
    assert!(export.poll().is_none());
    session.discard_recording().unwrap();
    send.send(()).unwrap();
    controls::finish(&ui, &mut session, export.outcome_for_test());
    assert_eq!(ui.get_capture_save_status(), ReportStatus::Expired);
    assert_eq!(ui.get_capture_count(), 0);
    assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
    fs::remove_dir(root).unwrap();
}
