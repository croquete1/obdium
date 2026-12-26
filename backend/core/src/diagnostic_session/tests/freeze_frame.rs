use super::*;
use crate::freeze_frame::{FrameRequest, FrameStep, Observation};
use crate::pid_support::Pid00Inventory;

const PID: LivePid = LivePid::VehicleSpeed;
const SOURCE: EcuSource = EcuSource::Can11(0x7E8);
const PROBE: &str = "7E8 06 41 00 00 00 00 00";

fn armed_session() -> (DiagnosticSession, Rc<RefCell<FakeState>>) {
    let (mut session, state) = session_with_fake();
    session.connect(target()).unwrap();
    complete_connect(&mut session, &state);
    session.probe().unwrap();
    complete_probe(&mut session, &state);
    (session, state)
}

fn outcome(
    protocol: &str,
    probe: &str,
    pid: Option<LivePid>,
    replies: &[&str],
) -> DiagnosticResult {
    let inventory = Pid00Inventory::from_offline_automatic_probe(protocol, probe).unwrap();
    let mut request = FrameRequest::from_probe(&inventory, pid).unwrap();
    for (index, reply) in replies.iter().enumerate() {
        match request.advance(reply).unwrap() {
            FrameStep::Next(next) => request = next,
            FrameStep::Complete(read) => {
                assert_eq!(index + 1, replies.len());
                return DiagnosticResult::Frame(Ok(read));
            }
        }
    }
    panic!("incomplete test exchange")
}

#[test]
fn frame_requires_a_fresh_classic_can_probe_and_an_approved_selection() {
    let (mut session, state) = session_with_fake();
    assert_eq!(
        session.read_frame(None),
        Err(DiagnosticSessionError::InvalidState)
    );
    session.connect(target_for(0)).unwrap();
    complete_connect(&mut session, &state);
    assert!(!session.can_read_frame(None));
    assert_eq!(
        session.read_frame(None),
        Err(DiagnosticSessionError::MissingCapabilitySnapshot)
    );
    session.probe().unwrap();
    let legacy =
        CapabilitySnapshot::from_offline_automatic_probe("A3", "48 6B 10 41 00 80 00 00 00 84")
            .unwrap();
    complete(
        &state,
        last_sequence(&state),
        DiagnosticResult::Probe(Ok(legacy)),
    );
    assert!(session.poll());
    assert!(!session.can_read_frame(None));
    assert_eq!(
        session.read_frame(None),
        Err(DiagnosticSessionError::UnsupportedProtocol)
    );
    assert_eq!(state.borrow().requests.len(), 2);

    let (mut session, state) = armed_session();
    for pid in [LivePid::ManifoldAbsolutePressure, LivePid::MassAirFlow] {
        assert!(!session.can_read_frame(Some(pid)));
        assert_eq!(
            session.read_frame(Some(pid)),
            Err(DiagnosticSessionError::UnresolvedLiveScale)
        );
    }
    assert!(session.can_read_frame(None));
    assert_eq!(state.borrow().requests.len(), 2);
    session.read_frame(None).unwrap();
    assert!(!session.can_read_frame(None));
    assert_eq!(session.phase(), DiagnosticSessionPhase::ReadingFrame);
    assert_eq!(
        session.read_frame(None),
        Err(DiagnosticSessionError::InvalidState)
    );
    assert!(matches!(
        state.borrow().requests.last(),
        Some((_, DiagnosticRequest::ReadFrame(None)))
    ));
    complete(
        &state,
        last_sequence(&state),
        outcome("A6", PROBE, None, &["7E8 03 7F 02 78"]),
    );
    assert!(session.poll());
    let (read, _) = session.frame_read().unwrap();
    assert!(matches!(
        read.sources()[&SOURCE].availability,
        Observation::Negative([0x7F, 2, 0x78])
    ));
    assert!(!session.can_read_frame(Some(PID)));
    assert!(!session.can_read_custom_pid());
    assert!(session.read_frame(None).is_err());
    assert_eq!(state.borrow().requests.len(), 3);
    session.probe().unwrap();
    assert!(session.frame_read().is_none());
}

