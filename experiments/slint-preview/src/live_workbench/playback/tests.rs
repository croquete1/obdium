mod dashboard;
mod file_map;
mod inspection;

use super::super::presentation;
use super::*;
use crate::{
    apply_ui_language, configure_measurements, core_boundary_tests::headless_window, ReadingState,
    UiLanguage, WatchPanel,
};
use obdium::scalar::{Unit, UnitPreferences};
use serde_json::{json, Value};

use slint::Model;
use std::collections::VecDeque;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

type Targets = Rc<RefCell<VecDeque<(bool, Option<PathBuf>)>>>;

struct Fixture {
    ui: PreviewWindow,
    controller: Rc<Controller>,
    targets: Targets,
    seconds: Arc<AtomicU64>,
    origin: Instant,
}

impl Fixture {
    fn new() -> Self {
        let ui = headless_window();
        configure_measurements(&ui);
        presentation::configure_numbers(&ui);
        apply_ui_language(&ui, UiLanguage::English).unwrap();
        ui.invoke_prepare_visual_evidence(5, 1, true, true, false);
        ui.set_timeline_open(true);
        assert!(ui.get_timeline_visible() && ui.get_offline_playback());
        let targets = Targets::default();
        let requests = Rc::clone(&targets);
        let seconds = Arc::new(AtomicU64::default());
        let clock = Arc::clone(&seconds);
        let origin = Instant::now();
        let controller = Controller::connect(
            &ui,
            Rc::default(),
            Rc::default(),
            Arc::new(move || origin + Duration::from_secs(clock.load(Ordering::SeqCst))),
            Some(Box::new(move |_, copy| {
                let (expected, path) = requests
                    .borrow_mut()
                    .pop_front()
                    .expect("unexpected dialog");
                assert_eq!(copy, expected);
                Box::new(move || path)
            })),
        );
        Self {
            ui,
            controller,
            targets,
            seconds,
            origin,
        }
    }

    fn step(&self, seconds: u64) {
        self.seconds.store(seconds, Ordering::SeqCst);
        self.controller
            .tick(&self.ui, self.origin + Duration::from_secs(seconds));
    }

    fn file(&self, action: PlaybackAction, target: Option<PathBuf>) {
        self.file_while(action, target, || {});
    }

    fn file_while(
        &self,
        action: PlaybackAction,
        target: Option<PathBuf>,
        before_reply: impl FnOnce(),
    ) {
        let panel = self.ui.global::<PlaybackPanel>();
        let copy = action == PlaybackAction::Share;
        self.targets.borrow_mut().push_back((copy, target));
        panel.invoke_request(action, 0);
        assert!(self.targets.borrow().is_empty());
        assert!(self.controller.export.borrow().busy());
        assert!(self
            .controller
            .export
            .borrow_mut()
            .reserve_picker()
            .is_none());
        if copy {
            assert_eq!(self.ui.get_playback_share_status(), ReportStatus::Choosing);
        } else {
            assert!(panel.get_loading());
        }
        panel.invoke_request(PlaybackAction::Unload, 0);
        panel.invoke_request(action, 0);
        before_reply();
        let mut state = self.controller.state.borrow_mut();
        let reply = state.pending.as_ref().unwrap().receive();
        state.complete(&self.ui, reply, (self.controller.now)());
        drop(state);
        self.step(self.seconds.load(Ordering::SeqCst));
        assert!(!self.controller.export.borrow().busy());
    }
}

#[test]
fn overview_visits_observation_times_and_clears_on_unload() {
    let f = Fixture::new();
    let panel = f.ui.global::<PlaybackPanel>();
    panel.invoke_request(PlaybackAction::Example, 0);
    assert_eq!(panel.get_density().iter().sum::<i32>(), 29);
    assert_eq!(panel.get_longest_duration(), "00:02.000");
    panel.invoke_request(PlaybackAction::Toggle, 0);
    panel.invoke_request(PlaybackAction::Interval, 0);
    assert!(!panel.get_playing());
    assert_eq!(panel.get_instant(), 2);
    assert_eq!(panel.get_elapsed(), "00:02.000");
    panel.invoke_request(PlaybackAction::Interval, 0);
    assert_eq!(panel.get_instant(), 1);
    assert_eq!(panel.get_elapsed(), "00:00.000");
    panel.invoke_request(PlaybackAction::Unload, 0);
    assert_eq!(panel.get_density().row_count(), 0);
    assert!(panel.get_longest_duration().is_empty());
}

#[test]
fn stepping_and_seeking_recompute_every_graph_without_future_measurements() {
    let f = Fixture::new();
    let ui = &f.ui;
    let live = ui.global::<WatchPanel>();
    live.set_completed("41".into());
    live.set_filter(7);
    let panel = ui.global::<PlaybackPanel>();
    panel.invoke_request(PlaybackAction::Example, 0);
    assert_eq!(panel.get_kind(), RecordingKind::Example);
    assert_eq!(panel.get_total(), 29);
    assert_eq!(panel.get_instant(), 1);
    assert!(!panel.get_playing());
    assert_eq!(panel.get_duration(), "00:56.000");
    let row = |index| panel.get_plot().traces.row_data(index).unwrap();
    assert_eq!(row(1).value, "0");
    assert_eq!(row(1).maximum, "0");
    assert_eq!(row(2).status, ReadingState::Historical);
    assert_eq!(row(0).count, 1);
    assert_eq!(row(0).span, "0");
    assert_eq!(panel.get_plot().pages, 2);
    panel.invoke_navigate(WatchAction::Next, 0);
    assert_eq!(panel.get_plot().traces.row_count(), 2);
    assert_eq!(row(1).code, "0111");
    panel.invoke_navigate(WatchAction::Mode, 1);
    assert_eq!(panel.get_plot().traces.row_count(), 6);
    assert_eq!(panel.get_plot().legend.row_count(), 7);
    assert_eq!(panel.get_plot().time_ticks.row_count(), 1);
    assert_eq!(panel.get_plot().time_ticks.row_data(0).unwrap(), "0");
    assert!(panel
        .get_plot()
        .traces
        .iter()
        .all(|r| r.count == 1 && !r.overlay.is_empty()));
    panel.invoke_navigate(WatchAction::Isolate, 6);
    panel.invoke_navigate(WatchAction::Filter, 2);
    assert_eq!(panel.get_isolated(), 0);
    assert_eq!(row(0).source, "CAN 7E9");
    assert_eq!(panel.get_plot().traces.row_count(), 1);
    panel.invoke_navigate(WatchAction::Mode, 2);
    panel.invoke_request(PlaybackAction::Seek, 10000);
    assert_eq!(row(0).count, 27);
    assert_eq!(row(0).gaps, 2);
    assert_eq!(row(0).bins.iter().sum::<i32>(), 27);
    panel.invoke_navigate(WatchAction::Window, 0);
    assert_eq!(row(0).count, 15);
    panel.invoke_navigate(WatchAction::Mode, 1);
    // End of a 56 s file, 15 observations with a missing response at 44 s.
    let ticks = panel
        .get_plot()
        .time_ticks
        .iter()
        .map(|t| t.to_string())
        .collect::<Vec<_>>();
    assert_eq!(ticks, ["26", "33.5", "41", "48.5", "56"]);
    panel.invoke_navigate(WatchAction::Mode, 2);
    panel.invoke_navigate(WatchAction::Cursor, 1);
    assert_eq!(panel.get_plot().cursor, 1);
    panel.invoke_request(PlaybackAction::Seek, 0);
    assert_eq!(panel.get_plot().cursor, 0);
    assert_eq!(panel.get_plot().max_cursor, 0);
    assert_eq!(row(0).bins.iter().collect::<Vec<_>>(), [1]);
    assert_eq!(row(0).gaps, 0);
    assert_eq!(row(0).maximum, "0");
    for _ in 0..5 {
        panel.invoke_request(PlaybackAction::Next, 0);
    }
    assert_eq!(row(0).count, 6);
    assert_eq!(row(0).value, "39");
    assert_eq!(row(0).gaps, 0);
    // A gap has no timestamp by itself. The first peer reading that
    // bounds it is at 12 s. At 11.2 s the future gap must still be hidden.
    panel.invoke_request(PlaybackAction::Seek, 2000);
    assert_eq!(row(0).count, 6);
    assert_eq!(row(0).gaps, 0);
    assert_eq!(row(0).age, "1");
    panel.invoke_request(PlaybackAction::Next, 0);
    assert_eq!(row(0).count, 6);
    assert_eq!(row(0).gaps, 1);
    assert_eq!(row(0).status, ReadingState::Missing);
    panel.invoke_request(PlaybackAction::Next, 0);
    assert_eq!(row(0).gaps, 1);
    assert_eq!(row(0).count, 7);
    panel.invoke_request(PlaybackAction::Previous, 0);
    assert_eq!(row(0).gaps, 1);
    assert_eq!(row(0).maximum, "39");
    assert_eq!(row(0).age, "0");
    assert_eq!(row(0).value, "");
    panel.invoke_navigate(WatchAction::Cursor, 1);
    assert_eq!(row(0).cursor, "39");
    assert_eq!(row(0).cursor_age, "2");
    assert_eq!(live.get_filter(), 7);
    assert_eq!(live.get_completed(), "41");
    assert_eq!(live.get_traces().row_count(), 0);
    assert!(!ui.get_demo_active());
}

