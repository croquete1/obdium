use super::*;
use crate::diagnostic_session::live_monitor::{LiveMonitor, MonitorState, Period};
use std::time::Duration;

const RPM: LivePid = LivePid::EngineSpeed;
const SPEED: LivePid = LivePid::VehicleSpeed;

fn ready() -> (DiagnosticSession, Rc<RefCell<FakeState>>) {
    let (mut session, state) = session_with_fake();
    session.connect(target()).unwrap();
    complete_connect(&mut session, &state);
    session.probe().unwrap();
    complete_probe(&mut session, &state);
    (session, state)
}

fn finish(
    session: &mut DiagnosticSession,
    state: &Rc<RefCell<FakeState>>,
    at: Instant,
    result: DiagnosticResult,
) {
    let sequence = last_sequence(state);
    state
        .borrow_mut()
        .completions
        .push_back(DiagnosticCompletion {
            sequence,
            started: at,
            finished: at,
            result,
        });
    assert!(session.poll_with_clock(|| at));
}

fn sample(pid: LivePid, number: f32) -> DiagnosticResult {
    let unit = if pid == RPM {
        Unit::RPM
    } else {
        Unit::KilometersPerHour
    };
    DiagnosticResult::Live(Ok(LiveRead {
        pid,
        readings: vec![EcuLiveReading {
            source: EcuSource::Can11(0x7E8),
            value: Scalar::new(number, unit, None),
            payload: vec![],
        }],
        missing_sources: vec![],
    }))
}

fn commands(state: &Rc<RefCell<FakeState>>) -> Vec<String> {
    state
        .borrow()
        .requests
        .iter()
        .skip(2)
        .map(|(_, r)| match r {
            DiagnosticRequest::Probe => "probe".to_owned(),
            DiagnosticRequest::ReadLive(p) => p.read_code().unwrap().to_owned(),
            DiagnosticRequest::ReadConfiguredLive(p) => {
                format!("configured {}", p.read_code().unwrap())
            }
            DiagnosticRequest::Disconnect => "disconnect".to_owned(),
            _ => panic!("unexpected adapter transaction"),
        })
        .collect()
}

#[test]
fn the_single_shot_guard_survives_monitoring_and_slow_reads_do_not_create_catch_up_bursts() {
    let (mut s, w) = ready();
    let t = Instant::now();
    let at = |ms| t + Duration::from_millis(ms);
    let mut watch =
        LiveMonitor::start(&s, &[(RPM, Period::Two), (SPEED, Period::Five)], t).unwrap();
    assert!(commands(&w).is_empty());
    assert!(watch.advance(&mut s, t));
    for n in 1..=7000 {
        assert!(!watch.advance(&mut s, at(n)));
    }
    assert_eq!(commands(&w), ["010C"]);
    finish(&mut s, &w, at(5500), sample(RPM, 0.0));
    assert!(watch.advance(&mut s, at(7001)));
    assert_eq!(watch.channels()[0].observed_at(), Some(at(5500)));
    assert_eq!(
        watch.channels()[0].latency(),
        Some(Duration::from_millis(5500))
    );
    let last = watch
        .history()
        .series_for(RPM)
        .next()
        .unwrap()
        .samples()
        .next()
        .unwrap();
    assert_eq!((last.value, last.observed_at), (0.0, at(5500)));
    assert!(!s.can_read_live(SPEED));
    watch.advance(&mut s, at(7002));
    assert_eq!(commands(&w), ["010C", "probe"]);
    finish(
        &mut s,
        &w,
        at(7050),
        DiagnosticResult::Probe(Ok(can_snapshot())),
    );
    watch.advance(&mut s, at(7050));
    watch.advance(&mut s, at(7999));
    assert_eq!(commands(&w), ["010C", "probe"]);
    watch.advance(&mut s, at(8002));
    assert_eq!(commands(&w), ["010C", "probe", "010D"]);
    finish(&mut s, &w, at(8100), sample(SPEED, 42.0));
    watch.advance(&mut s, at(8100));
    watch.advance(&mut s, at(9002));
    assert_eq!(commands(&w), ["010C", "probe", "010D", "probe"]);
    finish(
        &mut s,
        &w,
        at(9040),
        DiagnosticResult::Probe(Ok(can_snapshot())),
    );
    watch.advance(&mut s, at(9040));
    watch.advance(&mut s, at(10002));
    assert_eq!(commands(&w), ["010C", "probe", "010D", "probe", "010C"]);
}

