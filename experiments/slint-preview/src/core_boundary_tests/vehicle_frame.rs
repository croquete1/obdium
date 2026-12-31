use super::*;
use obdium::freeze_frame::{FrameRead, FrameRequest, FrameStep};
use obdium::pid_support::Pid00Inventory;

const PROBE: &str = "7E8 06 41 00 00 00 00 00\r7E9 06 41 00 00 00 00 00";

fn armed_session() -> (DiagnosticSession, Rc<RefCell<FailureSessionWorkerState>>) {
    let (mut session, state, _) = new_failure_session();
    connect_and_probe(&mut session, &state);
    (session, state)
}

fn connect_and_probe(
    session: &mut DiagnosticSession,
    state: &Rc<RefCell<FailureSessionWorkerState>>,
) {
    session
        .connect(ConnectionTarget::test_fixture().unwrap())
        .unwrap();
    queue_session_result(state, DiagnosticResult::Connect(Ok(())));
    assert!(session.poll());
    session.probe().unwrap();
    let snapshot = CapabilitySnapshot::from_offline_automatic_probe("A6", PROBE).unwrap();
    queue_session_result(state, DiagnosticResult::Probe(Ok(snapshot)));
    assert!(session.poll());
}

fn outcome(pid: Option<LivePid>, responses: &[&str]) -> FrameRead {
    let probe = Pid00Inventory::from_offline_automatic_probe("A6", PROBE).unwrap();
    let mut request = FrameRequest::from_probe(&probe, pid).unwrap();
    for (index, response) in responses.iter().enumerate() {
        match request.advance(response).unwrap() {
            FrameStep::Next(next) => request = next,
            FrameStep::Complete(read) => {
                assert_eq!(index + 1, responses.len());
                return read;
            }
        }
    }
    panic!("Incomplete synthetic Mode 02 fixture")
}

#[test]
fn a_missing_or_refused_frame_is_never_presented_as_a_successful_read() {
    for reply in [
        "7E8 03 7F 02 78",
        "7E9 03 7F 02 22",
        "7E8 07 42 00 00 40 08 00 00",
        "NO DATA",
    ] {
        let (mut session, state) = armed_session();
        session.read_frame(None).unwrap();
        let read = outcome(None, &[reply]);
        queue_session_result(&state, DiagnosticResult::Frame(Ok(read)));
        assert!(session.poll());
        assert!(session.frame_read().is_some());
        assert_ne!(
            native_presentation(&session).status,
            UiStatus::NativeReadComplete
        );
        assert_eq!(state.borrow().submitted_requests, 3);
    }
}

fn render(ui: &PreviewWindow, session: &DiagnosticSession) {
    render_native_session(
        ui,
        session,
        false,
        ui.get_demo_active(),
        native_view_options(&None, false, false),
        UnitPreferences::default(),
    );
}

fn window(session: &Rc<RefCell<DiagnosticSession>>) -> PreviewWindow {
    let ui = headless_window();
    configure_measurements(&ui);
    apply_ui_language(&ui, UiLanguage::PortuguesePortugal).unwrap();
    crate::vehicle_frame::refresh_choices(&ui);
    ui.invoke_prepare_visual_evidence(2, 1, true, true, false);
    bind_diagnostic_reads(&ui, Rc::clone(session), render);
    render(&ui, &session.borrow());
    ui
}

fn text(ui: &PreviewWindow, index: usize) -> String {
    let row = ui.get_native_frame_rows().row_data(index).unwrap();
    ui.invoke_native_frame_row_text(row).to_string()
}

