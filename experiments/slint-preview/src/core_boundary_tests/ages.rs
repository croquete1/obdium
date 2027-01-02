mod scan;

use super::*;
use obdium::pid_support::EcuSource;

fn refresh(
    ui: &PreviewWindow,
    session: &DiagnosticSession,
    now: Instant,
    last: &mut Instant,
    changed: bool,
    units: UnitPreferences,
) {
    native_ages::tick(ui, session, now, last, changed, |at| {
        render_native_session_at(
            ui,
            session,
            false,
            false,
            native_view_options(&None, false, false),
            units,
            at,
        )
    });
}

pub(super) fn complete_at(
    session: &mut DiagnosticSession,
    state: &Rc<RefCell<FailureSessionWorkerState>>,
    at: Instant,
    result: DiagnosticResult,
) {
    let sequence = state.borrow().sequence;
    state
        .borrow_mut()
        .completions
        .push_back(DiagnosticCompletion {
            sequence,
            started: at,
            finished: at,
            result,
        });
    assert!(session.poll());
}

fn probe_at(
    session: &mut DiagnosticSession,
    state: &Rc<RefCell<FailureSessionWorkerState>>,
    observed_at: Instant,
) {
    session.probe().unwrap();
    let snapshot = CapabilitySnapshot::from_offline_automatic_probe(
        "A6",
        "7E8 06 41 00 00 08 00 00\r7E9 06 41 00 00 08 00 00",
    )
    .unwrap();
    complete_at(
        session,
        state,
        observed_at,
        DiagnosticResult::Probe(Ok(snapshot)),
    );
}

fn observations(
    session: &mut DiagnosticSession,
    state: &Rc<RefCell<FailureSessionWorkerState>>,
    base: Instant,
) {
    for index in 0..60_u8 {
        let observed_at = base - Duration::from_secs(u64::from(59 - index));
        probe_at(session, state, observed_at);
        session.read_live(LivePid::VehicleSpeed).unwrap();
        let mut read = diagnostic_view::synthetic_diagnostic_preview();
        let speed = 41 + index;
        read.readings[0].value.value = f32::from(speed);
        read.readings[0].payload[2] = speed;
        if index < 58 {
            let mut other = read.readings[0].clone();
            other.source = EcuSource::Can11(0x7E9);
            other.value.value = f32::from(index);
            other.payload[2] = index;
            read.readings.push(other);
            read.missing_sources.clear();
        }
        complete_at(
            session,
            state,
            observed_at,
            DiagnosticResult::Live(Ok(read)),
        );
    }
}

#[test]
fn live_updates_keep_cards_and_expire_only_changed_inspection_data() {
    let ui = headless_window();
    crate::configure_measurements(&ui);
    let (mut session, state, target) = new_failure_session();
    session.connect(target).unwrap();
    // The final synthetic completion must not be in the future at poll time.
    let base = Instant::now() - Duration::from_secs(1);
    complete_at(
        &mut session,
        &state,
        base - Duration::from_secs(60),
        DiagnosticResult::Connect(Ok(())),
    );
    observations(&mut session, &state, base);
    let mut last = base;
    let units = UnitPreferences::default();
    ui.set_live_index(1);
    refresh(&ui, &session, base, &mut last, true, units);
    slint::platform::update_timers_and_animations();
    let cards = ui.get_live_trends();
    let first = cards.row_data(0).unwrap();
    ui.invoke_inspect_live(first.source.clone(), 58);
    refresh(&ui, &session, base, &mut last, true, units);
    slint::platform::update_timers_and_animations();
    assert_eq!(ui.get_live_inspection(), 58);
    assert!(cards == ui.get_live_trends());
    assert!(first.marks.readings == cards.row_data(0).unwrap().marks.readings);

    // Inserting a genuine zero evicts the first slot and shifts the cursor's meaning.
    let at = base + Duration::from_secs(1);
    probe_at(&mut session, &state, at);
    session.read_live(LivePid::VehicleSpeed).unwrap();
    complete_at(
        &mut session,
        &state,
        at,
        DiagnosticResult::Live(Ok(diagnostic_view::synthetic_diagnostic_preview())),
    );
    refresh(&ui, &session, at, &mut last, true, units);
    slint::platform::update_timers_and_animations();
    assert!(cards == ui.get_live_trends());
    assert_eq!(ui.get_live_inspection(), 0);
    let updated = cards.row_data(0).unwrap();
    assert_eq!(updated.latest.as_str(), "0.0");
    assert_eq!(updated.sample_count.as_str(), "60");
    assert_ne!(first.commands, updated.commands);
    assert!(cards.row_data(1).unwrap().ends_in_gap);

    refresh(
        &ui,
        &session,
        at + Duration::from_secs(2),
        &mut last,
        false,
        units,
    );
    assert_eq!(cards.row_data(0).unwrap().age_seconds.as_str(), "2");
    assert_eq!(cards.row_data(1).unwrap().age_seconds.as_str(), "5");
}