#[test]
fn only_supported_distinct_choices_on_a_freshly_probed_session_can_start() {
    let (mut s, w) = ready();
    for choices in [
        &[][..],
        &[(RPM, Period::Two), (RPM, Period::Five)],
        &[(RPM, Period::Two), (LivePid::MassAirFlow, Period::Ten)],
    ] {
        assert!(LiveMonitor::start(&s, choices, Instant::now()).is_err());
    }
    assert!(commands(&w).is_empty());
    s.read_live(RPM).unwrap();
    let choices = &[(SPEED, Period::Two)];
    assert!(LiveMonitor::start(&s, choices, Instant::now()).is_err());
    finish(&mut s, &w, Instant::now(), sample(RPM, 900.0));
    assert!(LiveMonitor::start(&s, choices, Instant::now()).is_err());
    assert_eq!(commands(&w), ["010C"]);
}

#[test]
fn a_new_owner_with_an_identical_probe_cannot_inherit_any_watch() {
    for _ in 0..100 {
        let (mut s, w) = ready();
        let now = Instant::now();
        let mut m = LiveMonitor::start(&s, &[(RPM, Period::Two)], now).unwrap();
        m.advance(&mut s, now);
        assert!(s.cancel().is_ok());
        complete(&w, last_sequence(&w), sample(RPM, 900.0));
        assert!(!s.poll());
        let (mut other, new) = ready();
        assert!(m.advance(&mut other, Instant::now()));
        assert_eq!(m.state(), MonitorState::Disconnected);
        assert!(m.history().series_for(RPM).next().is_none());
        assert!(commands(&new).is_empty());
        assert!(w.borrow().shutdown_requested);
    }
}

#[test]
fn rapid_pause_resume_freezes_results_and_keeps_a_break_between_samples() {
    let (mut s, w) = ready();
    let t = Instant::now();
    let at = |secs| t + Duration::from_secs(secs);
    let mut m = LiveMonitor::start(&s, &[(RPM, Period::Two)], t).unwrap();
    m.advance(&mut s, t);
    finish(&mut s, &w, t, sample(RPM, 100.0));
    m.advance(&mut s, t);
    m.advance(&mut s, at(2));
    finish(
        &mut s,
        &w,
        at(2),
        DiagnosticResult::Probe(Ok(can_snapshot())),
    );
    m.advance(&mut s, at(2));
    m.advance(&mut s, at(3));
    m.pause();
    m.resume();
    finish(&mut s, &w, at(4), sample(RPM, 9000.0));
    m.advance(&mut s, at(4));
    assert_eq!(m.completed(), 1);
    m.pause();
    m.advance(&mut s, at(50));
    assert_eq!(commands(&w), ["010C", "probe", "010C"]);
    m.resume();
    m.advance(&mut s, at(50));
    finish(
        &mut s,
        &w,
        at(50),
        DiagnosticResult::Probe(Ok(can_snapshot())),
    );
    m.advance(&mut s, at(50));
    m.advance(&mut s, at(51));
    finish(&mut s, &w, at(51), sample(RPM, 0.0));
    m.advance(&mut s, at(51));
    let points = m
        .history()
        .series_for(RPM)
        .next()
        .unwrap()
        .positions()
        .map(|r| r.map(|p| p.value))
        .collect::<Vec<_>>();
    assert_eq!(points, [Some(100.0), None, Some(0.0)]);
    m.stop();
    assert!(!m.advance(&mut s, at(55)));
    assert_eq!(m.state(), MonitorState::Stopped);
}

#[test]
fn stop_at_the_probe_boundary_never_dispatches_the_measurement() {
    let (mut s, w) = ready();
    let t = Instant::now();
    let mut m = LiveMonitor::start(&s, &[(RPM, Period::Two)], t).unwrap();
    m.advance(&mut s, t);
    finish(&mut s, &w, t, sample(RPM, 1000.0));
    m.advance(&mut s, t);
    m.advance(&mut s, t + Duration::from_secs(2));
    m.stop();
    finish(
        &mut s,
        &w,
        t + Duration::from_secs(3),
        DiagnosticResult::Probe(Ok(can_snapshot())),
    );
    assert!(!m.advance(&mut s, Instant::now()));
    assert_eq!(commands(&w), ["010C", "probe"]);
    assert_eq!(m.completed(), 1);
    s.disconnect().unwrap();
    assert!(m.advance(&mut s, Instant::now()));
    assert!(m.history().series_for(RPM).next().is_none());
    assert!(m.channels().is_empty());
}

