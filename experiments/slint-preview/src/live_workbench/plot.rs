//! Projection of accepted, bounded histories. Only the displayed window
//! changes with the view controls. Raw observations stay in canonical units.
pub(super) mod axis;
mod interval;
mod paired;

use super::{Lane, View};
use crate::{diagnostic_view, ObservationGap, ReadingState, TraceSymbol, WatchTrace};
use obdium::live_history::{LiveHistory, LiveHistorySample};
use obdium::scalar::UnitPreferences;
use slint::{ModelRc, VecModel};
use std::fmt::Write;
use std::time::{Duration, Instant};

type Sample = Option<LiveHistorySample>;
const BIN_COUNT: usize = 6;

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
        (self.high - self.low) / BIN_COUNT as f64
    }

    fn label(self, value: f64) -> String {
        diagnostic_view::chart_label(value, self.step())
    }
}

#[derive(Debug)]
struct Stats {
    measured: Scale,
    minimum_at: Instant,
    maximum_at: Instant,
    mean: f64,
    count: i32,
}

fn bin_index(value: f64, low: f64, high: f64) -> usize {
    if low == high {
        0
    } else {
        (((value - low) / (high - low) * BIN_COUNT as f64) as usize).min(BIN_COUNT - 1)
    }
}

fn statistics(points: &[Sample]) -> Option<Stats> {
    summarize(points.iter().flatten())
}

fn summarize<'a>(mut samples: impl Iterator<Item = &'a LiveHistorySample>) -> Option<Stats> {
    let first = samples.next().filter(|p| p.value.is_finite())?;
    let (mut minimum, mut maximum) = (first, first);
    let mut sum = f64::from(first.value);
    let mut count = 1;
    // The projected history is ordered. On equal extrema retain the
    // latest observation in the selection, independent of cursor direction.
    for sample in samples {
        if !sample.value.is_finite() {
            return None;
        }
        if sample.value <= minimum.value {
            minimum = sample;
        }
        if sample.value >= maximum.value {
            maximum = sample;
        }
        sum += f64::from(sample.value);
        count += 1;
    }
    Some(Stats {
        measured: Scale {
            low: f64::from(minimum.value),
            high: f64::from(maximum.value),
        },
        minimum_at: minimum.observed_at,
        maximum_at: maximum.observed_at,
        mean: sum / f64::from(count),
        count,
    })
}

// Positions run oldest to newest, while the panel cursor counts back
// from the newest slot. Keep gaps in that offset but out of the mean.
fn panel_distribution(
    trace: &mut WatchTrace,
    points: &[Sample],
    heights: &[Option<f32>],
    mean: f64,
) {
    // The scan runs newest first. Equal values and gaps break both runs.
    // Keep the most recent run on ties and use the oldest slot as target.
    let (mut above, mut below) = (0, 0);
    let mut distance = 0.;
    let mut sum_y = 0.;
    for (offset, (sample, height)) in points.iter().zip(heights).rev().enumerate() {
        let (Some(sample), Some(y)) = (sample, height) else {
            (above, below) = (0, 0);
            continue;
        };
        sum_y += f64::from(*y);
        let delta = f64::from(sample.value) - mean;
        trace.above += i32::from(delta > 0.);
        trace.below += i32::from(delta < 0.);
        above = if delta > 0. { above + 1 } else { 0 };
        below = if delta < 0. { below + 1 } else { 0 };
        if above > trace.above_run {
            trace.above_run = above;
            trace.above_start = offset as i32;
        }
        if below > trace.below_run {
            trace.below_run = below;
            trace.below_start = offset as i32;
        }
        if delta.abs() > distance {
            distance = delta.abs();
            trace.deviation_offset = offset as i32;
            trace.deviation = number(delta).into();
        }
    }
    // The panel scale is affine, so the average projected height
    // stays aligned with the actual series, including its padding.
    trace.mean_y = (sum_y / f64::from(trace.count.max(1))) as f32;
}

fn histogram_position(value: f64, scale: Scale) -> f64 {
    if scale.low == scale.high {
        50.
    } else {
        100. * (value - scale.low) / (scale.high - scale.low)
    }
}

// Nearest rank keeps every target on an actual observation. Equal values
// always jump to the newest occurrence, even across a gap.
fn percentiles(
    points: &[Sample],
    scale: Scale,
    heights: Option<&[Option<f32>]>,
) -> ModelRc<crate::Percentile> {
    let ranked = points
        .iter()
        .rev()
        .enumerate()
        .filter_map(|(offset, sample)| sample.map(|s| (f64::from(s.value), offset)))
        .collect::<Vec<_>>();
    let marks = crate::trace_geometry::observed_quartiles(ranked)
        .filter_map(|(value, offset)| {
            Some(crate::Percentile {
                value: scale.label(value).into(),
                position: match heights {
                    Some(y) => (*y.iter().rev().nth(offset)?)?,
                    None => histogram_position(value, scale) as f32,
                },
                offset: offset as i32,
            })
        })
        .collect::<Vec<_>>();
    ModelRc::new(VecModel::from(marks))
}