#[test]
fn the_diagnostic_button_requires_a_valid_choice_and_a_current_probe() {
    let (session, state) = armed_session();
    let session = Rc::new(RefCell::new(session));
    let ui = window(&session);
    assert!(ui.get_frame_read_available());
    assert_eq!(ui.get_native_frame_index(), 0);
    let names = ui.get_native_frame_names();
    assert_eq!(names.row_count(), 7);
    assert_eq!(names.row_data(0).unwrap().as_str(), "Apenas o DTC guardado");
    for (index, number) in ["04", "05", "0C", "0D", "0F", "11"].iter().enumerate() {
        assert!(names
            .row_data(index + 1)
            .unwrap()
            .ends_with(&format!("PID 0x{number}")));
    }
    for index in [-1, 7, i32::MAX] {
        ui.set_native_frame_index(index);
        ui.invoke_read_frame();
        assert_eq!(
            ui.get_native_status_key(),
            UiStatus::NativeFrameInvalidSelection
        );
        assert!(session.borrow().can_read_frame(None));
    }
    ui.set_native_frame_index(0);
    ui.invoke_prepare_visual_evidence(1, 1, true, true, false);
    ui.invoke_read_frame();
    ui.invoke_prepare_visual_evidence(2, 1, true, true, false);
    ui.set_demo_active(true);
    ui.invoke_read_frame();
    assert_eq!(state.borrow().submitted_requests, 2);
    ui.set_demo_active(false);
    render(&ui, &session.borrow());
    ui.invoke_read_frame();
    assert!(matches!(
        state.borrow().last_request,
        Some(DiagnosticRequest::ReadFrame(None))
    ));
    assert!(!ui.get_frame_read_available());
    ui.invoke_read_frame();
    assert_eq!(state.borrow().submitted_requests, 3);

    let read = outcome(None, &["7E8 03 7F 02 78\r7E9 03 7F 02 22"]);
    queue_session_result(&state, DiagnosticResult::Frame(Ok(read)));
    assert!(session.borrow_mut().poll());
    render(&ui, &session.borrow());
    assert_eq!(ui.get_native_frame_rows().row_count(), 4);
    assert!(ui
        .get_native_status()
        .starts_with("Quadro 00 incompleto ou indisponível."));
    assert_eq!(
        text(&ui, 0),
        "CAN 7E8 · PID 0x00 · Resposta pendente (NRC 0x78) · Bytes originais 7F 02 78"
    );
    assert_eq!(text(&ui, 1), "CAN 7E8 · PID 0x02 · Não solicitado");
    assert_eq!(
        text(&ui, 2),
        "CAN 7E9 · PID 0x00 · Resposta negativa NRC 0x22 · Bytes originais 7F 02 22"
    );
    ui.set_frame_read_available(true);
    ui.invoke_read_frame();
    assert!(!ui.get_frame_read_available());
    assert_eq!(state.borrow().submitted_requests, 3);
    assert_eq!(ui.get_native_frame_rows().row_count(), 4);
}