#[test]
fn historical_measurement_keeps_the_start_time_and_never_extends_live_history() {
    let (mut session, state) = armed_session();
    session.read_live(PID).unwrap();
    complete(
        &state,
        last_sequence(&state),
        DiagnosticResult::Live(Ok(speed_read())),
    );
    assert!(session.poll());
    assert_eq!(
        session.read_frame(Some(PID)),
        Err(DiagnosticSessionError::CapabilityProbeRequired)
    );
    session.probe().unwrap();
    let snapshot = CapabilitySnapshot::from_offline_automatic_probe("A6", PROBE).unwrap();
    complete(
        &state,
        last_sequence(&state),
        DiagnosticResult::Probe(Ok(snapshot)),
    );
    assert!(session.poll());
    assert!(!session.can_read_live(PID));
    assert!(session.can_read_frame(Some(PID)));
    session.read_frame(Some(PID)).unwrap();
    let result = outcome(
        "A6",
        PROBE,
        Some(PID),
        &[
            "7E8 07 42 00 00 40 08 00 00",
            "7E8 05 42 02 00 03 10",
            "7E8 04 42 0D 00 64",
        ],
    );
    let sequence = last_sequence(&state);
    let finished = Instant::now();
    let started = finished - std::time::Duration::from_secs(2);
    state
        .borrow_mut()
        .completions
        .push_back(DiagnosticCompletion {
            sequence,
            started,
            finished,
            result,
        });
    assert!(session.poll());
    let (read, observed) = session.frame_read().unwrap();
    assert_eq!(observed, started);
    let Observation::Value(sample) = &read.sources()[&SOURCE].measurement else {
        panic!("no historical value");
    };
    assert_eq!(sample.value.value, 100.0);
    assert!(session.live_read().is_none());
    let live = session.live_history().series_for(PID).next().unwrap();
    assert_eq!(
        live.samples()
            .map(|sample| sample.value)
            .collect::<Vec<_>>(),
        [0.0]
    );
    assert_eq!(live.positions().count(), 1);
    assert!(session.dtc_read().is_none());
    session.disconnect().unwrap();
    assert!(session.frame_read().is_none());
}

#[test]
fn frame_must_match_the_requested_pid_protocol_and_every_probed_source() {
    for (protocol, probe, pid) in [
        ("A6", PROBE, None),
        ("A6", PROBE, Some(LivePid::EngineSpeed)),
        ("A8", PROBE, Some(PID)),
        ("A6", "7E9 06 41 00 00 00 00 00", Some(PID)),
        (
            "A6",
            "7E8 06 41 00 00 00 00 00\r7E9 06 41 00 00 00 00 00",
            Some(PID),
        ),
    ] {
        let (mut session, state) = armed_session();
        session.read_frame(Some(PID)).unwrap();
        complete(
            &state,
            last_sequence(&state),
            outcome(protocol, probe, pid, &["NO DATA"]),
        );
        assert!(session.poll());
        assert_eq!(
            session.failure(),
            Some(DiagnosticSessionFailure::InvalidResponse)
        );
        assert!(session.frame_read().is_none());
        assert!(state.borrow().shutdown_requested);
    }
}

#[test]
fn cancellation_replacement_and_out_of_order_frame_results_never_reach_a_new_session() {
    for (cancel, replace, delta) in [(true, false, 0), (false, true, 0), (false, false, 1)] {
        let (mut session, state) = armed_session();
        session.read_frame(None).unwrap();
        let sequence = last_sequence(&state);
        if cancel {
            session.cancel().unwrap();
        }
        if replace {
            session.advance_generation().unwrap();
        }
        complete(
            &state,
            sequence + delta,
            outcome("A6", PROBE, None, &["NO DATA"]),
        );
        if cancel {
            assert!(!session.poll());
        } else {
            assert!(session.poll());
            assert_eq!(
                session.failure(),
                Some(DiagnosticSessionFailure::StaleResponse)
            );
        }
        assert!(state.borrow().shutdown_requested);
        assert!(session.frame_read().is_none());
        state.borrow_mut().shutdown_complete = true;
        assert!(session.poll());
        assert_eq!(session.phase(), DiagnosticSessionPhase::Disconnected);
        session.connect(target()).unwrap();
        complete_connect(&mut session, &state);
        assert!(session.frame_read().is_none());
        assert!(!session.can_read_frame(None));
    }
}

#[test]
fn invalid_frame_evidence_causes_cleanup_and_preserves_the_failure() {
    let (mut session, state) = armed_session();
    session.read_frame(None).unwrap();
    let unexpected = EcuSource::Can11(0x7EA);
    let result = DiagnosticResult::Frame(Err(FrameError::UnexpectedSource(unexpected).into()));
    complete(&state, last_sequence(&state), result);
    assert!(session.poll());
    assert_eq!(session.phase(), DiagnosticSessionPhase::Disconnecting);
    assert!(session.frame_read().is_none());
    assert!(matches!(
        state.borrow().requests.last(),
        Some((_, DiagnosticRequest::Disconnect))
    ));
    complete(
        &state,
        last_sequence(&state),
        DiagnosticResult::Disconnected,
    );
    assert!(session.poll());
    assert_eq!(
        session.failure(),
        Some(DiagnosticSessionFailure::UnexpectedSource(unexpected))
    );
    assert!(session.frame_read().is_none());
    assert!(!session.can_read_frame(None));
}
