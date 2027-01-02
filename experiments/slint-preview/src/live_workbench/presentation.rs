use super::{plot, Board, Choice, Run, PERIODS};
use crate::IntervalMark;
use crate::{
    diagnostic_view, localized_live_pid_name, PreviewWindow, WatchChoice, WatchPanel, WatchState,
};
use obdium::diagnostic_session::live_monitor::MonitorState;
use obdium::pid_support::EcuSource;
use obdium::scalar::UnitPreferences;
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::time::Instant;

pub(super) fn source_text(ui: &PreviewWindow, source: EcuSource) -> SharedString {
    ui.invoke_source_label(
        diagnostic_view::source_text(source).into(),
        ui.global::<WatchPanel>().get_legacy(),
    )
}

fn choice_row(ui: &PreviewWindow, c: &Choice) -> WatchChoice {
    WatchChoice {
        title: localized_live_pid_name(ui, c.pid),
        code: format!("01{:02X}", c.pid.number()).into(),
        pid: i32::from(c.pid.number()),
        period: PERIODS
            .iter()
            .position(|&period| period == c.period)
            .map_or(0, |i| i as i32),
        selected: c.selected,
        sources: c
            .sources
            .iter()
            .map(|&id| source_text(ui, id).to_string())
            .collect::<Vec<_>>()
            .join(" · ")
            .into(),
    }
}

fn selection(ui: &PreviewWindow, choices: &[Choice]) {
    let panel = ui.global::<WatchPanel>();
    let model = panel.get_choices();
    if let Some(rows) = model
        .as_any()
        .downcast_ref::<VecModel<WatchChoice>>()
        .filter(|rows| rows.row_count() == choices.len())
    {
        // Keep focus and any open combo box on indexed updates.
        for (index, choice) in choices.iter().enumerate() {
            let item = choice_row(ui, choice);
            if rows.row_data(index).as_ref() != Some(&item) {
                rows.set_row_data(index, item);
            }
        }
    } else {
        panel.set_choices(ModelRc::new(VecModel::from(
            choices
                .iter()
                .map(|c| choice_row(ui, c))
                .collect::<Vec<_>>(),
        )));
    }
}

// Snap a pointer to one visible observation time. Keyboard steps can
// distinguish instants even when their centres occupy the same pixel.
fn nearest_position(positions: ModelRc<f32>, x: f32) -> i32 {
    nearest(positions, x, |p| p)
}

fn nearest_mark(marks: ModelRc<IntervalMark>, x: f32) -> i32 {
    nearest(marks, x, |mark| {
        // A pointer inside a known break inspects the break. Do not snap
        // to an adjacent observation and present it as a valid response.
        if mark.gap && mark.band.left < x && x < mark.band.right {
            x
        } else {
            mark.x
        }
    })
}

fn nearest<T: Clone + 'static>(items: ModelRc<T>, x: f32, position: impl Fn(T) -> f32) -> i32 {
    if !x.is_finite() {
        return 0;
    }
    items
        .iter()
        .map(|item| (position(item) - x).abs())
        .enumerate()
        .min_by(|(_, a), (_, b)| a.total_cmp(b))
        .map_or(0, |(i, _)| (items.row_count() - i) as i32)
}

fn compact_address(source: SharedString) -> SharedString {
    // Only the extended CAN prefix may be omitted in a narrow ECU
    // column. Keep all eight address digits and all anonymised aliases.
    match source.strip_prefix("CAN ") {
        Some(id) if id.len() == 8 && id.bytes().all(|b| b.is_ascii_hexdigit()) => id.into(),
        _ => source,
    }
}

pub(crate) fn configure_numbers(ui: &PreviewWindow) {
    ui.global::<WatchPanel>()
        .on_compact_address(compact_address);
    ui.global::<WatchPanel>()
        .on_nearest_position(nearest_position);
    ui.global::<WatchPanel>().on_nearest_mark(nearest_mark);
    ui.global::<crate::CardPanel>()
        .on_nearest_reading(nearest_mark);
    let weak = ui.as_weak();
    ui.global::<WatchPanel>().on_number(move |value| {
        if let Some(ui) = weak.upgrade() {
            ui.invoke_measurement_text(value, ui.get_language_index())
        } else {
            value
        }
    });
}

pub(super) fn model<T: Clone + PartialEq + 'static>(
    existing: ModelRc<T>,
    values: Vec<T>,
) -> ModelRc<T> {
    if existing.iter().eq(values.iter().cloned()) {
        existing
    } else {
        ModelRc::new(VecModel::from(values))
    }
}

