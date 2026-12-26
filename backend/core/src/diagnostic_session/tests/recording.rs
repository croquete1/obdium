use super::*;
use crate::replay::{export_legacy_array, parse_recording, ReadCapture, RecordedRead};
use crate::Command;

fn probe_group() -> RecordedRead {
    let mut group = ReadCapture::default();
    group.sent(&Command::new_pid(b"0100"));
    group.received("7E8 06 41 00 00 18 00 00\r");
    group.sent(&Command::new_at(b"AT DPN"));
    group.received("A6\r");
    group.finish().unwrap()
}

fn speed_group() -> RecordedRead {
    let mut group = ReadCapture::default();
    group.sent(&Command::new_pid(b"010D"));
    group.received("7E8 03 41 0D 00\r");
    group.finish().unwrap()
}

fn recording_with_probe() -> (DiagnosticSession, Rc<RefCell<FakeState>>) {
    let (mut session, state) = session_with_fake();
    session.connect(target()).unwrap();
    complete_connect(&mut session, &state);
    session.start_recording().unwrap();
    session.probe().unwrap();
    assert!(state.borrow().record_requested);
    state.borrow_mut().recorded = Some(probe_group());
    complete_probe(&mut session, &state);
    assert_eq!(session.recording_summary().entries, 2);
    (session, state)
}

#[test]
fn starting_and_stopping_do_not_dispatch_or_refresh_capabilities() {
    let (mut session, state) = session_with_fake();
    assert_eq!(session.recording_summary().phase, RecordingPhase::Idle);
    assert_eq!(
        session.start_recording(),
        Err(DiagnosticSessionError::InvalidState)
    );
    session.connect(target()).unwrap();
    assert!(!state.borrow().record_requested);
    assert!(!session.can_start_recording());
    complete_connect(&mut session, &state);
    session.probe().unwrap();
    assert!(!session.can_start_recording());
    assert!(!state.borrow().record_requested);
    state.borrow_mut().recorded = Some(probe_group());
    complete_probe(&mut session, &state);
    assert_eq!(session.recording_summary().entries, 0);
    assert!(session.can_start_recording());
    let calls = state.borrow().requests.len();
    let observed = session.capabilities_observed_at();
    session.start_recording().unwrap();
    assert!(session.start_recording().is_err());
    assert!(session.discard_recording().is_err());
    assert!(session.prepare_recording_export().is_none());
    session.stop_recording().unwrap();
    assert!(session.stop_recording().is_err());
    assert!(session.prepare_recording_export().is_none());
    assert!(session.can_start_recording());
    assert_eq!(state.borrow().requests.len(), calls);
    assert_eq!(session.capabilities_observed_at(), observed);
    assert!(session.can_read_live(LivePid::VehicleSpeed));
}

#[test]
fn only_accepted_reads_are_exportable_and_cancelling_a_picker_is_retryable() {
    let (mut session, state) = recording_with_probe();
    session.read_live(LivePid::VehicleSpeed).unwrap();
    assert!(state.borrow().record_requested);
    state.borrow_mut().recorded = Some(speed_group());
    complete(
        &state,
        last_sequence(&state),
        DiagnosticResult::Live(Ok(speed_read())),
    );
    assert!(session.poll());
    assert_eq!(session.recording_summary().entries, 3);
    assert!(session.prepare_recording_export().is_none());
    session.stop_recording().unwrap();
    assert!(!session.can_start_recording());
    assert!(session.start_recording().is_err());
    drop(session.prepare_recording_export().unwrap());
    let prepared = session.prepare_recording_export().unwrap();
    let bytes = prepared.json_lines().unwrap();
    let rows = parse_recording(bytes).unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(session.recording_summary().bytes, bytes.len());
    assert_eq!(rows[0]["request"], "0100");
    assert_eq!(rows[1]["request"], "AT DPN");
    assert_eq!(rows[2]["request"], "010D");
    assert_eq!(rows[2]["response"], "7E8 03 41 0D 00\r");
    assert_eq!(
        parse_recording(&export_legacy_array(bytes).unwrap()).unwrap(),
        rows
    );
    session.discard_recording().unwrap();
    assert!(prepared.json_lines().is_none());
    assert!(session.can_start_recording());
    session.start_recording().unwrap();
    assert_eq!(session.recording_summary().entries, 0);
    assert!(!session.can_read_live(LivePid::VehicleSpeed));
}

