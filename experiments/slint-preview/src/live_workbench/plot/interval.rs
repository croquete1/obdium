//! Exact observations in the inclusive selection between A and the cursor.
//! The table describes every row. Only the open row needs a second chart.
use super::{
    axis, coordinates, overlay, summarize, vertical_position, Bounds, Sample, Scale, Stats,
};
use crate::{IntervalMark, IntervalStats, ObservationGap, WatchTrace};
use obdium::live_history::LiveHistorySample;
use slint::{ModelRc, SharedString, VecModel};
use std::time::{Duration, Instant};

pub(super) struct Detail {
    from: Instant,
    to: Instant,
    origin: Instant,
    measured: Option<Scale>,
    pub(super) extrema: Option<[Instant; 2]>,
    labels: Scale,
    marks: Vec<IntervalMark>,
}

impl Detail {
    fn span(&self) -> Duration {
        self.to.duration_since(self.from)
    }

    fn label(&self, at: Instant) -> SharedString {
        axis::label(at.saturating_duration_since(self.origin))
    }

    pub(super) fn observe(&mut self, point: &LiveHistorySample) {
        let Some(range) = self.measured else { return };
        if !(self.from..=self.to).contains(&point.observed_at) {
            return;
        }
        let (x, y) = coordinates(point, range, self.from, self.span());
        self.marks.push(IntervalMark {
            time: self.label(point.observed_at),
            reading: self.labels.label(f64::from(point.value)).into(),
            x: x as f32,
            y: y as f32,
            ..Default::default()
        });
    }

    pub(super) fn gap(&mut self, before: Instant, after: Instant) {
        // Only draw the intersecting part. The two labels identify
        // actual neighbouring samples, never a guessed failure instant.
        let left = axis::horizontal(before.max(self.from), self.from, self.span()) as f32;
        let right = axis::horizontal(after.min(self.to), self.from, self.span()) as f32;
        self.marks.push(IntervalMark {
            gap: true,
            time: self.label(before),
            until: self.label(after),
            band: ObservationGap {
                left,
                right,
                elapsed: super::seconds(after.duration_since(before)).into(),
            },
            x: (left + right) / 2.,
            ..Default::default()
        });
    }

    pub(super) fn finish(self, result: &mut WatchTrace) {
        result.interval_plot.marks = ModelRc::new(VecModel::from(self.marks));
    }

    fn draw(&self, result: &mut WatchTrace, points: &[Sample], stats: &Stats) {
        // The real slice retains every internal break and repeated timestamp.
        let inside =
            |point: &Sample| point.is_some_and(|p| (self.from..=self.to).contains(&p.observed_at));
        let (Some(first), Some(last)) = (
            points.iter().position(inside),
            points.iter().rposition(inside),
        ) else {
            return;
        };
        let plot = &mut result.interval_plot;
        let span = self.span();
        let scale = stats.measured;
        plot.commands = overlay(&points[first..=last], scale, self.from, span).into();
        plot.minimum_x = axis::horizontal(stats.minimum_at, self.from, span) as f32;
        plot.maximum_x = axis::horizontal(stats.maximum_at, self.from, span) as f32;
        plot.flat = scale.low == scale.high;
        plot.mean_y = vertical_position(stats.mean, scale) as f32;
    }
}

pub(super) enum Scope {
    Selection {
        labels: Scale,
        vertical: Scale,
        inspect: bool,
    },
    File,
}

pub(super) fn project(
    result: &mut WatchTrace,
    points: &[Sample],
    bounds: Bounds,
    scope: Scope,
) -> Option<Detail> {
    let (from, to) = bounds.selection()?;
    let origin = bounds.file_origin.unwrap_or(bounds.start);
    let values = points
        .iter()
        .flatten()
        .filter(|p| (from..=to).contains(&p.observed_at));
    let stats = summarize(values);
    let (labels, vertical, inspect) = match scope {
        Scope::Selection {
            labels,
            vertical,
            inspect,
        } => {
            if inspect {
                result.interval_plot.reversed = bounds.pinned.is_some_and(|at| at > from);
                result.interval_plot.ticks = axis::ticks(
                    from.saturating_duration_since(origin),
                    to.duration_since(from),
                );
            }
            (labels, vertical, inspect)
        }
        Scope::File => {
            // All rows share a single time axis but have independent value scales.
            let scale = stats.as_ref()?.measured;
            (scale, scale, true)
        }
    };
    let detail = inspect.then(|| Detail {
        from,
        to,
        origin,
        labels,
        measured: stats.as_ref().map(|s| s.measured),
        extrema: stats.as_ref().map(|s| [s.minimum_at, s.maximum_at]),
        marks: Vec::new(),
    });
    if let Some(stats) = stats {
        let position = |value: f64| {
            if vertical.low == vertical.high {
                0.5
            } else {
                ((value - vertical.low) / (vertical.high - vertical.low)) as f32
            }
        };
        let range = stats.measured;
        result.selection = IntervalStats {
            minimum_at: axis::label(stats.minimum_at.saturating_duration_since(origin)),
            maximum_at: axis::label(stats.maximum_at.saturating_duration_since(origin)),
            count: stats.count,
            minimum: labels.label(range.low).into(),
            mean: labels.label(stats.mean).into(),
            maximum: labels.label(range.high).into(),
            low: position(range.low),
            average: position(stats.mean),
            high: position(range.high),
            ..Default::default()
        };
        if let Some(ref chart) = detail {
            chart.draw(result, points, &stats);
        }
    }
    detail
}
