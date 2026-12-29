//! Projection of accepted, bounded histories. Only the displayed window
//! changes with the view controls. Raw observations stay in canonical units.
mod axis;

use super::{Lane, View};
use crate::{diagnostic_view, ReadingState, WatchTrace};
use obdium::live_history::{LiveHistory, LiveHistorySample};
use obdium::scalar::UnitPreferences;
use slint::{ModelRc, VecModel};
use std::fmt::Write;
use std::time::{Duration, Instant};

type Sample = Option<LiveHistorySample>;

#[derive(Clone, Copy, Debug)]
struct Scale {
    low: f64,
    high: f64,
}

impl Scale {
    fn extend(&mut self, other: Self) {
        self.low = self.low.min(other.low);
        self.high = self.high.max(other.high);
    }

    fn step(self) -> f64 {
        (self.high - self.low) / 6.
    }

    fn label(self, value: f64) -> String {
        diagnostic_view::chart_label(value, self.step())
    }
}

#[derive(Debug)]
struct Stats {
    measured: Scale,
    mean: f64,
    count: i32,
    bins: Vec<i32>,
}

fn bin_index(value: f64, low: f64, high: f64) -> usize {
    if low == high {
        0
    } else {
        (((value - low) / (high - low) * 6.0) as usize).min(5)
    }
}

fn statistics(points: &[Sample]) -> Option<Stats> {
    let values = points.iter().flatten().map(|p| f64::from(p.value));
    let first = values.clone().next()?;
    let (low, high, sum, count) =
        values
            .clone()
            .try_fold((first, first, 0.0, 0), |(low, high, sum, count), value| {
                value.is_finite().then_some((
                    low.min(value),
                    high.max(value),
                    sum + value,
                    count + 1,
                ))
            })?;
    let mut bins = vec![0; if high == low { 1 } else { 6 }];
    for value in values {
        let index = bin_index(value, low, high);
        bins[index] += 1;
    }
    Some(Stats {
        measured: Scale { low, high },
        mean: sum / f64::from(count),
        count,
        bins,
    })
}

fn number(value: f64) -> String {
    diagnostic_view::chart_label(value, 0.)
}

fn seconds(value: Duration) -> String {
    if value.is_zero() {
        "0".to_owned()
    } else {
        number(value.as_secs_f64())
    }
}

fn coordinates(p: &LiveHistorySample, scale: Scale, start: Instant, span: Duration) -> (f64, f64) {
    let x = axis::horizontal(p.observed_at, start, span);
    let y = if scale.high == scale.low {
        50.0
    } else {
        95.0 - 90.0 * ((f64::from(p.value) - scale.low) / (scale.high - scale.low))
    };
    (x, y)
}

// One time axis across sources. There is deliberately no shared numerical
// y axis for unrelated units. Isolated observations remain visible.
fn overlay(samples: &[Sample], scale: Scale, start: Instant, span: Duration) -> String {
    let mut path = String::new();
    let mut connected = false;
    for (index, point) in samples.iter().enumerate() {
        let Some(p) = point else {
            connected = false;
            continue;
        };
        let (x, y) = coordinates(p, scale, start, span);
        if !path.is_empty() {
            path.push(' ');
        }
        if connected {
            let _ = write!(path, "L {x:.3} {y:.3}");
        } else if samples.get(index + 1).is_some_and(Option::is_some) {
            let _ = write!(path, "M {x:.3} {y:.3}");
        } else {
            let _ = write!(path, "M {x:.3} {:.3} L {x:.3} {:.3}", y - 1.5, y + 1.5);
        }
        connected = true;
    }
    path
}

fn window(
    history: &LiveHistory,
    lane: &Lane,
    prefs: UnitPreferences,
    limit: usize,
) -> Option<Vec<Sample>> {
    let Some(series) = history
        .series_for(lane.pid)
        .find(|s| s.source == lane.source)
    else {
        return Some(Vec::new());
    };
    let mut values = diagnostic_view::history_samples(series, prefs)?;
    // Gap markers do not evict measurements.
    if let Some((start, _)) = values
        .iter()
        .enumerate()
        .rev()
        .filter(|(_, s)| s.is_some())
        .nth(limit - 1)
    {
        values.drain(..start);
    }
    Some(values)
}

