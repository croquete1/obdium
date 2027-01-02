use super::super::history::{Frame, Reading};
use super::{CustomPidMonitor, Entry, Selection};
use crate::diagnostic_view::{custom_equivalent, source_text};
use crate::trace_geometry::{fraction, label, line, ordinate, position, ticks};
use crate::{
    CustomBucket, CustomCursor, CustomCurve, CustomLine, CustomPoint, CustomReadingKind,
    ObservationGap,
};
use obdium::custom_pid::CustomPidMode;
use obdium::pid_support::EcuSource;
use obdium::scalar::UnitPreferences;
use slint::{ModelRc, SharedString, VecModel};
use std::time::{Duration, Instant};

// A cursor move or the age clock must not rebuild paths and combo boxes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::custom_pid_monitor) struct Key {
    id: u64,
    zoom: Option<(Instant, Instant)>,
    source: Option<EcuSource>,
    second: Option<EcuSource>,
    at: Instant,
    units: UnitPreferences,
    definitions: u32,
    next_id: u64,
    count: usize,
}

impl Key {
    pub(super) fn new(monitor: &CustomPidMonitor, selected: Selection, at: Instant) -> Self {
        let definitions = monitor.entries.iter().fold(0u32, |mask, entry| {
            (mask << 1) | u32::from(entry.has_history())
        });
        Self {
            id: selected.id,
            zoom: selected.zoom,
            source: selected.source,
            second: selected.second,
            at,
            units: monitor.preferences,
            definitions,
            next_id: monitor.next_id,
            count: monitor.entries.len(),
        }
    }
}

fn model<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(items))
}

fn number(value: f64) -> SharedString {
    if value == 0.0 {
        return "0".into();
    }
    if !(0.001..1e9).contains(&value.abs()) {
        return format!("{value:e}").into();
    }
    value.to_string().into()
}

#[derive(Clone, Copy)]
struct Scale {
    low: f64,
    high: f64,
}

impl Scale {
    fn shared(frames: &[&Frame], selected: Selection) -> Option<Self> {
        frames
            .iter()
            .flat_map(|frame| {
                [selected.source, selected.second]
                    .into_iter()
                    .flatten()
                    .filter_map(|source| {
                        frame
                            .reading(Some(source))
                            .value()
                            .map(|sample| sample.value)
                    })
            })
            .map(|value| Self {
                low: value,
                high: value,
            })
            .reduce(|a, b| Self {
                low: a.low.min(b.low),
                high: a.high.max(b.high),
            })
    }

    fn ordinate(self, value: f64) -> f64 {
        ordinate(value, self.low, self.high)
    }
}

struct Axis {
    origin: Instant,
    start: Instant,
    span: Duration,
    scale: Option<Scale>,
}

impl Axis {
    fn x(&self, frame: &Frame) -> f64 {
        position(frame.at.saturating_duration_since(self.start), self.span)
    }

    fn time(&self, at: Instant) -> SharedString {
        label(at.saturating_duration_since(self.origin))
    }
}

fn point(reading: Reading, preferences: UnitPreferences, scale: Option<Scale>) -> CustomPoint {
    let mut point = CustomPoint::default();
    point.kind = match reading {
        Reading::Value(measurement) => {
            point.value = number(measurement.value);
            let (equivalent, unit) = custom_equivalent(measurement, preferences);
            point.equivalent = equivalent.into();
            point.equivalent_unit = unit.into();
            if let Some(scale) = scale {
                point.y = scale.ordinate(measurement.value) as f32;
            }
            CustomReadingKind::Value
        }
        Reading::Negative(code) => {
            point.code = format!("{code:02X}").into();
            CustomReadingKind::Negative
        }
        Reading::Missing => CustomReadingKind::Missing,
        Reading::NoEcuReply => CustomReadingKind::NoEcuReply,
        Reading::AdapterNoData => CustomReadingKind::AdapterNoData,
        Reading::Invalid => CustomReadingKind::Invalid,
        Reading::Outside => CustomReadingKind::Outside,
        Reading::Failed => CustomReadingKind::Failed,
    };
    point
}