#[test]
fn age_ticks_keep_models_and_advance_independent_ecu_clocks() {
    let ui = headless_window();
    crate::configure_measurements(&ui);
    apply_ui_language(&ui, UiLanguage::PortuguesePortugal).unwrap();
    check_other_responses(&ui);
    let (mut session, state, target) = new_failure_session();
    session.connect(target).unwrap();
    let base = Instant::now();
    complete_at(
        &mut session,
        &state,
        base - Duration::from_secs(60),
        DiagnosticResult::Connect(Ok(())),
    );
    observations(&mut session, &state, base);
    let mut last = base;
    let mut units = UnitPreferences::default();
    ui.set_live_index(1);
    refresh(&ui, &session, base, &mut last, true, units);
    let trends = ui.get_live_trends();
    let names = ui.get_live_names();
    let results = ui.get_live_result_rows();
    let capabilities = ui.get_native_capability_rows();
    assert_eq!(trends.row_count(), 2);
    let first = trends.row_data(0).unwrap();
    assert_eq!(first.source.as_str(), "CAN 7E8");
    assert_eq!(first.sample_count.as_str(), "60");
    assert_eq!(first.latest.as_str(), "100.0");
    assert_eq!(trends.row_data(1).unwrap().sample_count.as_str(), "58");
    assert!(!first.commands.is_empty());
    assert!(!ui.get_live_read_available());
    assert!(ui.get_live_trend_zero().contains("km/h"));
    slint::platform::update_timers_and_animations();
    ui.invoke_inspect_live(first.source.clone(), 58);
    let inspect = || {
        slint::platform::update_timers_and_animations();
        let row = ui.get_live_trends().row_data(0).unwrap();
        ui.invoke_trend_reading(ui.get_live_inspection(), row.marks, row.unit, false)
    };
    assert_eq!(inspect(), "#58/60 · +57 s · 98 km/h");
    ui.set_report_status(ReportStatus::Saved);
    refresh(
        &ui,
        &session,
        base + Duration::from_millis(999),
        &mut last,
        false,
        units,
    );
    assert_eq!(last, base);
    assert!(trends == ui.get_live_trends());
    refresh(
        &ui,
        &session,
        base + Duration::from_secs(1),
        &mut last,
        false,
        units,
    );
    assert!(
        trends == ui.get_live_trends(),
        "unchanged trends were replaced"
    );
    assert!(names == ui.get_live_names());
    assert!(results == ui.get_live_result_rows());
    assert!(capabilities == ui.get_native_capability_rows());
    assert_eq!(ui.get_live_index(), 1);
    assert_eq!(ui.get_report_status(), ReportStatus::Idle);
    assert!(ui.get_live_trend_zero().ends_with("(há 1 segundo)"));
    assert_eq!(ui.get_live_age_value().as_str(), "1");
    assert!(ui.get_live_age_singular());
    let current = trends.row_data(0).unwrap();
    assert_eq!(current.age_seconds.as_str(), "1");
    assert!(current.age_singular);
    assert_eq!(current.commands, first.commands);
    assert_eq!(inspect(), "#58/60 · +57 s · 98 km/h");
    let older = trends.row_data(1).unwrap();
    assert_eq!(older.source.as_str(), "CAN 7E9");
    assert_eq!(older.age_seconds.as_str(), "3");
    assert!(!older.age_singular);
    assert_eq!(older.gap_count, "1");
    assert!(older.ends_in_gap);
    assert_eq!(ui.invoke_live_gap_text(older.clone()), "Interrupções: 1. Cada uma indica um ou mais pedidos sem medição desta ECU. O pedido mais recente não devolveu uma medição desta ECU.");
    assert!(ui.invoke_live_gap_text(current).is_empty());
    refresh(
        &ui,
        &session,
        base + Duration::from_secs(5),
        &mut last,
        false,
        units,
    );
    assert_eq!(ui.get_live_age_value().as_str(), "5");
    assert!(!ui.get_live_age_singular());
    assert!(ui.get_live_trend_zero().ends_with("(há 5 segundos)"));
    assert_eq!(trends.row_data(1).unwrap().age_seconds.as_str(), "7");
    assert_eq!(inspect(), "#58/60 · +57 s · 98 km/h");

    units.set_speed(Unit::MilesPerHour);
    refresh(&ui, &session, last, &mut last, true, units);
    assert!(trends != ui.get_live_trends());
    assert_eq!(inspect(), "Selecione um ponto no gráfico");
    let converted = ui.get_live_trends().row_data(0).unwrap();
    assert_eq!(converted.unit.as_str(), "mph");
    assert_eq!(converted.latest.as_str(), "62.1");
    let converted_older = ui.get_live_trends().row_data(1).unwrap();
    assert_eq!(converted_older.gap_count, older.gap_count);
    assert!(converted_older.ends_in_gap);
    assert_eq!(converted_older.age_seconds, "7");
    assert_eq!(state.borrow().submitted_requests, 121);
    session.disconnect().unwrap();
    refresh(&ui, &session, last, &mut last, true, units);
    assert!(!ui.get_live_age_present());
    assert_eq!(ui.get_live_trends().row_count(), 0);
    assert_eq!(ui.get_live_result_rows().row_count(), 0);
    assert_eq!(state.borrow().submitted_requests, 122);
    assert!(matches!(
        state.borrow().last_request,
        Some(DiagnosticRequest::Disconnect)
    ));
}