#[test]
fn disconnect_freezes_the_prefix_and_reconnection_cannot_add_to_or_replace_it() {
    let (mut session, state) = recording_with_probe();
    session.disconnect().unwrap();
    assert!(!state.borrow().record_requested);
    let export = session.prepare_recording_export().unwrap();
    assert_eq!(session.recording_summary().phase, RecordingPhase::Stopped);
    complete(
        &state,
        last_sequence(&state),
        DiagnosticResult::Disconnected,
    );
    assert!(session.poll());
    session.connect(target()).unwrap();
    complete_connect(&mut session, &state);
    assert!(session.start_recording().is_err());
    session.probe().unwrap();
    assert!(!state.borrow().record_requested);
    state.borrow_mut().recorded = Some(probe_group());
    complete_probe(&mut session, &state);
    assert_eq!(export.json_lines().unwrap(), probe_group().json_lines());
    assert_eq!(session.recording_summary().entries, 2);
    session.begin_shutdown();
    assert!(export.json_lines().is_none());
    assert!(session.prepare_recording_export().is_none());
}

#[test]
fn stopping_during_a_request_excludes_its_reply_but_preserves_the_reading() {
    let (mut session, state) = recording_with_probe();
    session.read_live(LivePid::VehicleSpeed).unwrap();
    session.stop_recording().unwrap();
    let frozen = session.prepare_recording_export().unwrap();
    state.borrow_mut().recorded = Some(speed_group());
    complete(
        &state,
        last_sequence(&state),
        DiagnosticResult::Live(Ok(speed_read())),
    );
    assert!(session.poll());
    assert_eq!(session.live_read().unwrap().pid, LivePid::VehicleSpeed);
    assert_eq!(frozen.json_lines().unwrap(), probe_group().json_lines());
}

#[test]
fn a_missing_group_interrupts_capture_without_hiding_a_valid_diagnostic_result() {
    let (mut session, state) = recording_with_probe();
    session.read_live(LivePid::VehicleSpeed).unwrap();
    complete(
        &state,
        last_sequence(&state),
        DiagnosticResult::Live(Ok(speed_read())),
    );
    assert!(session.poll());
    assert_eq!(session.phase(), DiagnosticSessionPhase::Connected);
    assert_eq!(session.live_read().unwrap().pid, LivePid::VehicleSpeed);
    assert_eq!(
        session.recording_summary().phase,
        RecordingPhase::Interrupted
    );
    assert_eq!(session.recording_summary().entries, 2);
    session.probe().unwrap();
    assert!(!state.borrow().record_requested);
}

#[test]
fn stale_cancelled_failed_and_mismatched_results_never_extend_the_recording() {
    enum Failure {
        Sequence,
        Generation,
        Cancel,
        Timeout,
        Pid,
        Error,
    }
    for failure in [
        Failure::Sequence,
        Failure::Generation,
        Failure::Cancel,
        Failure::Timeout,
        Failure::Pid,
        Failure::Error,
    ] {
        let (mut session, state) = recording_with_probe();
        session.read_live(LivePid::VehicleSpeed).unwrap();
        state.borrow_mut().recorded = Some(speed_group());
        let mut sequence = last_sequence(&state);
        let mut result = Ok(speed_read());
        match failure {
            Failure::Sequence => sequence += 1,
            Failure::Generation => session.generation += 1,
            Failure::Cancel => session.cancel().unwrap(),
            Failure::Timeout => state.borrow_mut().next_poll_error = Some(SubmitError::TimedOut),
            Failure::Pid => result = Ok(rpm_read()),
            Failure::Error => {
                result = Err(NativeReadError::Transport(AdapterError::ReplyIdleTimeout))
            }
        }
        complete(&state, sequence, DiagnosticResult::Live(result));
        session.poll();
        assert!(session.live_read().is_none());
        assert_eq!(
            session.recording_summary().phase,
            RecordingPhase::Interrupted
        );
        let export = session.prepare_recording_export().unwrap();
        assert_eq!(export.json_lines().unwrap(), probe_group().json_lines());
        drop(session);
        assert!(export.json_lines().is_none());
    }
}