struct Projection {
    bounds: Option<Bounds>,
    vertical: Option<Scale>,
    marker_slot: f64,
}

fn row<S>(
    lane: &Lane<S>,
    values: Option<&[Sample]>,
    view: &View,
    now: Instant,
    running: bool,
    projection: Projection,
) -> WatchTrace {
    let Projection {
        bounds,
        vertical,
        marker_slot,
    } = projection;
    let mut result = WatchTrace {
        code: format!("01{:02X}", lane.pid.number()).into(),
        interval: lane.period.duration().as_secs() as i32,
        age: lane
            .at
            .and_then(|at| now.checked_duration_since(at))
            .map(|age| age.as_secs().to_string().into())
            .unwrap_or_default(),
        latency: lane
            .latency
            .map(|d| d.as_millis().to_string().into())
            .unwrap_or_default(),
        ..WatchTrace::default()
    };
    let Some(points) = values else {
        result.status = ReadingState::Invalid;
        return result;
    };
    let Some(last) = points.iter().rev().flatten().next() else {
        if lane.at.is_some() {
            result.status = ReadingState::Missing;
        }
        return result;
    };
    let Some(stats) = statistics(points) else {
        result.status = ReadingState::Invalid;
        return result;
    };
    let measured = stats.measured;
    let vertical = vertical.unwrap_or(measured);
    let Some(first) = points.iter().flatten().next() else {
        return result;
    };
    let Some(age) = now.checked_duration_since(last.observed_at) else {
        result.status = ReadingState::Invalid;
        return result;
    };
    if lane.at.is_none_or(|at| at < last.observed_at || at > now) {
        result.status = ReadingState::Invalid;
        return result;
    }
    result.status = if lane.at != Some(last.observed_at) {
        ReadingState::Missing
    } else if !running {
        ReadingState::Historical
    } else if matches!(points.last(), Some(None)) {
        ReadingState::Waiting
    } else if age >= lane.period.duration() {
        ReadingState::Stale
    } else {
        ReadingState::Observed
    };
    if !matches!(result.status, ReadingState::Missing | ReadingState::Waiting) {
        result.value = measured.label(f64::from(last.value)).into();
        result.file_time = bounds
            .and_then(|scale| scale.file_time(last.observed_at))
            .unwrap_or_default();
    }
    result.count = stats.count;
    result.gaps = points.iter().filter(|p| p.is_none()).count() as i32;
    result.span = seconds(
        last.observed_at
            .saturating_duration_since(first.observed_at),
    )
    .into();
    result.unit = last.unit.as_str().into();
    result.minimum = measured.label(measured.low).into();
    result.maximum = measured.label(measured.high).into();
    result.mean = measured.label(stats.mean).into();
    let cursor = if view.mode == 1 {
        bounds.and_then(|scale| {
            let at = scale.selected?;
            // No nearest sample, carry-forward or interpolation across a gap.
            points
                .iter()
                .flatten()
                .find(|p| p.observed_at == at)
                .copied()
        })
    } else {
        points.iter().rev().nth(view.cursor).copied().flatten()
    };
    if let Some(point) = cursor {
        result.cursor = measured.label(f64::from(point.value)).into();
        result.cursor_file_time = bounds
            .and_then(|scale| scale.file_time(point.observed_at))
            .unwrap_or_default();
        if view.mode == 2 && view.cursor > 0 {
            result.cursor_bin =
                1 + bin_index(f64::from(point.value), measured.low, measured.high) as i32;
        }
        result.cursor_age = now
            .saturating_duration_since(point.observed_at)
            .as_secs()
            .to_string()
            .into();
        if let Some(scale) = bounds.filter(|scale| scale.selected.is_some()) {
            result.cursor_y = coordinates(&point, vertical, scale.start, scale.duration).1 as f32;
        }
    }
    if view.mode == 1 {
        if let Some(Bounds {
            start,
            duration: span,
            selected,
            ..
        }) = bounds
        {
            result.overlay = overlay(points, vertical, start, span).into();
            result.ticks = ModelRc::new(VecModel::from(
                [
                    vertical.high,
                    (vertical.low + vertical.high) / 2.,
                    vertical.low,
                ]
                .map(|v| slint::SharedString::from(vertical.label(v)))
                .to_vec(),
            ));
            // The numbered key sits on an actual observation. Spread labels
            // along the time axis without inventing a point inside a gap.
            let cursor_x = selected.map(|at| axis::horizontal(at, start, span));
            let mark = points
                .iter()
                .flatten()
                .map(|p| coordinates(p, vertical, start, span))
                // Reserve the cursor and the dot at the narrowest plot.
                .filter(|(x, _)| cursor_x.is_none_or(|at| (at - x).abs() >= 4.5))
                .min_by(|a, b| {
                    (a.0 - marker_slot)
                        .abs()
                        .total_cmp(&(b.0 - marker_slot).abs())
                });
            if let Some((x, y)) = mark {
                result.marker_x = x as f32;
                result.marker_y = y as f32;
                result.has_marker = true;
            }
        }
    } else if view.mode == 2 {
        let width = (measured.high - measured.low) / stats.bins.len() as f64;
        if stats.bins.len() > 1 {
            result.bin_width = number(width).into();
        }
        let mut edges = (0..stats.bins.len())
            .map(|i| slint::SharedString::from(measured.label(measured.low + i as f64 * width)))
            .collect::<Vec<_>>();
        edges.push(result.maximum.clone());
        result.edges = ModelRc::new(VecModel::from(edges));
        result.peak = stats.bins.iter().copied().max().unwrap_or_default();
        result.bins = ModelRc::new(VecModel::from(stats.bins));
    } else if let Some(plot) =
        diagnostic_view::chart_slots(points.iter().map(|p| p.map(|s| s.value)))
    {
        result.commands = plot.commands.into();
        result.marks = crate::chart_markers::marks(&plot.heights, view.cursor);
        result.ticks = ModelRc::new(VecModel::from(
            plot.ticks.map(slint::SharedString::from).to_vec(),
        ));
    }
    result
}