#[test]
fn expanded_playback_panel_uses_the_same_recorded_slots_and_never_resumes_on_close() {
    let f = Fixture::new();
    let panel = f.ui.global::<PlaybackPanel>();
    panel.invoke_request(PlaybackAction::Example, 0);
    panel.invoke_request(PlaybackAction::Toggle, 0);
    f.step(14);
    panel.invoke_navigate(WatchAction::Detail, 3);
    assert_eq!(panel.get_isolated(), 3);
    assert!(panel.get_playing());
    // The timer has not presented the next frame yet. A click must use
    // exactly the samples the user can see, even at a slow rendering rate.
    f.seconds.store(16, Ordering::SeqCst);
    panel.invoke_navigate(WatchAction::SampleAt, 1);
    assert!(!panel.get_playing());
    assert_eq!(panel.get_elapsed(), "00:14.000");
    let row = || panel.get_plot().traces.row_data(2).unwrap();
    assert!(row().cursor.is_empty() && !row().marks.cursor_present);
    panel.invoke_navigate(WatchAction::Cursor, 1);
    assert_eq!(row().cursor_file_time, "10");
    assert_eq!(row().cursor, "39");
    panel.invoke_navigate(WatchAction::Detail, 0);
    assert!(!panel.get_playing());
    assert_eq!(panel.get_isolated(), 0);
    assert_eq!(panel.get_plot().cursor, 2);
    panel.invoke_navigate(WatchAction::Detail, 3);
    assert_eq!(panel.get_plot().cursor, 2);
    assert_eq!(row().cursor_file_time, "10");
    panel.invoke_request(PlaybackAction::Toggle, 0);
    assert!(panel.get_playing());
    assert_eq!(panel.get_plot().cursor, 0);
    panel.invoke_navigate(WatchAction::SampleAt, 0);
    assert!(!panel.get_playing());
    assert_eq!(panel.get_elapsed(), "00:14.000");
}

#[test]
fn clock_pauses_when_hidden_or_inspected_and_restarts_at_the_end() {
    let f = Fixture::new();
    let ui = &f.ui;
    let panel = ui.global::<PlaybackPanel>();
    panel.invoke_request(PlaybackAction::Example, 0);
    panel.invoke_request(PlaybackAction::Toggle, 0);
    f.step(5);
    assert_eq!(panel.get_elapsed(), "00:05.000");
    assert_eq!(panel.get_instant(), 3);
    panel.invoke_request(PlaybackAction::Rate, 4);
    f.step(8);
    assert_eq!(panel.get_elapsed(), "00:17.000");
    assert_eq!(panel.get_instant(), 9);
    panel.invoke_navigate(WatchAction::Cursor, 1);
    assert!(!panel.get_playing());
    assert_eq!(panel.get_plot().cursor, 1);
    panel.invoke_request(PlaybackAction::Toggle, 0);
    f.step(9);
    ui.invoke_prepare_visual_evidence(4, 1, true, true, false);
    f.step(9);
    assert!(!panel.get_playing());
    panel.invoke_request(PlaybackAction::Toggle, 0);
    f.step(300);
    assert_eq!(panel.get_elapsed(), "00:21.000");
    apply_ui_language(ui, UiLanguage::PortuguesePortugal).unwrap();
    ui.invoke_prepare_visual_evidence(5, 1, true, true, false);
    f.step(310);
    assert_eq!(panel.get_elapsed(), "00:21,000");
    assert!(panel.get_origin().contains("SIMULAÇÃO"));
    assert_eq!(
        panel.get_plot().traces.row_data(1).unwrap().title,
        "Velocidade do veículo"
    );
    panel.invoke_request(PlaybackAction::Toggle, 0);
    f.step(319);
    assert!(panel.get_last() && !panel.get_playing());
    panel.invoke_request(PlaybackAction::Toggle, 0);
    assert!(panel.get_first() && panel.get_playing());
    assert_eq!(panel.get_plot().traces.row_data(0).unwrap().count, 1);
    ui.set_native_active(true);
    ui.set_disconnect_available(true);
    assert!(!ui.get_offline_playback());
    assert!(ui.get_workbench_connection_open());
    panel.invoke_request(PlaybackAction::Unload, 0);
    assert_eq!(panel.get_plot().traces.row_count(), 0);
    assert!(!panel.get_loaded() && !panel.get_playing());
}

struct Directory(PathBuf);