#[test]
fn each_frame_keeps_its_request_and_query_time_across_settings_and_navigation() {
    let (session, state) = armed_session();
    let session = Rc::new(RefCell::new(session));
    let ui = window(&session);
    ui.set_native_frame_index(4);
    ui.invoke_read_frame();
    assert!(matches!(
        state.borrow().last_request,
        Some(DiagnosticRequest::ReadFrame(Some(LivePid::VehicleSpeed)))
    ));
    let read = outcome(
        Some(LivePid::VehicleSpeed),
        &[
            "7E8 07 42 00 00 40 08 00 00\r7E9 07 42 00 00 40 08 00 00",
            "7E9 05 42 02 00 04 56\r7E8 05 42 02 00 03 10",
            "7E8 04 42 0D 00 64\r7E9 04 42 0D 00 00",
        ],
    );
    let now = Instant::now();
    let sequence = state.borrow().sequence;
    state
        .borrow_mut()
        .completions
        .push_back(DiagnosticCompletion {
            sequence,
            started: now - Duration::from_secs(1),
            finished: now,
            result: DiagnosticResult::Frame(Ok(read)),
        });
    let mut session = session.borrow_mut();
    assert!(session.poll());
    let mut units = UnitPreferences::default();
    render_native_session_at(
        &ui,
        &session,
        false,
        false,
        native_view_options(&None, false, false),
        units,
        now,
    );
    let rows = ui.get_native_frame_rows();
    assert_eq!(rows.row_count(), 6);
    assert_eq!(ui.get_native_status_key(), UiStatus::NativeFrameObserved);
    assert_eq!(
        text(&ui, 0),
        "CAN 7E8 · PID 0x00 · Mapa de suporte do modo 02 · Bytes originais 42 00 00 40 08 00 00"
    );
    assert_eq!(
        text(&ui, 1),
        "CAN 7E8 · PID 0x02 · DTC guardado P0310 · Bytes originais 42 02 00 03 10"
    );
    assert_eq!(
        text(&ui, 2),
        "CAN 7E8 · PID 0x0D · Velocidade do veículo: 100 km/h · Bytes originais 42 0D 00 64"
    );
    assert!(text(&ui, 4).contains("DTC guardado P0456"));
    assert!(text(&ui, 5).contains("Velocidade do veículo: 0 km/h"));
    let sources = ui.get_native_frame_sources();
    assert_eq!(sources.labels.row_count(), 3);
    assert_eq!(sources.labels.row_data(2).unwrap(), "CAN 7E9");
    slint::platform::update_timers_and_animations();
    ui.set_native_source_index(2);
    slint::platform::update_timers_and_animations();
    let selected = ui.get_visible_native_frames();
    assert_eq!(selected.row_count(), 3);
    assert!(selected.iter().all(|r| r.sample.source == "CAN 7E9"));
    assert_eq!(
        ui.invoke_native_frame_row_text(selected.row_data(2).unwrap()),
        text(&ui, 5)
    );
    assert!(!ui.invoke_native_frame_warning(selected.row_data(2).unwrap()));

    let mut unassigned = RecordedFrame {
        no_data: true,
        ..Default::default()
    };
    let mut pending = rows.row_data(1).unwrap().sample;
    pending.response = FrameResponse::Pending;
    unassigned.entry = "3".into();
    ui.set_recorded_frames(ModelRc::new(VecModel::from(vec![
        pending,
        rows.row_data(5).unwrap().sample,
        unassigned,
    ])));
    // Finish the model replacement before simulating user input.
    slint::platform::update_timers_and_animations();
    assert_eq!(ui.get_flagged_recorded().row_count(), 2);
    ui.set_review_recorded(true);
    let flagged = ui.get_visible_recorded_frames();
    assert_eq!(flagged.row_count(), 2);
    assert_eq!(
        flagged.row_data(0).unwrap().response,
        FrameResponse::Pending
    );
    assert!(flagged.row_data(1).unwrap().no_data);
    assert_eq!(ui.get_flagged_native().row_count(), 0);
    slint::platform::update_timers_and_animations();
    let counts = ui.invoke_recorded_categories(ui.get_flagged_recorded());
    assert_eq!(
        (counts.pending, counts.absent, counts.negative, counts.other),
        (1, 1, 0, 0)
    );
    ui.set_recorded_category(2);
    assert_eq!(ui.get_visible_recorded_frames().row_count(), 1);
    assert_eq!(
        ui.get_visible_recorded_frames()
            .row_data(0)
            .unwrap()
            .response,
        FrameResponse::Pending
    );
    ui.set_recorded_category(1);
    assert_eq!(ui.get_visible_recorded_frames().row_count(), 0);
    ui.set_recorded_category(3);
    assert!(
        ui.get_visible_recorded_frames()
            .row_data(0)
            .unwrap()
            .no_data
    );
    ui.set_recorded_source_index(1);
    slint::platform::update_timers_and_animations();
    assert!(!ui.get_review_recorded());
    assert_eq!(ui.get_recorded_category(), 0);
    let recorded = ui.get_visible_recorded_frames();
    assert_eq!(recorded.row_count(), 2);
    assert_eq!(
        recorded.row_data(0).unwrap().response,
        FrameResponse::Pending
    );
    assert!(recorded.row_data(1).unwrap().no_data);
    assert_eq!(ui.get_visible_native_frames().row_count(), 3);
    ui.set_recorded_source_index(99);
    assert_eq!(ui.get_visible_recorded_frames().row_count(), 3);
    ui.set_recorded_frames(ModelRc::default());
    ui.set_native_source_index(0);
    assert_eq!(ui.get_visible_native_frames().row_count(), 6);

    let mut negative = rows.row_data(1).unwrap();
    negative.kind = crate::NativeFrameKind::Negative;
    negative.sample.response = FrameResponse::Negative;
    let mut pending = negative.clone();
    pending.sample.response = FrameResponse::Pending;
    let mut unsupported = negative.clone();
    unsupported.kind = crate::NativeFrameKind::Unsupported;
    unsupported.sample.response = FrameResponse::Positive;
    ui.set_native_frame_rows(ModelRc::new(VecModel::from(vec![
        negative,
        pending,
        unsupported,
    ])));
    slint::platform::update_timers_and_animations();
    let counts = ui.invoke_native_categories(ui.get_flagged_native());
    assert_eq!(
        (counts.negative, counts.pending, counts.absent, counts.other),
        (1, 1, 0, 1)
    );
    ui.set_native_category(2);
    assert_eq!(ui.get_visible_native_frames().row_count(), 1);
    assert_eq!(
        ui.get_visible_native_frames()
            .row_data(0)
            .unwrap()
            .sample
            .response,
        FrameResponse::Pending
    );
    ui.set_native_category(4);
    assert_eq!(
        ui.get_visible_native_frames().row_data(0).unwrap().kind,
        crate::NativeFrameKind::Unsupported
    );
    ui.set_native_frame_rows(rows.clone());
    slint::platform::update_timers_and_animations();
    assert_eq!(ui.get_native_category(), 0);
    assert_eq!(ui.get_native_source_index(), 0);
    assert_eq!(ui.get_visible_native_frames().row_count(), 6);

    assert_eq!(
        ui.get_native_frame_age_description().as_str(),
        "Consulta iniciada há 1 segundo"
    );
    assert!(!ui.get_live_result_present());
    assert!(!ui.get_native_dtc_result_present());
    assert_eq!(ui.get_live_trends().row_count(), 0);
    assert_eq!(console::response_code(&session), "");

    let mut last = now;
    native_ages::tick(
        &ui,
        &session,
        now + Duration::from_secs(1),
        &mut last,
        false,
        |_| panic!("unexpected rebuild"),
    );
    assert_eq!(
        ui.get_native_frame_age_description().as_str(),
        "Consulta iniciada há 2 segundos"
    );
    assert!(rows == ui.get_native_frame_rows());
    ui.invoke_prepare_visual_evidence(6, 2, false, false, false);
    units.set_speed(Unit::MilesPerHour);
    apply_recorded_units(&ui, units);
    ui.set_native_frame_index(2);
    assert!(text(&ui, 2).contains("Velocidade do veículo: 62,14 mph"));
    apply_ui_language(&ui, UiLanguage::English).unwrap();
    crate::vehicle_frame::refresh_choices(&ui);
    ui.invoke_prepare_visual_evidence(2, 2, false, false, false);
    assert_eq!(
        ui.get_native_frame_names().row_data(4).unwrap().as_str(),
        "Vehicle speed · PID 0x0D"
    );
    assert_eq!(
        text(&ui, 2),
        "CAN 7E8 · PID 0x0D · Vehicle speed: 62.14 mph · Raw bytes 42 0D 00 64"
    );
    assert_eq!(
        ui.get_native_frame_age_description().as_str(),
        "Query started 2 seconds ago"
    );
    assert_eq!(state.borrow().submitted_requests, 3);
    session.disconnect().unwrap();
    render(&ui, &session);
    assert_eq!(ui.get_native_frame_rows().row_count(), 0);
    assert!(ui.get_native_frame_age_description().is_empty());
    assert!(!ui.get_frame_read_available());
}