#[derive(Clone, Copy)]
struct Bounds {
    start: Instant,
    duration: Duration,
    selected: Option<Instant>,
    file_origin: Option<Instant>,
}

impl Bounds {
    // A file keeps its own origin on every page, even after zooming.
    // A live trace has no recording time.
    fn file_time(self, at: Instant) -> Option<slint::SharedString> {
        at.checked_duration_since(self.file_origin?)
            .map(axis::label)
    }
}

#[derive(Default)]
pub(super) struct TimeAxis {
    pub pair: crate::ChartPair,
    pub span: String,
    pub ticks: ModelRc<slint::SharedString>,
    pub steps: usize,
    pub cursor_time: slint::SharedString,
    pub cursor_x: f32,
    pub positions: ModelRc<f32>,
    bounds: Option<Bounds>,
}

pub(super) fn project(
    lanes: &[Lane],
    history: &LiveHistory,
    preferences: UnitPreferences,
    view: &View,
    now: Instant,
    running: bool,
) -> (Vec<WatchTrace>, TimeAxis) {
    let windows = lanes
        .iter()
        .map(|lane| window(history, lane, preferences, view.limit()))
        .collect::<Vec<_>>();
    project_windows(lanes, windows, view, now, running, None)
}

// Only peers on the displayed page share a scale. Grouping by unit alone
// would make unrelated percentages (load and throttle) affect each other.
fn comparison_scales<S>(
    lanes: &[Lane<S>],
    windows: &[Option<Vec<Sample>>],
    view: &View,
) -> Vec<Option<Scale>> {
    if view.mode != 1 || view.isolated != 0 {
        return Vec::new();
    }
    let domains = lanes
        .iter()
        .zip(windows)
        .map(|(lane, points)| {
            let mut valid = points.as_ref()?.iter().flatten();
            let first = valid.next()?;
            let initial = f64::from(first.value);
            let mut scale = Scale {
                low: initial,
                high: initial,
            };
            for sample in valid {
                let value = f64::from(sample.value);
                scale.low = scale.low.min(value);
                scale.high = scale.high.max(value);
            }
            Some(((lane.pid, first.unit), scale))
        })
        .collect::<Vec<_>>();
    // At most six domains. Do not copy or re-scan the histories per peer.
    domains
        .iter()
        .map(|domain| {
            let (key, mut scale) = (*domain)?;
            for &(other, range) in domains.iter().flatten() {
                if other == key {
                    scale.extend(range);
                }
            }
            Some(scale)
        })
        .collect()
}