#[test]
fn manual_read_wins_even_if_the_pid_and_result_match_the_schedule() {
    let (mut s, w) = ready();
    let now = Instant::now();
    let mut m = LiveMonitor::start(&s, &[(RPM, Period::Two)], now).unwrap();
    s.read_live(RPM).unwrap();
    finish(&mut s, &w, Instant::now(), sample(RPM, 0.0));
    assert!(m.advance(&mut s, Instant::now()));
    assert_eq!(m.state(), MonitorState::Interrupted);
    assert_eq!(m.completed(), 0);
    assert!(!m.advance(&mut s, now + Duration::from_secs(90)));
    assert_eq!(commands(&w), ["010C"]);
    assert_eq!(s.live_read().unwrap().readings[0].value.value, 0.0);
}

#[test]
fn changed_source_support_or_protocol_retires_monitor_and_checkpoint() {
    for (protocol, reply) in [
        ("A6", "7E9 06 41 00 00 18 00 00"),
        ("A6", "7E8 06 41 00 00 08 00 00"),
        ("A8", "7E8 06 41 00 00 18 00 00"),
    ] {
        let (mut s, w) = ready();
        let t = Instant::now();
        let mut m = LiveMonitor::start(&s, &[(RPM, Period::Two)], t).unwrap();
        m.advance(&mut s, t);
        finish(&mut s, &w, t, sample(RPM, 1200.0));
        m.advance(&mut s, t);
        m.advance(&mut s, t + Duration::from_secs(2));
        let changed = CapabilitySnapshot::from_offline_automatic_probe(protocol, reply).unwrap();
        finish(
            &mut s,
            &w,
            t + Duration::from_secs(3),
            DiagnosticResult::Probe(Ok(changed)),
        );
        m.advance(&mut s, t + Duration::from_secs(3));
        assert_eq!(m.state(), MonitorState::SourcesChanged);
        assert!(m.history().series_for(RPM).next().is_none());
        assert!(!s.has_current_probe());
        assert!(!m.advance(&mut s, Instant::now()));
        assert_eq!(commands(&w), ["010C", "probe"]);
    }
}

#[test]
fn no_data_and_timeout_are_distinct_terminal_failures_without_a_retry() {
    for (error, failure) in [
        (
            NativeReadError::Live(LiveReadError::NoData),
            DiagnosticSessionFailure::NoData,
        ),
        (
            NativeReadError::Transport(AdapterError::ReplyDeadlineExceeded),
            DiagnosticSessionFailure::TimedOut,
        ),
    ] {
        let (mut s, w) = ready();
        let now = Instant::now();
        let mut m = LiveMonitor::start(&s, &[(RPM, Period::Two)], now).unwrap();
        m.advance(&mut s, now);
        finish(
            &mut s,
            &w,
            Instant::now(),
            DiagnosticResult::Live(Err(error)),
        );
        m.advance(&mut s, Instant::now());
        assert_eq!(s.failure(), Some(failure));
        assert_eq!(m.state(), MonitorState::Failed);
        assert_eq!(m.completed(), 0);
        assert!(m.history().series_for(RPM).next().is_none());
        m.advance(&mut s, now + Duration::from_secs(45));
        assert_eq!(commands(&w), ["010C", "disconnect"]);
    }
}

#[test]
fn refresh_is_scheduled_before_the_target_without_moving_the_read_earlier() {
    for period in [Period::Two, Period::Five, Period::Ten, Period::Thirty] {
        let (mut s, w) = ready();
        let start = Instant::now();
        let mut m = LiveMonitor::start(&s, &[(RPM, period)], start).unwrap();
        m.advance(&mut s, start);
        finish(&mut s, &w, start, sample(RPM, 0.0));
        m.advance(&mut s, start);
        let due = start + period.duration();
        let refresh_at = due - Duration::from_secs(1);
        assert!(!m.advance(&mut s, refresh_at - Duration::from_millis(1)));
        assert!(m.advance(&mut s, refresh_at));
        assert_eq!(commands(&w), ["010C", "probe"]);
        finish(
            &mut s,
            &w,
            refresh_at,
            DiagnosticResult::Probe(Ok(can_snapshot())),
        );
        assert!(m.advance(&mut s, refresh_at));
        assert!(!m.advance(&mut s, due - Duration::from_millis(1)));
        assert!(m.advance(&mut s, due));
        assert_eq!(commands(&w), ["010C", "probe", "010C"]);
    }
}