// Count and select from the same unrounded observations. Offset zero is
// the most recent slot. Missing slots count for time, never for a bar.
// A missing observation invalidates both neighbouring changes. Preserve
// the slot so a chart never joins measurements across a lost response.
fn adjacent_changes(
    points: &[Sample],
) -> impl DoubleEndedIterator<Item = Option<(f64, Duration)>> + '_ {
    points.windows(2).map(|pair| {
        let [Some(before), Some(after)] = pair else {
            return None;
        };
        Some((
            f64::from(after.value) - f64::from(before.value),
            after
                .observed_at
                .saturating_duration_since(before.observed_at),
        ))
    })
}

pub(super) struct PeakChange {
    pub(super) index: usize,
    pub(super) delta: f64,
    pub(super) elapsed: Duration,
}

// Use the last equal maximum, including flat pairs. A missing pair is
// never a zero delta and cannot win a tie.
pub(super) fn peak_change(points: &[Sample]) -> Option<PeakChange> {
    adjacent_changes(points)
        .enumerate()
        .filter_map(|(index, pair)| {
            pair.map(|(delta, elapsed)| PeakChange {
                index,
                delta,
                elapsed,
            })
        })
        .max_by(|a, b| a.delta.abs().total_cmp(&b.delta.abs()))
}

// Keep one column per original interval. The validity mask remains
// separate so a missing response never paints a flat reading.
pub(super) fn export_changes(points: &[Sample]) -> Option<(PeakChange, Vec<f32>)> {
    let peak = peak_change(points)?;
    let scale = peak.delta.abs();
    let levels = adjacent_changes(points)
        .map(|pair| match pair {
            Some((delta, _)) if scale > 0. => (delta / scale) as f32,
            _ => 0.,
        })
        .collect();
    Some((peak, levels))
}

pub(super) fn export_peak(row: &mut WatchTrace, peak: PeakChange) {
    row.export_pair = (peak.index + 1) as i32;
    row.export_delta = number(peak.delta).into();
    row.export_elapsed = seconds(peak.elapsed).into();
}

fn card_changes(
    card: &mut crate::DashboardCard,
    points: &[Sample],
    held_language: Option<i32>,
    origin: Instant,
    change: Option<&PeakChange>,
    peak: f64,
) {
    let Some(change) = change else {
        return;
    };
    card.peak_delta = number(change.delta).into();
    card.peak_back = (points.len() - 1 - change.index) as i32;
    let mut rise = 0.;
    let mut fall = 0.;
    let bars = adjacent_changes(points)
        .zip(points.windows(2))
        .enumerate()
        .map(|(index, (pair, samples))| {
            let (Some((delta, elapsed)), [Some(before), Some(after)]) = (pair, samples) else {
                return crate::CardChange::default();
            };
            card.rises += i32::from(delta > 0.);
            card.falls += i32::from(delta < 0.);
            card.unchanged += i32::from(delta == 0.);
            // The held window is immutable. Use the newest equal peak and
            // keep the same reverse positions as the chart inspector.
            let back = (points.len() - 1 - index) as i32;
            if delta > 0. && delta >= rise {
                rise = delta;
                card.rise_back = back;
            }
            if delta < 0. && delta <= fall {
                fall = delta;
                card.fall_back = back;
            }
            // Avoid formatting every interval on a running, unheld card.
            let (detail, interval) = held_language
                .map(|language| {
                    let label = |value| crate::localize_measurement(number(value).into(), language);
                    let instant = |point: &LiveHistorySample| {
                        crate::localize_measurement(
                            axis::label(point.observed_at.saturating_duration_since(origin)),
                            language,
                        )
                    };
                    let detail = format!(
                        "{} → {} {} · Δ {} · {} s",
                        label(f64::from(before.value)),
                        label(f64::from(after.value)),
                        card.unit,
                        label(delta),
                        label(elapsed.as_secs_f64())
                    );
                    (
                        detail.into(),
                        format!("{}–{}", instant(before), instant(after)).into(),
                    )
                })
                .unwrap_or_default();
            crate::CardChange {
                detail,
                interval,
                paired: true,
                level: if peak == 0. {
                    0.
                } else {
                    (delta / peak) as f32
                },
            }
        })
        .collect::<Vec<_>>();
    if card.rises + card.falls + card.unchanged > 0 {
        card.change_scale = number(peak).into();
        card.changes = ModelRc::new(VecModel::from(bars));
    }
}

