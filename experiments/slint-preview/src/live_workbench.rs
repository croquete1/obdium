//! Native Slint controller for a bounded, user-started, standard PID monitor.
//! Only the diagnostic session can authorize a live transaction.
mod cards;
mod demo;
mod export;
pub(super) mod playback;
mod plot;
mod presentation;
pub(crate) use presentation::configure_numbers;
mod record;

use crate::{
    custom_pid_monitor::CustomPidMonitor, diagnostic_view, display_preferences, report_export,
    PreviewSession, PreviewWindow, ScanState, VehicleScan, WatchAction, WatchPanel, WatchState,
};
use obdium::diagnostic_session::live_monitor::{LiveMonitor, MonitorState, Period};
use obdium::diagnostic_session::{DiagnosticSession, DiagnosticSessionFailure};
use obdium::live_data::LivePid;
use obdium::live_history::LiveHistory;
use obdium::pid_support::{EcuSource, PidSupport};
use slint::ComponentHandle;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

const PERIODS: [Period; 4] = [Period::Two, Period::Five, Period::Ten, Period::Thirty];
const WINDOWS: [usize; 3] = [15, 30, 60];
const COMPARISON_ROWS: usize = 6;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Choice {
    pid: LivePid,
    sources: Vec<EcuSource>,
    selected: bool,
    period: Period,
}

fn available(session: &DiagnosticSession) -> Vec<Choice> {
    let Some(snapshot) = session
        .capabilities()
        .filter(|_| session.has_current_probe())
    else {
        return Vec::new();
    };
    diagnostic_view::supported_live_pids(snapshot)
        .into_iter()
        .filter_map(|pid| {
            let mut sources = snapshot
                .sources()
                .filter(|&source| {
                    snapshot.reported_support(source, pid) == PidSupport::ReportedSupported
                })
                .collect::<Vec<_>>();
            sources.sort_unstable();
            (!sources.is_empty()).then_some(Choice {
                pid,
                sources,
                selected: false,
                period: Period::Five,
            })
        })
        .collect()
}

#[derive(Clone, Debug)]
struct Lane<S = EcuSource> {
    pid: LivePid,
    source: S,
    period: Period,
    at: Option<Instant>,
    latency: Option<Duration>,
}

#[derive(Clone, Copy)]
struct View {
    filter: usize,
    compare_pid: Option<LivePid>,
    page: usize,
    pages: usize,
    page_len: usize,
    mode: i32,
    window: usize,
    cursor: usize,
    // At offset zero, distinguish an explicitly selected bar from idle.
    inspect_latest: bool,
    // Pin an observation time, never an offset that can change as a window advances.
    inspected_at: Option<Instant>,
    pinned_at: Option<Instant>,
    interval_table: bool,
    // One-based row in the current comparison page. Zero shows the full table.
    interval_row: usize,
    max_cursor: usize,
    isolated: usize,
    separate_traces: bool,
}

impl Default for View {
    fn default() -> Self {
        Self {
            filter: 0,
            compare_pid: None,
            page: 0,
            pages: 1,
            page_len: 0,
            mode: 0,
            window: 2,
            cursor: 0,
            inspect_latest: false,
            inspected_at: None,
            pinned_at: None,
            interval_table: false,
            interval_row: 0,
            max_cursor: 0,
            isolated: 0,
            separate_traces: false,
        }
    }
}

impl View {
    fn limit(&self) -> usize {
        WINDOWS[self.window]
    }

    fn can_separate(&self) -> bool {
        self.mode == 1 && self.isolated == 0 && self.page_len > 1
    }

    fn stacked(&self) -> bool {
        self.separate_traces && self.can_separate()
    }

    fn displays(&self, index: usize) -> bool {
        self.isolated == 0 || self.isolated == index + 1
    }

    fn per_page(&self) -> usize {
        if self.mode == 1 {
            COMPARISON_ROWS
        } else {
            4
        }
    }