const HISTOGRAM_BINS: usize = 5;

// Use the very same domain as the plot. A constant domain has one
// bucket, and the rightmost bucket includes the upper endpoint.
#[derive(Default)]
struct Distribution {
    buckets: [CustomBucket; HISTOGRAM_BINS],
    attempts: [Vec<i32>; HISTOGRAM_BINS],
    low: [f64; HISTOGRAM_BINS],
    high: [f64; HISTOGRAM_BINS],
}

impl Distribution {
    fn record(&mut self, value: f64, back: i32, scale: Scale) {
        let n = self.buckets.len();
        let index = if scale.low == scale.high {
            0
        } else {
            ((fraction(value, scale.low, scale.high) * n as f64) as usize).min(n - 1)
        };
        let bucket = &mut self.buckets[index];
        if bucket.count == 0 || value < self.low[index] {
            self.low[index] = value;
        }
        if bucket.count == 0 || value > self.high[index] {
            self.high[index] = value;
        }
        self.attempts[index].push(back);
        bucket.count += 1;
        bucket.back = back;
    }

    fn finish(self, scale: Scale) -> ModelRc<CustomBucket> {
        let n = if scale.low == scale.high {
            1
        } else {
            self.buckets.len()
        };
        model(
            self.buckets
                .into_iter()
                .take(n)
                .zip(self.attempts)
                .enumerate()
                .map(|(i, (mut bucket, attempts))| {
                    bucket.attempts = model(attempts);
                    if bucket.count > 0 {
                        bucket.low = number(self.low[i]);
                        bucket.high = number(self.high[i]);
                    }
                    bucket
                })
                .collect(),
        )
    }
}

#[derive(Default)]
struct Statistics {
    observations: Vec<(f64, i32)>,
    min: Option<f64>,
    max: Option<f64>,
    mean: f64,
    distribution: Distribution,
}

impl Statistics {
    fn record(&mut self, line: &mut CustomLine, value: f64, back: i32, scale: Scale) {
        self.distribution.record(value, back, scale);
        self.observations.push((value, back));
        line.valid += 1;
        let n = f64::from(line.valid);
        // Opposite signs can overflow the subtraction even for finite inputs.
        if self.mean.is_sign_negative() == value.is_sign_negative() {
            self.mean += (value - self.mean) / n;
        } else {
            self.mean = self.mean * ((n - 1.0) / n) + value / n;
        }
        if self.min.is_none_or(|old| value <= old) {
            self.min = Some(value);
            line.minimum = number(value);
            line.minimum_back = back;
        }
        if self.max.is_none_or(|old| value >= old) {
            self.max = Some(value);
            line.maximum = number(value);
            line.maximum_back = back;
        }
    }

    fn finish(self, line: &mut CustomLine, scale: Option<Scale>) {
        if let Some(scale) = scale.filter(|_| line.valid > 0) {
            line.buckets = self.distribution.finish(scale);
            if line.valid >= 4 {
                line.quartiles = model(
                    crate::trace_geometry::observed_quartiles(self.observations)
                        .map(|(value, back)| crate::CustomQuartile {
                            value: number(value),
                            back,
                            position: fraction(value, scale.low, scale.high) as f32,
                        })
                        .collect(),
                );
            }
            line.mean = if (0.001..1e9).contains(&self.mean.abs()) {
                format!("{:.3}", self.mean)
                    .trim_end_matches('0')
                    .trim_end_matches('.')
                    .into()
            } else {
                number(self.mean)
            };
        }
    }
}

fn trace(
    frames: &[&Frame],
    source: Option<EcuSource>,
    axis: &Axis,
    units: UnitPreferences,
) -> CustomLine {
    let mut points = Vec::with_capacity(frames.len());
    let mut path = Vec::with_capacity(frames.len());
    let mut stats = Statistics::default();
    let mut trace = CustomLine::default();
    if let Some(source) = source {
        trace.source = source_text(source).into();
    }
    for (index, frame) in frames.iter().enumerate() {
        let back = (frames.len() - index) as i32;
        let reading = frame.reading(source);
        let x = axis.x(frame);
        let mut sample = point(reading, units, axis.scale);
        sample.x = x as f32;
        sample.time = axis.time(frame.at);
        if let (Some(value), Some(scale)) = (reading.value(), axis.scale) {
            stats.record(&mut trace, value.value, back, scale);
            path.push(Some((x, scale.ordinate(value.value))));
        } else {
            // A marked column describes one attempt, not an interpolated duration.
            sample.band = band(frames, axis, index);
            path.push(None);
        }
        points.push(sample);
    }
    stats.finish(&mut trace, axis.scale);
    trace.commands = line(&path, |point| *point).into();
    trace.points = model(points);
    trace
}