fn histogram(trace: &mut WatchTrace, points: &[Sample], scale: Scale, view: &View) {
    let cursor = view.cursor;
    let count = if scale.high == scale.low {
        1
    } else {
        BIN_COUNT
    };
    // Same reverse offsets as the cursor. Zero denotes a missing reply.
    // Reverse iteration gives the newest pair precedence on equal changes.
    let mut largest = 0.;
    let (mut rise, mut fall) = (0., 0.);
    let mut changes = vec![0.; points.len()];
    for (back, pair) in adjacent_changes(points).rev().enumerate() {
        let Some((change, elapsed)) = pair else {
            continue;
        };
        changes[back] = change;
        trace.rises += i32::from(change > 0.);
        trace.falls += i32::from(change < 0.);
        trace.unchanged += i32::from(change == 0.);
        if back == cursor {
            trace.cursor_change = number(change).into();
            trace.cursor_elapsed = seconds(elapsed).into();
        }
        if change > rise {
            rise = change;
            trace.rise_start = back as i32 + 1;
        } else if change < fall {
            fall = change;
            trace.fall_start = back as i32 + 1;
        }
        if change.abs() > largest {
            largest = change.abs();
            trace.change_start = back as i32 + 1;
            trace.change_value = number(change).into();
            trace.change_seconds = seconds(elapsed).into();
        }
    }
    // Adjacent valid bins determine availability. The numeric level alone
    // must never turn a gap or the first observation into a zero change.
    trace.rise_value = number(rise).into();
    trace.fall_value = number(fall).into();
    trace.change_scale = number(largest).into();
    trace.change_levels = ModelRc::new(VecModel::from(
        changes
            .into_iter()
            .map(|value| {
                if largest > 0. {
                    (value / largest) as f32
                } else {
                    0.
                }
            })
            .collect::<Vec<_>>(),
    ));
    let mut order = vec![0; points.len()];
    let mut levels = vec![0_f32; points.len()];
    let mut path = String::new();
    let mut connected = false;
    let mut bins = vec![0; count];
    let mut targets = vec![-1; count];
    let mut seek_older = trace.cursor_bin;
    let mut marks = String::new();
    for (back, sample) in points.iter().rev().enumerate() {
        let Some(sample) = sample else {
            connected = false;
            continue;
        };
        let bin = bin_index(f64::from(sample.value), scale.low, scale.high);
        order[back] = bin as i32 + 1;
        bins[bin] += 1;
        // A rug shares the continuous horizontal scale with the bin edges.
        // Tied measurements coincide. Only bar heights count repetitions.
        let position = histogram_position(f64::from(sample.value), scale);
        let _ = write!(marks, "M {position:.3} 0 V 10 ");
        // Align with the hit area of each slot. This axis is read order,
        // not elapsed time. Gaps start a new subpath, including at zero.
        levels[back] = position as f32;
        let x = 100. - (back as f64 + 0.5) * 100. / points.len() as f64;
        let op = if connected { 'L' } else { 'M' };
        let _ = write!(path, "{op} {x:.3} {:.3} ", 100. - position);
        connected = true;
        if back == cursor && trace.cursor_bin == bin as i32 + 1 {
            // Repeated clicks go backwards from the newest reading in this bar.
            trace.bin_visit = bins[bin];
            trace.bin_position = position as f32;
        }
        // First activation (or wrap) selects the newest observation.
        // Another activation in the same interval steps back exactly once.
        if seek_older == bin as i32 + 1 && back > cursor {
            targets[bin] = back as i32;
            seek_older = 0;
        } else if targets[bin] < 0 {
            targets[bin] = back as i32;
        }
    }

    // One keyboard stop per chart, in order of occupied intervals only.
    let occupied: Vec<i32> = (0..count)
        .filter(|&i| bins[i] > 0)
        .map(|i| i as i32)
        .collect();
    trace.cursor_rank = occupied
        .iter()
        .position(|i| i + 1 == trace.cursor_bin)
        .map_or(0, |i| i as i32 + 1);
    trace.occupied_bins = ModelRc::new(VecModel::from(occupied));
    trace.bin_targets = ModelRc::new(VecModel::from(targets));
    let width = (scale.high - scale.low) / count as f64;
    if count > 1 {
        trace.bin_width = number(width).into();
    }
    let mut edges = (0..count)
        .map(|i| slint::SharedString::from(scale.label(scale.low + i as f64 * width)))
        .collect::<Vec<_>>();
    edges.push(trace.maximum.clone());
    trace.edges = ModelRc::new(VecModel::from(edges));
    trace.percentiles = percentiles(points, scale, None);
    trace.sample_marks = marks.into();
    trace.peak = bins.iter().copied().max().unwrap_or_default();
    // Accumulate the same bins used by navigation. An empty interval is a
    // plateau, while a missing observation contributes to neither count.
    let mut total = 0;
    let cumulative = bins
        .iter()
        .map(|count| {
            total += count;
            total
        })
        .collect::<Vec<i32>>();
    trace.cumulative = ModelRc::new(VecModel::from(cumulative));
    // Most recent run wins a tie. Missing slots split runs, including
    // repeated visits to the same interval on either side of a gap.
    let mut offset = 0;
    let mut newest_gap = None;
    let mut older_gap = None;
    for run in order.chunk_by(|a, b| a == b) {
        if run[0] == 0 {
            let end = offset + run.len() as i32;
            trace.gap_runs += 1;
            newest_gap.get_or_insert(offset);
            if view.inspecting() {
                if (offset as usize..end as usize).contains(&cursor) {
                    trace.gap_offset = offset;
                    trace.gap_length = end - offset;
                    // A marker may stand for several failed requests. Only
                    // timestamped neighbours can bound the observation interval.
                    let start = points.len() - end as usize;
                    let before = start.checked_sub(1).and_then(|i| points[i]);
                    let after = points.get(start + run.len()).copied().flatten();
                    if let (Some(a), Some(b)) = (before, after) {
                        if b.observed_at > a.observed_at {
                            trace.gap_elapsed =
                                seconds(b.observed_at.duration_since(a.observed_at)).into();
                        }
                    }
                } else if offset as usize > cursor {
                    older_gap.get_or_insert(offset);
                }
            }
        } else if run.len() > 1 && run.len() as i32 > trace.streak_count {
            trace.streak_count = run.len() as i32;
            trace.streak_end = offset;
        }
        offset += run.len() as i32;
    }
    // Visit each interruption once, newest to oldest, wrapping at the edge.
    trace.next_gap = older_gap.or(newest_gap).unwrap_or(-1);
    if trace.change_start > 0 {
        let start = trace.change_start as usize;
        let slot = 100. / levels.len() as f64;
        let x = 100. - (start as f64 + 0.5) * slot;
        trace.change_path = format!(
            "M {x:.3} {:.3} L {:.3} {:.3}",
            100. - levels[start],
            x + slot,
            100. - levels[start - 1]
        )
        .into();
    }
    trace.order_levels = ModelRc::new(VecModel::from(levels));
    trace.order_path = path.into();
    trace.bin_history = ModelRc::new(VecModel::from(order));
    trace.bins = ModelRc::new(VecModel::from(bins));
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
    (x, vertical_position(f64::from(p.value), scale))
}