// Slint recreates the percentile buttons when their model changes. Keep
// outstanding accessible actions valid across cursor-only updates, never
// across a different source, unit, value, position or observation offset.
pub(super) fn retain_percentiles(
    rows: &mut [crate::WatchTrace],
    previous: ModelRc<crate::WatchTrace>,
) {
    for (index, row) in rows.iter_mut().enumerate() {
        if row.percentiles.row_count() == 0 {
            continue;
        }
        let Some(old) = previous.row_data(index) else {
            continue;
        };
        if row.code == old.code
            && row.source == old.source
            && row.unit == old.unit
            && row.percentiles.iter().eq(old.percentiles.iter())
        {
            row.percentiles = old.percentiles;
        }
    }
}

pub(super) fn layouts<S: Copy + PartialEq>(
    ui: &PreviewWindow,
    lanes: &[super::Lane<S>],
    view: &super::View,
    previous: crate::ChartLayouts,
) -> (crate::ChartLayouts, i32) {
    let panel = ui.global::<WatchPanel>();
    let mut names = panel.get_base_layouts().iter().collect::<Vec<_>>();
    let mut pids = Vec::new();
    let mut selected = view.mode;
    for pid in super::shared_pids(lanes) {
        if view.compare_pid == Some(pid) {
            selected = names.len() as i32;
        }
        let code = format!("01{:02X}", pid.number());
        names.push(panel.invoke_ecu_comparison(code.into()));
        pids.push(i32::from(pid.number()));
    }
    names.push(ui.global::<crate::CardPanel>().get_layout());
    (
        crate::ChartLayouts {
            names: model(previous.names, names),
            pids: model(previous.pids, pids),
        },
        selected,
    )
}

// A shared scale is meaningful only when all visible measurements have
// the same PID and unit. Missing observations never supply axis extrema.
pub(super) fn common_ticks(rows: &[crate::WatchTrace]) -> ModelRc<SharedString> {
    let mut valid = rows
        .iter()
        .filter(|row| row.ticks.row_count() == 3 && !row.overlay.is_empty());
    let Some(first) = valid.next() else {
        return ModelRc::default();
    };
    if valid.all(|row| row.code == first.code && row.unit == first.unit) {
        first.ticks.clone()
    } else {
        ModelRc::default()
    }
}

pub(super) fn line_names(ui: &PreviewWindow, rows: &[crate::WatchTrace]) -> Vec<SharedString> {
    std::iter::once(ui.global::<WatchPanel>().get_all_lines())
        .chain(
            rows.iter().enumerate().map(|(index, row)| {
                format!("{} · {} · {}", index + 1, row.title, row.source).into()
            }),
        )
        .collect()
}

