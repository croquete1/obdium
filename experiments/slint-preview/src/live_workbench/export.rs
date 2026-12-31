//! The UI freezes one bounded model. File selection, rendering, encoding
//! and verified publication run on the existing single export worker.
mod chart;
mod table;

use super::{
    presentation,
    record::{Document, MAX_BYTES},
    Board, Controller, Lane, Run, View,
};
use crate::{
    localized_live_pid_name, report_export, PreviewWindow, ReportStatus, UiLanguage, WatchFormat,
    WatchPanel,
};
use obdium::diagnostic_session::live_monitor::{MonitorSelection, MonitorState};
use obdium::live_history::{
    LiveHistory, MAX_LIVE_HISTORY_SAMPLES_PER_SERIES, MAX_LIVE_HISTORY_SERIES,
};
use obdium::scalar::UnitPreferences;
use slint::ComponentHandle;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Instant, SystemTime};
use time::{format_description::well_known::Rfc3339, OffsetDateTime};

impl WatchFormat {
    fn extension(self) -> &'static str {
        match self {
            Self::Csv => "csv",
            Self::Json => "json",
            Self::Txt => "txt",
            Self::Png => "png",
        }
    }
}

fn selected_utc() -> Option<String> {
    let ms = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .ok()?
        .as_millis();
    OffsetDateTime::from_unix_timestamp_nanos(i128::try_from(ms).ok()?.checked_mul(1_000_000)?)
        .ok()?
        .format(&Rfc3339)
        .ok()
}

struct Snapshot {
    selected_utc: String,
    now: Instant,
    simulated: bool,
    completed: u64,
    lanes: Vec<Lane>,
    history: LiveHistory,
    visible_only: bool,
    view: View,
}

impl Snapshot {
    fn capture(board: &Board, now: Instant, visible_only: bool) -> Option<Self> {
        if board.cards.active {
            // Held values do not describe the acquisition history being saved.
            return None;
        }
        let run = board.run.as_ref()?;
        if !matches!(run.state(), MonitorState::Paused | MonitorState::Stopped) {
            return None;
        }
        let (mut lanes, history, completed) = run.data();
        if completed == 0 || history.capacity_reached() || lanes.len() > MAX_LIVE_HISTORY_SERIES {
            return None;
        }
        let mut view = board.view;
        if visible_only {
            if view.compare_pid.is_some_and(|pid| {
                view.mode != 1 || view.filter != 0 || !super::shared_pids(&lanes).contains(&pid)
            }) {
                return None;
            }
            let page = view.page_of(&mut lanes, &board.sources);
            // Never widen a frozen selection if its source or page disappeared.
            if view.filter > board.sources.len()
                || view.page != board.view.page
                || view.isolated != board.view.isolated
                || view.page_len != board.view.page_len
            {
                return None;
            }
            lanes = if view.isolated != 0 {
                let selected = page.get(view.isolated - 1)?.clone();
                // Keep the displayed ordinal for PNG. The frozen selection
                // still contains exactly one lane for every export format.
                vec![selected]
            } else {
                page.to_vec()
            };
        }
        if !lanes.iter().any(|lane| {
            history
                .series_for(lane.pid)
                .any(|s| s.source == lane.source)
        }) {
            return None;
        }
        Some(Self {
            selected_utc: selected_utc()?,
            now,
            simulated: matches!(run, Run::Demo(_)),
            completed,
            lanes,
            history: history.clone(),
            visible_only,
            view,
        })
    }

    fn origin(&self) -> &'static str {
        if self.simulated {
            "simulated"
        } else {
            "diagnostic_session"
        }
    }

    fn limit(&self) -> usize {
        if self.visible_only {
            self.view.limit()
        } else {
            MAX_LIVE_HISTORY_SAMPLES_PER_SERIES
        }
    }

    fn encode(&self, format: WatchFormat, chart: Option<ChartOptions>) -> Option<Vec<u8>> {
        let document = Document::from_snapshot(self)?;
        let bytes = match format {
            WatchFormat::Csv => document.csv()?,
            WatchFormat::Json => serde_json::to_vec_pretty(&document).ok()?,
            WatchFormat::Txt => document.text()?,
            WatchFormat::Png => chart::encode(self, chart?)?,
        };
        (!bytes.is_empty() && bytes.len() <= MAX_BYTES).then_some(bytes)
    }
}