fn vertical_position(value: f64, scale: Scale) -> f64 {
    crate::trace_geometry::ordinate(value, scale.low, scale.high)
}

// One time axis across sources. There is deliberately no shared numerical
// y axis for unrelated units. Isolated observations remain visible.
fn overlay(samples: &[Sample], scale: Scale, start: Instant, span: Duration) -> String {
    crate::trace_geometry::line(samples, |p| coordinates(p, scale, start, span))
}

// Alternate time slots so coincident traces retain both identities.
// Empty slots stay empty. Symbols are always plotted at real sample coordinates.
fn comparison_symbols(
    points: &[Sample],
    scale: Scale,
    start: Instant,
    span: Duration,
    lane: usize,
) -> ModelRc<TraceSymbol> {
    const SLOTS: usize = 12;
    const SLOT_WIDTH: f64 = 96.0 / SLOTS as f64;
    let mut slots: [Option<(f64, f64)>; SLOTS] = [None; SLOTS];
    for point in points.iter().flatten() {
        let (x, y) = coordinates(point, scale, start, span);
        let slot = (((x - 2.) / SLOT_WIDTH) as usize).min(SLOTS - 1);
        if slot % 2 != lane {
            continue;
        }
        let centre = 2. + (slot as f64 + 0.5) * SLOT_WIDTH;
        if slots[slot].is_none_or(|(old, _)| (x - centre).abs() < (old - centre).abs()) {
            slots[slot] = Some((x, y));
        }
    }
    let symbols = slots
        .into_iter()
        .flatten()
        .map(|(x, y)| TraceSymbol {
            x: x as f32,
            y: y as f32,
        })
        .collect::<Vec<_>>();
    ModelRc::new(VecModel::from(symbols))
}

// A missing response has no timestamp. Only mark an interval if both
// neighbouring readings exist on the displayed time axis.
fn observation_marks(
    points: &[Sample],
    bounds: Bounds,
    trace: &mut WatchTrace,
    mut detail: Option<interval::Detail>,
) {
    let start = bounds.start;
    let span = bounds.duration;
    let selected = bounds.selection();
    let mut bands = Vec::new();
    let mut previous: Option<Instant> = None;
    let mut interrupted = false;
    for sample in points {
        let Some(point) = sample else {
            interrupted = true;
            continue;
        };
        let at = point.observed_at;
        if let Some(before) = previous.filter(|&before| interrupted && before < at) {
            // Gap markers do not carry a timestamp. Count the distinct open
            // bands intersecting the selection, never invent a failure time
            // or count one missing sample for every other ECU's reading.
            if selected.is_some_and(|(from, to)| before < to && at > from) {
                trace.selection.gaps += 1;
                if let Some(chart) = detail.as_mut() {
                    chart.gap(before, at);
                }
            }
            let left = axis::horizontal(before, start, span) as f32;
            let right = axis::horizontal(at, start, span) as f32;
            if left < right {
                bands.push(ObservationGap {
                    left,
                    right,
                    elapsed: seconds(at.duration_since(before)).into(),
                });
            }
        }
        if let Some(chart) = detail.as_mut() {
            chart.observe(point);
        }
        interrupted = false;
        previous = Some(at);
    }
    trace.breaks = ModelRc::new(VecModel::from(bands));
    if let Some(chart) = detail {
        chart.finish(trace);
    }
}