impl Directory {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("obdium-timeline-{name}-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn document() -> Value {
    // The exported stream does not timestamp every missed response. Only
    // the latest explicit absence and valid measurements have a known time.
    let speed = json!({
        "pid":"010D", "ecu":"CAN 7E8","unit":"km/h","target_period_s":2,
        "last_read_age_ns":1000000000_u64, "last_read_latency_ns":70000000,
        "latest_status":"missing",
        "samples":[
            {"age_ns":5000000000_u64,"value":0,"gap_after":false},
            {"age_ns":3000000000_u64,"value":100,"gap_after":true}
        ]
    });
    let second = json!({
        "pid":"0105", "ecu":"CAN 7E9","unit":"°C","target_period_s":5,
        "last_read_age_ns":1000000000_u64, "last_read_latency_ns":48000000,
        "latest_status":"observed",
        "samples":[{"age_ns":1000000000_u64,"value":-18,"gap_after":false}]
    });
    let mut waiting = second.clone();
    waiting["ecu"] = json!("CAN 7EA");
    waiting["pid"] = json!("010F");
    waiting["samples"] = json!([]);
    waiting["last_read_age_ns"] = Value::Null;
    waiting["last_read_latency_ns"] = Value::Null;
    waiting["latest_status"] = json!("waiting");
    json!({
        "schema":"obdium.monitor.v1","origin":"diagnostic_session","scope":"retained",
        "completed_reads_in_run":4,"selected_utc":"2026-01-03T12:23:54Z",
        "series":[speed, second, waiting]
    })
}

#[test]
fn replacing_a_file_while_away_never_reopens_the_previous_origin_or_measurements() {
    let dir = Directory::new("hidden");
    let source = dir.0.join("next.json");
    fs::write(&source, serde_json::to_vec(&document()).unwrap()).unwrap();
    let f = Fixture::new();
    let panel = f.ui.global::<PlaybackPanel>();
    panel.invoke_request(PlaybackAction::Example, 0);
    panel.invoke_request(PlaybackAction::Seek, 10000);
    assert_eq!(panel.get_instant(), 29);
    assert_eq!(panel.get_kind(), RecordingKind::Example);
    f.file_while(PlaybackAction::Open, Some(source), || {
        f.ui.invoke_prepare_visual_evidence(6, 1, true, true, false);
        assert!(!f.ui.get_timeline_visible() && panel.get_loading());
    });
    // The user can come back before the next timer callback.
    f.ui.invoke_prepare_visual_evidence(5, 1, true, true, false);
    assert!(f.ui.get_timeline_visible() && !panel.get_loading());
    assert_eq!(panel.get_kind(), RecordingKind::Recorded);
    assert!(panel.get_origin().contains("Unverified"));
    assert_eq!((panel.get_instant(), panel.get_total()), (1, 3));
    assert_eq!(panel.get_plot().traces.row_data(0).unwrap().value, "0");
    assert!(!panel.get_playing());
}

#[test]
fn actual_import_keeps_missing_waiting_and_zero_distinct_across_units_and_failed_replacement() {
    let dir = Directory::new("import");
    let source = dir.0.join("original.json");
    let raw = serde_json::to_vec(&document()).unwrap();
    fs::write(&source, &raw).unwrap();
    let f = Fixture::new();
    let panel = f.ui.global::<PlaybackPanel>();
    f.file(PlaybackAction::Open, Some(source.clone()));
    assert_eq!(panel.get_feedback(), FileFeedback::Idle);
    assert_eq!(panel.get_kind(), RecordingKind::Recorded);
    assert!(panel.get_origin().contains("Unverified"));
    assert_eq!(panel.get_total(), 3);
    assert!(panel.get_first());
    let row = |index| panel.get_plot().traces.row_data(index).unwrap();
    assert_eq!(row(0).value, "0");
    assert_eq!(row(0).latency, "");
    assert_eq!(row(1).status, ReadingState::Waiting);
    assert_eq!(row(1).count, 0);
    assert_eq!(row(1).minimum, "");
    panel.invoke_request(PlaybackAction::Next, 0);
    assert_eq!(row(0).value, "100");
    assert_eq!(row(0).status, ReadingState::Historical);
    assert_eq!(row(0).gaps, 0);
    let mut imperial = UnitPreferences::default();
    imperial.set_speed(Unit::MilesPerHour);
    imperial.set_temp(Unit::Fahrenheit);
    f.controller
        .state
        .borrow_mut()
        .player
        .as_mut()
        .unwrap()
        .present(&f.ui, imperial, false);
    assert_eq!(row(0).value, "62.137");
    assert_eq!(row(0).unit, "mph");
    panel.invoke_request(PlaybackAction::Next, 0);
    assert!(panel.get_last());
    assert_eq!(row(0).value, "");
    assert_eq!(row(0).status, ReadingState::Missing);
    assert_eq!(row(0).latency, "70");
    assert_eq!(row(0).gaps, 1);
    assert_eq!(row(0).maximum, "100");
    assert_eq!(row(1).value, "-18");
    assert_eq!(row(2).status, ReadingState::Waiting);
    panel.invoke_request(PlaybackAction::Previous, 0);
    assert_eq!(row(0).latency, "");
    assert_eq!(row(1).count, 0);
    let bad = dir.0.join("bad.json");
    fs::write(&bad, b"{}").unwrap();
    f.file(PlaybackAction::Open, Some(bad.clone()));
    assert_eq!(panel.get_feedback(), FileFeedback::Invalid);
    assert!(panel
        .get_message()
        .contains("The previous timeline is still open."));
    assert_eq!(panel.get_instant(), 2);
    assert_eq!(row(0).value, "100");
    fs::File::create(&bad)
        .unwrap()
        .set_len(super::super::record::MAX_BYTES as u64 + 1)
        .unwrap();
    f.file(PlaybackAction::Open, Some(bad));
    assert_eq!(panel.get_feedback(), FileFeedback::TooLarge);
    assert!(panel
        .get_message()
        .contains("The previous timeline is still open."));
    f.file(PlaybackAction::Open, Some(dir.0.join("absent.json")));
    assert_eq!(panel.get_feedback(), FileFeedback::Io);
    f.file(PlaybackAction::Open, None);
    assert_eq!(panel.get_feedback(), FileFeedback::Cancelled);
    assert_eq!(row(0).value, "100");
    assert_eq!(fs::read(source).unwrap(), raw);
}

#[test]
fn saving_a_copy_requires_confirmation_and_preserves_every_original_byte_and_hidden_series() {
    let dir = Directory::new("copy");
    let source = dir.0.join("original.json");
    let copy = dir.0.join("copy.json");
    let raw = serde_json::to_vec_pretty(&document()).unwrap();
    fs::write(&source, &raw).unwrap();
    let f = Fixture::new();
    let panel = f.ui.global::<PlaybackPanel>();
    f.file(PlaybackAction::Open, Some(source.clone()));
    panel.invoke_navigate(WatchAction::Filter, 2);
    assert_eq!(panel.get_plot().traces.row_count(), 1);
    panel.set_preparing(true);
    panel.invoke_request(PlaybackAction::Share, 0);
    assert!(!f.controller.export.borrow().busy());
    panel.invoke_request(PlaybackAction::Prepare, 0);
    panel.invoke_request(PlaybackAction::Cancel, 0);
    assert!(!panel.get_preparing());
    panel.invoke_request(PlaybackAction::Prepare, 0);
    f.file(PlaybackAction::Share, None);
    assert_eq!(f.ui.get_playback_share_status(), ReportStatus::Cancelled);
    assert!(!panel.get_preparing());
    panel.invoke_request(PlaybackAction::Prepare, 0);
    f.file(PlaybackAction::Share, Some(source.clone()));
    assert_eq!(f.ui.get_playback_share_status(), ReportStatus::Occupied);
    assert_eq!(fs::read(&source).unwrap(), raw);
    f.file(PlaybackAction::Share, Some(dir.0.join("wrong.csv")));
    assert_eq!(f.ui.get_playback_share_status(), ReportStatus::Invalid);
    assert!(!dir.0.join("wrong.csv").exists());
    f.file(PlaybackAction::Share, Some(copy.clone()));
    assert_eq!(f.ui.get_playback_share_status(), ReportStatus::Saved);
    assert!(!panel.get_preparing());
    assert_eq!(fs::read(&source).unwrap(), raw);
    let text = fs::read_to_string(&copy).unwrap();
    assert!(!text.contains("2026") && !text.contains("CAN") && !text.contains("completed_reads"));
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 2);
    f.file(PlaybackAction::Open, Some(copy));
    assert_eq!(panel.get_kind(), RecordingKind::SharedRecorded);
    assert_eq!(panel.get_filter(), 0);
    assert_eq!(panel.get_plot().traces.row_count(), 3);
    panel.invoke_request(PlaybackAction::Seek, 10000);
    let first = panel.get_plot().traces.row_data(0).unwrap();
    assert_eq!(first.source, "ECU 1");
    assert_eq!(first.status, ReadingState::Missing);
    assert_eq!(first.latency, "");
    assert_eq!(first.gaps, 1);
    assert_eq!(panel.get_plot().traces.row_data(1).unwrap().source, "ECU 2");
    assert_eq!(panel.get_total(), 3);
}

#[test]
fn expired_or_retired_selection_never_publishes_and_picker_lease_is_released() {
    let dir = Directory::new("deadline");
    let base = Instant::now();
    for (name, retire) in [("expired.json", false), ("retired.json", true)] {
        let file = Arc::new(example(base).unwrap());
        let retained = (!retire).then(|| Arc::clone(&file));
        let target = dir.0.join(name);
        let mut export = report_export::Export::default();
        let lease = export.reserve_picker().unwrap();
        let destination = target.clone();
        let submitted = Arc::new(AtomicU64::default());
        let timer = Arc::clone(&submitted);
        let pending = Pending::spawn(
            lease,
            Task::Copy(Arc::downgrade(&file)),
            Box::new(move || {
                if retire {
                    drop(file);
                } else {
                    submitted.store(300, Ordering::SeqCst);
                }
                Some(destination)
            }),
            Arc::new(move || base + Duration::from_secs(timer.load(Ordering::SeqCst))),
        )
        .unwrap();
        assert!(export.busy());
        assert!(matches!(
            pending.receive(),
            Reply::Copied(ReportStatus::Expired)
        ));
        if let Some(active) = retained {
            assert_eq!(Arc::strong_count(&active), 1);
        }
        drop(pending);
        assert!(export.reserve_picker().is_some());
        assert!(!target.exists());
    }
}