fn probed(reply: &str) -> (DiagnosticSession, Rc<RefCell<FakeState>>) {
    let (mut s, w) = session_with_fake();
    s.connect(target()).unwrap();
    complete_connect(&mut s, &w);
    s.probe().unwrap();
    let snapshot = CapabilitySnapshot::from_offline_automatic_probe("A6", reply).unwrap();
    finish(
        &mut s,
        &w,
        Instant::now(),
        DiagnosticResult::Probe(Ok(snapshot)),
    );
    (s, w)
}

#[test]
fn configured_channels_dispatch_typed_requests_and_preserve_units() {
    for (pid, expected, value, unit) in [
        (
            LivePid::ManifoldAbsolutePressure,
            "configured 010B",
            100.0,
            Unit::KiloPascal,
        ),
        (
            LivePid::MassAirFlow,
            "configured 0110",
            10.0,
            Unit::GramsPerSecond,
        ),
    ] {
        let (mut s, w) = probed("7E8 06 41 00 00 23 80 00");
        let at = Instant::now();
        let mut m = LiveMonitor::start(&s, &[(pid, Period::Ten)], at).unwrap();
        assert!(m.advance(&mut s, at));
        assert_eq!(commands(&w), [expected]);
        finish(
            &mut s,
            &w,
            at,
            DiagnosticResult::ConfiguredLive(Ok(configured_read(pid))),
        );
        assert!(m.advance(&mut s, at));
        let sample = m
            .history()
            .series_for(pid)
            .next()
            .unwrap()
            .samples()
            .next()
            .unwrap();
        assert_eq!(
            (sample.value, sample.unit, sample.observed_at),
            (value, unit, at)
        );
        assert_eq!(m.completed(), 1);
    }
}

#[test]
fn a_missing_secondary_reading_breaks_only_that_ecus_line() {
    let reply = "7E8 06 41 00 00 18 00 00\r7E9 06 41 00 00 08 00 00";
    let (mut s, w) = probed(reply);
    let at = Instant::now();
    let mut m = LiveMonitor::start(&s, &[(SPEED, Period::Two)], at).unwrap();
    for index in 0..3 {
        let now = at + Duration::from_secs(index * 4);
        if index != 0 {
            let probe_at = now - Duration::from_secs(1);
            m.advance(&mut s, probe_at);
            let fresh = CapabilitySnapshot::from_offline_automatic_probe("A6", reply).unwrap();
            finish(&mut s, &w, probe_at, DiagnosticResult::Probe(Ok(fresh)));
            m.advance(&mut s, probe_at);
        }
        m.advance(&mut s, now);
        let DiagnosticResult::Live(Ok(mut read)) = sample(SPEED, index as f32) else {
            unreachable!()
        };
        let other = EcuSource::Can11(0x7E9);
        if index == 1 {
            read.missing_sources.push(other);
        } else {
            read.readings.push(EcuLiveReading {
                source: other,
                value: Scalar::new(8.0 - index as f32, Unit::KilometersPerHour, None),
                payload: vec![],
            });
        }
        finish(&mut s, &w, now, DiagnosticResult::Live(Ok(read)));
        m.advance(&mut s, now);
    }
    let positions = |id| {
        m.history()
            .series_for(SPEED)
            .find(|s| s.source == EcuSource::Can11(id))
            .unwrap()
            .positions()
            .map(|p| p.map(|s| s.value))
            .collect::<Vec<_>>()
    };
    assert_eq!(positions(0x7E8), [Some(0.0), Some(1.0), Some(2.0)]);
    assert_eq!(positions(0x7E9), [Some(8.0), None, Some(6.0)]);
    assert_eq!(m.completed(), 3);
}