// Shade the distance to the sample mean on the same axis as the trace.
// A crossing only splits the drawn segment. It is not a new observation.
fn shade_deviations(
    trace: &mut WatchTrace,
    points: &[Sample],
    scale: Scale,
    mean: f64,
    start: Instant,
    span: Duration,
) {
    if scale.low >= scale.high || span.is_zero() {
        return;
    }
    let baseline = 95. - 90. * (mean - scale.low) / (scale.high - scale.low);
    trace.mean_y = baseline as f32;
    let mut above = String::new();
    let mut below = String::new();
    let mut shade = |x1: f64, y1: f64, x2: f64, y2: f64| {
        if x1 >= x2 || (y1 == baseline && y2 == baseline) {
            return;
        }
        let path = if y1 < baseline || y2 < baseline {
            &mut above
        } else {
            &mut below
        };
        let _ = write!(
            path,
            "M{x1:.3} {baseline:.3} L{x1:.3} {y1:.3} L{x2:.3} {y2:.3} L{x2:.3} {baseline:.3} Z "
        );
    };
    for pair in points.windows(2) {
        let (Some(a), Some(b)) = (&pair[0], &pair[1]) else {
            continue;
        };
        let (x1, y1) = coordinates(a, scale, start, span);
        let (x2, y2) = coordinates(b, scale, start, span);
        if (y1 - baseline) * (y2 - baseline) < 0. {
            let crossing = x1 + (x2 - x1) * (baseline - y1) / (y2 - y1);
            shade(x1, y1, crossing, baseline);
            shade(crossing, baseline, x2, y2);
        } else {
            shade(x1, y1, x2, y2);
        }
    }
    trace.above_area = above.into();
    trace.below_area = below.into();
}

pub(super) fn window(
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

// Only jump to an unambiguous observation of the exact extremum. Equal
// values prefer the newest instant, never a rounded display label.
fn extreme_offset(points: &[Sample], times: &[Instant], value: f64) -> i32 {
    let Some(at) = points
        .iter()
        .flatten()
        .filter(|p| f64::from(p.value) == value)
        .map(|p| p.observed_at)
        .max()
    else {
        return 0;
    };
    if !matches!(
        paired::Observation::at(points, at),
        paired::Observation::Unique(_)
    ) {
        return 0;
    }
    times
        .binary_search(&at)
        .map_or(0, |index| (times.len() - index) as i32)
}

struct Projection<'a> {
    times: &'a [Instant],
    bounds: Option<Bounds>,
    vertical: Option<Scale>,
    marker_slot: f64,
    pair_lane: Option<usize>,
    single_trace: bool,
    inspect_interval: bool,
}

// Inspect the exact same lane at both instants. A gap in one trace
// cannot borrow a nearby observation from another trace or ECU.
fn project_pin(
    result: &mut WatchTrace,
    points: &[Sample],
    cursor: Sample,
    measured: Scale,
    vertical: Scale,
    scale: Bounds,
) {
    let Some(at) = scale.pinned else { return };
    match paired::Observation::at(points, at) {
        paired::Observation::Unique(sample) => {
            result.pinned = measured.label(f64::from(sample.value)).into();
            result.pinned_y = coordinates(&sample, vertical, scale.start, scale.duration).1 as f32;
            if let Some(point) = cursor {
                result.time_delta = number(f64::from(point.value) - f64::from(sample.value)).into();
            }
        }
        paired::Observation::Ambiguous => result.pin_ambiguous = true,
        paired::Observation::Missing => {}
    }
}

fn reading<S>(
    lane: &Lane<S>,
    values: Option<&[Sample]>,
    now: Instant,
    running: bool,
    bounds: Option<Bounds>,
) -> (WatchTrace, Option<Stats>) {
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
        return (result, None);
    };
    let Some(last) = points.iter().rev().flatten().next() else {
        if lane.at.is_some() {
            result.status = ReadingState::Missing;
        }
        return (result, None);
    };
    let Some(stats) = statistics(points) else {
        result.status = ReadingState::Invalid;
        return (result, None);
    };
    let measured = stats.measured;
    let Some(first) = points.iter().flatten().next() else {
        return (result, None);
    };
    let Some(age) = now.checked_duration_since(last.observed_at) else {
        result.status = ReadingState::Invalid;
        return (result, None);
    };
    if lane.at.is_none_or(|at| at < last.observed_at || at > now) {
        result.status = ReadingState::Invalid;
        return (result, None);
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
    result.gaps = points.len() as i32 - result.count;
    result.span = seconds(
        last.observed_at
            .saturating_duration_since(first.observed_at),
    )
    .into();
    result.unit = last.unit.as_str().into();
    result.minimum = measured.label(measured.low).into();
    result.maximum = measured.label(measured.high).into();
    result.mean = measured.label(stats.mean).into();
    (result, Some(stats))
}

