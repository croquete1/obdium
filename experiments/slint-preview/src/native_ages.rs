//! Refresh elapsed times without rebuilding diagnostic rows or chart geometry.
use super::{
    console, diagnostic_view::LiveChartSeries, DiagnosticSession, LiveTrend, PreviewWindow,
};
use obdium::{live_data::LivePid, live_history::LiveHistorySample};
use slint::{Model, ModelNotify, ModelRc, ModelTracker, SharedString};
use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

pub(super) fn tick(
    ui: &PreviewWindow,
    session: &DiagnosticSession,
    now: Instant,
    last: &mut Instant,
    changed: bool,
    render: impl FnOnce(Instant),
) {
    if changed {
        render(now);
    } else if now.saturating_duration_since(*last) >= Duration::from_secs(1)
        && (session.capabilities().is_some()
            || session.pid_inventory().is_some()
            || session.adapter_identity().is_some()
            || session.live_read().is_some()
            || session.dtc_read().is_some()
            || session.frame_read().is_some())
    {
        refresh(ui, session, now);
        readiness(ui, session.readiness_observed_at(), now);
        console::refresh(ui, session, now);
        super::report_export::update(ui, session);
        if let Some(trends) = ui.get_live_trends().as_any().downcast_ref::<Trends>() {
            trends.refresh(now);
        }
    } else {
        return;
    }
    *last = now;
}

#[derive(Default)]
struct Age {
    present: bool,
    value: SharedString,
    singular: bool,
}

impl Age {
    fn from_observation(at: Option<Instant>, now: Instant) -> Self {
        Self::from_seconds(Self::seconds(at, now))
    }

    fn seconds(at: Option<Instant>, now: Instant) -> Option<u64> {
        at.map(|stamp| now.saturating_duration_since(stamp).as_secs())
    }

    fn from_seconds(seconds: Option<u64>) -> Self {
        let Some(seconds) = seconds else {
            return Self::default();
        };
        Self {
            present: true,
            value: seconds.to_string().into(),
            singular: seconds == 1,
        }
    }
}

pub(super) fn readiness(ui: &PreviewWindow, at: Option<Instant>, now: Instant) {
    let age = Age::from_observation(at, now);
    ui.set_native_readiness_age_present(age.present);
    ui.set_native_readiness_age_value(age.value);
    ui.set_native_readiness_age_singular(age.singular);
}

pub(super) fn refresh(ui: &PreviewWindow, session: &DiagnosticSession, now: Instant) {
    let at = session
        .capabilities_observed_at()
        .or_else(|| session.pid_inventory().map(|(_, at)| at));
    let age = Age::from_observation(at, now);
    ui.set_native_capability_age_present(age.present);
    ui.set_native_capability_age_value(age.value);
    ui.set_native_capability_age_singular(age.singular);

    let age = Age::from_observation(session.live_observed_at(), now);
    ui.set_live_age_present(age.present);
    ui.set_live_age_value(age.value);
    ui.set_live_age_singular(age.singular);

    let age = Age::from_observation(session.dtc_observed_at(), now);
    ui.set_native_dtc_age_present(age.present);
    ui.set_native_dtc_age_value(age.value);
    ui.set_native_dtc_age_singular(age.singular);

    let age = Age::from_observation(session.frame_read().map(|(_, started)| started), now);
    ui.set_native_frame_age_value(age.value);

    let age = Age::from_observation(session.custom_pid_observed_at(), now);
    ui.set_custom_pid_age_present(age.present);
    ui.set_custom_pid_age_value(age.value);
    ui.set_custom_pid_age_singular(age.singular);

    ui.set_vin_age_value(Age::from_observation(session.vin_observed_at(), now).value);
}

// Retain each displayed series' own timestamp. A failed conversion or a missing
// ECU may omit a series, so a positional join with the raw history is unsafe.
struct TrendRow {
    data: LiveTrend,
    observed_at: Instant,
    samples: Vec<Option<LiveHistorySample>>,
}

struct Trends {
    pid: Option<LivePid>,
    rows: RefCell<Vec<TrendRow>>,
    notify: ModelNotify,
}

impl Model for Trends {
    type Data = LiveTrend;

    fn row_count(&self) -> usize {
        self.rows.borrow().len()
    }

    fn row_data(&self, index: usize) -> Option<LiveTrend> {
        self.rows.borrow().get(index).map(|row| row.data.clone())
    }