#[test]
fn stopped_results_are_retired_on_a_changed_ecu_even_with_the_same_protocol() {
    let (mut s, w) = ready();
    let at = Instant::now();
    let mut watch = LiveMonitor::start(&s, &[(RPM, Period::Five)], at).unwrap();
    watch.advance(&mut s, at);
    finish(&mut s, &w, at, sample(RPM, 123.0));
    watch.advance(&mut s, at);
    watch.stop();
    s.probe().unwrap();
    let replacement =
        CapabilitySnapshot::from_offline_automatic_probe("A6", "7E9 06 41 00 00 18 00 00").unwrap();
    finish(&mut s, &w, at, DiagnosticResult::Probe(Ok(replacement)));
    assert!(watch.advance(&mut s, Instant::now()));
    assert_eq!(watch.state(), MonitorState::SourcesChanged);
    assert!(watch.history().series_for(RPM).next().is_none());
    assert!(s.live_history().series_for(RPM).next().is_none());
    // The operator's own fresh probe is independent of the stopped run.
    assert!(s.has_current_probe());
    assert_eq!(commands(&w), ["010C", "probe"]);
}

#[test]
fn more_than_two_hours_of_mixed_periods_stay_serial_bounded_and_fair() {
    use crate::live_history::MAX_LIVE_HISTORY_SAMPLES_PER_SERIES;
    let (mut s, w) = ready();
    let t = Instant::now();
    let mut watch = LiveMonitor::start(&s, &[(RPM, Period::Two), (SPEED, Period::Ten)], t).unwrap();
    let mut last_speed = None;
    let mut speed_count = 0;
    for second in 0..8000 {
        let now = t + Duration::from_secs(second);
        assert!(watch.advance(&mut s, now), "slot {second}");
        assert!(!watch.advance(&mut s, now));
        let result = {
            let state = w.borrow();
            assert_eq!(state.requests.len(), 3 + second as usize);
            match state.requests.last().unwrap().1 {
                DiagnosticRequest::Probe if second % 2 == 1 => {
                    DiagnosticResult::Probe(Ok(can_snapshot()))
                }
                DiagnosticRequest::ReadLive(SPEED) if second % 2 == 0 => {
                    let elapsed = second - last_speed.unwrap_or(second);
                    if last_speed.is_some() {
                        assert!((10..=12).contains(&elapsed), "speed interval {elapsed}");
                    }
                    last_speed = Some(second);
                    speed_count += 1;
                    sample(SPEED, 0.0)
                }
                DiagnosticRequest::ReadLive(RPM) if second % 2 == 0 => sample(RPM, second as f32),
                _ => panic!("unexpected parallel or out-of-order operation"),
            }
        };
        finish(&mut s, &w, now, result);
        assert!(watch.advance(&mut s, now));
        assert!(!watch.advance(&mut s, now));
        assert!(!watch.pending());
    }
    assert!(speed_count > 650);
    assert_eq!(watch.completed(), 4000);
    for pid in [SPEED, RPM] {
        let series = watch.history().series_for(pid).next().unwrap();
        assert_eq!(
            series.samples().count(),
            MAX_LIVE_HISTORY_SAMPLES_PER_SERIES
        );
        let last = series.samples().last().unwrap().observed_at;
        assert!(t + Duration::from_secs(8000) - last <= Duration::from_secs(12));
    }
}

#[test]
fn malformed_results_cannot_count_as_successful_or_missing_measurements() {
    for case in 0..5 {
        let (mut s, w) = ready();
        let now = Instant::now();
        let mut m = LiveMonitor::start(&s, &[(SPEED, Period::Five)], now).unwrap();
        m.advance(&mut s, now);
        let DiagnosticResult::Live(Ok(mut read)) = sample(SPEED, 0.0) else {
            unreachable!()
        };
        match case {
            0 => read.readings[0].value.value = f32::NAN,
            1 => read.readings[0].value.unit = Unit::RPM,
            2 => read.readings[0].source = EcuSource::Can11(0x7E9),
            3 => read.missing_sources.push(read.readings[0].source),
            _ => {
                read.missing_sources.push(read.readings[0].source);
                read.readings.clear();
            }
        }
        finish(&mut s, &w, now, DiagnosticResult::Live(Ok(read)));
        m.advance(&mut s, now);
        assert_eq!(m.state(), MonitorState::Failed, "malformed fixture {case}");
        assert_eq!(m.completed(), 0);
        assert!(!m.advance(&mut s, now + Duration::from_secs(300)));
        assert_eq!(commands(&w), ["010D"]);
    }
}