    fn page_of<'a, S: Copy + PartialEq>(
        &mut self,
        lanes: &'a mut Vec<Lane<S>>,
        sources: &[S],
    ) -> &'a [Lane<S>] {
        if let Some(pid) = self.compare_pid {
            lanes.retain(|l| l.pid == pid);
        } else if let Some(id) = self.filter.checked_sub(1).and_then(|i| sources.get(i)) {
            lanes.retain(|l| l.source == *id);
        }
        let count = self.per_page();
        self.pages = lanes.len().div_ceil(count).max(1);
        self.page = self.page.min(self.pages - 1);
        let start = self.page * count;
        let visible = &lanes[start..(start + count).min(lanes.len())];
        self.page_len = visible.len();
        if self.isolated > self.page_len {
            self.select_page(self.page);
        }
        visible
    }

    fn select_page(&mut self, page: usize) {
        self.page = page;
        self.isolated = 0;
        self.clear_cursor();
    }

    fn compare_sources<S: Copy + PartialEq>(&mut self, key: i32, lanes: &[Lane<S>]) {
        let Some(pid) = shared_pids(lanes)
            .into_iter()
            .find(|p| i32::from(p.number()) == key)
        else {
            return;
        };
        if self.compare_pid != Some(pid) {
            self.compare_pid = Some(pid);
            self.mode = 1;
            self.filter = 0;
            self.select_page(0);
        }
    }

    fn inspecting(&self) -> bool {
        self.cursor > 0 || self.inspect_latest
    }

    fn clear_reference(&mut self) {
        self.pinned_at = None;
        self.interval_table = false;
        self.interval_row = 0;
    }

    fn clear_cursor(&mut self) {
        self.cursor = 0;
        self.inspect_latest = false;
        self.clear_reference();
        self.inspected_at = None;
    }

    // Only the active, displayed interval targets can freeze a frame.
    // Use the last rendered model, not an advancing recording clock.
    fn request(
        &mut self,
        action: WatchAction,
        value: i32,
        sources: usize,
        traces: impl FnOnce() -> slint::ModelRc<crate::WatchTrace>,
    ) -> bool {
        use slint::Model;
        let panel_target = matches!(action, WatchAction::DeviationAt | WatchAction::RunAt)
            || (action == WatchAction::PercentileAt && self.mode == 0 && self.isolated != 0);
        let timeline = action == WatchAction::HistoryAt && self.mode == 2 && self.isolated != 0;
        if !timeline
            && !panel_target
            && !matches!(action, WatchAction::BinAt | WatchAction::PercentileAt)
        {
            return self.navigate(action, value, sources);
        }
        if self.mode != (if panel_target { 0 } else { 2 })
            || !(0..=self.max_cursor as i32).contains(&value)
        {
            return false;
        }
        if !traces().iter().enumerate().any(|(i, trace)| {
            self.displays(i)
                && if timeline {
                    trace.bin_history.row_count() > 1
                        && trace.bin_history.row_data(value as usize).is_some()
                } else if action == WatchAction::RunAt {
                    (trace.above_run > 0 && trace.above_start == value)
                        || (trace.below_run > 0 && trace.below_start == value)
                } else if action == WatchAction::DeviationAt {
                    !trace.deviation.is_empty() && trace.deviation_offset == value
                } else if action == WatchAction::PercentileAt {
                    trace.percentiles.iter().any(|mark| mark.offset == value)
                } else {
                    trace.bin_targets.iter().any(|target| target == value)
                }
        }) {
            return false;
        }
        self.cursor = value as usize;
        self.inspect_latest = value == 0;
        true
    }

    fn update_limit(&mut self, limit: usize) {
        self.max_cursor = limit;
        if self.cursor > limit {
            // A missing instant must never silently become another timestamp.
            self.clear_cursor();
        }
    }

    // Returns true only for an accepted inspection of the current data.
    // The owner pauses that source, even on a click on the newest sample.
    fn navigate(&mut self, action: WatchAction, value: i32, sources: usize) -> bool {
        use WatchAction::*;
        let previous = self.cursor;
        // Reset dependent selections only after validating the requested
        // change against the last projected page, including a partial page.
        match action {
            // Both layouts share the same union of observation times. Moving
            // between them never seeks, changes the selection or pauses a run.
            Stack if self.can_separate() && matches!(value, 0 | 1) => {
                self.separate_traces = value == 1;
                if !self.separate_traces {
                    self.clear_reference();
                }
            }
            IntervalRow
                if self.interval_table
                    && self.stacked()
                    && self.pinned_at.is_some()
                    && self.inspected_at.is_some()
                    && self.cursor > 0
                    && (0..=self.page_len as i32).contains(&value) =>
            {
                self.interval_row = value as usize;
            }
            IntervalTable
                if self.stacked()
                    && self.pinned_at.is_some()
                    && self.inspected_at.is_some()
                    && self.cursor > 0
                    && matches!(value, 0 | 1) =>
            {
                self.interval_table = value == 1;
                if !self.interval_table {
                    self.interval_row = 0;
                }
            }
            PinTime if self.stacked() && self.cursor > 0 => match value {
                1 if self.pinned_at.is_none() => self.pinned_at = self.inspected_at,
                0 => self.clear_reference(),
                _ => {}
            },
            Isolate | Detail
                if ((action == Isolate && self.mode == 1)
                    || (action == Detail && self.mode != 1))
                    && (0..=self.page_len as i32).contains(&value)
                    && self.isolated != value as usize =>
            {
                self.isolated = value as usize;
                // Only an overlay changes the time base when it is isolated.
                if action == Isolate {
                    self.clear_cursor();
                }
            }
            Filter
                if (0..=sources as i32).contains(&value)
                    && (self.filter != value as usize || self.compare_pid.is_some()) =>
            {
                self.compare_pid = None;
                self.filter = value as usize;
                self.select_page(0);
            }
            Mode if (0..=2).contains(&value)
                && (self.mode != value || self.compare_pid.is_some()) =>
            {
                // Panels and histograms use identical lanes and offsets.
                // A time comparison changes both the axis and the page size.
                if self.mode == 1 || value == 1 || self.compare_pid.is_some() {
                    self.select_page(0);
                }
                self.compare_pid = None;
                self.inspect_latest = false;
                self.mode = value;
            }
            Window
                if (0..WINDOWS.len() as i32).contains(&value) && self.window != value as usize =>
            {
                self.window = value as usize;
                self.clear_cursor();
            }
            // Compare uses one-based positions in the union of timestamps.
            // Zero closes the inspector without resuming the session.
            CursorAt
                if self.mode == 1
                    && self.cursor != 0
                    && (1..=self.max_cursor as i32).contains(&value) =>
            {
                self.cursor = value as usize;
            }
            // A panel uses a zero-based offset from the latest position.
            // It must not be interpreted as a comparison timestamp.
            SampleAt
                if self.mode == 0
                    && self.max_cursor > 0
                    && (0..=self.max_cursor as i32).contains(&value) =>
            {
                self.cursor = value as usize;
                self.inspect_latest = value == 0;
                return true;
            }
            Cursor if value == 0 => self.clear_cursor(),
            Cursor if value == 1 => self.cursor = (self.cursor + 1).min(self.max_cursor),
            Cursor if value == -1 && self.cursor > usize::from(self.mode == 1) => self.cursor -= 1,
            Previous if self.page > 0 => self.select_page(self.page - 1),
            Next if self.page + 1 < self.pages => self.select_page(self.page + 1),
            _ => {}
        }
        if self.cursor != previous {
            self.inspected_at = None;
            self.inspect_latest = false;
        }
        action == Cursor && self.cursor != previous
    }
}