// Only project the visible cards. Use the same reading and validity rules
// as the full trace without calculating its cursors, percentiles or histogram.
fn held_readings(
    card: &mut crate::DashboardCard,
    points: &[Sample],
    bounds: Bounds,
    scale: Scale,
    measured: Scale,
    language: i32,
) {
    let origin = bounds.file_origin.unwrap_or(bounds.start);
    let local = |text| crate::localize_measurement(text, language);
    let time = |at: Instant| local(axis::label(at.saturating_duration_since(origin)));
    let mut marks = Vec::with_capacity(points.len());
    let mut previous = None;
    let mut missing = false;
    let mut high = 0;
    let mut low = 0;
    let gap = |before, after| {
        let left = axis::horizontal(before, bounds.start, bounds.duration) as f32;
        let right = axis::horizontal(after, bounds.start, bounds.duration) as f32;
        crate::IntervalMark {
            gap: true,
            time: time(before),
            until: time(after),
            band: ObservationGap {
                left,
                right,
                ..Default::default()
            },
            x: (left + right) / 2.,
            ..Default::default()
        }
    };
    for sample in points {
        let Some(point) = sample else {
            missing = true;
            continue;
        };
        if let Some(before) = previous.filter(|_| missing) {
            marks.push(gap(before, point.observed_at));
        }
        let (x, y) = coordinates(point, scale, bounds.start, bounds.duration);
        let value = f64::from(point.value);
        if value == measured.high {
            high = marks.len();
        }
        if value == measured.low {
            low = marks.len();
        }
        marks.push(crate::IntervalMark {
            x: x as f32,
            y: y as f32,
            reading: local(number(value).into()),
            time: time(point.observed_at),
            ..Default::default()
        });
        previous = Some(point.observed_at);
        missing = false;
    }
    // A final unanswered request has a known right boundary, but no value.
    if let Some(before) = previous.filter(|_| missing || card.status == ReadingState::Missing) {
        marks.push(gap(before, bounds.start + bounds.duration));
    }
    card.high_back = (marks.len() - high) as i32;
    card.low_back = (marks.len() - low) as i32;
    card.readings = ModelRc::new(VecModel::from(marks));
}

#[derive(Default)]
pub(super) struct CardDraft {
    pub(super) card: crate::DashboardCard,
    peak: Option<PeakChange>,
    points: Option<Vec<Sample>>,
    stats: Option<Stats>,
    end: Option<Instant>,
    file_origin: Option<Instant>,
    held_language: Option<i32>,
}

pub(super) fn prepare_card<S>(
    lane: &Lane<S>,
    values: Option<Vec<Sample>>,
    now: Instant,
    running: bool,
    file_origin: Option<Instant>,
    held_language: Option<i32>,
) -> CardDraft {
    let (row, stats) = reading(lane, values.as_deref(), now, running, None);
    let at = lane.at.filter(|at| *at <= now);
    let card = crate::DashboardCard {
        code: row.code,
        value: row.value,
        unit: row.unit,
        status: row.status,
        age: row.age,
        count: row.count,
        gaps: row.gaps,
        low: row.minimum,
        high: row.maximum,
        mean: row.mean,
        file_time: file_origin
            .zip(at)
            .and_then(|(origin, at)| at.checked_duration_since(origin))
            .map(axis::label)
            .unwrap_or_default(),
        ..Default::default()
    };
    CardDraft {
        card,
        peak: values.as_deref().and_then(peak_change),
        points: values,
        stats,
        end: at,
        file_origin,
        held_language,
    }
}

// Only six visible cards participate. Never combine unrelated PIDs or
// convert already formatted labels back into numbers.
pub(super) fn align_cards(drafts: &mut [CardDraft]) {
    for index in 0..drafts.len() {
        let current = &drafts[index];
        let Some(stats) = &current.stats else {
            continue;
        };
        let mut scale = stats.measured;
        let mut shared = false;
        let mut amplitude = current.peak.as_ref().map(|p| p.delta.abs());
        let mut shared_changes = false;
        for (other_index, other) in drafts.iter().enumerate() {
            if index != other_index
                && current.card.code == other.card.code
                && current.card.unit == other.card.unit
            {
                if let Some(other_stats) = &other.stats {
                    if let (Some(limit), Some(peer)) = (&mut amplitude, &other.peak) {
                        *limit = limit.max(peer.delta.abs());
                        shared_changes = true;
                    }
                    scale.extend(other_stats.measured);
                    shared = true;
                }
            }
        }
        let draft = &mut drafts[index];
        draft.card.shared_scale = shared;
        draft.card.shared_changes = shared_changes;
        draw_card(draft, scale, amplitude.unwrap_or_default());
    }
}

#[cfg(test)]
pub(super) fn card<S>(
    lane: &Lane<S>,
    values: Option<&[Sample]>,
    now: Instant,
    running: bool,
    file_origin: Option<Instant>,
    held_language: Option<i32>,
) -> crate::DashboardCard {
    let mut draft = prepare_card(
        lane,
        values.map(<[_]>::to_vec),
        now,
        running,
        file_origin,
        held_language,
    );
    align_cards(std::slice::from_mut(&mut draft));
    draft.card
}

