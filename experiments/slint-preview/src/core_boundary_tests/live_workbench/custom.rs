//! Read-only custom measurements must disappear as soon as the session ends.
use super::super::ages::complete_at;
use super::*;
use crate::custom_pid_monitor::{CustomPidMonitor, EntryStatus};
use obdium::adapter_connection::NativeReadError;
use obdium::custom_pid::decode_custom_pid_response;
use obdium::pid_support::EcuSource;

const EXPECTED: [EcuSource; 2] = [EcuSource::Can11(0x7e8), EcuSource::Can11(0x7e9)];

fn connected() -> (Inputs, Rc<RefCell<FailureSessionWorkerState>>, Instant) {
    let (inputs, worker) = probe("7E8 06 41 00 00 08 00 00\r7E9 06 41 00 00 08 00 00");
    let start = Instant::now() - Duration::from_secs(8);
    let mut session = inputs.session.borrow_mut();
    let mut monitor = inputs.custom.borrow_mut();
    let definition =
        CustomPidDefinition::new("Fixture", "F100", 1, "A", "RPM", "Synthetic monitor").unwrap();
    monitor.add(definition).unwrap();
    assert!(monitor.start(start));
    let (_, request) = monitor.begin_due_request(start, true).unwrap();
    let reply = decode_custom_pid_response(
        "7E8 04 62 F1 00 00\r7E9 04 62 F1 00 2A",
        &request,
        &EXPECTED,
    )
    .unwrap();
    session.read_custom_pid_monitor(request).unwrap();
    complete_at(
        &mut session,
        &worker,
        start,
        DiagnosticResult::CustomPid(Ok(reply)),
    );
    assert!(observe_custom_pid_monitor(
        &mut monitor,
        &session,
        UnitPreferences::default(),
        start
    ));
    assert_eq!(monitor.entries()[0].status, EntryStatus::Observed);
    assert_eq!(monitor.entries()[0].rows[0].value, "0");
    assert_eq!(monitor.entries()[0].rows[1].value, "42");
    drop(monitor);
    drop(session);
    (inputs, worker, start)
}

fn assert_revoked(monitor: &CustomPidMonitor) {
    let entry = &monitor.entries()[0];
    assert!(
        entry.rows.is_empty(),
        "session ended with custom ECU results still displayed"
    );
    assert!(entry.observed_at.is_none());
    assert_eq!(entry.status, EntryStatus::Disconnected);
    assert!(!monitor.is_running());
    assert!(monitor.pending_id().is_none());
}

#[test]
fn custom_disconnect_revokes_even_a_stopped_monitor_before_the_worker_returns() {
    let (inputs, _, at) = connected();
    let mut monitor = inputs.custom.borrow_mut();
    monitor.stop();
    let mut session = inputs.session.borrow_mut();
    session.disconnect().unwrap();
    assert_eq!(session.phase(), DiagnosticSessionPhase::Disconnecting);
    let changed =
        observe_custom_pid_monitor(&mut monitor, &session, UnitPreferences::default(), at);
    assert_revoked(&monitor);
    assert!(changed);
    assert!(!observe_custom_pid_monitor(
        &mut monitor,
        &session,
        UnitPreferences::default(),
        at
    ));
}

#[test]
fn custom_cleanup_revokes_both_sources_after_a_transport_failure() {
    let (inputs, worker, start) = connected();
    let at = start + Duration::from_secs(1);
    let mut monitor = inputs.custom.borrow_mut();
    let mut session = inputs.session.borrow_mut();
    let (_, request) = monitor.begin_due_request(at, true).unwrap();
    session.read_custom_pid_monitor(request).unwrap();
    complete_at(
        &mut session,
        &worker,
        at,
        DiagnosticResult::CustomPid(Err(NativeReadError::Disconnected)),
    );
    assert_eq!(session.phase(), DiagnosticSessionPhase::Disconnecting);
    assert!(observe_custom_pid_monitor(
        &mut monitor,
        &session,
        UnitPreferences::default(),
        at
    ));
    assert_revoked(&monitor);
}