// Build the view choices from the complete session topology. A delayed or
// missing sample must not remove a source or reorder the available choices.
fn shared_pids<S: Copy + PartialEq>(lanes: &[Lane<S>]) -> Vec<LivePid> {
    let mut groups = Vec::<(LivePid, S, bool)>::new();
    for lane in lanes {
        if let Some((_, first, shared)) = groups.iter_mut().find(|(pid, _, _)| *pid == lane.pid) {
            *shared |= lane.source != *first;
        } else {
            groups.push((lane.pid, lane.source, false));
        }
    }
    groups
        .into_iter()
        .filter_map(|(pid, _, shared)| shared.then_some(pid))
        .collect()
}

enum Run {
    Live(LiveMonitor),
    Demo(demo::Demo),
}

impl Run {
    fn state(&self) -> MonitorState {
        match self {
            Self::Live(m) => m.state(),
            Self::Demo(demo) => demo.state,
        }
    }

    fn active(&self) -> bool {
        matches!(self.state(), MonitorState::Running | MonitorState::Paused)
    }

    fn pause(&mut self) {
        match self {
            Self::Live(m) => m.pause(),
            Self::Demo(demo) if demo.state == MonitorState::Running => {
                demo.state = MonitorState::Paused
            }
            Self::Demo(_) => {}
        }
    }

    fn resume(&mut self) {
        match self {
            Self::Live(m) => m.resume(),
            Self::Demo(demo) if demo.state == MonitorState::Paused => {
                demo.history.break_trends();
                demo.state = MonitorState::Running;
            }
            Self::Demo(_) => {}
        }
    }

    fn stop(&mut self) {
        if self.active() {
            match self {
                Self::Live(m) => m.stop(),
                Self::Demo(demo) => demo.state = MonitorState::Stopped,
            }
        }
    }