fn draw_card(draft: &mut CardDraft, scale: Scale, amplitude: f64) {
    let (Some(stats), Some(points), Some(end)) = (&draft.stats, draft.points.as_deref(), draft.end)
    else {
        return;
    };
    let card = &mut draft.card;
    let file_origin = draft.file_origin;
    let held_language = draft.held_language;
    card.axis_low = scale.label(scale.low).into();
    card.axis_high = scale.label(scale.high).into();
    let (Some(first), Some(last)) = (
        points.iter().flatten().next(),
        points.iter().rev().flatten().next(),
    ) else {
        return;
    };
    let start = first.observed_at;
    let duration = end.saturating_duration_since(start);
    let bounds = Bounds {
        start,
        duration,
        selected: None,
        pinned: None,
        file_origin,
    };
    if let Some(language) = held_language {
        held_readings(card, points, bounds, scale, stats.measured, language);
    }
    card_changes(
        card,
        points,
        held_language,
        file_origin.unwrap_or(start),
        draft.peak.as_ref(),
        amplitude,
    );
    card.span = seconds(duration).into();
    // Acquisition cards are relative to the first real observation. A
    // recording keeps its file origin even when the visible history rolls.
    let origin = file_origin.unwrap_or(start);
    card.axis_start = axis::label(start.saturating_duration_since(origin));
    card.axis_end = axis::label(end.saturating_duration_since(origin));
    card.flat = scale.low == scale.high;
    card.commands = overlay(points, scale, start, duration).into();
    card.mean_y = vertical_position(stats.mean, scale) as f32;
    let (x, y) = coordinates(last, scale, start, duration);
    card.last_x = x as f32;
    card.last_y = y as f32;
    if card.gaps > 0 && !duration.is_zero() {
        let mut gaps = WatchTrace::default();
        observation_marks(points, bounds, &mut gaps, None);
        card.breaks = gaps.breaks;
    }
}