#[test]
fn the_same_pid_on_a_second_ecu_dates_a_known_gap_even_behind_a_filter() {
    let f = Fixture::new();
    let panel = f.ui.global::<PlaybackPanel>();
    panel.invoke_request(PlaybackAction::Example, 0);
    for _ in 0..6 {
        panel.invoke_request(PlaybackAction::Next, 0);
    }
    assert_eq!(panel.get_elapsed(), "00:12.000");
    let row = |index| panel.get_plot().traces.row_data(index).unwrap();
    assert_eq!(row(1).value, "54");
    assert_eq!(row(1).status, ReadingState::Historical);
    assert_eq!(row(2).source, "CAN 7E9");
    assert_eq!(row(2).value, "");
    assert_eq!(row(2).status, ReadingState::Missing);
    assert_eq!(row(2).latency, "");
    assert_eq!(row(2).age, "0");
    assert_eq!(row(2).gaps, 1);
    panel.invoke_navigate(WatchAction::Filter, 2);
    assert_eq!(row(0).status, ReadingState::Missing);
    panel.invoke_request(PlaybackAction::Previous, 0);
    assert_eq!(row(0).status, ReadingState::Historical);
    assert_eq!(row(0).value, "39");
    assert_eq!(row(0).gaps, 0);
}

#[test]
fn the_clock_and_each_trace_change_age_on_their_own_boundaries() {
    let f = Fixture::new();
    let mut file = document();
    file["series"][0]["samples"][1]["age_ns"] = json!(2_500_000_000_u64);
    let parsed = Archive::parse(&serde_json::to_vec(&file).unwrap()).unwrap();
    f.controller
        .state
        .borrow_mut()
        .install(&f.ui, Ok(parsed), f.origin);
    f.step(0);
    let panel = f.ui.global::<PlaybackPanel>();
    panel.invoke_request(PlaybackAction::Toggle, 0);
    let trace = || panel.get_plot().traces.row_data(0).unwrap();
    let tick = |millis| {
        f.controller
            .tick(&f.ui, f.origin + Duration::from_millis(millis))
    };
    tick(2500);
    assert_eq!(trace().age, "0");
    tick(3000);
    assert_eq!(trace().age, "0");
    tick(3499);
    assert_eq!(trace().age, "0");
    tick(3500);
    assert_eq!(trace().age, "1");
    assert_eq!(trace().cursor_age, "1");
    tick(4000);
    assert!(panel.get_last());
    assert_eq!(trace().status, ReadingState::Missing);
}

#[test]
fn a_reversed_clock_also_pauses_the_rendered_transport_at_the_same_position() {
    let f = Fixture::new();
    let panel = f.ui.global::<PlaybackPanel>();
    panel.invoke_request(PlaybackAction::Example, 0);
    f.step(3);
    panel.invoke_request(PlaybackAction::Toggle, 0);
    assert!(panel.get_playing());
    f.step(2);
    assert!(!panel.get_playing());
    assert!(panel.get_first());
}

#[test]
fn the_full_monitor_export_reopens_with_every_series_including_the_last_page() {
    let dir = Directory::new("capacity");
    let path = dir.0.join("retained.json");
    fs::write(&path, export::full_json_for_test()).unwrap();
    let f = Fixture::new();
    let panel = f.ui.global::<PlaybackPanel>();
    f.file(PlaybackAction::Open, Some(path));
    assert_eq!(panel.get_feedback(), FileFeedback::Idle);
    assert_eq!(panel.get_total(), 60);
    assert_eq!(panel.get_plot().pages, 32);
    assert_eq!(panel.get_plot().sources.row_count(), 129);
    for _ in 1..32 {
        panel.invoke_navigate(WatchAction::Next, 0);
    }
    assert_eq!(panel.get_plot().page, 31);
    let row = || panel.get_plot().traces.row_data(3).unwrap();
    assert_eq!(row().source, "CAN 18DAF17F");
    assert_eq!(row().value, "-39");
    assert_eq!(row().count, 1);
    panel.invoke_request(PlaybackAction::Seek, 10000);
    assert_eq!(row().count, 60);
    assert_eq!(row().gaps, 60);
    assert_eq!(row().value, "20");
    assert_eq!(panel.get_plot().max_cursor, 119);
    let saved = dir.0.join("copy.json");
    panel.invoke_request(PlaybackAction::Prepare, 0);
    f.file(PlaybackAction::Share, Some(saved.clone()));
    assert_eq!(f.ui.get_playback_share_status(), ReportStatus::Saved);
    let copy = Archive::read(&saved).unwrap();
    assert_eq!(copy.tracks.len(), 128);
    assert_eq!(copy.sources.len(), 128);
    assert!(copy.tracks.iter().all(|track| track.samples.len() == 60));
}

#[test]
fn gaps_without_a_peer_timestamp_and_before_first_retained_sample_are_not_invented() {
    let f = Fixture::new();
    let mut file = document();
    file["series"][0]["samples"][0]["gap_after"] = json!(true);
    file["series"][1]["samples"][0]["age_ns"] = json!(4_000_000_000_u64);
    file["series"][1]["last_read_age_ns"] = json!(4_000_000_000_u64);
    let file = Archive::parse(&serde_json::to_vec(&file).unwrap()).unwrap();
    let mut player = Player::new(file, f.origin).unwrap();
    let panel = f.ui.global::<PlaybackPanel>();
    let speed = || panel.get_plot().traces.row_data(0).unwrap();
    player.clock.step(&player.file.instants, true, f.origin);
    player.present(&f.ui, UnitPreferences::default(), true);
    assert_eq!(speed().value, "0");
    assert_eq!(speed().status, ReadingState::Historical);
    assert_eq!(speed().age, "1");
    assert_eq!(speed().gaps, 0);
    player.clock.step(&player.file.instants, true, f.origin);
    player.present(&f.ui, UnitPreferences::default(), true);
    assert_eq!(speed().value, "100");
    assert_eq!(speed().gaps, 1);
}

#[test]
fn a_single_instant_never_runs_or_mislabels_simulated_input_as_a_session() {
    let f = Fixture::new();
    let mut file = document();
    file["series"] = json!([file["series"][1]]);
    file["origin"] = json!("simulated");
    let file = Archive::parse(&serde_json::to_vec(&file).unwrap()).unwrap();
    f.controller
        .state
        .borrow_mut()
        .install(&f.ui, Ok(file), f.origin);
    f.step(0);
    let panel = f.ui.global::<PlaybackPanel>();
    panel.invoke_request(PlaybackAction::Toggle, 0);
    f.step(1000);
    assert_eq!(panel.get_kind(), RecordingKind::Simulated);
    assert_eq!(panel.get_total(), 1);
    assert!(panel.get_first() && panel.get_last() && !panel.get_playing());
    assert_eq!(panel.get_plot().traces.row_data(0).unwrap().value, "-18");
    f.ui.set_timeline_open(false);
    assert!(!f.ui.get_workbench_connection_open());
    f.ui.set_native_status_key(crate::UiStatus::NativeOperationFailed);
    assert!(f.ui.get_workbench_connection_open());
}

