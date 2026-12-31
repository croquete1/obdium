//! Detached timed playback of monitor files. No session or transport handle.
mod archive;
mod clock;
mod files;
mod overview;
mod projection;
#[cfg(all(test, feature = "test-support"))]
mod tests;

use super::{demo, export, Board, Run};
use crate::{
    display_preferences, report_export, ChartData, FileFeedback, PlaybackAction, PlaybackPanel,
    PreviewWindow, RecordingKind, ReportStatus, WatchAction,
};
use archive::{Archive, Origin};
use files::{Clock, Pending, Picker, Reply, Task};
use obdium::diagnostic_session::live_monitor::MonitorState;
use overview::Overview;
use projection::Player;
use slint::ComponentHandle;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

fn example(now: Instant) -> Option<Archive> {
    let mut choices = demo::choices();
    for choice in choices.iter_mut().take(5) {
        choice.selected = true;
    }
    let (mut run, at) = demo::Demo::example(&choices, now)?;
    run.state = MonitorState::Paused;
    let mut board = Board {
        choices,
        ..Board::default()
    };
    board.install(Run::Demo(run));
    let mut file = Archive::parse(&export::demo_json(&board, at)?)?;
    file.origin = Origin::Demo;
    Some(file)
}

#[derive(Default)]
struct State {
    player: Option<Player>,
    overview: Option<Overview>,
    pending: Option<Pending>,
    preparing: bool,
}

impl State {
    fn install(&mut self, ui: &PreviewWindow, file: Result<Archive, FileFeedback>, now: Instant) {
        let panel = ui.global::<PlaybackPanel>();
        match file.and_then(|file| Player::new(file, now).ok_or(FileFeedback::Invalid)) {
            Ok(player) => {
                self.player = Some(player);
                // Replacing a file may leave the session and kind unchanged.
                // Do not carry the expanded form to the new recording.
                panel.set_connection_details(false);
                panel.set_feedback(FileFeedback::Idle);
            }
            Err(status) => panel.set_feedback(status),
        }
    }

    fn complete(&mut self, ui: &PreviewWindow, reply: Reply, now: Instant) {
        self.pending = None;
        match reply {
            Reply::Opened(result) => self.install(ui, result, now),
            Reply::Copied(status) => {
                ui.set_playback_share_status(status);
                self.preparing = !matches!(status, ReportStatus::Saved | ReportStatus::Cancelled);
                ui.global::<PlaybackPanel>().set_preparing(self.preparing);
            }
        }
    }

    fn leave_map(&mut self, ui: &PreviewWindow) {
        if self.overview.take().is_some() {
            Overview::reset(ui);
        }
    }

    fn map_request(
        &mut self,
        ui: &PreviewWindow,
        units: obdium::scalar::UnitPreferences,
        action: PlaybackAction,
        value: i32,
    ) {
        let Some(player) = &mut self.player else {
            return;
        };
        let Some(map) = &mut self.overview else {
            return;
        };
        match action {
            PlaybackAction::Mark if map.select(&player.file, value) => (),
            PlaybackAction::MapRow if map.focus(value) => (),
            PlaybackAction::MapPage if map.change_page(&player.file, value) => (),
            PlaybackAction::ReturnToPlot => {
                self.leave_map(ui);
                return;
            }
            PlaybackAction::Visit => {
                let Some(at) = map.time(&player.file) else {
                    return;
                };
                if at != player.clock.position() {
                    player.clock.visit(at);
                    player.view.clear_cursor();
                    player.present(ui, units, true);
                }
                self.leave_map(ui);
                return;
            }
            _ => return,
        }
        map.present(player, ui, units);
    }

    fn unload(&mut self, ui: &PreviewWindow) {
        self.player = None;
        ui.global::<crate::CardPanel>()
            .set_recorded(Default::default());
        let panel = ui.global::<PlaybackPanel>();
        panel.set_connection_details(false);
        panel.set_kind(RecordingKind::None);
        panel.set_plot(ChartData::default());
        panel.set_playing(false);
        panel.set_instant(0);
        panel.set_total(0);
        panel.set_density(Default::default());
        panel.set_density_peak(0);
        panel.set_interval_start(false);
        panel.set_longest_duration("".into());
        panel.set_position(0.);
        panel.set_elapsed("".into());
        panel.set_duration("".into());
    }
}

