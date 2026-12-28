use super::{plot, Board, Choice, Run, PERIODS};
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
    if !x.is_finite() {
        return 0;
    }
    positions
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| (a - x).abs().total_cmp(&(b - x).abs()))
        .map_or(0, |(i, _)| (positions.row_count() - i) as i32)
}

pub(super) fn configure_numbers(ui: &PreviewWindow) {
    ui.global::<WatchPanel>()
        .on_nearest_position(nearest_position);
    let weak = ui.as_weak();
    ui.global::<WatchPanel>().on_number(move |value| {
        if let Some(ui) = weak.upgrade() {
            ui.invoke_measurement_text(value, ui.get_language_index())
        } else {
            value
        }
    });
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
            panel.set_legend(ModelRc::default());
            panel.set_isolated(0);
            panel.set_cursor(0);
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
        let names = std::iter::once(panel.get_all_sources())
            .chain(self.sources.iter().map(|&id| source_text(ui, id)))
            .collect::<Vec<_>>();
        if !panel.get_sources().iter().eq(names.iter().cloned()) {
            panel.set_sources(ModelRc::new(VecModel::from(names)));
        }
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
        let positions = rows
            .iter()
            .map(|r| r.count + r.gaps)
            .max()
            .unwrap_or_default();
        self.view.update_limit(if self.view.mode == 1 {
            span.steps
        } else {
            (positions - 1).max(0) as usize
        });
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
        panel.set_traces(ModelRc::new(VecModel::from(rows)));
    }
}
