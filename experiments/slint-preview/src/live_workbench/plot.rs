//! Projection of accepted, bounded histories. Only the displayed window
//! changes with the view controls. Raw observations stay in canonical units.
use super::{Lane, View};
use crate::{diagnostic_view, ReadingState, WatchTrace};
use obdium::live_history::{LiveHistory, LiveHistorySample};
use obdium::scalar::UnitPreferences;
use slint::{ModelRc, VecModel};
use std::fmt::Write;
use std::time::{Duration, Instant};

type Sample = Option<LiveHistorySample>;

#[derive(Debug)]
struct Stats {
    low: f64,
    high: f64,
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
        low,
        high,
        mean: sum / f64::from(count),
        count,
        bins,
    })
}

fn number(value: f64) -> String {
    if value == 0.0 {
        return "0".into();
    }
    // A small positive flow or a negative correction must never look like zero.
    if value.abs() < 0.001 || value.abs() >= 1e7 {
        return format!("{value:.3e}");
    }
    let text = format!("{value:.3}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

fn seconds(value: Duration) -> String {
    if value.is_zero() {
        "0".to_owned()
    } else {
        number(value.as_secs_f64())
    }
}

fn coordinates(p: &LiveHistorySample, stats: &Stats, start: Instant, span: Duration) -> (f64, f64) {
    let fraction = if span.is_zero() {
        0.5
    } else {
        p.observed_at.saturating_duration_since(start).as_secs_f64() / span.as_secs_f64()
    };
    let x = 2.0 + 96.0 * fraction;
    let y = if stats.high == stats.low {
        50.0
    } else {
        95.0 - 90.0 * ((f64::from(p.value) - stats.low) / (stats.high - stats.low))
    };
    (x, y)
}

// One time axis across sources. There is deliberately no shared numerical
// y axis for unrelated units. Isolated observations remain visible.
fn overlay(samples: &[Sample], stats: &Stats, start: Instant, span: Duration) -> String {
    let mut path = String::new();
    let mut connected = false;
    for (index, point) in samples.iter().enumerate() {
        let Some(p) = point else {
            connected = false;
            continue;
        };
        let (x, y) = coordinates(p, stats, start, span);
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

fn row<S>(
    lane: &Lane<S>,
    values: Option<&[Sample]>,
    view: &View,
    now: Instant,
    bounds: Option<(Instant, Duration)>,
    running: bool,
    marker_slot: f64,
) -> WatchTrace {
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
        result.value = number(f64::from(last.value)).into();
    }
    result.count = stats.count;
    result.gaps = points.iter().filter(|p| p.is_none()).count() as i32;
    result.span = seconds(
        last.observed_at
            .saturating_duration_since(first.observed_at),
    )
    .into();
    result.unit = last.unit.as_str().into();
    result.minimum = number(stats.low).into();
    result.maximum = number(stats.high).into();
    result.mean = number(stats.mean).into();
    if let Some(point) = points.iter().rev().nth(view.cursor).copied().flatten() {
        result.cursor = number(f64::from(point.value)).into();
        if view.mode == 2 && view.cursor > 0 {
            result.cursor_bin = 1 + bin_index(f64::from(point.value), stats.low, stats.high) as i32;
        }
        result.cursor_age = now
            .saturating_duration_since(point.observed_at)
            .as_secs()
            .to_string()
            .into();
    }
    if view.mode == 1 {
        if let Some((start, span)) = bounds {
            result.overlay = overlay(points, &stats, start, span).into();
            // The numbered key sits on an actual observation. Spread labels
            // along the time axis without inventing a point inside a gap.
            let mark = points
                .iter()
                .flatten()
                .map(|p| coordinates(p, &stats, start, span))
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
        let width = (stats.high - stats.low) / stats.bins.len() as f64;
        if stats.bins.len() > 1 {
            result.bin_width = number(width).into();
        }
        let mut edges = (0..stats.bins.len())
            .map(|i| slint::SharedString::from(number(stats.low + i as f64 * width)))
            .collect::<Vec<_>>();
        edges.push(result.maximum.clone());
        result.edges = ModelRc::new(VecModel::from(edges));
        result.peak = stats.bins.iter().copied().max().unwrap_or_default();
        result.bins = ModelRc::new(VecModel::from(stats.bins));
    } else if let Some(plot) =
        diagnostic_view::chart_slots(points.iter().map(|p| p.map(|s| s.value)))
    {
        result.commands = plot.commands.into();
        result.ticks = ModelRc::new(VecModel::from(
            plot.ticks.map(slint::SharedString::from).to_vec(),
        ));
    }
    result
}

pub(super) struct TimeAxis {
    pub span: String,
    pub ticks: ModelRc<slint::SharedString>,
}

impl TimeAxis {
    fn new(duration: Duration, offset: Option<Duration>) -> Self {
        let span = seconds(duration);
        let labels = if let Some(origin) = offset {
            // Keep the file clock as the origin when a filter or a shorter
            // window hides the first readings. Never print five equal ticks.
            let parts = match duration.as_nanos() {
                0 => 0,
                1..=3 => 1,
                _ => 4,
            };
            let mut labels = (0..=parts)
                .map(|i| {
                    let elapsed = origin + duration.mul_f64(f64::from(i) / f64::from(parts.max(1)));
                    let label = format!("{}.{:09}", elapsed.as_secs(), elapsed.subsec_nanos());
                    slint::SharedString::from(label.trim_end_matches('0').trim_end_matches('.'))
                })
                .collect::<Vec<_>>();
            if labels.iter().any(|label| label.len() > 10) && labels.len() > 2 {
                labels.remove(3);
                labels.remove(1);
            }
            labels
        } else {
            (0..=4)
                .map(|i| {
                    slint::SharedString::from(number(duration.as_secs_f64() * f64::from(i) / 4.0))
                })
                .collect::<Vec<_>>()
        };
        Self {
            span,
            ticks: ModelRc::new(VecModel::from(labels)),
        }
    }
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

// The file player supplies already displayed values on its own time base.
// It cannot construct a live history, even for an imported MAP/MAF value.
pub(super) fn project_windows<S>(
    lanes: &[Lane<S>],
    windows: Vec<Option<Vec<Sample>>>,
    view: &View,
    now: Instant,
    running: bool,
    epoch: Option<Instant>,
) -> (Vec<WatchTrace>, TimeAxis) {
    let mut times = windows
        .iter()
        .flatten()
        .flatten()
        .flatten()
        .map(|p| p.observed_at);
    let bounds = times.next().map(|first| {
        let (start, end) = times.fold((first, first), |(min, max), at| (min.min(at), max.max(at)));
        (start, end.saturating_duration_since(start))
    });
    let mut placed = Vec::<(f32, f32)>::new();
    let rows = lanes
        .iter()
        .zip(windows)
        .enumerate()
        .map(|(i, (lane, values))| {
            let target = 100.0 * (i + 1) as f64 / (lanes.len() + 1) as f64;
            let mut trace = row(lane, values.as_deref(), view, now, bounds, running, target);
            if trace.has_marker && (view.isolated == 0 || view.isolated == i + 1) {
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
    (
        rows,
        TimeAxis::new(
            bounds.map_or(Duration::ZERO, |(_, span)| span),
            epoch.and_then(|origin| {
                bounds.map(|(start, _)| start.saturating_duration_since(origin))
            }),
        ),
    )
}

#[cfg(test)]
mod tests;