#[test]
fn comparing_two_speeds_stops_playback_and_inspects_only_the_chosen_time() {
    let f = Fixture::new();
    let panel = f.ui.global::<PlaybackPanel>();
    let watch = f.ui.global::<WatchPanel>();
    let row = |index| panel.get_plot().traces.row_data(index).unwrap();
    panel.invoke_request(PlaybackAction::Example, 0);
    panel.invoke_navigate(WatchAction::Mode, 1);
    panel.invoke_request(PlaybackAction::Toggle, 0);
    f.step(14);
    assert!(panel.get_playing());
    assert_eq!(panel.get_plot().max_cursor, 8);
    for invalid in [0, -1, 2, i32::MAX] {
        panel.invoke_navigate(WatchAction::Cursor, invalid);
        assert!(panel.get_playing());
    }
    assert!(panel.get_plot().cursor_time.is_empty());
    assert_eq!(panel.get_plot().cursor_positions.row_count(), 0);
    panel.invoke_navigate(WatchAction::Cursor, 1);
    assert!(!panel.get_playing());
    assert_eq!(panel.get_plot().cursor_time, "14");
    assert_eq!(row(1).cursor, "60");
    assert_eq!(row(2).cursor, "58");
    panel.invoke_navigate(WatchAction::Cursor, 1);
    f.step(28);
    let at_gap = panel.get_plot();
    assert_eq!(panel.get_elapsed(), "00:14.000");
    assert_eq!(panel.get_instant(), 8);
    assert_eq!(at_gap.cursor_time, "12");
    assert_eq!(at_gap.cursor_positions.row_count(), 8);
    assert_eq!(at_gap.cursor_positions.row_data(6), Some(at_gap.cursor_x));
    assert_eq!(row(1).cursor, "54");
    assert_eq!(row(2).cursor, "");
    assert_eq!(row(2).value, "58");
    assert_eq!(watch.invoke_inspected(row(2)), "No sample");
    assert_eq!(watch.invoke_inspected(row(1)), "54 km/h");

    // Clicking near a known instant snaps the common time once. It
    // must not choose a different neighbour for each individual lane.
    let snap = |x| watch.invoke_nearest_position(at_gap.cursor_positions.clone(), x);
    assert_eq!(snap(2.), 8);
    assert_eq!(snap(98.), 1);
    assert_eq!(snap(f32::NAN), 0);
    assert_eq!(snap(at_gap.cursor_x - 0.1), 2);
    assert_eq!(snap(at_gap.cursor_x + 0.1), 2);
    for position in [-1, 0, 9, i32::MAX] {
        panel.invoke_navigate(WatchAction::CursorAt, position);
        assert_eq!(panel.get_plot().cursor, 2);
    }
    panel.invoke_navigate(WatchAction::CursorAt, snap(2.));
    assert_eq!(panel.get_plot().cursor_time, "0");
    assert_eq!(watch.invoke_inspected(row(2)), "0 km/h");
    panel.invoke_navigate(WatchAction::Cursor, 1);
    assert_eq!(panel.get_plot().cursor, 8);
    panel.invoke_navigate(WatchAction::Cursor, -1);
    assert_eq!(panel.get_plot().cursor_time, "2");
    panel.invoke_navigate(WatchAction::Isolate, 3);
    assert_eq!(panel.get_plot().cursor, 0);
    assert!(panel.get_plot().cursor_time.is_empty());
    assert_eq!(panel.get_plot().max_cursor, 7);
    panel.invoke_navigate(WatchAction::CursorAt, 2);
    assert_eq!(panel.get_plot().cursor, 0);
    panel.invoke_navigate(WatchAction::Cursor, 1);
    panel.invoke_navigate(WatchAction::Cursor, 1);
    assert_eq!(panel.get_plot().cursor_time, "10");
    assert_eq!(row(2).cursor, "39");
    assert!(row(1).overlay.is_empty() && row(1).cursor.is_empty());
    panel.invoke_navigate(WatchAction::Cursor, 0);
    assert!(!panel.get_playing());
    assert_eq!(panel.get_elapsed(), "00:14.000");
    panel.invoke_navigate(WatchAction::Cursor, 1);
    panel.invoke_request(PlaybackAction::Toggle, 0);
    assert!(panel.get_playing() && panel.get_plot().cursor_time.is_empty());
    assert_eq!(watch.get_traces().row_count(), 0);
}

#[test]
fn cursor_keeps_file_time_when_zoomed_and_never_uses_an_observation_beyond_seek() {
    let f = Fixture::new();
    let panel = f.ui.global::<PlaybackPanel>();
    panel.invoke_request(PlaybackAction::Example, 0);
    panel.invoke_request(PlaybackAction::Seek, 10000);
    panel.invoke_navigate(WatchAction::Mode, 1);
    panel.invoke_navigate(WatchAction::Window, 0);
    panel.invoke_navigate(WatchAction::Isolate, 3);
    panel.invoke_navigate(WatchAction::Cursor, 1);
    panel.invoke_navigate(WatchAction::CursorAt, 15);
    let plot = panel.get_plot();
    assert_eq!(plot.cursor_time, "26");
    assert_eq!(plot.cursor_x, 2.);
    assert_eq!(plot.traces.row_data(2).unwrap().cursor, "23");
    panel.invoke_request(PlaybackAction::Seek, 2000);
    assert_eq!(panel.get_plot().cursor, 0);
    panel.invoke_navigate(WatchAction::Cursor, 1);
    assert_eq!(panel.get_plot().cursor_time, "10");
    assert_eq!(panel.get_plot().traces.row_data(2).unwrap().gaps, 0);
    panel.invoke_navigate(WatchAction::Window, 2);
    assert_eq!(panel.get_plot().cursor, 0);
    panel.invoke_navigate(WatchAction::Cursor, 1);
    panel.invoke_navigate(WatchAction::Mode, 2);
    assert!(panel.get_plot().cursor_time.is_empty());
    assert_eq!(panel.get_plot().cursor, 0);
}

#[test]
fn comparing_the_same_parameter_in_a_recording_keeps_the_file_clock_and_original_sources() {
    let f = Fixture::new();
    let panel = f.ui.global::<PlaybackPanel>();
    panel.invoke_request(PlaybackAction::Example, 0);
    panel.invoke_request(PlaybackAction::Seek, 7500);
    assert_eq!(panel.get_elapsed(), "00:42.000");
    assert_eq!(
        panel.get_plot().layouts.names.row_data(3).unwrap(),
        "010D by ECU"
    );
    panel.invoke_navigate(WatchAction::Filter, 2);
    panel.invoke_navigate(WatchAction::CompareSources, 13);
    assert_eq!(panel.get_filter(), 0);
    assert_eq!(panel.get_layout_index(), 3);
    assert_eq!(panel.get_plot().common_ticks.row_count(), 3);
    assert_eq!(panel.get_plot().traces.row_count(), 2);
    panel.invoke_navigate(WatchAction::Cursor, 1);
    let at = |i| panel.get_plot().traces.row_data(i).unwrap();
    assert_eq!(at(0).cursor, "41");
    assert_eq!(at(1).cursor, "39");
    assert_eq!(at(1).cursor_file_time, "42");
    panel.invoke_navigate(WatchAction::CursorAt, 16);
    assert_eq!(panel.get_plot().cursor_time, "12");
    assert!(at(1).cursor.is_empty());
    assert_eq!(panel.get_elapsed(), "00:42.000");
    panel.invoke_navigate(WatchAction::Filter, 1);
    assert_eq!(panel.get_layout_index(), 1);
    assert_eq!(panel.get_filter(), 1);
    assert_eq!(panel.get_plot().cursor, 0);
    assert!(panel
        .get_plot()
        .traces
        .iter()
        .all(|t| t.source == "CAN 7E8"));
    assert_eq!(f.ui.global::<WatchPanel>().get_traces().row_count(), 0);
}

#[test]
fn switching_panel_shapes_in_playback_preserves_the_observation_time_and_playhead() {
    let f = Fixture::new();
    let panel = f.ui.global::<PlaybackPanel>();
    panel.invoke_request(PlaybackAction::Example, 0);
    panel.invoke_request(PlaybackAction::Toggle, 0);
    f.step(14);
    panel.invoke_navigate(WatchAction::Detail, 3);
    panel.invoke_navigate(WatchAction::SampleAt, 2);
    let row = || panel.get_plot().traces.row_data(2).unwrap();
    for mode in [2, 0] {
        panel.invoke_navigate(WatchAction::Mode, mode);
        assert_eq!(panel.get_isolated(), 3);
        assert_eq!(panel.get_plot().cursor, 2);
        assert_eq!(row().cursor, "39");
        assert_eq!(row().cursor_file_time, "10");
        assert_eq!(panel.get_elapsed(), "00:14.000");
        assert!(!panel.get_playing());
    }
    panel.invoke_navigate(WatchAction::Filter, 2);
    assert_eq!(panel.get_isolated(), 0);
    assert_eq!(panel.get_plot().cursor, 0);
}