#[test]
fn custom_history_compares_the_same_instant_without_submitting_another_request() {
    let (inputs, worker, at) = connected();
    let ui = headless_window();
    configure_measurements(&ui);
    ui.invoke_prepare_visual_evidence(2, 1, true, true, false);
    custom_pid_monitor::attach(&ui, &inputs.custom);
    render_custom_pid_monitor(&ui, &inputs.custom.borrow(), true, at);
    let before = worker.borrow().submitted_requests;
    let panel = ui.global::<CustomTrendPanel>();
    panel.invoke_control(CustomTrendAction::Open, 0, ui.get_first_custom_history());
    assert!(panel.get_active());
    panel.invoke_control(CustomTrendAction::Compare, 0, "".into());
    let curve = panel.get_curve();
    assert_eq!(curve.primary.points.row_data(0).unwrap().value, "0");
    assert_eq!(curve.peer.points.row_data(0).unwrap().value, "42");
    assert_eq!(curve.low, "0");
    assert_eq!(curve.high, "42");
    assert_eq!(curve.difference.points.row_data(0).unwrap().value, "-42");
    assert_eq!(curve.peak, 1);
    panel.invoke_inspect_gaps();
    assert!(!panel.get_reviewing());
    assert_eq!(curve.primary.mean, "0");
    assert_eq!(curve.peer.mean, "42");
    assert_eq!(curve.difference.mean, "-42");
    assert_eq!(curve.primary.buckets.row_data(0).unwrap().count, 1);
    assert_eq!(curve.peer.buckets.row_data(4).unwrap().count, 1);
    panel.invoke_control(CustomTrendAction::Ecu, 0, "CAN 7E9".into());
    let swapped = panel.get_curve();
    assert_eq!(swapped.difference.points.row_data(0).unwrap().value, "42");
    assert_eq!(curve.definitions, swapped.definitions);
    assert_eq!(curve.sources, swapped.sources);
    panel.invoke_control(CustomTrendAction::Inspect, 1, "".into());
    assert!(!panel.get_cursor().following);
    assert_eq!(worker.borrow().submitted_requests, before);
    inputs.session.borrow_mut().disconnect().unwrap();
    end_custom_monitor(&ui, &inputs.session.borrow(), &inputs.custom);
    assert!(!panel.get_active());
    assert_eq!(panel.get_curve().positions.row_count(), 0);
}