pub(super) fn demo_json(board: &Board, now: Instant) -> Option<Vec<u8>> {
    let snapshot = Snapshot::capture(board, now, false)?;
    snapshot.simulated.then_some(())?;
    snapshot.encode(WatchFormat::Json, None)
}

struct ChartOptions {
    units: UnitPreferences,
    language: UiLanguage,
    labels: Vec<(String, String)>,
}

impl ChartOptions {
    fn from_ui(ui: &PreviewWindow, lanes: &[Lane], units: UnitPreferences) -> Self {
        Self {
            units,
            language: UiLanguage::from_index(ui.get_language_index())
                .unwrap_or(UiLanguage::English),
            labels: lanes
                .iter()
                .map(|lane| {
                    (
                        localized_live_pid_name(ui, lane.pid).to_string(),
                        presentation::source_text(ui, lane.source).to_string(),
                    )
                })
                .collect(),
        }
    }
}

impl Controller {
    fn select(
        &self,
        ui: &PreviewWindow,
        now: Instant,
        visible_only: bool,
    ) -> Option<(Snapshot, MonitorSelection)> {
        if self.inputs.smoke || !ui.get_monitor_visible() {
            return None;
        }
        let mut session = self.inputs.session.borrow_mut();
        let access = self.inputs.access(&session);
        let mut board = self.board.borrow_mut();
        if board.cards.active || access.busy || board.access.demo != access.demo {
            return None;
        }
        let selection = match board.run.as_mut()? {
            Run::Live(m) if access.native && access.demo.is_none() => {
                m.select_history(&mut session)?
            }
            Run::Demo(_) if session.can_connect() => self
                .inputs
                .demo
                .borrow_mut()
                .select_monitor_history(access.demo?)?,
            _ => return None,
        };
        Some((Snapshot::capture(&board, now, visible_only)?, selection))
    }
}

pub(super) fn picker(
    ui: &PreviewWindow,
    format: WatchFormat,
    simulated: bool,
) -> impl FnOnce() -> Option<PathBuf> + Send + 'static {
    let extension = format.extension();
    let prefix = if simulated {
        "obdium-simulated"
    } else {
        "obdium-monitor"
    };
    let dialog = report_export::dialog(ui)
        .add_filter(extension.to_ascii_uppercase(), &[extension])
        .set_file_name(format!("{prefix}.{extension}"));
    move || dialog.save_file()
}

pub(super) fn attach<P>(
    ui: &PreviewWindow,
    controller: &Rc<Controller>,
    clock: impl Fn() -> Instant + 'static,
    make_picker: impl Fn(&PreviewWindow, WatchFormat, bool) -> P + 'static,
) where
    P: FnOnce() -> Option<PathBuf> + Send + 'static,
{
    let callback = Rc::clone(controller);
    let weak = ui.as_weak();
    ui.global::<WatchPanel>()
        .on_save(move |format, visible_only| {
            let Some(ui) = weak.upgrade() else { return };
            if callback.inputs.export.borrow().busy() {
                return;
            }
            let visible_only = visible_only || format == WatchFormat::Png;
            let Some((snapshot, selection)) = callback.select(&ui, clock(), visible_only) else {
                ui.set_monitor_export_status(ReportStatus::Expired);
                return;
            };
            let chart = (format == WatchFormat::Png)
                .then(|| ChartOptions::from_ui(&ui, &snapshot.lanes, callback.inputs.units.get()));
            let picker = make_picker(&ui, format, snapshot.simulated);
            let status = callback.inputs.export.borrow_mut().start_monitor(
                selection,
                format.extension(),
                picker,
                move || snapshot.encode(format, chart),
            );
            ui.set_monitor_export_status(status);
            if status == ReportStatus::Choosing {
                callback.board.borrow_mut().access.busy = true;
                ui.global::<WatchPanel>().set_busy(true);
            }
        });
}

#[cfg(all(test, feature = "test-support"))]
pub(super) fn full_json_for_test() -> Vec<u8> {
    tests::full_history()
        .encode(WatchFormat::Json, None)
        .unwrap()
}

#[cfg(test)]
mod tests;