    fn model_tracker(&self) -> &dyn ModelTracker {
        &self.notify
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

impl Trends {
    fn refresh(&self, now: Instant) {
        for index in 0..self.row_count() {
            let changed = {
                let mut rows = self.rows.borrow_mut();
                let row = &mut rows[index];
                let age = now.saturating_duration_since(row.observed_at).as_secs();
                row.set_age(age.to_string(), age == 1)
            };
            if changed {
                self.notify.row_changed(index);
            }
        }
    }

    fn matches(&self, pid: Option<LivePid>, series: &[LiveChartSeries]) -> bool {
        let rows = self.rows.borrow();
        self.pid == pid
            && rows.len() == series.len()
            && rows.iter().zip(series).all(|(row, next)| {
                row.data.source.as_str() == next.source && row.data.unit.as_str() == next.unit
            })
    }

    fn update(&self, ui: &PreviewWindow, series: Vec<LiveChartSeries>) {
        let mut changed = Vec::new();
        let mut reset = false;
        // Publish the whole batch before a Slint observer can read any row.
        for (index, (row, next)) in self.rows.borrow_mut().iter_mut().zip(series).enumerate() {
            if row.samples != next.samples {
                *row = TrendRow::new(next);
                reset = true;
            } else if !row.set_age(next.age_seconds, next.age_singular) {
                continue;
            }
            changed.push(index);
        }
        // A retained model no longer triggers Slint's changed live-trends.
        // Never let an old cursor refer to a different history slot.
        if reset {
            ui.invoke_inspect_live(SharedString::default(), 0);
        }
        for index in changed {
            self.notify.row_changed(index);
        }
    }
}

pub(super) fn set_trends(ui: &PreviewWindow, pid: Option<LivePid>, series: Vec<LiveChartSeries>) {
    let current = ui.get_live_trends();
    if let Some(model) = current.as_any().downcast_ref::<Trends>() {
        if model.matches(pid, &series) {
            model.update(ui, series);
            return;
        }
    }
    ui.set_live_trends(ModelRc::new(Trends {
        pid,
        rows: RefCell::new(series.into_iter().map(TrendRow::new).collect()),
        notify: ModelNotify::default(),
    }));
}

impl TrendRow {
    fn set_age(&mut self, seconds: String, singular: bool) -> bool {
        if self.data.age_seconds.as_str() == seconds {
            return false;
        }
        self.data.age_seconds = seconds.into();
        self.data.age_singular = singular;
        true
    }

    fn new(series: LiveChartSeries) -> Self {
        let [tick_top, tick_middle, tick_bottom] = series.ticks;
        let marks = match series.samples.iter().flatten().next() {
            Some(first) => {
                use crate::chart_markers::Reference;
                let data = series.samples.iter().map(|sample| {
                    let time = sample
                        .and_then(|s| s.observed_at.checked_duration_since(first.observed_at));
                    (
                        sample.map(|s| s.value),
                        time.map(Reference::Elapsed).unwrap_or(Reference::Unknown),
                    )
                });
                crate::chart_markers::inspectable(&series.heights, data, first.unit)
            }
            None => Default::default(),
        };
        let row = LiveTrend {
            source: series.source.into(),
            sample_count: series.sample_count.into(),
            elapsed_span_value: series.elapsed_span_value.into(),
            elapsed_span_unit: series.elapsed_span_unit.into(),
            sample_singular: series.sample_singular,
            gap_count: series.gap_count.to_string().into(),
            ends_in_gap: series.ends_in_gap,
            minimum: series.minimum.into(),
            maximum: series.maximum.into(),
            latest: series.latest.into(),
            unit: series.unit.into(),
            age_seconds: series.age_seconds.into(),
            age_singular: series.age_singular,
            commands: series.commands.into(),
            marks,
            tick_top: tick_top.into(),
            tick_middle: tick_middle.into(),
            tick_bottom: tick_bottom.into(),
        };
        Self {
            data: row,
            observed_at: series.observed_at,
            samples: series.samples,
        }
    }
}

/// The vehicle report has its own clock. Profile and display changes can
/// invalidate it even when the diagnostic worker has no new result.
#[derive(Default)]
pub(super) struct ScanRefresh {
    displayed_seconds: Cell<Option<u64>>,
    invalidated: Cell<bool>,
}

impl ScanRefresh {
    pub(super) fn invalidate(&self) {
        self.invalidated.set(true);
    }

    pub(super) fn tick(
        &self,
        ui: &PreviewWindow,
        observed_at: Option<Instant>,
        now: Instant,
        advanced: bool,
        render: impl FnOnce(),
    ) {
        let invalidated = self.invalidated.replace(false);
        let seconds = Age::seconds(observed_at, now);
        if advanced || (invalidated && observed_at.is_some()) {
            render();
        } else if seconds == self.displayed_seconds.get() {
            return;
        }
        let age = Age::from_seconds(seconds);
        ui.set_vehicle_scan_age_present(age.present);
        ui.set_vehicle_scan_age_value(age.value);
        self.displayed_seconds.set(seconds);
    }
}