#[test]
fn paired_difference_in_a_recording_uses_the_cursor_and_never_the_playhead_as_a_substitute() {
    let f = Fixture::new();
    let panel = f.ui.global::<PlaybackPanel>();
    panel.invoke_request(PlaybackAction::Example, 0);
    panel.invoke_request(PlaybackAction::Seek, 7500);
    panel.invoke_navigate(WatchAction::CompareSources, 13);
    assert!(!panel.get_plot().pair.applicable);
    panel.invoke_navigate(WatchAction::Cursor, 1);
    let pair = panel.get_plot().pair;
    assert!(pair.applicable);
    assert_eq!(pair.difference, "2");
    assert_eq!(pair.unit, "km/h");
    assert_eq!(
        (pair.points.row_count(), pair.matched, pair.equal),
        (22, 21, 4)
    );
    assert_eq!((pair.earlier, pair.later), (16, 0));
    assert_eq!((pair.peak, pair.positive), (20, 17));
    panel.invoke_navigate(WatchAction::CursorAt, pair.peak);
    assert_eq!(panel.get_plot().cursor_time, "4");
    assert_eq!(panel.get_plot().pair.difference, "2");
    assert_eq!(panel.get_elapsed(), "00:42.000");
    panel.invoke_navigate(WatchAction::CursorAt, pair.earlier);
    let at_gap = panel.get_plot().pair;
    assert_eq!((at_gap.run_first, at_gap.run_last), (0, 0));
    assert!(at_gap.previous_run > 16);
    assert_eq!(at_gap.next_run, 15);
    assert!(at_gap.run_seconds.is_empty());
    assert!(!at_gap.mean.is_empty());
    assert_eq!(at_gap.mean, pair.mean);
    assert_eq!(at_gap.mean_absolute, pair.mean_absolute);
    assert_eq!(at_gap.mean, at_gap.mean_absolute);
    assert_eq!(panel.get_plot().cursor_time, "12");
    assert_eq!(panel.get_elapsed(), "00:42.000");
    assert!(panel.get_plot().pair.difference.is_empty());
    assert!(panel.get_plot().pair.applicable);
    panel.invoke_navigate(WatchAction::Cursor, 0);
    assert!(!panel.get_plot().pair.applicable);
}

#[test]
fn recordings_offer_a_paused_example_and_resume_it_without_replacing_the_file() {
    use crate::test_window::click_at;
    use slint::platform::WindowEvent;

    let f = Fixture::new();
    let ui = &f.ui;
    ui.set_timeline_open(false);
    ui.window().set_size(slint::LogicalSize::new(960., 540.));
    ui.show().unwrap();
    ui.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    let render = || {
        slint::platform::update_timers_and_animations();
        ui.window().take_snapshot().unwrap()
    };
    let snapshot = render();
    let stride = snapshot.width() as usize * 4;
    // The local example is on the right of the first recordings card.
    let top = snapshot
        .as_bytes()
        .chunks_exact(stride)
        .enumerate()
        .find_map(|(y, row)| {
            (y > 115
                && row[880 * 4..884 * 4]
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|p| *p == [255; 4]))
            .then_some(y)
        })
        .expect("no offline example on the recordings page");
    click_at(ui, 880., top as f32 + 13.);
    render();
    let panel = ui.global::<PlaybackPanel>();
    assert!(ui.get_timeline_visible() && ui.get_offline_playback());
    assert_eq!(panel.get_kind(), RecordingKind::Example);
    assert!(!panel.get_playing());
    panel.invoke_request(PlaybackAction::Next, 0);
    render();
    assert_eq!(panel.get_instant(), 2);
    ui.set_timeline_open(false);
    render();
    // Returning through the same location must never reload an example.
    click_at(ui, 880., top as f32 + 13.);
    render();
    assert!(ui.get_timeline_visible());
    assert_eq!(panel.get_instant(), 2);
    assert!(!panel.get_playing());
    assert!(f.targets.borrow().is_empty());
    ui.hide().unwrap();
}

#[test]
fn keyboard_follows_the_example_into_playback_without_retraversing_the_sidebar() {
    use crate::core_boundary_tests::press_key;
    use slint::platform::{Key, WindowEvent};

    let f = Fixture::new();
    let ui = &f.ui;
    let panel = ui.global::<PlaybackPanel>();
    ui.window().set_size(slint::LogicalSize::new(960., 540.));
    ui.show().unwrap();
    ui.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    let render = || {
        slint::platform::update_timers_and_animations();
        ui.window().take_snapshot().unwrap();
    };
    render();
    let press = |key| {
        press_key(ui, key);
        render();
    };
    // From Recordings, skip the file picker and choose the offline example.
    press(Key::Tab.into());
    press(Key::Tab.into());
    press(" ".into());
    assert_eq!(panel.get_kind(), RecordingKind::Example);
    assert!(!panel.get_playing());
    press(" ".into());
    assert!(panel.get_playing());
    press(" ".into());
    assert!(!panel.get_playing());
    press(Key::Tab.into());
    press(" ".into());
    assert_eq!(panel.get_instant(), 2);
    assert!(f.targets.borrow().is_empty());
    ui.hide().unwrap();
}

#[test]
fn wide_playback_keeps_the_file_cursor_and_exits_for_sharing_or_session_failure() {
    use crate::core_boundary_tests::press_key;
    use crate::UiStatus;
    use slint::platform::{Key, WindowEvent};

    let f = Fixture::new();
    let ui = &f.ui;
    ui.invoke_prepare_visual_evidence(5, 1, false, false, false);
    ui.window().set_size(slint::LogicalSize::new(960., 540.));
    ui.show().unwrap();
    ui.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    let panel = ui.global::<PlaybackPanel>();
    let render = || {
        slint::platform::update_timers_and_animations();
        ui.window().take_snapshot().unwrap();
    };
    panel.invoke_request(PlaybackAction::Example, 0);
    panel.invoke_request(PlaybackAction::Seek, 7500);
    render();
    assert!(!ui.get_chart_area_available());
    press_key(ui, Key::F11.into());
    assert!(!ui.get_wide_chart());
    panel.invoke_navigate(WatchAction::Mode, 1);
    panel.invoke_navigate(WatchAction::Cursor, 1);
    panel.invoke_navigate(WatchAction::CursorAt, 16);
    render();
    assert!(ui.get_chart_area_available());
    press_key(ui, Key::F11.into());
    render();
    assert!(ui.get_wide_chart());
    assert_eq!(panel.get_plot().cursor_time, "12");
    assert_eq!(panel.get_elapsed(), "00:42.000");
    assert!(!panel.get_playing());
    panel.invoke_request(PlaybackAction::Prepare, 0);
    render();
    assert!(panel.get_preparing());
    assert!(!ui.get_wide_chart());
    assert!(!ui.get_chart_area_available());
    panel.invoke_request(PlaybackAction::Cancel, 0);
    render();
    assert!(ui.get_chart_area_available());
    assert!(!ui.get_wide_chart());
    ui.invoke_toggle_chart_area();
    render();
    assert!(ui.get_wide_chart());
    ui.set_native_active(true);
    ui.set_native_status_key(UiStatus::NativeOperationFailed);
    ui.set_cancel_available(true);
    render();
    assert!(!ui.get_wide_chart());
    assert!(ui.get_cancel_available());
    assert!(!ui.get_chart_area_available());
    assert_eq!(panel.get_plot().cursor_time, "12");
    assert!(f.targets.borrow().is_empty());
    ui.hide().unwrap();
}

#[test]
fn panel_deviation_selects_an_observation_without_seeking_the_file() {
    let f = Fixture::new();
    let panel = f.ui.global::<PlaybackPanel>();
    panel.invoke_request(PlaybackAction::Example, 0);
    panel.invoke_navigate(WatchAction::Mode, 0);
    panel.invoke_navigate(WatchAction::Detail, 1);
    panel.invoke_request(PlaybackAction::Toggle, 0);
    f.step(14);
    let rpm = || panel.get_plot().traces.row_data(0).unwrap();
    assert_eq!(rpm().deviation_offset, 7);
    panel.invoke_navigate(WatchAction::DeviationAt, 3);
    assert!(panel.get_playing());
    panel.invoke_navigate(WatchAction::DeviationAt, 7);
    assert!(!panel.get_playing());
    assert_eq!(panel.get_elapsed(), "00:14.000");
    assert_eq!(rpm().cursor_file_time, "0");
    assert_eq!(rpm().cursor, "810.25");
}

