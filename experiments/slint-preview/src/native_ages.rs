//! Refresh elapsed times without rebuilding diagnostic rows or chart geometry.
use super::{
    console, diagnostic_view::LiveChartSeries, DiagnosticSession, LiveTrend, PreviewWindow,
};
use slint::{Model, ModelRc, ModelTracker, SharedString, VecModel};
use std::cell::Cell;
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
struct Trends {
    rows: VecModel<LiveTrend>,
    observed_at: Vec<Instant>,
}

impl Model for Trends {
    type Data = LiveTrend;

    fn row_count(&self) -> usize {
        self.rows.row_count()
    }

    fn row_data(&self, index: usize) -> Option<LiveTrend> {
        self.rows.row_data(index)
    }

    fn model_tracker(&self) -> &dyn ModelTracker {
        self.rows.model_tracker()
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

impl Trends {
    fn refresh(&self, now: Instant) {
        for (index, &at) in self.observed_at.iter().enumerate() {
            if let Some(mut row) = self.rows.row_data(index) {
                let elapsed = now.saturating_duration_since(at).as_secs();
                let seconds = elapsed.to_string();
                if row.age_seconds.as_str() != seconds {
                    row.age_seconds = seconds.into();
                    row.age_singular = elapsed == 1;
                    self.rows.set_row_data(index, row);
                }
            }
        }
    }
}

pub(super) fn trends(series: Vec<LiveChartSeries>) -> ModelRc<LiveTrend> {
    let (observed_at, rows): (Vec<_>, Vec<_>) = series
        .into_iter()
        .map(|series| {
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
            (series.observed_at, row)
        })
        .unzip();
    ModelRc::new(Trends {
        rows: VecModel::from(rows),
        observed_at,
    })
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