fn band(frames: &[&Frame], axis: &Axis, i: usize) -> ObservationGap {
    let x = axis.x(frames[i]);
    let midpoint = |other: &&Frame| ((axis.x(other) + x) * 0.5) as f32;
    ObservationGap {
        left: i
            .checked_sub(1)
            .and_then(|j| frames.get(j))
            .map_or(0.0, midpoint),
        right: frames.get(i + 1).map_or(100.0, midpoint),
        ..Default::default()
    }
}

// Pair by request, never by display text, sample order within a response,
// or proximity in time. Keep the definition's unit (including temperature).
fn differences(
    frames: &[&Frame],
    selected: Selection,
    axis: &Axis,
) -> (CustomLine, SharedString, i32) {
    let Some(second) = selected.second else {
        return Default::default();
    };
    let values: Vec<_> = frames
        .iter()
        .map(|frame| {
            let a = frame.reading(selected.source).value()?;
            let b = frame.reading(Some(second)).value()?;
            let delta = a.value - b.value;
            delta.is_finite().then_some(delta)
        })
        .collect();
    let mut limit = 0.0_f64;
    let mut peak = 0;
    for (i, value) in values.iter().enumerate() {
        if let Some(value) = value.filter(|v| v.abs() >= limit) {
            limit = value.abs();
            peak = (values.len() - i) as i32;
        }
    }
    let scale = Scale {
        low: -limit,
        high: limit,
    };
    let mut series = CustomLine::default();
    let mut stats = Statistics::default();
    let mut points = Vec::with_capacity(values.len());
    for (i, (frame, value)) in frames.iter().zip(values).enumerate() {
        let x = axis.x(frame) as f32;
        let mut sample = CustomPoint {
            x,
            time: axis.time(frame.at),
            ..Default::default()
        };
        if let Some(delta) = value {
            sample.kind = CustomReadingKind::Value;
            sample.value = number(delta);
            sample.y = ordinate(delta, -limit, limit) as f32;
            stats.record(&mut series, delta, (frames.len() - i) as i32, scale);
        } else {
            sample.kind = CustomReadingKind::Missing;
            sample.band = band(frames, axis, i);
        }
        points.push(sample);
    }
    stats.finish(&mut series, Some(scale));
    series.points = model(points);
    (series, number(limit), peak)
}