#[test]
fn histogram_inspection_freezes_the_rendered_frame_and_only_visits_real_readings() {
    let f = Fixture::new();
    let panel = f.ui.global::<PlaybackPanel>();
    panel.invoke_request(PlaybackAction::Example, 0);
    panel.invoke_navigate(WatchAction::Mode, 2);
    panel.invoke_navigate(WatchAction::Detail, 1);
    let rpm = || panel.get_plot().traces.row_data(0).unwrap();
    // With just one sample, the first interval is also the last.
    panel.invoke_request(PlaybackAction::Toggle, 0);
    assert!(panel.get_playing());
    assert_eq!(rpm().bin_targets.iter().collect::<Vec<_>>(), [0]);
    panel.invoke_navigate(WatchAction::BinAt, 0);
    assert!(!panel.get_playing());
    assert_eq!(rpm().cursor_bin, 1);
    assert_eq!(rpm().cursor, "810.25");
    panel.invoke_request(PlaybackAction::Toggle, 0);
    assert_eq!(rpm().cursor_bin, 0);
    f.step(14);
    panel.invoke_navigate(WatchAction::BinAt, -1);
    panel.invoke_navigate(WatchAction::BinAt, 7); // Older than the offered first reading.
    assert!(panel.get_playing());
    assert_eq!(rpm().bin_targets.row_data(0), Some(6));
    f.seconds.store(16, Ordering::SeqCst);
    panel.invoke_navigate(WatchAction::BinAt, 6);
    assert!(!panel.get_playing());
    assert_eq!(panel.get_elapsed(), "00:14.000");
    assert_eq!(rpm().cursor_file_time, "2");
    assert_eq!(rpm().cursor, "920.25");
    panel.invoke_navigate(WatchAction::BinAt, 7);
    assert_eq!(rpm().cursor_file_time, "0");
    assert_eq!(rpm().cursor, "810.25");
    panel.invoke_navigate(WatchAction::BinAt, 0);
    assert_eq!(rpm().cursor_bin, 6);
    assert_eq!(rpm().cursor_file_time, "14");
    let end = rpm().streak_end;
    let length = rpm().streak_count;
    assert!(length >= 2);
    panel.invoke_navigate(WatchAction::HistoryAt, end + length - 1);
    let first = rpm();
    assert!(first.cursor_bin > 0);
    panel.invoke_navigate(WatchAction::HistoryAt, end);
    assert_eq!(first.cursor_bin, rpm().cursor_bin);
    assert_ne!(first.cursor_file_time, rpm().cursor_file_time);
    assert_eq!(panel.get_elapsed(), "00:14.000");
    panel.invoke_navigate(WatchAction::Cursor, 0);
    assert_eq!(rpm().cursor_bin, 0);
    assert!(!panel.get_playing());
    assert_eq!(panel.get_elapsed(), "00:14.000");
}

#[test]
fn the_reading_list_opens_the_right_recorded_ecu_without_moving_the_playhead() {
    use crate::core_boundary_tests::click_at;
    use slint::platform::WindowEvent;

    let f = Fixture::new();
    let ui = &f.ui;
    ui.invoke_prepare_visual_evidence(5, 1, false, false, false);
    ui.window().set_size(slint::LogicalSize::new(960., 540.));
    ui.show().unwrap();
    ui.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    let panel = ui.global::<PlaybackPanel>();
    panel.invoke_request(PlaybackAction::Example, 0);
    panel.invoke_request(PlaybackAction::Seek, 2500);
    panel.invoke_navigate(WatchAction::Cursor, 1);
    for mode in [0, 2, 1] {
        panel.invoke_navigate(WatchAction::Mode, mode);
        slint::platform::update_timers_and_animations();
        let image = ui.window().take_snapshot().unwrap();
        let width = image.width() as usize;
        // The third source is the only one with a green numbered key.
        // Hit the title, not a chart or the separate expand button.
        let y = image
            .as_bytes()
            .chunks_exact(width * 4)
            .position(|row| row.as_chunks::<4>().0[..width / 5].contains(&[0x24, 0x61, 0x3d, 0xff]))
            .expect("third reading on the first screen");
        click_at(ui, 95., (y + 9) as f32);
        assert_eq!(panel.get_isolated(), 3);
        assert_eq!(panel.get_plot().cursor, if mode == 1 { 0 } else { 1 });
        assert_eq!(panel.get_elapsed(), "00:14.000");
        let third = panel.get_plot().traces.row_data(2).unwrap();
        assert_eq!(third.source, "CAN 7E9");
        assert!(third.cursor.is_empty());
        assert_eq!(third.cursor_bin, 0);
        assert!(!panel.get_playing());
        if mode == 1 {
            panel.invoke_navigate(WatchAction::Isolate, 0);
        } else {
            panel.invoke_navigate(WatchAction::Detail, 0);
        }
    }
    assert!(f.targets.borrow().is_empty());
    ui.hide().unwrap();
}

#[test]
fn switching_recorded_lanes_keeps_the_file_position_and_the_missing_reply() {
    let f = Fixture::new();
    let panel = f.ui.global::<PlaybackPanel>();
    panel.invoke_request(PlaybackAction::Example, 0);
    panel.invoke_request(PlaybackAction::Seek, 7500);
    panel.invoke_navigate(WatchAction::Mode, 1);
    panel.invoke_navigate(WatchAction::Cursor, 1);
    panel.invoke_navigate(WatchAction::CursorAt, 16);
    for stacked in [true, false] {
        panel.invoke_navigate(WatchAction::Stack, i32::from(stacked));
        let data = panel.get_plot();
        assert_eq!(data.stacked, stacked);
        assert_eq!(data.cursor_time, "12");
        assert_eq!(data.traces.row_data(1).unwrap().cursor, "54");
        let missing = data.traces.row_data(2).unwrap();
        assert!(missing.cursor.is_empty());
        assert_eq!(missing.breaks.row_count(), usize::from(stacked));
        assert_eq!(panel.get_elapsed(), "00:42.000");
        assert!(!panel.get_playing());
    }
    panel.invoke_navigate(WatchAction::Cursor, 0);
    panel.invoke_request(PlaybackAction::Toggle, 0);
    panel.invoke_navigate(WatchAction::Stack, 1);
    assert!(panel.get_playing());
    assert!(panel.get_plot().stacked);
    assert!(!panel.get_plot().inspecting);
    assert!(f.targets.borrow().is_empty());
}