#[test]
fn zoom_limits_both_ecus_gap_navigation_and_statistics_to_the_same_requests() {
    let ui = headless_window();
    configure_measurements(&ui);
    ui.invoke_prepare_visual_evidence(2, 1, true, true, false);
    let monitor = Rc::new(RefCell::new(CustomPidMonitor::default()));
    custom_pid_monitor::attach(&ui, &monitor);
    let panel = ui.global::<CustomTrendPanel>();
    panel.invoke_control(CustomTrendAction::Example, 0, "".into());
    let act = |action, back| panel.invoke_control(action, back, "".into());
    use CustomTrendAction::*;
    let scale = || {
        panel
            .get_curve()
            .ticks
            .iter()
            .map(|t| t.to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(scale(), ["0", "16", "32", "48", "64"]);
    act(Inspect, 25);
    act(Reference, 0);
    act(Zoom, 0);
    assert!(!panel.get_cursor().zoomed);
    act(Inspect, 7);
    act(Zoom, 0);
    assert_eq!(panel.get_curve().positions.row_count(), 19);
    // Requests 3 and 21 occurred at 4 and 50 seconds. Tick time
    // stays relative to the session, even after zooming into the range.
    assert_eq!(scale(), ["4", "15.5", "27", "38.5", "50"]);
    let chart = panel.get_curve();
    for (line, expected) in [
        (&chart.primary, ["18", "31", "44"]),
        (&chart.peer, ["13", "25", "36"]),
        (&chart.difference, ["-2", "5", "14"]),
    ] {
        let labels = line
            .quartiles
            .iter()
            .map(|q| q.value.to_string())
            .collect::<Vec<_>>();
        assert_eq!(labels, expected);
    }
    let median = chart.primary.quartiles.row_data(1).unwrap();
    assert_eq!(median.back, 11);
    act(Inspect, median.back);
    assert_eq!(panel.get_cursor().back, 11);
    act(Inspect, 1);
    assert_eq!(panel.get_curve().difference.valid, 15);
    assert_eq!(panel.get_cursor().gaps, 4);
    assert_eq!(panel.get_cursor().reference_back, 19);
    assert_eq!(panel.get_cursor().back, 1);
    act(Inspect, 20);
    assert_eq!(panel.get_cursor().back, 1);
    act(Inspect, 19);
    assert_eq!(panel.get_cursor().previous_gap, 0);
    act(Zoom, 0);
    assert_eq!(panel.get_cursor().back, 25);
    assert_eq!(panel.get_curve().positions.row_count(), 27);
    act(Inspect, 27);
    act(Zoom, 0);
    assert_eq!(panel.get_curve().positions.row_count(), 3);
    assert_eq!(panel.get_curve().primary.quartiles.row_count(), 0);
    act(Follow, 0);
    assert_eq!(panel.get_curve().difference.valid, 22);
    assert!(panel.get_cursor().following);
}

#[test]
fn difference_baseline_distinguishes_unpaired_history_from_a_real_zero() {
    let ui = headless_window();
    configure_measurements(&ui);
    ui.invoke_prepare_visual_evidence(2, 1, true, true, false);
    crate::live_workbench::configure_numbers(&ui);
    let monitor = Rc::new(RefCell::new(CustomPidMonitor::default()));
    custom_pid_monitor::attach(&ui, &monitor);
    let panel = ui.global::<CustomTrendPanel>();
    panel.invoke_control(CustomTrendAction::Example, 0, "".into());
    panel.set_show_delta(true);
    ui.window().set_size(slint::LogicalSize::new(960., 540.));
    ui.show().unwrap();
    let baseline = || {
        slint::platform::update_timers_and_animations();
        let image = ui.window().take_snapshot().unwrap();
        image
            .as_bytes()
            .chunks_exact(image.width() as usize * 4)
            .any(|line| {
                line.as_chunks::<4>()
                    .0
                    .iter()
                    .skip(520)
                    .filter(|&&px| px == [0x25, 0x32, 0x3a, 255])
                    .count()
                    > 200
            })
    };
    assert!(baseline());
    // Supply two otherwise identical projections. Only a paired zero
    // should restore the baseline when there are no other paired values.
    let mut chart = panel.get_curve();
    let mut points = chart.difference.points.iter().collect::<Vec<_>>();
    for point in &mut points {
        point.kind = CustomReadingKind::Missing;
        point.value = Default::default();
    }
    chart.limit = "0".into();
    for paired in [false, true] {
        chart.peak = i32::from(paired);
        chart.difference.valid = chart.peak;
        if paired {
            let last = points.last_mut().unwrap();
            last.kind = CustomReadingKind::Value;
            last.y = 50.;
            last.value = "0".into();
        }
        chart.difference.points = slint::ModelRc::new(slint::VecModel::from(points.clone()));
        panel.set_curve(chart.clone());
        assert_eq!(baseline(), paired);
    }
    ui.hide().unwrap();
}

#[test]
fn custom_example_exposes_real_zero_negative_response_and_adapter_gap_without_tracking() {
    let ui = headless_window();
    configure_measurements(&ui);
    ui.invoke_prepare_visual_evidence(2, 1, true, true, false);
    let monitor = Rc::new(RefCell::new(CustomPidMonitor::default()));
    custom_pid_monitor::attach(&ui, &monitor);
    let panel = ui.global::<CustomTrendPanel>();
    panel.invoke_control(CustomTrendAction::Example, 0, "".into());
    assert!(panel.get_example());
    let curve = panel.get_curve();
    assert_eq!(curve.positions.row_count(), 27);
    assert_eq!(curve.difference.valid, 22);
    assert_eq!(curve.difference.maximum, "28");
    assert_eq!(curve.difference.minimum, "-13");
    assert_eq!(curve.difference.maximum_back, curve.peak);
    assert_eq!(curve.primary.valid, 24);
    assert_eq!(curve.peer.valid, 23);
    panel.invoke_control(CustomTrendAction::Inspect, 25, "".into());
    panel.invoke_control(CustomTrendAction::Reference, 0, "".into());
    assert_eq!(panel.get_cursor().primary_change, "0");
    panel.invoke_control(CustomTrendAction::Inspect, 22, "".into());
    assert_eq!(panel.get_cursor().reference_back, 25);
    assert_eq!(panel.get_cursor().elapsed, "8");
    assert_eq!(panel.get_cursor().primary_change, "10");
    assert!(panel.get_cursor().peer_change.is_empty());
    panel.invoke_control(CustomTrendAction::Inspect, 27, "".into());
    assert_eq!(panel.get_cursor().elapsed, "-4");
    assert_eq!(panel.get_cursor().primary_change, "-6");
    assert_eq!(panel.get_cursor().peer_change, "-7");
    panel.invoke_control(CustomTrendAction::Follow, 0, "".into());
    assert_eq!(panel.get_cursor().reference_back, 25);
    panel.invoke_control(CustomTrendAction::Reference, 0, "".into());
    assert_eq!(panel.get_cursor().reference_back, 0);
    assert_eq!(panel.get_cursor().gaps, 5);
    panel.invoke_inspect_gaps();
    assert!(panel.get_reviewing());
    assert_eq!(panel.get_cursor().back, 6);
    for (number, back) in [(5, 6), (4, 9), (3, 15), (2, 19), (1, 22)] {
        let cursor = panel.get_cursor();
        assert_eq!(cursor.gap_number, number);
        assert_eq!(cursor.back, back);
        assert_eq!(cursor.previous_reading, back + 1);
        assert_eq!(cursor.next_reading, back - 1);
        if number > 1 {
            panel.invoke_control(CustomTrendAction::Inspect, cursor.previous_gap, "".into());
        }
    }
    assert_eq!(panel.get_cursor().previous_gap, 0);
    assert_eq!(panel.get_cursor().next_gap, 19);
    panel.invoke_control(
        CustomTrendAction::Inspect,
        panel.get_cursor().next_reading,
        "".into(),
    );
    assert_eq!(panel.get_cursor().gap_number, 0);
    assert_eq!(panel.get_cursor().previous_gap, 22);
    assert_eq!(curve.primary.mean, "22.5");
    assert_eq!(curve.peer.mean, "16.87");
    assert_eq!(curve.difference.mean, "5.545");
    panel.set_statistics(true);
    panel.invoke_open_histogram(1);
    assert_eq!(panel.get_distribution(), 2);
    assert!(!panel.get_show_delta());
    panel.invoke_open_histogram(2);
    assert_eq!(panel.get_distribution(), 3);
    assert!(panel.get_show_delta());
    let bins = curve.difference.buckets.iter().collect::<Vec<_>>();
    assert_eq!(
        bins.iter().map(|b| b.count).collect::<Vec<_>>(),
        [0, 2, 10, 8, 2]
    );
    assert_eq!(bins[0].back, 0);
    assert_eq!(bins[1].low, "-13");
    assert_eq!(bins[1].high, "-7");
    assert_eq!(bins[2].back, 3);
    assert_eq!(bins[4].high, "28");
    let last = &bins[4];
    assert_eq!(last.attempts.iter().collect::<Vec<_>>(), [8, 7]);
    let navigate =
        |cursor, earlier| panel.invoke_band_neighbor(last.attempts.clone(), cursor, earlier);
    assert_eq!(navigate(8, true), 0);
    assert_eq!(navigate(7, false), 0);
    assert_eq!(navigate(8, false), 7);
    assert_eq!(navigate(7, true), 8);
    panel.invoke_control(CustomTrendAction::Inspect, navigate(1, true), "".into());
    assert_eq!(panel.get_cursor().back, 7);
    assert_eq!(panel.get_distribution(), 3);
    assert_eq!(
        panel.invoke_band_neighbor(bins[0].attempts.clone(), 1, true),
        0
    );
    panel.invoke_control(CustomTrendAction::Inspect, bins[4].back, "".into());
    assert_eq!(panel.get_cursor().back, 7);
    panel.invoke_control(
        CustomTrendAction::Inspect,
        curve.peer.minimum_back,
        "".into(),
    );
    let index = 27 - panel.get_cursor().back;
    assert_eq!(
        curve.peer.points.row_data(index as usize).unwrap().value,
        "-6"
    );
    for gap in [5, 8, 12, 18, 21] {
        let missing = curve.difference.points.row_data(gap).unwrap();
        assert_eq!(missing.kind, CustomReadingKind::Missing);
        assert!(missing.value.is_empty());
    }
    assert_eq!(curve.difference.points.row_data(0).unwrap().value, "0");
    assert_eq!(curve.difference.points.row_data(0).unwrap().y, 50.0);
    assert_eq!(curve.difference.points.row_data(1).unwrap().value, "-7");
    assert_eq!(curve.primary.points.row_data(0).unwrap().value, "0");
    let negative = curve.peer.points.row_data(5).unwrap();
    assert_eq!(negative.kind, CustomReadingKind::Negative);
    assert_eq!(negative.code, "31");
    assert_eq!(
        curve.primary.points.row_data(12).unwrap().kind,
        CustomReadingKind::AdapterNoData
    );
    assert_eq!(
        curve.primary.points.row_data(8).unwrap().kind,
        CustomReadingKind::Missing
    );
    assert_eq!(
        curve.primary.points.row_data(21).unwrap().kind,
        CustomReadingKind::NoEcuReply
    );
    panel.invoke_control(CustomTrendAction::Back, 0, "".into());
    assert!(monitor.borrow().is_empty());
    assert!(!monitor.borrow().is_running());
}