fn check_other_responses(ui: &PreviewWindow) {
    use obdium::pid_support::{Pid00Inventory, PidInventory};
    let (mut session, state, target) = new_failure_session();
    session.connect(target).unwrap();
    queue_session_result(&state, DiagnosticResult::Connect(Ok(())));
    assert!(session.poll());
    let units = UnitPreferences::default();
    let mut last = Instant::now();
    let mut tick = |session: &DiagnosticSession, at: Instant| {
        refresh(ui, session, at, &mut last, true, units);
        let rows = ui.get_native_capability_rows();
        refresh(
            ui,
            session,
            at + Duration::from_secs(1),
            &mut last,
            false,
            units,
        );
        assert!(rows == ui.get_native_capability_rows());
    };
    session.read_adapter_identity().unwrap();
    let identity = obdium::AdapterIdentity::from_ati_reply("ELM327 v1.5").unwrap();
    queue_session_result(&state, DiagnosticResult::AdapterIdentity(Ok(identity)));
    assert!(session.poll());
    tick(&session, session.adapter_identity().unwrap().1);
    assert_eq!(ui.get_console_adapter_age().as_str(), "1");

    session.collect_pid_inventory().unwrap();
    let response = "7E8 06 41 00 80 00 00 00";
    let header = Pid00Inventory::from_offline_automatic_probe("A6", response).unwrap();
    queue_session_result(
        &state,
        DiagnosticResult::PidInventory(Ok(PidInventory::new(header))),
    );
    assert!(session.poll());
    tick(&session, session.pid_inventory().unwrap().1);
    assert!(ui.get_console_adapter_age().is_empty());
    assert_eq!(ui.get_native_capability_age_value().as_str(), "1");
    assert!(ui.get_native_capability_age_singular());

    for dtc in [true, false] {
        session.probe().unwrap();
        let snapshot = CapabilitySnapshot::from_offline_automatic_probe("A6", response).unwrap();
        queue_session_result(&state, DiagnosticResult::Probe(Ok(snapshot)));
        assert!(session.poll());
        if dtc {
            let read = diagnostic_view::synthetic_dtc_read(true, 0).unwrap();
            session.read_dtcs(read.service).unwrap();
            queue_session_result(&state, DiagnosticResult::Dtcs(Ok(read)));
            assert!(session.poll());
            tick(&session, session.dtc_observed_at().unwrap());
            assert!(ui
                .get_native_dtc_age_description()
                .ends_with("há 1 segundo"));
            assert!(ui.get_dtc_export_available());
        } else {
            session.read_readiness().unwrap();
            let read = ReadinessRead {
                status: ReadinessReadStatus::NoData,
                replies: Vec::new(),
                missing_sources: vec![EcuSource::Can11(0x7E8)],
                unsupported_sources: Vec::new(),
            };
            queue_session_result(&state, DiagnosticResult::Readiness(Ok(read)));
            assert!(session.poll());
            tick(&session, session.readiness_observed_at().unwrap());
            assert!(ui
                .get_native_readiness_age_description()
                .ends_with("há 1 segundo"));
            assert!(ui.get_native_dtc_age_description().is_empty());
            assert!(!ui.get_dtc_export_available());
        }
    }
    assert_eq!(state.borrow().submitted_requests, 7);
}