type PickerFactory = Box<dyn Fn(&PreviewWindow, bool) -> Picker>;

pub(crate) struct Controller {
    state: RefCell<State>,
    export: Rc<RefCell<report_export::Export>>,
    units: Rc<display_preferences::State>,
    now: Clock,
    picker: Option<PickerFactory>,
}

impl Controller {
    pub(crate) fn attach(
        ui: &PreviewWindow,
        export: Rc<RefCell<report_export::Export>>,
        units: Rc<display_preferences::State>,
        smoke: bool,
    ) -> Rc<Self> {
        Self::connect(
            ui,
            export,
            units,
            Arc::new(Instant::now),
            (!smoke).then(|| Box::new(files::picker) as PickerFactory),
        )
    }

    fn connect(
        ui: &PreviewWindow,
        export: Rc<RefCell<report_export::Export>>,
        units: Rc<display_preferences::State>,
        now: Clock,
        picker: Option<PickerFactory>,
    ) -> Rc<Self> {
        let controller = Rc::new(Self {
            state: RefCell::default(),
            export,
            units,
            now,
            picker,
        });
        let panel = ui.global::<PlaybackPanel>();
        let callback = Rc::clone(&controller);
        let window = ui.as_weak();
        panel.on_request(move |action, value| {
            if let Some(ui) = window.upgrade() {
                callback.request(&ui, action, value);
            }
        });
        let callback = Rc::clone(&controller);
        let window = ui.as_weak();
        let location = Rc::clone(&controller);
        panel.on_nearest_file_instant(move |x| {
            let state = location.state.borrow();
            state
                .player
                .as_ref()
                .filter(|_| state.overview.is_some())
                .map_or(0, |p| Overview::nearest(&p.file, x))
        });
        let deck = Rc::clone(&controller);
        let deck_window = ui.as_weak();
        ui.global::<crate::CardPanel>()
            .on_file_action(move |action, key, text| {
                let Some(ui) = deck_window.upgrade().filter(|ui| ui.get_timeline_visible()) else {
                    return;
                };
                let mut state = deck.state.borrow_mut();
                if state.pending.is_some() || state.preparing || state.overview.is_some() {
                    return;
                }
                if let Some(player) = &mut state.player {
                    player.card_action(action, key, text);
                    player.present(&ui, deck.units.get(), true);
                }
            });
        panel.on_navigate(move |action, value| {
            if let Some(ui) = window.upgrade() {
                callback.navigate(&ui, action, value);
            }
        });
        controller
    }

    fn start(&self, ui: &PreviewWindow, data: &mut State, task: Task) {
        let Some(picker) = self.picker.as_ref() else {
            return;
        };
        let Some(parent) = self.export.borrow_mut().reserve_picker() else {
            return;
        };
        let copy = matches!(task, Task::Copy(_));
        data.pending = Pending::spawn(parent, task, picker(ui, copy), Arc::clone(&self.now));
        if copy {
            ui.set_playback_share_status(if data.pending.is_some() {
                ReportStatus::Choosing
            } else {
                ReportStatus::Failed
            });
        } else {
            ui.global::<PlaybackPanel>()
                .set_feedback(if data.pending.is_some() {
                    FileFeedback::Loading
                } else {
                    FileFeedback::Io
                });
        }
    }