    fn data(&self) -> (Vec<Lane>, &LiveHistory, u64) {
        match self {
            Self::Demo(demo) => (demo.lanes(), &demo.history, demo.completed),
            Self::Live(m) => {
                let lanes = m
                    .channels()
                    .iter()
                    .flat_map(|ch| {
                        ch.sources().iter().map(|&source| Lane {
                            pid: ch.pid(),
                            source,
                            period: ch.period(),
                            at: ch.observed_at(),
                            latency: ch.latency(),
                        })
                    })
                    .collect();
                (lanes, m.history(), m.completed())
            }
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Access {
    demo: Option<u64>,
    native: bool,
    connected_idle: bool,
    busy: bool,
}

#[derive(Default)]
struct Board {
    choices: Vec<Choice>,
    run: Option<Run>,
    cards: cards::LiveCards,
    view: View,
    notice: WatchState,
    access: Access,
    last_refresh: Option<Instant>,
    visible: bool,
    language: i32,
    sources: Vec<EcuSource>,
}

impl Board {
    fn sync_selection(&mut self, session: &DiagnosticSession, access: Access) {
        if access.demo != self.access.demo {
            *self = Self::default();
        }
        self.access = access;
        if self.run.is_some() {
            return;
        }
        if access.demo.is_some() {
            if self.choices.is_empty() {
                self.choices = demo::choices();
            }
            return;
        }
        let fresh = if access.native {
            available(session)
        } else {
            Vec::new()
        };
        if access.native && session.has_current_probe() {
            self.notice = if fresh.is_empty() {
                WatchState::Unsupported
            } else if self.notice == WatchState::Rejected {
                WatchState::Rejected
            } else {
                WatchState::Idle
            };
        } else if self.notice == WatchState::Unsupported {
            self.notice = WatchState::Idle;
        }
        if !self
            .choices
            .iter()
            .map(|c| (c.pid, &c.sources))
            .eq(fresh.iter().map(|c| (c.pid, &c.sources)))
        {
            // A new probe is not permission to silently reselect sensors.
            self.choices = fresh;
        }
    }

    fn edit(&mut self, action: WatchAction, pid: i32, value: i32) {
        if self.run.is_some() {
            return;
        }
        if action == WatchAction::All {
            let select = self.choices.iter().any(|c| !c.selected);
            for choice in &mut self.choices {
                choice.selected = select;
            }
        } else if let Some(choice) = self
            .choices
            .iter_mut()
            .find(|c| i32::from(c.pid.number()) == pid)
        {
            match action {
                WatchAction::Toggle if matches!(value, 0 | 1) => choice.selected = value == 1,
                WatchAction::Period if choice.selected => {
                    if let Some(&period) = PERIODS.get(value as usize) {
                        choice.period = period;
                    }
                }
                _ => {}
            }
        }
    }

    fn start(&mut self, session: &DiagnosticSession, now: Instant) {
        if self.run.is_some() || self.access.busy || !self.choices.iter().any(|c| c.selected) {
            return;
        }
        let selected = self.choices.iter().filter(|c| c.selected);
        let run = if self.access.demo.is_some() && session.can_connect() {
            Some(Run::Demo(demo::Demo::new(&self.choices, now)))
        } else if self.access.native && self.access.demo.is_none() {
            let channels = selected.map(|c| (c.pid, c.period)).collect::<Vec<_>>();
            LiveMonitor::start(session, &channels, now)
                .ok()
                .map(Run::Live)
        } else {
            None
        };
        let Some(run) = run else {
            self.notice = WatchState::Rejected;
            return;
        };
        self.install(run);
    }

    fn clear_run(&mut self, notice: WatchState) {
        self.run = None;
        self.cards = Default::default();
        self.view = View::default();
        self.sources.clear();
        self.notice = notice;
        if notice != WatchState::Idle {
            self.choices.clear();
        }
    }

    fn install(&mut self, run: Run) {
        self.clear_run(WatchState::Idle);
        self.sources = self
            .choices
            .iter()
            .filter(|c| c.selected)
            .flat_map(|c| c.sources.iter().copied())
            .collect();
        self.sources.sort_unstable();
        self.sources.dedup();
        self.run = Some(run);
    }

    fn control(
        &mut self,
        ui: &PreviewWindow,
        session: &DiagnosticSession,
        action: WatchAction,
        key: i32,
        value: i32,
        now: Instant,
    ) {
        use WatchAction::*;
        match action {
            Toggle | Period | All => self.edit(action, key, value),
            Start => self.start(session, now),
            Reset if !self.access.busy && self.run.as_ref().is_some_and(|run| !run.active()) => {
                self.clear_run(WatchState::Idle);
                self.sync_selection(session, self.access);
            }
            _ => {
                if let Some(run) = &mut self.run {
                    match action {
                        Pause => run.pause(),
                        _ if self.cards.active && !matches!(action, Stop | Resume) => {}
                        Resume if !self.access.busy => {
                            self.view.clear_cursor();
                            run.resume();
                        }
                        Stop => run.stop(),
                        CompareSources => self.view.compare_sources(key, &run.data().0),
                        _ => {
                            if self.view.request(action, key, self.sources.len(), || {
                                ui.global::<WatchPanel>().get_traces()
                            }) && run.state() == MonitorState::Running
                            {
                                run.pause();
                            }
                        }
                    }
                }
            }
        }
    }

    fn advance(&mut self, session: &mut DiagnosticSession, now: Instant, visible: bool) -> bool {
        let Some(run) = &mut self.run else {
            return false;
        };
        let pause = (!visible || self.access.busy) && run.state() == MonitorState::Running;
        if pause {
            run.pause();
        }
        let advanced = match run {
            Run::Demo(d) => d.advance(now),
            Run::Live(m) => m.advance(session, now),
        };
        let notice = match run.state() {
            MonitorState::SourcesChanged => WatchState::SourcesChanged,
            MonitorState::Disconnected => WatchState::Disconnected,
            MonitorState::Failed => match session.failure() {
                Some(DiagnosticSessionFailure::NoData) => WatchState::NoData,
                Some(DiagnosticSessionFailure::TimedOut) => WatchState::Timeout,
                Some(DiagnosticSessionFailure::NegativeResponse { .. }) => WatchState::Negative,
                Some(DiagnosticSessionFailure::UnresolvedLiveScale) => WatchState::ScaleUnavailable,
                _ => WatchState::Failed,
            },
            _ => return advanced || pause,
        };
        self.clear_run(notice);
        true
    }
}

pub(super) struct Inputs {
    pub session: Rc<RefCell<DiagnosticSession>>,
    pub demo: Rc<RefCell<PreviewSession>>,
    pub custom: Rc<RefCell<CustomPidMonitor>>,
    pub export: Rc<RefCell<report_export::Export>>,
    pub scan: Rc<RefCell<VehicleScan>>,
    pub units: Rc<display_preferences::State>,
    pub smoke: bool,
}

impl Inputs {
    fn access(&self, session: &DiagnosticSession) -> Access {
        let custom = self.custom.borrow();
        let demo = self.demo.borrow().active_generation();
        Access {
            demo: demo.filter(|_| session.can_connect()),
            native: demo.is_none() && !self.smoke && !session.is_closing(),
            connected_idle: session.can_probe() && session.failure().is_none(),
            busy: self.export.borrow().busy()
                || self.scan.borrow().state() == ScanState::Running
                || custom.is_running()
                || custom.pending_id().is_some(),
        }
    }
}

pub(super) struct Controller {
    inputs: Inputs,
    board: RefCell<Board>,
}

impl Controller {
    pub(super) fn attach(ui: &PreviewWindow, inputs: Inputs) -> Rc<Self> {
        Self::attach_with_clock(ui, inputs, Instant::now)
    }

    pub(super) fn attach_with_clock(
        ui: &PreviewWindow,
        inputs: Inputs,
        clock: impl Fn() -> Instant + 'static,
    ) -> Rc<Self> {
        let controller = Rc::new(Self {
            inputs,
            board: RefCell::new(Board::default()),
        });
        let callback = Rc::clone(&controller);
        let weak = ui.as_weak();
        presentation::configure_numbers(ui);
        let clock = Rc::new(clock);
        let save_clock = Rc::clone(&clock);
        export::attach(ui, &controller, move || save_clock(), export::picker);
        let card_controller = Rc::clone(&controller);
        let card_clock = Rc::clone(&clock);
        let card_window = ui.as_weak();
        ui.global::<crate::CardPanel>()
            .on_live_action(move |action, key, text| {
                let Some(ui) = card_window.upgrade().filter(|ui| ui.get_monitor_visible()) else {
                    return;
                };
                let inputs = &card_controller.inputs;
                let session = inputs.session.borrow();
                let access = inputs.access(&session);
                let mut board = card_controller.board.borrow_mut();
                let same_mode = access.demo == board.access.demo;
                board.sync_selection(&session, access);
                if same_mode {
                    board.card_action(action, key, text);
                }
                board.present(&ui, inputs.units.get(), card_clock());
            });
        ui.global::<WatchPanel>()
            .on_control(move |action, key, value| {
                let Some(ui) = weak.upgrade() else {
                    return;
                };
                if !ui.get_monitor_visible()
                    && !matches!(action, WatchAction::Pause | WatchAction::Stop)
                {
                    return;
                }
                let now = clock();
                let session = callback.inputs.session.borrow();
                let access = callback.inputs.access(&session);
                let mut board = callback.board.borrow_mut();
                let same_mode = access.demo == board.access.demo;
                board.sync_selection(&session, access);
                if same_mode {
                    board.control(&ui, &session, action, key, value, now);
                    if !access.busy
                        && matches!(
                            action,
                            WatchAction::Start | WatchAction::Resume | WatchAction::Reset
                        )
                    {
                        ui.set_monitor_export_status(crate::ReportStatus::Idle);
                    }
                }
                board.present(&ui, callback.inputs.units.get(), now);
            });
        controller
    }

    #[cfg(all(test, feature = "test-support"))]
    pub(super) fn use_test_picker<P>(
        self: &Rc<Self>,
        ui: &PreviewWindow,
        clock: impl Fn() -> Instant + 'static,
        make_picker: impl Fn(&PreviewWindow, crate::WatchFormat, bool) -> P + 'static,
    ) where
        P: FnOnce() -> Option<std::path::PathBuf> + Send + 'static,
    {
        export::attach(ui, self, clock, make_picker);
    }

    pub(super) fn active(&self) -> bool {
        self.board.borrow().run.as_ref().is_some_and(Run::active)
    }

    /// A successful disconnect or cancellation changes ownership immediately.
    /// Clear visible data before the next timer tick, without advancing acquisition.
    pub(super) fn session_ending(
        &self,
        ui: &PreviewWindow,
        session: &DiagnosticSession,
        now: Instant,
    ) {
        use obdium::diagnostic_session::DiagnosticSessionPhase;
        if !matches!(
            session.phase(),
            DiagnosticSessionPhase::Disconnecting
                | DiagnosticSessionPhase::Disconnected
                | DiagnosticSessionPhase::Stopping
        ) {
            return;
        }
        let mut board = self.board.borrow_mut();
        if matches!(board.run, Some(Run::Live(_))) {
            board.clear_run(WatchState::Disconnected);
            board.present(ui, self.inputs.units.get(), now);
        }
    }

    /// Called after polling the shared session. Work when idle is limited
    /// to changes of the selection prerequisites or of the visible view.
    pub(super) fn tick(&self, ui: &PreviewWindow, now: Instant, changed: bool) -> bool {
        let visible = ui.get_monitor_visible();
        let mut board = self.board.borrow_mut();
        let visibility_changed = visible != board.visible;
        board.visible = visible;
        if !visible && board.run.is_none() {
            return false;
        }
        let mut session = self.inputs.session.borrow_mut();
        let access = self.inputs.access(&session);
        let refresh = changed
            || visibility_changed
            || board.access != access
            || ui.get_language_index() != board.language;
        if refresh {
            board.sync_selection(&session, access);
        }
        let native = matches!(board.run, Some(Run::Live(_)));
        let advanced = board.advance(&mut session, now, visible);
        let update_age = visible
            && board.run.is_some()
            && board
                .last_refresh
                .is_none_or(|last| now.saturating_duration_since(last) >= Duration::from_secs(1));
        if refresh || advanced || update_age {
            board.present(ui, self.inputs.units.get(), now);
        }
        native && advanced
    }
}

fn verify_reference(data: &crate::ChartData, interval: bool) -> std::io::Result<()> {
    use slint::Model;
    let pin = &data.time_pin;
    if !data.stacked
        || pin.show_table != interval
        || pin.time != "12"
        || data.cursor_time != "42"
        || pin.span != "30"
        || data.traces.row_data(1).is_none_or(|r| {
            r.pinned != "54"
                || r.cursor != "41"
                || r.time_delta != "-13"
                || r.selection.count != 16
                || r.selection.gaps != 0
                || r.selection.minimum != "0"
                || r.selection.mean != "28.688"
                || r.selection.maximum != "60"
        })
        || data.traces.row_data(2).is_none_or(|r| {
            !r.pinned.is_empty()
                || r.cursor != "39"
                || !r.time_delta.is_empty()
                || r.selection.count != 15
                || r.selection.gaps != 1
                || r.selection.minimum != "0"
                || r.selection.mean != "25.267"
                || r.selection.maximum != "58"
        })
    {
        return Err(std::io::Error::other(
            "Incorrect reference or difference across a gap",
        ));
    }
    Ok(())
}

fn verify_interval_focus(data: &crate::ChartData) -> std::io::Result<()> {
    use slint::Model;
    verify_reference(data, true)?;
    if data.time_pin.detail != 3
        || data.traces.row_data(2).is_none_or(|r| {
            let plot = r.interval_plot;
            plot.reversed
                || plot.flat
                || plot.commands.is_empty()
                || plot.marks.row_count() != 16
                || plot.marks.iter().filter(|mark| mark.gap).count() != 1
                || plot
                    .marks
                    .row_data(0)
                    .is_none_or(|m| !m.gap || m.time != "10" || m.until != "14")
                || plot
                    .marks
                    .row_data(1)
                    .is_none_or(|m| m.gap || m.time != "14" || m.reading != "58")
                || plot.ticks.row_count() != 5
                || r.selection.maximum_at != "14"
                || r.selection.minimum_at != "34"
        })
        || data
            .traces
            .iter()
            .enumerate()
            .any(|(i, r)| i != 2 && !r.interval_plot.commands.is_empty())
    {
        return Err(std::io::Error::other(
            "Incorrect observation or times for the selected sensor",
        ));
    }
    Ok(())
}

/// Exercise both session and offline layouts using only the synthetic history.
/// No worker, adapter, session, user settings or timers are constructed.
pub(super) fn visual_fixture(ui: &PreviewWindow, fixture: &str) -> std::io::Result<()> {
    use slint::Model;
    presentation::configure_numbers(ui);
    let session = fixture.starts_with("monitor-session-");
    let selection = matches!(fixture, "monitor-selection" | "monitor-session-selection");
    let pending = fixture == "monitor-session-pending";
    let paired = fixture == "monitor-ecu";
    let inspect = fixture == "monitor-session-inspect";
    let interval = inspect || fixture == "monitor-session-interval";
    let pin = interval || fixture == "monitor-session-pin";
    let stacked = pin || matches!(fixture, "monitor-lanes" | "monitor-session-lanes");
    let inspecting =
        paired || stacked || matches!(fixture, "monitor-cursor" | "monitor-session-cursor");
    let detail = matches!(fixture, "monitor-detail" | "monitor-distribution");
    let compare = inspecting || matches!(fixture, "monitor-compare" | "monitor-session-compare");
    let export =
        detail || inspecting || matches!(fixture, "monitor-export" | "monitor-session-export");
    ui.set_demo_active(!session);
    ui.set_monitor_open(true);
    if session {
        ui.set_visual_evidence_monitor(true);
        ui.set_demo_available(false);
        ui.set_native_active(true);
        ui.set_native_status_key(if pending {
            crate::UiStatus::NativeReading
        } else if selection {
            crate::UiStatus::NativeProbeComplete
        } else {
            crate::UiStatus::NativeReadComplete
        });
        ui.set_disconnect_available(!pending);
        ui.set_cancel_available(pending);
        ui.set_probe_available(!pending);
    }
    let mut board = Board {
        choices: demo::choices(),
        access: Access {
            demo: (!session).then_some(1),
            native: session,
            connected_idle: session && !pending,
            ..Access::default()
        },
        ..Board::default()
    };
    let start = Instant::now();
    if selection {
        board.present(ui, Default::default(), start);
        if ui.get_session_monitor() != session || ui.get_workbench_connection_open() {
            return Err(std::io::Error::other(
                "Expected full-width monitor selection",
            ));
        }
        return Ok(());
    }
    let cards = fixture == "monitor-session-cards";
    if cards {
        for choice in &mut board.choices {
            choice.selected = true;
        }
    }
    if compare && session {
        let throttle = board
            .choices
            .iter_mut()
            .find(|choice| choice.pid == LivePid::ThrottlePosition)
            .ok_or_else(|| std::io::Error::other("Missing throttle in the comparison fixture"))?;
        throttle.selected = true;
    }
    let (mut demo, now) = demo::Demo::example(&board.choices, start)
        .ok_or_else(|| std::io::Error::other("Missing offline monitor observation"))?;
    if export || pending {
        demo.state = MonitorState::Paused;
    }
    board.install(Run::Demo(demo));
    if paired {
        let run = board
            .run
            .as_ref()
            .ok_or_else(|| std::io::Error::other("Missing ECU comparison"))?;
        board.view.compare_sources(0x0d, &run.data().0);
    }
    board.view.mode = match fixture {
        _ if compare => 1,
        "monitor-histogram" | "monitor-distribution" => 2,
        _ => 0,
    };
    board.view.cursor = if board.view.mode == 1 || detail { 0 } else { 3 };
    board.present(ui, Default::default(), now);
    let panel = ui.global::<WatchPanel>();
    if detail {
        let hist = board.view.mode == 2;
        let source = if hist { 1 } else { 3 };
        board
            .view
            .navigate(WatchAction::Detail, source, board.sources.len());
        if hist {
            board
                .view
                .navigate(WatchAction::Cursor, 1, board.sources.len());
        } else {
            board
                .view
                .navigate(WatchAction::SampleAt, 22, board.sources.len());
        }
        board.present(ui, Default::default(), now);
        if panel.get_isolated() != source
            || panel
                .get_traces()
                .row_data((source - 1) as usize)
                .is_none_or(|r| {
                    if hist {
                        r.cursor_bin == 0 || r.bins.row_count() != 6
                    } else {
                        !r.cursor.is_empty()
                            || r.marks.cursor_present
                            || r.marks.missing.row_count() != 2
                    }
                })
        {
            return Err(std::io::Error::other("Unexpected detail selection"));
        }
    }
    if inspecting {
        board
            .view
            .navigate(WatchAction::Cursor, 1, board.sources.len());
        // At 12 s there is no 7E9 reply. At 42 s both speeds are known.
        let both = session || paired;
        if stacked {
            board
                .view
                .navigate(WatchAction::Stack, 1, board.sources.len());
        }
        if pin {
            board
                .view
                .navigate(WatchAction::CursorAt, 23, board.sources.len());
            board.present(ui, Default::default(), now);
            board
                .view
                .navigate(WatchAction::PinTime, 1, board.sources.len());
        }
        board.view.navigate(
            WatchAction::CursorAt,
            if both { 8 } else { 23 },
            board.sources.len(),
        );
        board.present(ui, Default::default(), now);
        let traces = panel.get_traces();
        let first = usize::from(!paired);
        if interval {
            board
                .view
                .navigate(WatchAction::IntervalTable, 1, board.sources.len());
            board.present(ui, Default::default(), now);
        }
        if pin {
            verify_reference(&panel.get_plot(), interval)?;
        }
        if inspect {
            board
                .view
                .navigate(WatchAction::IntervalRow, 3, board.sources.len());
            board.present(ui, Default::default(), now);
            verify_interval_focus(&panel.get_plot())?;
        }
        if panel.get_stacked() != stacked
            || panel.get_cursor_time() != if both { "42" } else { "12" }
            || (paired
                && (panel.get_layout_index() != 3 || panel.get_common_ticks().row_count() != 3))
            || traces
                .row_data(first)
                .is_none_or(|r| r.cursor != if both { "41" } else { "54" })
            || traces
                .row_data(first + 1)
                .is_none_or(|r| r.cursor != if both { "39" } else { "" })
        {
            return Err(std::io::Error::other("Incorrect cursor in comparison"));
        }
    }
    if compare
        && !inspecting
        && (panel.get_state() != WatchState::Running
            || !panel.get_cursor_time().is_empty()
            || panel.get_traces().iter().any(|r| {
                r.status != crate::ReadingState::Observed || r.value.is_empty() || r.age != "1"
            }))
    {
        return Err(std::io::Error::other(
            "Missing latest live comparison readings",
        ));
    }
    // The demo has no worker. Represent the last outstanding request
    // separately so that the paused layout also exercises cancellation.
    panel.set_pending(pending);
    let rows = panel.get_traces();
    if session {
        // Exercise the line that also contains sample count, gaps and span.
        for (index, mut row) in rows.iter().enumerate() {
            row.latency = "125".into();
            rows.set_row_data(index, row);
        }
    }
    if !ui.get_monitor_visible()
        || !ui.get_show_monitor_summary()
        || ui.get_session_monitor() != session
        || ui.get_cancel_available() != pending
        || ui.get_disconnect_available() != (session && !pending)
        || ui.get_demo_active() == session
        || panel.get_synthetic() == session
        || ui.get_native_active() != session
        || panel.get_completed()
            != if cards {
                "174"
            } else if compare && session {
                "145"
            } else {
                "116"
            }
        || export != panel.get_export_available()
        || rows.row_count()
            != if paired {
                2
            } else if compare && session {
                6
            } else if board.view.mode == 1 {
                5
            } else {
                4
            }
        || rows
            .row_data(if paired { 1 } else { 2 })
            .is_none_or(|r| r.count != 27 || r.gaps != 2)
        || rows.iter().any(|r| match board.view.mode {
            1 => r.overlay.is_empty(),
            2 => r.bins.iter().sum::<i32>() != r.count,
            _ => r.commands.is_empty(),
        })
    {
        return Err(std::io::Error::other(
            "Unexpected synthetic monitor evidence",
        ));
    }
    if cards {
        use crate::{CardAction, CardPanel};
        for (command, key) in [
            (CardAction::Open, 0),
            (CardAction::Prioritize, 3),
            (CardAction::Hold, 3),
        ] {
            board.card_action(command, key, Default::default());
            board.present(ui, Default::default(), now);
        }
        let page = ui.global::<CardPanel>().get_live();
        if !page.active
            || page.pages != 2
            || page.rows.row_count() != 6
            || page.rows.row_data(0).is_none_or(|r| {
                r.key != 3 || !r.priority || !r.held || r.value != "29" || r.breaks.row_count() != 2
            })
        {
            return Err(std::io::Error::other("Incomplete live card evidence"));
        }
    }
    Ok(())
}