impl Board {
    pub(super) fn present(&mut self, ui: &PreviewWindow, units: UnitPreferences, now: Instant) {
        self.last_refresh = Some(now);
        self.language = ui.get_language_index();
        let panel = ui.global::<WatchPanel>();
        panel.set_busy(self.access.busy);
        panel.set_synthetic(self.access.demo.is_some());
        panel.set_has_run(self.run.is_some());
        if !self.cards.active && ui.global::<crate::CardPanel>().get_live().active {
            ui.global::<crate::CardPanel>().set_live(Default::default());
        }
        if self.run.is_none() && ui.get_monitor_export_status() == crate::ReportStatus::Saved {
            ui.set_monitor_export_status(crate::ReportStatus::Idle);
        }
        panel.set_pending(matches!(&self.run, Some(Run::Live(m)) if m.pending()));
        let selected = self.choices.iter().filter(|c| c.selected).count() as i32;
        panel.set_selected(selected);
        panel.set_start_available(!self.access.busy && selected > 0 && self.run.is_none());
        let Some(run) = &self.run else {
            panel.set_state(self.notice);
            panel.set_export_available(false);
            panel.set_chart_available(false);
            panel.set_traces(ModelRc::default());
            panel.set_sources(ModelRc::default());
            panel.set_layouts(crate::ChartLayouts::default());
            panel.set_layout_index(0);
            panel.set_stacked(false);
            panel.set_common_ticks(ModelRc::default());
            panel.set_pair(Default::default());
            panel.set_time_pin(Default::default());
            panel.set_legend(ModelRc::default());
            panel.set_isolated(0);
            panel.set_cursor(0);
            panel.set_inspecting(false);
            panel.set_cursor_time(SharedString::default());
            panel.set_cursor_x(0.0);
            panel.set_cursor_positions(ModelRc::default());
            panel.set_max_cursor(0);
            panel.set_completed("0".into());
            panel.set_span("0".into());
            panel.set_time_ticks(ModelRc::default());
            selection(ui, &self.choices);
            return;
        };
        let state = match run.state() {
            MonitorState::Running => WatchState::Running,
            MonitorState::Paused => WatchState::Paused,
            MonitorState::Stopped => WatchState::Stopped,
            MonitorState::Interrupted => WatchState::Interrupted,
            MonitorState::SourcesChanged => WatchState::SourcesChanged,
            MonitorState::Disconnected => WatchState::Disconnected,
            MonitorState::Failed => WatchState::Failed,
        };
        panel.set_state(state);
        let (mut lanes, history, completed) = run.data();
        if self.cards.active {
            panel.set_completed(completed.to_string().into());
            panel.set_chart_available(false);
            panel.set_export_available(false);
            self.cards.present(&lanes, history, ui, units, now, state);
            return;
        }
        let names = std::iter::once(panel.get_all_sources())
            .chain(self.sources.iter().map(|&id| source_text(ui, id)))
            .collect::<Vec<_>>();
        if !panel.get_sources().iter().eq(names.iter().cloned()) {
            panel.set_sources(ModelRc::new(VecModel::from(names)));
        }
        let (options, selected_layout) = layouts(ui, &lanes, &self.view, panel.get_layouts());
        panel.set_layouts(options);
        panel.set_layout_index(selected_layout);
        let page = self.view.page_of(&mut lanes, &self.sources);
        let (mut rows, span) = plot::project(
            page,
            history,
            units,
            &self.view,
            now,
            state == WatchState::Running,
        );
        for (row, lane) in rows.iter_mut().zip(page) {
            row.title = localized_live_pid_name(ui, lane.pid);
            row.source = source_text(ui, lane.source);
        }
        if state != WatchState::Running {
            retain_percentiles(&mut rows, panel.get_traces());
        }
        panel.set_stacked(self.view.stacked());
        panel.set_common_ticks(common_ticks(&rows));
        span.sync(&mut self.view);
        panel.set_pair(span.pair);
        panel.set_time_pin(span.time_pin);
        panel.set_max_cursor(self.view.max_cursor as i32);
        if self.view.mode == 1 {
            let names = line_names(ui, &rows);
            if !panel.get_legend().iter().eq(names.iter().cloned()) {
                panel.set_legend(ModelRc::new(VecModel::from(names)));
            }
        }
        panel.set_isolated(self.view.isolated as i32);
        panel.set_export_available(
            matches!(state, WatchState::Paused | WatchState::Stopped)
                && completed > 0
                && !panel.get_pending()
                && (self.access.demo.is_some() || self.access.connected_idle),
        );
        panel.set_chart_available(
            rows.iter()
                .enumerate()
                .any(|(i, row)| row.count > 0 && self.view.displays(i)),
        );
        panel.set_completed(completed.to_string().into());
        panel.set_span(span.span.into());
        panel.set_time_ticks(span.ticks);
        panel.set_cursor_time(span.cursor_time);
        panel.set_cursor_x(span.cursor_x);
        panel.set_cursor_positions(span.positions);
        panel.set_page(self.view.page as i32);
        panel.set_pages(self.view.pages as i32);
        panel.set_mode(self.view.mode);
        panel.set_filter(self.view.filter as i32);
        panel.set_window_index(self.view.window as i32);
        panel.set_cursor(self.view.cursor as i32);
        panel.set_inspecting(self.view.inspecting());
        panel.set_traces(ModelRc::new(VecModel::from(rows)));
    }
}

#[test]
fn percentile_controls_follow_the_same_observation_only() {
    fn trace(source: &str, code: &str, unit: &str, offset: i32) -> crate::WatchTrace {
        crate::WatchTrace {
            source: source.into(),
            code: code.into(),
            unit: unit.into(),
            percentiles: ModelRc::new(VecModel::from(vec![crate::Percentile {
                value: "54".into(),
                position: 0.5,
                offset,
            }])),
            ..Default::default()
        }
    }

    let old = trace("7E8", "010D", "km/h", 2);
    let previous = ModelRc::new(VecModel::from(vec![old.clone()]));
    for (mut next, same) in [
        (trace("7E8", "010D", "km/h", 2), true),
        (trace("7E9", "010D", "km/h", 2), false),
        (trace("7E8", "010C", "km/h", 2), false),
        (trace("7E8", "010D", "mph", 2), false),
        (trace("7E8", "010D", "km/h", 1), false),
    ] {
        let fresh = next.percentiles.clone();
        assert_ne!(fresh, old.percentiles);
        retain_percentiles(std::slice::from_mut(&mut next), previous.clone());
        assert_eq!(
            next.percentiles,
            if same { old.percentiles.clone() } else { fresh }
        );
    }
}