#[test]
fn a_private_read_cannot_inject_a_recording_or_consume_the_opt_in() {
    let (mut session, state) = recording_with_probe();
    session.read_vin().unwrap();
    assert!(!state.borrow().record_requested);
    state.borrow_mut().recorded = Some(probe_group());
    complete(
        &state,
        last_sequence(&state),
        DiagnosticResult::Vin(Ok(vin_read())),
    );
    assert!(session.poll());
    assert!(session.vin_read().is_some());
    assert_eq!(session.recording_summary().entries, 2);
    session.probe().unwrap();
    assert!(state.borrow().record_requested);
    state.borrow_mut().recorded = Some(probe_group());
    complete_probe(&mut session, &state);
    assert_eq!(session.recording_summary().entries, 4);
}

#[test]
fn the_ordered_reader_reopens_the_stopped_session_and_its_legacy_copy() {
    use crate::replay::{RecordedLiveOutcome, RecordedLiveValue};
    use std::io::{Seek, Write};
    let (mut session, state) = recording_with_probe();
    session.read_live(LivePid::VehicleSpeed).unwrap();
    state.borrow_mut().recorded = Some(speed_group());
    complete(
        &state,
        last_sequence(&state),
        DiagnosticResult::Live(Ok(speed_read())),
    );
    assert!(session.poll());
    session.stop_recording().unwrap();
    let export = session.prepare_recording_export().unwrap();
    let lines = export.json_lines().unwrap();
    let legacy = export_legacy_array(lines).unwrap();
    for bytes in [lines, legacy.as_slice()] {
        let path =
            std::env::temp_dir().join(format!("obdium-read-{:016x}.json", rand::random::<u64>()));
        let mut file = std::fs::OpenOptions::new()
            .create_new(true)
            .read(true)
            .write(true)
            .open(&path)
            .unwrap();
        file.write_all(bytes).unwrap();
        file.rewind().unwrap();
        let mut offline = crate::OBD::new();
        let loaded = offline.start_ordered_replay_file(file);
        std::fs::remove_file(path).unwrap();
        let summary = loaded.unwrap();
        assert_eq!(summary.entry_count, 3);
        assert!(!summary.incomplete_final_entry);
        let sample = offline
            .next_ordered_live_read(LivePid::VehicleSpeed)
            .unwrap();
        assert_eq!(sample.entry, 3);
        let RecordedLiveOutcome::Replies(rows) = sample.outcome else {
            panic!("missing speed")
        };
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].source, Some(CanId::Standard(0x7E8)));
        assert_eq!(rows[0].payload, [0x41, 0x0D, 0]);
        let RecordedLiveValue::Measurement(value) = &rows[0].value else {
            panic!("missing value")
        };
        assert_eq!(value.value, 0.0);
    }
}

#[test]
fn an_old_file_confirmation_cannot_release_an_identical_new_recording() {
    let (mut session, state) = recording_with_probe();
    session.stop_recording().unwrap();
    let first = session.prepare_recording_export().unwrap();
    let bytes = first.json_lines().unwrap().to_vec();
    session.discard_recording().unwrap();
    session.start_recording().unwrap();
    assert!(!session.release_saved_recording(&first));
    session.probe().unwrap();
    state.borrow_mut().recorded = Some(probe_group());
    complete_probe(&mut session, &state);
    session.stop_recording().unwrap();
    let next = session.prepare_recording_export().unwrap();
    assert_eq!(next.json_lines().unwrap(), bytes);
    assert!(!session.release_saved_recording(&first));
    assert_eq!(next.json_lines().unwrap(), bytes);
    assert!(session.release_saved_recording(&next.clone()));
    assert_eq!(session.recording_summary().phase, RecordingPhase::Idle);
    assert!(next.json_lines().is_none());
    assert!(!session.release_saved_recording(&next));
}