fn row<S>(
    lane: &Lane<S>,
    window: Option<Vec<Sample>>,
    view: &View,
    now: Instant,
    running: bool,
    projection: Projection<'_>,
) -> WatchTrace {
    let Projection {
        times,
        bounds,
        vertical,
        marker_slot,
        pair_lane,
        single_trace,
        inspect_interval,
    } = projection;
    let values = window.as_deref();
    let (mut result, stats) = reading(lane, values, now, running, bounds);
    // Preserve acquisition order even for a window with no valid samples.
    // These are positions, never timestamps or inferred request counts.
    if let Some(points) = values.filter(|_| result.status != ReadingState::Invalid) {
        let missing: Vec<i32> = points
            .iter()
            .enumerate()
            .filter_map(|(i, point)| point.is_none().then_some(i as i32))
            .collect();
        result.gaps = missing.len() as i32;
        if !missing.is_empty() {
            result.missing_positions = ModelRc::new(VecModel::from(missing));
        }
    }
    let (Some(points), Some(stats)) = (values, stats) else {
        return result;
    };
    let measured = stats.measured;
    let vertical = vertical.unwrap_or(measured);
    let cursor = if view.mode == 1 {
        bounds.and_then(|scale| {
            let at = scale.selected?;
            match paired::Observation::at(points, at) {
                paired::Observation::Unique(value) => Some(value),
                paired::Observation::Ambiguous => {
                    result.cursor_ambiguous = true;
                    None
                }
                paired::Observation::Missing => None,
            }
        })
    } else {
        points.iter().rev().nth(view.cursor).copied().flatten()
    };
    let detail = bounds.and_then(|scale| {
        project_pin(&mut result, points, cursor, measured, vertical, scale);
        interval::project(
            &mut result,
            points,
            scale,
            interval::Scope::Selection {
                labels: measured,
                vertical,
                inspect: inspect_interval,
            },
        )
    });
    if let Some(point) = cursor {
        result.cursor = measured.label(f64::from(point.value)).into();
        result.cursor_file_time = bounds
            .and_then(|scale| scale.file_time(point.observed_at))
            .unwrap_or_default();
        if view.mode == 2 && view.inspecting() {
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
        if let Some(
            bounds @ Bounds {
                start,
                duration: span,
                selected,
                ..
            },
        ) = bounds
        {
            if selected.is_some() && measured.low < measured.high && !times.is_empty() {
                result.min_offset = extreme_offset(points, times, measured.low);
                result.max_offset = extreme_offset(points, times, measured.high);
            }
            if detail.is_some()
                || ((single_trace || view.stacked()) && result.gaps > 0 && !span.is_zero())
            {
                observation_marks(points, bounds, &mut result, detail);
            }
            if single_trace && measured.low < measured.high {
                shade_deviations(&mut result, points, vertical, stats.mean, start, span);
            }
            if let Some(index) = pair_lane.filter(|_| !span.is_zero() && !view.stacked()) {
                result.symbols = comparison_symbols(points, vertical, start, span, index);
            }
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
            // Lanes carry their own permanent key outside the plot.
            if view.stacked() {
                return result;
            }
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
        histogram(&mut result, points, measured, view);
    } else if let Some(plot) =
        diagnostic_view::chart_slots(points.iter().map(|p| p.map(|s| s.value)))
    {
        // Use the rendered ordinate of the exact sample, including the
        // padded axis. Histogram positions are on a different scale.
        if view.isolated != 0 && result.count >= 4 {
            result.percentiles = percentiles(points, measured, Some(&plot.heights));
        }
        panel_distribution(&mut result, points, &plot.heights, stats.mean);
        result.commands = plot.commands.into();
        result.marks = crate::chart_markers::marks(&plot.heights, view.cursor);
        let gap_offset = |forward| {
            let count = result.marks.positions;
            let position = crate::chart_markers::adjacent_gap(
                result.marks.clone(),
                count - view.cursor as i32,
                forward,
            );
            if position == 0 {
                0
            } else {
                count - position + 1
            }
        };
        result.older_gap = gap_offset(false);
        result.newer_gap = gap_offset(true);
        // Keep the accepted window in the model and format only visible
        // ticks. File time stays absolute even when the window scrolls.
        let origin = bounds
            .and_then(|scale| scale.file_origin)
            .or_else(|| points.iter().flatten().map(|p| p.observed_at).min());
        if let (Some(origin), Some(samples)) = (origin, window) {
            use slint::ModelExt;
            result.axis_samples = ModelRc::new(VecModel::from(samples).map(move |sample| {
                let Some(point) = sample else {
                    return crate::AxisSample::default();
                };
                crate::AxisSample {
                    value: measured.label(f64::from(point.value)).into(),
                    reference: point
                        .observed_at
                        .checked_duration_since(origin)
                        .map(axis::label)
                        .unwrap_or_default(),
                }
            }));
        }
        result.ticks = ModelRc::new(VecModel::from(
            plot.ticks.map(slint::SharedString::from).to_vec(),
        ));
    }
    result
}

// The file map has independent scales and a fixed extent. Keep it
// separate from the clock's prefix, using the same break and point projection.
pub(super) fn whole_trace(
    values: Option<&[Sample]>,
    start: Instant,
    duration: Duration,
    latest: Option<Instant>,
) -> (WatchTrace, Option<[Instant; 2]>) {
    let mut trace = WatchTrace::default();
    let Some(points) = values else {
        trace.status = ReadingState::Invalid;
        return (trace, None);
    };
    let Some(first) = points.iter().flatten().next() else {
        trace.status = if latest.is_some() {
            ReadingState::Missing
        } else {
            ReadingState::Waiting
        };
        return (trace, None);
    };
    let bounds = Bounds {
        start,
        duration,
        selected: start.checked_add(duration),
        pinned: Some(start),
        file_origin: Some(start),
    };
    let Some(detail) = interval::project(&mut trace, points, bounds, interval::Scope::File) else {
        trace.status = ReadingState::Invalid;
        return (trace, None);
    };
    trace.status = ReadingState::Historical;
    trace.count = trace.selection.count;
    trace.unit = first.unit.as_str().into();
    trace.gaps = points.iter().filter(|p| p.is_none()).count() as i32;
    let extrema = detail.extrema;
    observation_marks(points, bounds, &mut trace, Some(detail));
    (trace, extrema)
}

#[derive(Clone, Copy)]
struct Bounds {
    start: Instant,
    duration: Duration,
    selected: Option<Instant>,
    pinned: Option<Instant>,
    file_origin: Option<Instant>,
}

impl Bounds {
    fn selection(self) -> Option<(Instant, Instant)> {
        let (a, b) = (self.pinned?, self.selected?);
        Some((a.min(b), a.max(b)))
    }

    // A file keeps its own origin on every page, even after zooming.
    // A live trace has no recording time.
    fn file_time(self, at: Instant) -> Option<slint::SharedString> {
        at.checked_duration_since(self.file_origin?)
            .map(axis::label)
    }
}

#[derive(Default)]
pub(super) struct TimeAxis {
    inspection_times: Vec<Instant>,
    pub pair: crate::ChartPair,
    pub time_pin: crate::TimePin,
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
    let vertical = comparison_scales(lanes, &windows, view);
    let axis = TimeAxis::new(
        lanes,
        &windows,
        view,
        epoch,
        vertical.first().copied().flatten(),
    );
    // An expanded trace may have fewer slots than the previous grid.
    // Keep an in-range position and close an out-of-range inspection before
    // building any labels or markers for the new viewport.
    let mut visible = *view;
    visible.update_limit(axis.steps);
    let view = &visible;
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
            let single_trace = view.isolated != 0 || lanes.len() == 1;
            let projection = Projection {
                single_trace,
                inspect_interval: axis.time_pin.detail == (i + 1) as i32,
                times: if single_trace {
                    &axis.inspection_times
                } else {
                    &[]
                },
                bounds: axis.bounds.filter(|_| view.displays(i)),
                vertical: vertical.get(i).copied().flatten(),
                marker_slot: target,
                pair_lane: (lanes.len() == 2 && !single_trace).then_some(i),
            };
            let mut trace = row(lane, values, view, now, running, projection);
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