pub(super) fn curve(monitor: &CustomPidMonitor, entry: &Entry, selected: Selection) -> CustomCurve {
    let frames = selected.frames(entry);
    let (Some(first), Some(last)) = (frames.first(), frames.last()) else {
        return CustomCurve::default();
    };
    let axis = Axis {
        origin: entry.history.origin.unwrap_or(first.at),
        start: first.at,
        span: last.at.saturating_duration_since(first.at),
        scale: Scale::shared(&frames, selected),
    };
    let definitions: Vec<_> = monitor.entries.iter().filter(|e| e.has_history()).collect();
    let sources = selected.sources(entry);
    let alternative: Vec<_> = sources
        .iter()
        .copied()
        .filter(|source| Some(*source) != selected.source)
        .collect();
    let lookup = |items: &[EcuSource], key| {
        items
            .iter()
            .position(|source| Some(*source) == key)
            .map_or(-1, |i| i as i32)
    };
    let labels = |items: &[EcuSource]| {
        model(
            items
                .iter()
                .map(|source| source_text(*source).into())
                .collect::<Vec<SharedString>>(),
        )
    };
    let identity = match entry.definition.mode() {
        CustomPidMode::Mode01 => format!("01 {:02X}", entry.definition.identifier()),
        CustomPidMode::Mode22 => format!("22 {:04X}", entry.definition.identifier()),
    };
    let (difference, limit, peak) = differences(&frames, selected, &axis);
    CustomCurve {
        difference,
        limit,
        peak,
        definitions: model(
            definitions
                .iter()
                .map(|e| e.definition.name().into())
                .collect(),
        ),
        definition_index: definitions
            .iter()
            .position(|e| e.id == selected.id)
            .map_or(-1, |i| i as i32),
        sources: labels(&sources),
        alternatives: labels(&alternative),
        source_index: lookup(&sources, selected.source),
        second_index: lookup(&alternative, selected.second),
        identifier: identity.into(),
        unit: entry.definition.unit_label().into(),
        primary: trace(&frames, selected.source, &axis, monitor.preferences),
        peer: selected
            .second
            .map(|source| trace(&frames, Some(source), &axis, monitor.preferences))
            .unwrap_or_default(),
        positions: model(frames.iter().map(|frame| axis.x(frame) as f32).collect()),
        start: axis.time(first.at),
        end: axis.time(last.at),
        ticks: ticks(first.at.saturating_duration_since(axis.origin), axis.span),
        low: axis
            .scale
            .map(|scale| number(scale.low))
            .unwrap_or_default(),
        high: axis
            .scale
            .map(|scale| number(scale.high))
            .unwrap_or_default(),
    }
}

fn change(start: &Frame, end: &Frame, source: Option<EcuSource>) -> SharedString {
    let (Some(a), Some(b)) = (start.reading(source).value(), end.reading(source).value()) else {
        return SharedString::default();
    };
    let delta = b.value - a.value;
    if delta.is_finite() {
        number(delta)
    } else {
        SharedString::default()
    }
}

pub(super) fn cursor(entry: &Entry, selected: Selection) -> CustomCursor {
    let all = &entry.history.frames;
    let window = selected.window(entry);
    let expired_window = selected.zoom.is_some() && window.is_none();
    let range = window.map_or(0..all.len(), |r| *r.start()..*r.end() + 1);
    let frames = || all.range(range.clone());
    let index = selected.pinned.map_or_else(
        || range.len().checked_sub(1),
        |at| frames().position(|frame| frame.at == at),
    );
    let expired = selected.pinned.is_some() && index.is_none();
    let index = index.unwrap_or_default();
    let mut cursor = CustomCursor {
        following: selected.pinned.is_none(),
        zoomed: selected.zoom.is_some(),
        zoom_expired: expired_window,
        retained: all.len() as i32,
        expired,
        back: (range.len() - index) as i32,
        ..Default::default()
    };
    if let Some(at) = selected.reference {
        if let Some((i, start)) = frames().enumerate().find(|(_, f)| f.at == at) {
            cursor.reference_back = (range.len() - i) as i32;
            if let Some(end) = all.get(range.start + index).filter(|_| !expired) {
                cursor.elapsed = if end.at < at {
                    format!("-{}", label(at.duration_since(end.at))).into()
                } else {
                    label(end.at.duration_since(at))
                };
                cursor.primary_change = change(start, end, selected.source);
                if selected.second.is_some() {
                    cursor.peer_change = change(start, end, selected.second);
                }
            }
        } else {
            cursor.reference_expired = true;
        }
    }
    for (i, frame) in frames().enumerate() {
        let back = (range.len() - i) as i32;
        let complete = frame.reading(selected.source).value().is_some()
            && selected
                .second
                .is_none_or(|peer| frame.reading(Some(peer)).value().is_some());
        if complete {
            if i < index {
                cursor.previous_reading = back;
            } else if i > index && cursor.next_reading == 0 {
                cursor.next_reading = back;
            }
            continue;
        }
        cursor.gaps += 1;
        cursor.last_gap = back;
        if i == index {
            cursor.gap_number = cursor.gaps;
        } else if i < index {
            cursor.previous_gap = back;
        } else if cursor.next_gap == 0 {
            cursor.next_gap = back;
        }
    }
    cursor
}