    fn request(&self, ui: &PreviewWindow, action: PlaybackAction, value: i32) {
        use PlaybackAction::*;
        let mut data = self.state.borrow_mut();
        let now = (self.now)();
        if action == Pause {
            if !ui.get_timeline_visible() {
                data.leave_map(ui);
            }
            if let Some(player) = &mut data.player {
                player.clock.pause(now);
                player.present(ui, self.units.get(), true);
            }
            return;
        }
        if !ui.get_timeline_visible() || data.pending.is_some() || self.export.borrow().busy() {
            return;
        }
        // Confirmation is owned here, not by the visibility of the save button.
        if data.preparing != matches!(action, Share | Cancel) {
            return;
        }
        if data.overview.is_some() {
            data.map_request(ui, self.units.get(), action, value);
            return;
        }
        let panel = ui.global::<PlaybackPanel>();
        panel.set_feedback(FileFeedback::Idle);
        ui.set_playback_share_status(ReportStatus::Idle);
        match action {
            Map => {
                let Some(player) = &mut data.player else {
                    return;
                };
                player.clock.freeze_frame();
                player.present(ui, self.units.get(), false);
                let mut map = Overview::new(player);
                map.present(player, ui, self.units.get());
                data.overview = Some(map);
                return;
            }
            Open => {
                if let Some(player) = &mut data.player {
                    player.clock.pause(now);
                }
                self.start(ui, &mut data, Task::Read);
            }
            Example if data.player.is_none() => {
                data.install(ui, example(now).ok_or(FileFeedback::Invalid), now)
            }
            Unload => data.unload(ui),
            Prepare if data.player.is_some() => {
                if let Some(player) = &mut data.player {
                    player.clock.pause(now);
                }
                data.preparing = true;
            }
            Cancel => data.preparing = false,
            Share => {
                let Some(file) = data.player.as_ref().map(|p| Arc::downgrade(&p.file)) else {
                    return;
                };
                self.start(ui, &mut data, Task::Copy(file));
            }
            _ => {
                let Some(player) = &mut data.player else {
                    return;
                };
                match action {
                    Toggle => player.clock.toggle(now),
                    Rate => player.clock.rate(value, now),
                    Previous | Next => {
                        player
                            .clock
                            .step(&player.file.instants, action == Next, now)
                    }
                    Interval => {
                        let Some(interval) = player.longest else {
                            return;
                        };
                        player.clock.visit_interval(interval);
                    }
                    Seek => player.clock.seek(value),
                    _ => return,
                }
                if !matches!(action, Rate) {
                    player.view.clear_cursor();
                }
            }
        }
        panel.set_preparing(data.preparing);
        if let Some(player) = &mut data.player {
            player.present(ui, self.units.get(), true);
        }
    }

    fn navigate(&self, ui: &PreviewWindow, action: WatchAction, value: i32) {
        let mut data = self.state.borrow_mut();
        if !ui.get_timeline_visible()
            || data.pending.is_some()
            || data.preparing
            || data.overview.is_some()
        {
            return;
        }
        if let Some(player) = &mut data.player {
            if player.cards.active {
                return;
            }
            if action == WatchAction::CompareSources {
                player.compare_sources(value);
            } else if player
                .view
                .request(action, value, player.file.sources.len(), || {
                    ui.global::<PlaybackPanel>().get_plot().traces
                })
            {
                player.clock.freeze_frame();
            }
            player.present(ui, self.units.get(), true);
        }
    }

    pub(crate) fn tick(&self, ui: &PreviewWindow, now: Instant) {
        let mut data = self.state.borrow_mut();
        if let Some(reply) = data.pending.as_ref().and_then(Pending::poll) {
            data.complete(ui, reply, now);
        }
        if !ui.get_timeline_visible() {
            data.leave_map(ui);
        }
        let State {
            player, overview, ..
        } = &mut *data;
        if let Some(player) = player {
            if let Some(map) = overview {
                map.present(player, ui, self.units.get());
            }
            // A picker may finish on another page. Commit the new origin
            // and its first readings before any control can use that file.
            if ui.get_timeline_visible() || player.needs_first_frame() {
                player.clock.refresh(now);
                player.present(ui, self.units.get(), false);
            } else if player.clock.playing() {
                player.clock.pause(now);
                player.present(ui, self.units.get(), true);
            }
        }
    }
}