#[test]
fn lane_reference_subtracts_the_recorded_endpoints_without_seeking_or_filling_a_gap() {
    let f = Fixture::new();
    let panel = f.ui.global::<PlaybackPanel>();
    let action = |kind, value| panel.invoke_navigate(kind, value);
    panel.invoke_request(PlaybackAction::Example, 0);
    panel.invoke_request(PlaybackAction::Seek, 7500);
    action(WatchAction::Mode, 1);
    action(WatchAction::Cursor, 1);
    action(WatchAction::CursorAt, 16);
    action(WatchAction::PinTime, 1);
    action(WatchAction::Stack, 1);
    action(WatchAction::PinTime, -1);
    action(WatchAction::PinTime, 2);
    assert!(panel.get_plot().time_pin.time.is_empty());
    action(WatchAction::PinTime, 1);
    action(WatchAction::CursorAt, 1);
    action(WatchAction::PinTime, 1);
    action(WatchAction::IntervalTable, -1);
    action(WatchAction::IntervalTable, 2);
    assert!(!panel.get_plot().time_pin.show_table);
    action(WatchAction::IntervalTable, 1);
    let forward = panel.get_plot();
    super::super::verify_reference(&forward, true).unwrap();
    assert_eq!(forward.time_pin.time, "12");
    assert_eq!(forward.cursor_time, "42");
    assert_eq!(forward.time_pin.span, "30");
    let speed = forward.traces.row_data(1).unwrap();
    assert_eq!(speed.pinned, "54");
    assert_eq!(speed.cursor, "41");
    assert_eq!(speed.time_delta, "-13");
    let gap = forward.traces.row_data(2).unwrap();
    assert_eq!(gap.cursor, "39");
    assert!(gap.pinned.is_empty() && gap.time_delta.is_empty());
    action(WatchAction::IntervalRow, 3);
    let detail = panel.get_plot();
    super::super::verify_interval_focus(&detail).unwrap();
    let focused = detail.traces.row_data(2).unwrap();
    let line = focused.interval_plot;
    assert_eq!(
        line.ticks.iter().map(|t| t.to_string()).collect::<Vec<_>>(),
        ["12", "19.5", "27", "34.5", "42"]
    );
    let stop = line.marks.row_data(0).unwrap().band;
    let watch = f.ui.global::<WatchPanel>();
    let snap = |x| watch.invoke_nearest_mark(line.marks.clone(), x);
    assert_eq!(snap(f32::NAN), 0);
    assert_eq!(snap(2.), 16);
    assert_eq!(snap(8.399), 16);
    assert_eq!(snap(8.4), 15);
    assert_eq!(snap(98.), 1);
    assert_eq!(stop.left, 2.);
    assert_eq!(stop.right, 8.4);
    assert_eq!(line.maximum_x, stop.right);
    assert_eq!(detail.time_pin.time, forward.time_pin.time);
    assert_eq!(detail.cursor_time, forward.cursor_time);
    assert_eq!(panel.get_elapsed(), "00:42.000");
    assert!(!panel.get_playing());

    action(WatchAction::PinTime, 0);
    action(WatchAction::PinTime, 1);
    action(WatchAction::CursorAt, 16);
    let reverse = panel.get_plot();
    assert!(!reverse.time_pin.show_table);
    assert_eq!(reverse.time_pin.detail, 0);
    action(WatchAction::IntervalTable, 1);
    action(WatchAction::IntervalRow, 3);
    let flipped = panel.get_plot().traces.row_data(2).unwrap().interval_plot;
    assert!(flipped.reversed);
    assert_eq!(line.commands, flipped.commands);
    assert_eq!(flipped.maximum_x, line.maximum_x);
    assert_eq!(flipped.minimum_x, line.minimum_x);
    assert_eq!(flipped.marks.row_data(0).unwrap().band, stop);
    assert_eq!(
        flipped.marks.iter().collect::<Vec<_>>(),
        line.marks.iter().collect::<Vec<_>>()
    );
    for (before, after) in forward.traces.iter().zip(reverse.traces.iter()) {
        assert_eq!(before.selection, after.selection);
    }
    assert_eq!(panel.get_elapsed(), "00:42.000");
    assert_eq!(reverse.time_pin.time, "42");
    assert_eq!(reverse.cursor_time, "12");
    assert_eq!(reverse.time_pin.span, "30");
    assert_eq!(reverse.traces.row_data(1).unwrap().time_delta, "13");
    let gap = reverse.traces.row_data(2).unwrap();
    assert!(gap.cursor.is_empty() && gap.time_delta.is_empty());
    assert_eq!(gap.pinned, "39");
    action(WatchAction::Stack, 0);
    assert!(panel.get_plot().time_pin.time.is_empty());
    assert_eq!(panel.get_plot().cursor_time, "12");
    action(WatchAction::Stack, 1);
    action(WatchAction::PinTime, 1);
    assert_eq!(panel.get_plot().time_pin.time, "12");
    action(WatchAction::IntervalTable, 1);
    assert!(panel.get_plot().time_pin.show_table);
    action(WatchAction::IntervalRow, 2);
    let same = panel.get_plot().traces.row_data(1).unwrap();
    assert!(same.interval_plot.flat);
    assert_eq!(same.selection.count, 1);
    assert_eq!(same.interval_plot.minimum_x, 50.);
    assert_eq!(same.interval_plot.maximum_x, 50.);
    assert_eq!(same.interval_plot.ticks.row_count(), 1);
    assert_eq!(same.selection.minimum_at, "12");
    assert_eq!(same.selection.maximum_at, "12");
    action(WatchAction::IntervalRow, 3);
    let absent = panel.get_plot().traces.row_data(2).unwrap();
    assert_eq!(absent.selection.count, 0);
    assert!(absent.interval_plot.commands.is_empty());
    assert!(absent.selection.minimum_at.is_empty() && absent.selection.maximum_at.is_empty());
    panel.invoke_request(PlaybackAction::Seek, 1000);
    assert_eq!(panel.get_plot().time_pin.detail, 0);
    assert!(!panel.get_plot().time_pin.show_table);
    let rewound = panel.get_plot();
    assert!(rewound.cursor_time.is_empty() && rewound.time_pin.time.is_empty());
    assert!(rewound
        .traces
        .iter()
        .all(|r| r.pinned.is_empty() && r.time_delta.is_empty()));
    assert!(f.targets.borrow().is_empty());
}

#[test]
fn dragging_the_recorded_cursor_keeps_the_playhead_paused() {
    use slint::platform::{Key, PointerEventButton, WindowEvent};

    let f = Fixture::new();
    let ui = &f.ui;
    ui.invoke_prepare_visual_evidence(5, 1, false, false, false);
    ui.window().set_size(slint::LogicalSize::new(960., 540.));
    ui.show().unwrap();
    ui.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    let panel = ui.global::<PlaybackPanel>();
    panel.invoke_request(PlaybackAction::Example, 0);
    panel.invoke_request(PlaybackAction::Seek, 7500);
    panel.invoke_navigate(WatchAction::Mode, 1);
    panel.invoke_navigate(WatchAction::Cursor, 1);
    slint::platform::update_timers_and_animations();
    ui.window().take_snapshot().unwrap();
    let button = PointerEventButton::Left;
    let position = slint::LogicalPosition::new(620., 380.);
    ui.window()
        .dispatch_event(WindowEvent::PointerPressed { position, button });
    assert!(matches!(panel.get_plot().cursor_time.as_str(), "20" | "22"));
    let position = slint::LogicalPosition::new(280., 380.);
    ui.window()
        .dispatch_event(WindowEvent::PointerMoved { position });
    assert_eq!(panel.get_plot().cursor_time, "0");
    ui.window()
        .dispatch_event(WindowEvent::PointerReleased { position, button });
    crate::test_window::press_key(ui, Key::End.into());
    assert_eq!(panel.get_plot().cursor_time, "42");
    assert_eq!(panel.get_elapsed(), "00:42.000");
    assert!(!panel.get_playing());
    assert!(f.targets.borrow().is_empty());
    ui.hide().unwrap();
}

#[test]
fn isolated_recording_jumps_to_the_extreme_values_without_seeking() {
    use crate::core_boundary_tests::click_at;
    use slint::platform::WindowEvent;
    let f = Fixture::new();
    let ui = &f.ui;
    ui.invoke_prepare_visual_evidence(5, 1, false, false, false);
    ui.window().set_size(slint::LogicalSize::new(960., 540.));
    ui.show().unwrap();
    ui.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    let panel = ui.global::<PlaybackPanel>();
    panel.invoke_request(PlaybackAction::Example, 0);
    panel.invoke_request(PlaybackAction::Seek, 7500);
    panel.invoke_navigate(WatchAction::Mode, 1);
    panel.invoke_navigate(WatchAction::Isolate, 3);
    panel.invoke_navigate(WatchAction::Cursor, 1);
    slint::platform::update_timers_and_animations();
    ui.window().take_snapshot().unwrap();
    // Check the exact light separator ink from the active design system.
    let token = include_str!("../../../ui/workbench-theme.slint")
        .lines()
        .find(|line| {
            line.trim_start()
                .starts_with("out property <brush> border:")
        })
        .and_then(|line| line.rsplit_once('#'))
        .and_then(|(_, hex)| hex.get(..6))
        .expect("light border token");
    let [_, r, g, b] = u32::from_str_radix(token, 16).unwrap().to_be_bytes();
    // The pair of actions immediately follows the last statistics divider.
    let image = ui.window().take_snapshot().unwrap();
    let divider = image
        .as_bytes()
        .chunks_exact(image.width() as usize * 4)
        .enumerate()
        .take(490)
        .filter(|(_, row)| {
            row.as_chunks::<4>().0[..260]
                .iter()
                .filter(|&&pixel| pixel == [r, g, b, 255])
                .count()
                > 200
        })
        .map(|(i, _)| i)
        .next_back()
        .expect("statistics separator");
    for (x, expected) in [(200., "58"), (70., "0")] {
        click_at(ui, x, divider as f32 + 19.);
        let trace = panel.get_plot().traces.row_data(2).unwrap();
        assert_eq!(trace.cursor, expected);
        assert_eq!(trace.cursor_file_time, panel.get_plot().cursor_time);
        assert_eq!(panel.get_elapsed(), "00:42.000");
        assert!(!panel.get_playing());
    }
    assert!(f.targets.borrow().is_empty());
    ui.hide().unwrap();
}