fn paused_export() -> (DiagnosticSession, LiveMonitor) {
    let (mut session, worker) = ready();
    let now = Instant::now();
    let mut watch = LiveMonitor::start(&session, &[(RPM, Period::Two)], now).unwrap();
    assert!(!watch.can_export(&session));
    watch.advance(&mut session, now);
    finish(&mut session, &worker, now, sample(RPM, 0.0));
    watch.advance(&mut session, now);
    assert!(!watch.can_export(&session));
    watch.pause();
    assert!(watch.can_export(&session));
    (session, watch)
}

#[test]
fn monitor_selection_expires_at_five_minutes_and_cannot_cross_sessions() {
    let (mut session, mut watch) = paused_export();
    let (mut other, _) = ready();
    assert!(watch.select_history(&mut other).is_none());
    let first = watch.select_history(&mut session).unwrap();
    let before = Instant::now();
    assert!(first.current());
    assert!(!first.current_at(before + Duration::from_secs(300)));
    let next = watch.select_history(&mut session).unwrap();
    assert!(!first.current());
    assert!(next.current());
    drop(watch);
    assert!(!next.current());
}

#[test]
fn monitor_selection_revoked_before_the_next_tick_on_user_actions() {
    for action in 0..5 {
        let (mut session, mut watch) = paused_export();
        let selection = watch.select_history(&mut session).unwrap();
        assert!(selection.current());
        match action {
            0 => watch.resume(),
            1 => session.disconnect().unwrap(),
            2 => session.probe().unwrap(),
            3 => session.begin_shutdown(),
            _ => watch.stop(),
        }
        assert!(!selection.current(), "action {action}");
        assert_eq!(watch.can_export(&session), action == 4);
    }
}

#[test]
fn monitor_selection_waits_for_discarded_inflight_requests() {
    let (mut session, mut watch) = paused_export();
    watch.resume();
    assert!(watch.advance(&mut session, Instant::now() + Duration::from_secs(2)));
    watch.pause();
    assert!(watch.select_history(&mut session).is_none());
    watch.stop();
    assert!(watch.select_history(&mut session).is_none());
}

#[test]
fn monitor_selection_revoked_on_demo_replacement() {
    let mut preview = crate::preview_services::session::PreviewSession::default();
    assert!(preview.select_monitor_history(0).is_none());
    assert!(preview.start());
    let generation = preview.active_generation().unwrap();
    let first = preview.select_monitor_history(generation).unwrap();
    assert!(first.current());
    assert!(preview.start());
    assert!(!first.current());
    assert!(preview.select_monitor_history(generation).is_none());
    let second = preview
        .select_monitor_history(preview.active_generation().unwrap())
        .unwrap();
    assert!(second.current());
    preview.stop();
    assert!(!second.current());
}

#[test]
fn monitor_selection_retires_stopped_graph_when_an_outstanding_probe_changes_network() {
    for reply in ["7E9 06 41 00 00 18 00 00", "7E8 06 41 00 00 08 00 00"] {
        let (mut session, worker) = ready();
        let start = Instant::now();
        let mut watch = LiveMonitor::start(&session, &[(RPM, Period::Two)], start).unwrap();
        watch.advance(&mut session, start);
        finish(&mut session, &worker, start, sample(RPM, 1200.0));
        watch.advance(&mut session, start);
        let at = start + Duration::from_secs(2);
        watch.advance(&mut session, at);
        watch.stop();
        assert!(!watch.can_export(&session));
        let changed = CapabilitySnapshot::from_offline_automatic_probe("A6", reply).unwrap();
        finish(
            &mut session,
            &worker,
            at,
            DiagnosticResult::Probe(Ok(changed)),
        );
        assert!(!watch.can_export(&session));
        assert!(watch.advance(&mut session, at));
        assert_eq!(watch.state(), MonitorState::SourcesChanged);
        assert!(watch.history().series_for(RPM).next().is_none());
        assert!(!session.has_current_probe());
        assert_eq!(commands(&worker), ["010C", "probe"]);
    }
}