// Compare the two explicitly selected sources only. A shared chart tick
// or a rounded timestamp does not imply simultaneous observations.
fn cursor_pair<S: PartialEq>(
    lanes: &[Lane<S>],
    windows: &[Option<Vec<Sample>>],
    view: &View,
    at: Option<Instant>,
) -> crate::ChartPair {
    let ([first, second], [Some(left), Some(right)], Some(at)) = (lanes, windows, at) else {
        return Default::default();
    };
    if view.mode != 1
        || view.isolated != 0
        || view.compare_pid != Some(first.pid)
        || second.pid != first.pid
        || first.source == second.source
    {
        return Default::default();
    }
    let unique = |points: &[Sample]| {
        let mut matches = points
            .iter()
            .flatten()
            .filter(|point| point.observed_at == at);
        let point = matches.next()?;
        matches.next().is_none().then_some(*point)
    };
    let mut pair = crate::ChartPair {
        applicable: true,
        ..Default::default()
    };
    if let (Some(a), Some(b)) = (unique(left), unique(right)) {
        if a.unit != b.unit {
            return Default::default();
        }
        // Subtract before display rounding. Keep a true zero distinct from
        // a missing or ambiguous observation on either ECU.
        pair.difference = number(f64::from(a.value) - f64::from(b.value)).into();
        pair.unit = a.unit.as_str().into();
    }
    pair
}

// The file player supplies already displayed values on its own time base.
// It cannot construct a live history, even for an imported MAP/MAF value.
pub(super) fn project_windows<S: PartialEq>(
    lanes: &[Lane<S>],
    mut windows: Vec<Option<Vec<Sample>>>,
    view: &View,
    now: Instant,
    running: bool,
    epoch: Option<Instant>,
) -> (Vec<WatchTrace>, TimeAxis) {
    // A discarded series cannot extend the axis or offer a selectable
    // instant. Only accepted measurements contribute to the comparison.
    for (lane, window) in lanes.iter().zip(&mut windows) {
        if let Some(points) = window {
            let unit = points.iter().flatten().next().map(|p| p.unit);
            if points.iter().flatten().any(|point| {
                !point.value.is_finite()
                    || Some(point.unit) != unit
                    || lane.at.is_none_or(|at| point.observed_at > at || at > now)
                    || epoch.is_some_and(|origin| point.observed_at < origin)
            }) {
                *window = None;
            }
        }
    }
    let mut axis = TimeAxis::new(&windows, view, epoch);
    axis.pair = cursor_pair(lanes, &windows, view, axis.bounds.and_then(|b| b.selected));
    // An expanded trace may have fewer slots than the previous grid.
    // Keep an in-range position and close an out-of-range inspection before
    // building any labels or markers for the new viewport.
    let mut visible = *view;
    visible.update_limit(axis.steps);
    let view = &visible;
    let vertical = comparison_scales(lanes, &windows, view);
    let mut placed = Vec::<(f32, f32)>::new();
    let rows = lanes
        .iter()
        .zip(windows)
        .enumerate()
        .map(|(i, (lane, values))| {
            let target = if view.isolated == 0 {
                100.0 * (i + 1) as f64 / (lanes.len() + 1) as f64
            } else {
                50.0
            };
            let projection = Projection {
                bounds: axis.bounds.filter(|_| view.displays(i)),
                vertical: vertical.get(i).copied().flatten(),
                marker_slot: target,
            };
            let mut trace = row(lane, values.as_deref(), view, now, running, projection);
            if trace.has_marker {
                // Coincident single observations cannot carry two legible keys.
                // Each remains individually selectable from the named legend.
                if placed.iter().any(|&(x, y)| {
                    (x - trace.marker_x).abs() < 7.0 && (y - trace.marker_y).abs() < 15.0
                }) {
                    trace.has_marker = false;
                } else {
                    placed.push((trace.marker_x, trace.marker_y));
                }
            }
            trace
        })
        .collect();
    (rows, axis)
}

#[cfg(test)]
mod tests;