#[test]
fn frame_text_distinguishes_adapter_absence_silence_unsupported_and_no_dtc() {
    let (session, _) = armed_session();
    let ui = window(&Rc::new(RefCell::new(session)));
    let pid = Some(LivePid::VehicleSpeed);
    let read = outcome(pid, &["NO DATA"]);
    crate::vehicle_frame::show(&ui, Some(&read));
    assert_eq!(
        text(&ui, 0),
        "CAN 7E8 · PID 0x00 · O adaptador indicou NO DATA"
    );
    assert_eq!(text(&ui, 2), "CAN 7E8 · PID 0x0D · Não solicitado");
    let read = outcome(pid, &["7E8 07 42 00 00 00 00 00 00"]);
    crate::vehicle_frame::show(&ui, Some(&read));
    assert_eq!(
        text(&ui, 1),
        "CAN 7E8 · PID 0x02 · PID não suportado no modo 02"
    );
    assert_eq!(text(&ui, 3), "CAN 7E9 · PID 0x00 · Sem resposta");
    let read = outcome(
        pid,
        &[
            "7E8 07 42 00 00 40 08 00 00\r7E9 07 42 00 00 40 08 00 00",
            "7E8 05 42 02 00 00 00\r7E9 05 42 02 00 04 56",
            "7E9 03 7F 02 78",
        ],
    );
    crate::vehicle_frame::show(&ui, Some(&read));
    assert_eq!(
        text(&ui, 1),
        "CAN 7E8 · PID 0x02 · Sem código associado · Bytes originais 42 02 00 00 00"
    );
    assert_eq!(text(&ui, 2), "CAN 7E8 · PID 0x0D · Não solicitado");
    assert_eq!(
        text(&ui, 5),
        "CAN 7E9 · PID 0x0D · Resposta pendente (NRC 0x78) · Bytes originais 7F 02 78"
    );
    assert_eq!(
        crate::vehicle_frame::status(&read),
        UiStatus::NativeFrameIncomplete
    );
}