/// Operates only on the built-in synthetic example. Even the sharing screen
/// uses no native picker and never accesses a user file or device.
pub(crate) fn visual_fixture(
    ui: &PreviewWindow,
    fixture: &str,
    connection_requested: bool,
) -> std::io::Result<()> {
    use slint::Model;
    use std::io::Error;

    super::presentation::configure_numbers(ui);
    let player = Controller::attach(ui, Rc::default(), Rc::default(), true);
    ui.set_timeline_open(true);
    let panel = ui.global::<PlaybackPanel>();
    if !ui.get_timeline_visible() || !ui.get_offline_playback() {
        return Err(Error::other("Timeline is hidden"));
    }
    if fixture == "playback-open" {
        return Ok(());
    }
    panel.invoke_request(PlaybackAction::Example, 0);
    if fixture == "playback-shared" {
        let now = Instant::now();
        let copy = player
            .state
            .borrow()
            .player
            .as_ref()
            .and_then(|p| p.file.sharing_copy())
            .ok_or_else(|| Error::other("No example to share"))?;
        let file = Archive::parse(&copy).ok_or_else(|| Error::other("Unreadable example copy"))?;
        player.state.borrow_mut().install(ui, Ok(file), now);
    }
    panel.invoke_request(PlaybackAction::Seek, 7500);
    match fixture {
        "playback-map"
        | "playback-session-map"
        | "playback-session-map-detail"
        | "playback-connected-map"
        | "playback-connected-map-detail" => {
            use crate::FileHitKind;
            let gap = fixture != "playback-map";
            panel.invoke_request(PlaybackAction::Map, 0);
            panel.invoke_request(PlaybackAction::Mark, if gap { 7 } else { 18 });
            if fixture.ends_with("-map-detail") {
                panel.invoke_request(PlaybackAction::MapRow, 3);
                let focused = panel.get_file_marker();
                if (focused.focused, focused.minimum, focused.maximum) != (3, 18, 24) {
                    return Err(Error::other("Incomplete recorded speed range"));
                }
            }
            let marker = panel.get_file_marker();
            let page = panel.get_file_page();
            if !panel.get_mapping()
                || page.rows.row_count() != 6
                || page
                    .rows
                    .row_data(2)
                    .is_none_or(|r| r.breaks.row_count() != 2 || r.count != 27)
                || marker.time != if gap { "12" } else { "34" }
                || marker.hits.row_data(2).is_none_or(|h| {
                    if gap {
                        h.kind != FileHitKind::Missing || !h.reading.is_empty()
                    } else {
                        h.kind != FileHitKind::Sample || h.reading != "0"
                    }
                })
            {
                return Err(Error::other("Incomplete recorded timeline map"));
            }
        }
        "playback-compare" | "playback-session-compare" => {
            panel.invoke_navigate(WatchAction::Mode, 1)
        }
        "playback-ecu" => {
            panel.invoke_navigate(WatchAction::CompareSources, 13);
            panel.invoke_navigate(WatchAction::Cursor, 1);
            let latest = panel.get_plot();
            if latest.pair.difference != "2" || latest.pair.earlier != 16 {
                return Err(Error::other("Missing earlier unpaired instant"));
            }
            panel.invoke_navigate(WatchAction::CursorAt, latest.pair.earlier);
            let data = panel.get_plot();
            if data.cursor_time != "12"
                || !data.pair.applicable
                || !data.pair.difference.is_empty()
                || data.pair.matched != 21
                || data.pair.equal != 4
                || data.pair.points.row_count() != 22
                || data.traces.row_data(0).is_none_or(|r| r.cursor != "54")
                || data.traces.row_data(1).is_none_or(|r| !r.cursor.is_empty())
            {
                return Err(Error::other(
                    "Incorrect pair at the missing file observation",
                ));
            }
        }
        "playback-cursor"
        | "playback-isolated"
        | "playback-session-cursor"
        | "playback-session-lanes"
        | "playback-session-pin"
        | "playback-session-interval"
        | "playback-session-inspect" => {
            panel.invoke_navigate(WatchAction::Mode, 1);
            let isolate = fixture == "playback-isolated";
            if isolate {
                panel.invoke_navigate(WatchAction::Isolate, 3);
            }
            panel.invoke_navigate(WatchAction::Cursor, 1);
            panel.invoke_navigate(WatchAction::CursorAt, 16);
            let inspect = fixture == "playback-session-inspect";
            let interval = inspect || fixture == "playback-session-interval";
            let pin = interval || fixture == "playback-session-pin";
            let stacked = pin || fixture == "playback-session-lanes";
            if stacked {
                panel.invoke_navigate(WatchAction::Stack, 1);
            }
            let data = panel.get_plot();
            if data.stacked != stacked
                || data.cursor_time != if isolate { "10" } else { "12" }
                || data
                    .traces
                    .row_data(2)
                    .is_none_or(|r| r.cursor != if isolate { "39" } else { "" })
                || data
                    .traces
                    .row_data(1)
                    .is_none_or(|r| r.cursor != if isolate { "" } else { "54" })
            {
                return Err(Error::other("Incorrect comparison reading"));
            }
            if pin {
                panel.invoke_navigate(WatchAction::PinTime, 1);
                panel.invoke_navigate(WatchAction::CursorAt, 1);
                if interval {
                    panel.invoke_navigate(WatchAction::IntervalTable, 1);
                }
                super::verify_reference(&panel.get_plot(), interval)?;
                if inspect {
                    panel.invoke_navigate(WatchAction::IntervalRow, 3);
                    super::verify_interval_focus(&panel.get_plot())?;
                }
            }
        }
        "playback-shared" => {
            panel.invoke_navigate(WatchAction::Mode, 2);
            panel.invoke_navigate(WatchAction::Filter, 2);
            panel.invoke_navigate(WatchAction::Cursor, 1);
        }
        "playback-copy" => panel.invoke_request(PlaybackAction::Prepare, 0),
        _ => {}
    }
    let pending = fixture == "playback-session-pending";
    let expanded = fixture.starts_with("playback-connected");
    let session = expanded || fixture.starts_with("playback-session");
    if session {
        ui.set_native_active(true);
        ui.set_native_status_key(if pending {
            crate::UiStatus::NativeReading
        } else {
            crate::UiStatus::NativeConnectedNeedsProbe
        });
        ui.set_disconnect_available(!pending);
        ui.set_cancel_available(pending);
        // Keep the existing expanded connection case as a control.
        if expanded {
            ui.invoke_toggle_connection_panel();
        }
    }
    let inspect = matches!(
        fixture,
        "playback-panels" | "playback-connected" | "playback-session" | "playback-session-pending"
    );
    if inspect {
        for _ in 0..3 {
            panel.invoke_navigate(WatchAction::Cursor, 1);
        }
    }
    let plot = panel.get_plot();
    let shared = fixture == "playback-shared";
    let paired = fixture == "playback-ecu";
    let count = if shared {
        1
    } else if paired {
        2
    } else if panel.get_mode() == 1 {
        6
    } else {
        4
    };
    if panel.get_playing()
        || panel.get_instant() != 22
        || panel.get_total() != 29
        || panel.get_preparing() != (fixture == "playback-copy")
        || ui.get_offline_playback() == session
        || ui.get_timeline_session() != (session && !pending)
        // The idle connected fixture explicitly opens the details. During a
        // pending operation the toolbar keeps cancellation even with both
        // side panes closed. Check the original request independently.
        || ui.get_workbench_connection_open() != (expanded || (pending && connection_requested))
        || ui.get_cancel_available() != pending
        || ui.get_disconnect_available() != (session && !pending)
        || (inspect
            && (plot.cursor != 3
                || plot.traces.row_data(0).is_none_or(|row| {
                    row.file_time != "42" || row.cursor_file_time != "36" || row.cursor != "1340.25"
                })))
        || plot.traces.row_count() != count
        || plot
            .traces
            .row_data(if shared { 0 } else if paired { 1 } else { 2 })
            .is_none_or(|row| {
                row.count != 21
                    || row.gaps != 1
                    || (shared && (row.source != "ECU 2" || row.cursor_bin == 0))
            })
        || plot
            .traces
            .iter()
            .enumerate()
            .any(|(i, row)| match panel.get_mode() {
                1 => {
                    row.overlay.is_empty()
                        == (panel.get_isolated() == 0 || panel.get_isolated() as usize == i + 1)
                }
                2 => row.bins.iter().sum::<i32>() != row.count,
                _ => row.commands.is_empty(),
            })
    {
        return Err(Error::other("Unexpected offline playback evidence"));
    }
    if fixture.ends_with("-cards") {
        use crate::{CardAction, CardPanel, ReadingState};
        let cards = ui.global::<CardPanel>();
        panel.invoke_request(PlaybackAction::Seek, 0);
        cards.invoke_file_action(CardAction::Open, 0, "".into());
        for _ in 0..if session { 5 } else { 16 } {
            panel.invoke_request(PlaybackAction::Next, 0);
        }
        cards.invoke_file_action(CardAction::Hold, 1, "".into());
        panel.invoke_request(PlaybackAction::Next, 0);
        if !session {
            cards.invoke_file_action(CardAction::Search, 0, "010D".into());
        }
        let data = cards.get_recorded();
        if !data.active
            || data.held != 1
            || data.rows.row_count() != if session { 6 } else { 2 }
            || data.rows.iter().find(|r| r.key == 3).is_none_or(|r| {
                if session {
                    r.status != ReadingState::Missing || !r.value.is_empty() || r.file_time != "12"
                } else {
                    r.value != "0" || r.file_time != "34" || r.breaks.row_count() != 1
                }
            })
        {
            return Err(Error::other("Incomplete recorded card evidence"));
        }
    }
    Ok(())
}