#[test]
fn cancel_drops_the_late_result_before_a_new_session_is_visible() {
    let state = Rc::new(RefCell::new(FailureSessionWorkerState::default()));
    let next = Rc::new(RefCell::new(FailureSessionWorkerState::default()));
    let mut workers = [Rc::clone(&state), Rc::clone(&next)].into_iter();
    let mut session = DiagnosticSession::with_test_worker_factory(move || {
        Ok(Box::new(FailureSessionWorker(workers.next().unwrap())))
    });
    connect_and_probe(&mut session, &state);
    let session = Rc::new(RefCell::new(session));
    let ui = window(&session);
    ui.set_native_frame_index(4);
    ui.invoke_read_frame();
    assert!(ui.get_cancel_available());
    let mut session = session.borrow_mut();
    session.cancel().unwrap();
    let stale = outcome(Some(LivePid::VehicleSpeed), &["NO DATA"]);
    queue_session_result(&state, DiagnosticResult::Frame(Ok(stale)));
    assert!(!session.poll());
    render(&ui, &session);
    assert_eq!(ui.get_native_frame_rows().row_count(), 0);
    assert!(!ui.get_frame_read_available());
    assert!(state.borrow().shutdown_requested);
    state.borrow_mut().shutdown_complete = true;
    assert!(session.poll());
    render(&ui, &session);
    assert_eq!(ui.get_native_frame_index(), 0);

    // Leave the old completion queued while a different worker starts.
    session
        .connect(ConnectionTarget::test_fixture().unwrap())
        .unwrap();
    queue_session_result(&next, DiagnosticResult::Connect(Ok(())));
    assert!(session.poll());
    render(&ui, &session);
    assert_eq!(ui.get_native_frame_rows().row_count(), 0);
    assert!(ui.get_native_frame_age_description().is_empty());
    assert!(!ui.get_frame_read_available());
    assert_eq!(state.borrow().completions.len(), 1);
    assert_eq!(state.borrow().submitted_requests, 3);
    assert_eq!(next.borrow().submitted_requests, 1);
}
