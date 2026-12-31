//! Display-only coordinates for charts indexed by read order.
use crate::{ChartMarks, ChartReading, SamplePoint};
use slint::{Model, ModelRc, ModelTracker, VecModel};

pub(crate) fn marks(heights: &[Option<f32>], cursor: usize) -> ChartMarks {
    let Some((latest, latest_y)) = heights
        .iter()
        .enumerate()
        .rev()
        .find_map(|(i, point)| point.map(|y| (i, y)))
    else {
        return ChartMarks::default();
    };
    let cursor_y = heights.iter().rev().nth(cursor).copied().flatten();
    let missing = heights
        .iter()
        .enumerate()
        .filter_map(|(i, p)| p.is_none().then_some(i as i32))
        .collect::<Vec<_>>();
    // A dense history is already represented by its path. Bound the
    // extra marker model to one monitor window, including missing slots.
    const MAX_MARKER_SLOTS: usize = 60;
    let samples = if heights.len() <= MAX_MARKER_SLOTS {
        ModelRc::new(VecModel::from(
            heights
                .iter()
                .enumerate()
                .filter_map(|(slot, y)| {
                    y.map(|y| SamplePoint {
                        slot: slot as i32,
                        y,
                    })
                })
                .collect::<Vec<_>>(),
        ))
    } else {
        ModelRc::default()
    };
    ChartMarks {
        offset: 0,
        samples,
        positions: heights.len() as i32,
        missing: if missing.is_empty() {
            ModelRc::default()
        } else {
            ModelRc::new(VecModel::from(missing))
        },
        latest_index: latest as i32,
        latest_y,
        cursor_present: cursor_y.is_some(),
        cursor_y: cursor_y.unwrap_or_default(),
        readings: Default::default(),
    }
}

// A file entry and an offset from the first observed sample have distinct
// meanings. A live gap can span several requests and has no inferred time.
#[derive(Clone, Copy)]
pub(crate) enum Reference {
    Entry(usize),
    Elapsed(std::time::Duration),
    Unknown,
}

pub(crate) fn inspectable(
    heights: &[Option<f32>],
    data: impl ExactSizeIterator<Item = (Option<f32>, Reference)>,
    unit: obdium::scalar::Unit,
) -> ChartMarks {
    let mut result = marks(heights, 0);
    if result.positions == 0 || data.len() != heights.len() {
        return result;
    }
    let mut slots = Vec::with_capacity(data.len());
    for ((value, reference), &height) in data.zip(heights) {
        if value.is_some() != height.is_some()
            || value.is_some_and(|v| !v.is_finite())
            || height.is_some_and(|y| !(0.0..=100.0).contains(&y))
        {
            return result;
        }
        slots.push((value, reference, height));
    }
    // Keep numbers in the model. Formatting the whole history for each ECU
    // on every refresh would allocate strings for points nobody inspects.
    result.readings = ModelRc::new(Readings { slots, unit });
    result
}

// Immutable until the whole trace is replaced. Scan the selected slice
// directly so dragging never formats every intermediate file entry.
struct Readings {
    slots: Vec<(Option<f32>, Reference, Option<f32>)>,
    unit: obdium::scalar::Unit,
}

impl Model for Readings {
    type Data = ChartReading;

    fn row_count(&self) -> usize {
        self.slots.len()
    }
    fn model_tracker(&self) -> &dyn ModelTracker {
        &()
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn row_data(&self, index: usize) -> Option<ChartReading> {
        let &(value, reference, height) = self.slots.get(index)?;
        Some(ChartReading {
            numeric: value.unwrap_or_default(),
            value: value
                .map(|v| crate::recording::recorded_number(v, self.unit).into())
                .unwrap_or_default(),
            reference: match reference {
                Reference::Entry(index) => index.to_string().into(),
                Reference::Elapsed(time) => {
                    crate::diagnostic_view::chart_label(time.as_secs_f64(), 0.).into()
                }
                Reference::Unknown => Default::default(),
            },
            y: height.unwrap_or_default(),
        })
    }
}

// Signed one-based slots encode peaks (+) and valleys (-). The first
// sample of a flat top/bottom owns the turn, confirmed only on exit.
pub(crate) fn turn_index(turns: ModelRc<i32>, position: i32) -> i32 {
    let (mut lo, mut hi) = (0, turns.row_count());
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        if turns
            .row_data(mid)
            .is_some_and(|v| v.unsigned_abs() < position.max(0) as u32)
        {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    lo as i32
}

// An absent reply breaks both adjacent segments. Strict comparisons
// keep the first equal excursion.
pub(crate) fn changes(marks: ChartMarks) -> crate::TrendChanges {
    let mut result = crate::TrendChanges::default();
    let Some(model) = marks.readings.as_any().downcast_ref::<Readings>() else {
        return result;
    };
    if let Some(first) = model.slots.iter().position(|s| s.0.is_some()) {
        result.first = first as i32 + 1;
        result.last = marks.latest_index + 1;
    }
    let (mut rise, mut fall) = (0., 0.);
    let mut turns = Vec::new();
    let mut direction = 0;
    let mut edge = 0;
    for (i, pair) in model.slots.windows(2).enumerate() {
        let (Some(a), Some(b)) = (pair[0].0, pair[1].0) else {
            direction = 0;
            continue;
        };
        let delta = f64::from(b) - f64::from(a);
        if delta != 0. {
            let next = if delta > 0. { 1 } else { -1 };
            if direction != 0 && next != direction {
                turns.push(direction * edge);
            }
            direction = next;
            edge = i as i32 + 2;
        }
        if delta > rise {
            rise = delta;
            result.rise_at = i as i32 + 2;
        }
        if delta < fall {
            fall = delta;
            result.fall_at = i as i32 + 2;
        }
    }
    result.turns = ModelRc::new(VecModel::from(turns));
    result.rise = difference(marks.clone(), result.rise_at - 1, result.rise_at);
    result.fall = difference(marks, result.fall_at - 1, result.fall_at);
    result
}

// Linear interpolation at (n - 1) * p. Select ranks without sorting
// the whole interval on every cursor movement. Keep the paired axis height.
fn quartile(points: &mut [(f32, f32)], quarter: usize) -> (slint::SharedString, f32) {
    let rank = (points.len() - 1) * quarter;
    let (_, lower, tail) = points.select_nth_unstable_by(rank / 4, |a, b| a.0.total_cmp(&b.0));
    let upper = tail
        .iter()
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .unwrap_or(lower);
    let fraction = (rank % 4) as f64 / 4.;
    let interpolate = |a: f32, b: f32| f64::from(a) * (1. - fraction) + f64::from(b) * fraction;
    (
        crate::diagnostic_view::chart_label(interpolate(lower.0, upper.0), 0.).into(),
        interpolate(lower.1, upper.1) as f32,
    )
}

pub(crate) fn band_runs(
    membership: slint::ModelRc<i32>,
    band: i32,
    start: i32,
) -> slint::ModelRc<crate::BandRun> {
    use slint::Model;
    if !(1..=5).contains(&band) || start < 1 {
        return Default::default();
    }
    let mut runs: Vec<crate::BandRun> = Vec::new();
    for (offset, value) in membership.iter().enumerate() {
        if value != band {
            continue;
        }
        let Some(at) = i32::try_from(offset)
            .ok()
            .and_then(|i| start.checked_add(i))
        else {
            return Default::default();
        };
        if let Some(run) = runs.last_mut().filter(|r| r.last == at - 1) {
            run.last = at;
        } else {
            runs.push(crate::BandRun {
                first: at,
                last: at,
            });
        }
    }
    slint::ModelRc::new(slint::VecModel::from(runs))
}

// Project the selected slots, including leading and trailing losses. Use
// the typed values rather than parsing rounded axis or localized labels.
pub(crate) fn zoom(marks: ChartMarks, first: i32, last: i32) -> crate::TrendSlice {
    if marks.offset != 0
        || first < 1
        || first >= last
        || last > marks.positions
        || (first == 1 && last == marks.positions)
    {
        return crate::TrendSlice::default();
    }
    let Some(model) = marks.readings.as_any().downcast_ref::<Readings>() else {
        return crate::TrendSlice::default();
    };
    let Some(slice) = model.slots.get((first - 1) as usize..last as usize) else {
        return crate::TrendSlice::default();
    };
    let values = slice.iter().map(|slot| slot.0);
    if values.clone().flatten().nth(1).is_none() {
        return crate::TrendSlice::default();
    }
    let Some(plot) = crate::diagnostic_view::chart_slots(values) else {
        return crate::TrendSlice::default();
    };
    let mut visible = inspectable(
        &plot.heights,
        slice
            .iter()
            .map(|&(value, reference, _)| (value, reference)),
        model.unit,
    );
    visible.offset = first - 1;
    let [tick_top, tick_middle, tick_bottom] = plot.ticks.map(slint::SharedString::from);
    crate::TrendSlice {
        marks: visible,
        commands: plot.commands.into(),
        tick_top,
        tick_middle,
        tick_bottom,
    }
}

pub(crate) fn interval(marks: ChartMarks, anchor: i32, current: i32) -> crate::TrendRange {
    let mut result = crate::TrendRange::default();
    let start = anchor.min(current);
    let end = anchor.max(current);
    // External positions stay one-based and absolute, even when the
    // displayed ordinate and the marker model belong to a smaller range.
    if marks.offset < 0 || start <= marks.offset || end - marks.offset > marks.positions {
        return result;
    }
    let Some(model) = marks.readings.as_any().downcast_ref::<Readings>() else {
        return result;
    };
    let Some(slice) = model
        .slots
        .get((start - marks.offset - 1) as usize..(end - marks.offset) as usize)
    else {
        return result;
    };
    // Only observed endpoint timestamps establish elapsed time. File
    // entry numbers and intermediate missing requests are not a clock.
    if let (Some((Some(_), Reference::Elapsed(a), _)), Some((Some(_), Reference::Elapsed(b), _))) =
        (slice.first(), slice.last())
    {
        if let Some(duration) = b.checked_sub(*a).filter(|_| start != end) {
            result.elapsed = crate::diagnostic_view::chart_label(duration.as_secs_f64(), 0.).into();
        }
    }
    let mut sum = 0.;
    let mut low = f32::INFINITY;
    let mut high = f32::NEG_INFINITY;
    let mut distribution = Vec::with_capacity(slice.len());
    let mut y_sum = 0.;
    for (offset, &(value, _, height)) in slice.iter().enumerate() {
        let Some(value) = value else {
            result.gaps += 1;
            continue;
        };
        let position = start + offset as i32;
        if value < low {
            low = value;
            result.low_at = position;
        }
        if value > high {
            high = value;
            result.high_at = position;
        }
        sum += f64::from(value);
        // inspectable validates paired values and heights on the same linear axis.
        if let Some(y) = height {
            distribution.push((value, y));
            y_sum += f64::from(y);
        }
        result.samples += 1;
    }
    if distribution.len() >= 4 && distribution.len() == result.samples as usize {
        (result.q1, result.q1_y) = quartile(&mut distribution, 1);
        (result.median, result.median_y) = quartile(&mut distribution, 2);
        (result.q3, result.q3_y) = quartile(&mut distribution, 3);
    }
    if result.samples > 0 {
        let n = f64::from(result.samples);
        let mean = sum / n;
        result.mean_y = (y_sum / n) as f32;
        // Position values before rounding. Keep the upper endpoint in the final band.
        let mut bands = vec![0_i32; if low == high { 1 } else { 5 }];
        let band_count = bands.len();
        let band = |value: f32| {
            if low == high {
                return 0;
            }
            let fraction = (f64::from(value) - f64::from(low)) / (f64::from(high) - f64::from(low));
            ((fraction * band_count as f64) as usize).min(band_count - 1)
        };
        result.cursor_band = slice[(current - start) as usize]
            .0
            .map_or(0, |v| band(v) as i32 + 1);
        // Keep one entry per original position so gaps never shift highlighted marks.
        let mut membership = Vec::with_capacity(slice.len());
        // Split the original positions, not the filtered readings. The first
        // half owns the middle slot, independent of cursor direction.
        let split = slice.len().div_ceil(2);
        let mut first = vec![0_i32; band_count];
        let mut totals = [(0.0_f64, 0_i32); 2];
        for (position, slot) in slice.iter().enumerate() {
            let Some(value) = slot.0 else {
                result.first_gaps += i32::from(position < split);
                membership.push(0);
                continue;
            };
            let index = band(value);
            membership.push(index as i32 + 1);
            bands[index] += 1;
            first[index] += i32::from(position < split);
            let half = &mut totals[usize::from(position >= split)];
            half.0 += f64::from(value);
            half.1 += 1;
            if f64::from(value) > mean {
                result.above += 1;
            } else if f64::from(value) < mean {
                result.below += 1;
            }
        }
        let step = (f64::from(high) - f64::from(low)) / band_count as f64;
        let edges = (0..=band_count)
            .map(|index| {
                let edge = if index == band_count {
                    f64::from(high)
                } else {
                    f64::from(low) + step * index as f64
                };
                slint::SharedString::from(crate::diagnostic_view::chart_label(edge, step))
            })
            .collect::<Vec<_>>();
        result.membership = ModelRc::new(VecModel::from(membership));
        result.edges = ModelRc::new(VecModel::from(edges));
        result.peak = bands.iter().copied().max().unwrap_or_default();
        result.split_peak = first
            .iter()
            .zip(&bands)
            .map(|(&early, &total)| early.max(total - early))
            .max()
            .unwrap_or_default();
        let [early, late] = totals.map(|(sum, n)| (n > 0).then(|| sum / f64::from(n)));
        let format =
            |value: f64| slint::SharedString::from(crate::diagnostic_view::chart_label(value, 0.));
        result.early_mean = early.map(format).unwrap_or_default();
        result.late_mean = late.map(format).unwrap_or_default();
        if let (Some(a), Some(b)) = (early, late) {
            result.mean_change = format(b - a);
        }
        result.first_bands = ModelRc::new(VecModel::from(first));
        result.bands = ModelRc::new(VecModel::from(bands));
        result.mean = crate::diagnostic_view::chart_label(mean, 0.).into();
        result.low = crate::recording::recorded_number(low, model.unit).into();
        result.high = crate::recording::recorded_number(high, model.unit).into();
    }
    result
}

// Missing slots are ordered, zero-based indices. UI positions start at
// one, with zero reserved for "no target". Never invent a boundary sample.
pub(crate) fn gap_context(marks: ChartMarks, current: i32) -> crate::GapContext {
    let mut result = crate::GapContext::default();
    if !(1..=marks.positions).contains(&current) {
        return result;
    }
    let mut missing = marks
        .missing
        .iter()
        .filter(|i| (0..marks.positions).contains(i))
        .peekable();
    while let Some(index) = missing.next() {
        let start = index + 1;
        let mut end = start;
        while missing.next_if_eq(&end).is_some() {
            end += 1;
        }
        let length = end - start + 1;
        if length > result.longest_count {
            result.longest_count = length;
            result.longest = start;
        }
        if end < current {
            result.previous = start;
        } else if start > current {
            if result.next == 0 {
                result.next = start;
            }
        } else {
            result.first = start;
            result.last = end;
            if start > 1 {
                result.before = start - 1;
            }
            if end < marks.positions {
                result.after = end + 1;
            }
        }
    }
    result
}

#[test]
fn gap_runs_keep_edge_absences_and_never_promote_missing_values_to_endpoints() {
    let chart = marks(&[None, Some(0.), None, None, Some(50.), None, None], 0);
    let middle = gap_context(chart.clone(), 4);
    assert_eq!(
        (middle.first, middle.last, middle.before, middle.after),
        (3, 4, 2, 5)
    );
    assert_eq!(
        (
            middle.previous,
            middle.next,
            middle.longest,
            middle.longest_count
        ),
        (1, 6, 3, 2)
    );
    let leading = gap_context(chart.clone(), 1);
    assert_eq!((leading.before, leading.after), (0, 2));
    let trailing = gap_context(chart.clone(), 7);
    assert_eq!((trailing.before, trailing.after), (5, 0));
    assert_eq!(gap_context(chart.clone(), 2).first, 0);
    assert_eq!(gap_context(chart, 0).longest, 0);
}

pub(crate) fn adjacent_gap(marks: ChartMarks, current: i32, forward: bool) -> i32 {
    if current < 1 || current > marks.positions {
        return 0;
    }
    let mut slots = marks
        .missing
        .iter()
        .filter(|&i| i >= 0 && i < marks.positions)
        .map(|i| i + 1);
    if forward {
        slots.find(|&i| i > current)
    } else {
        slots.take_while(|&i| i < current).last()
    }
    .unwrap_or_default()
}

// Both endpoints come from the same ECU model and display unit. The
// strings encode presence only. Never subtract rounded text or gap sentinels.
pub(crate) fn difference(marks: ChartMarks, anchor: i32, current: i32) -> slint::SharedString {
    let reading = |position: i32| {
        if !(1..=marks.positions).contains(&position) {
            return None;
        }
        let point = marks.readings.row_data((position - 1) as usize)?;
        (!point.value.is_empty() && point.numeric.is_finite()).then_some(f64::from(point.numeric))
    };
    let (Some(a), Some(b)) = (reading(anchor), reading(current)) else {
        return Default::default();
    };
    let label = crate::diagnostic_view::chart_label(b - a, 0.);
    if b > a {
        format!("+{label}").into()
    } else {
        label.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagnostic_view::chart_slots;
    use slint::Model;

    #[test]
    fn zoom_redraws_the_scale_without_renumbering_extrema_or_closing_a_gap() {
        use obdium::scalar::Unit;
        let values = [
            Some(4000.),
            Some(100.),
            None,
            Some(0.),
            Some(200.),
            Some(150.),
            None,
        ];
        let plot = chart_slots(values.into_iter()).unwrap();
        let data = inspectable(
            &plot.heights,
            values
                .into_iter()
                .enumerate()
                .map(|(i, v)| (v, Reference::Entry(10 + i * 2))),
            Unit::RPM,
        );
        let window = zoom(data.clone(), 2, 6);
        assert_eq!(window.tick_top, "200");
        assert_eq!(window.tick_middle, "100");
        assert_eq!(window.tick_bottom, "0");
        assert_eq!(window.commands.matches("M ").count(), 3); // Isolated cross then a new line.
        let visible = window.marks;
        assert_eq!((visible.offset, visible.positions), (1, 5));
        assert_eq!(visible.readings.row_data(0).unwrap().reference, "12");
        assert_eq!(visible.missing.iter().collect::<Vec<_>>(), [1]);
        assert_eq!(visible.readings.row_data(2).unwrap().value, "0");
        let before = interval(data.clone(), 6, 2);
        let after = interval(visible.clone(), 6, 2);
        assert_eq!(
            (after.samples, after.gaps, after.low_at, after.high_at),
            (4, 1, 4, 5)
        );
        assert_eq!(after.mean, before.mean);
        assert_eq!(after.cursor_band, before.cursor_band);
        assert_eq!(after.median, before.median);
        assert!(after.median_y < before.median_y);
        assert!(after.elapsed.is_empty());
        assert_eq!(interval(visible.clone(), 6, 3).cursor_band, 0);
        assert_eq!(interval(visible.clone(), 1, 6).samples, 0);
        assert_eq!(interval(visible.clone(), 4, 7).samples, 0);
        assert_eq!(zoom(visible, 2, 3).marks.positions, 0);
        for (start, end) in [
            (0, 3),
            (2, 2),
            (6, 2),
            (1, 7),
            (2, 8),
            (2, 3),
            (i32::MIN, i32::MAX),
        ] {
            assert_eq!(zoom(data.clone(), start, end).marks.positions, 0);
        }
    }

    #[test]
    fn deltas_precede_display_rounding_and_never_fill_missing_slots() {
        let points = [Some(1.001), None, Some(1.004)];
        let plot = chart_slots(points.into_iter()).unwrap();
        let data = inspectable(
            &plot.heights,
            points.into_iter().map(|v| (v, Reference::Unknown)),
            obdium::scalar::Unit::MilesPerHour,
        );
        assert_eq!(data.readings.row_data(0).unwrap().value, "1.00");
        assert_eq!(data.readings.row_data(2).unwrap().value, "1.00");
        assert_eq!(difference(data.clone(), 1, 3), "+0.003");
        let steps = changes(data.clone());
        assert_eq!((steps.rise_at, steps.fall_at), (0, 0));
        assert!(steps.rise.is_empty() && steps.fall.is_empty());
        for (start, end) in [(0, 1), (2, 1), (1, 2), (3, 4), (i32::MIN, 3)] {
            assert!(difference(data.clone(), start, end).is_empty());
        }
    }

    #[test]
    fn sparse_markers_preserve_gaps_and_zero_without_expanding_long_histories() {
        let series = marks(&[Some(0.), None, Some(50.), None], 1);
        let points: Vec<_> = series.samples.iter().map(|p| (p.slot, p.y)).collect();
        assert_eq!(points, [(0, 0.), (2, 50.)]);
        assert_eq!(marks(&[None; 4], 0).samples.row_count(), 0);
        assert_eq!(marks(&[Some(25.); 60], 0).samples.row_count(), 60);
        let dense = marks(&[Some(25.); 61], 1);
        assert_eq!(dense.samples.row_count(), 0);
        assert_eq!(dense.positions, 61);
        assert!(dense.cursor_present);
    }

    #[test]
    fn trend_inspection_uses_observed_offsets_and_never_assembles_partial_coordinates() {
        use obdium::scalar::Unit;
        use std::time::Duration;
        let interval = Reference::Elapsed(Duration::from_micros(450));
        let points = [
            (Some(-4.25), interval),
            (None, Reference::Unknown),
            (Some(0.), Reference::Elapsed(Duration::from_millis(3500))),
        ];
        let plot = chart_slots(points.iter().map(|(value, _)| *value)).unwrap();
        let data = inspectable(&plot.heights, points.into_iter(), Unit::RPM);
        assert_eq!(data.readings.row_count(), 3);
        let sample = data.readings.row_data(0).unwrap();
        assert_eq!(sample.value, "-4.25");
        assert_eq!(sample.reference, "4.500e-4");
        assert_eq!(Some(sample.y), plot.heights[0]);
        let gap = data.readings.row_data(1).unwrap();
        assert!(gap.value.is_empty() && gap.reference.is_empty());
        let zero = data.readings.row_data(2).unwrap();
        assert_eq!(zero.reference, "3.5");
        assert_eq!(zero.value, "0");
        for bad in [
            vec![(Some(3.), interval)],
            vec![(Some(f32::NAN), interval), points[1], points[2]],
            vec![(Some(1.), interval), (Some(42.), interval), points[2]],
            vec![points[0], points[1], (None, interval)],
        ] {
            let unavailable = inspectable(&plot.heights, bad.into_iter(), Unit::RPM);
            assert_eq!(unavailable.readings.row_count(), 0);
            assert_eq!(unavailable.positions, 3);
        }
    }

    #[test]
    fn cursor_and_missing_positions_follow_the_rendered_trace_even_with_a_trailing_gap() {
        let series = [Some(0.), None, Some(40.), Some(20.), None];
        let plot = chart_slots(series.into_iter()).unwrap();
        let latest = marks(&plot.heights, 0);
        assert_eq!(latest.positions, 5);
        assert_eq!(latest.missing.iter().collect::<Vec<_>>(), [1, 4]);
        assert_eq!(latest.latest_index, 3);
        assert_eq!(latest.latest_y, 50.);
        assert!(!latest.cursor_present);
        assert!(!marks(&plot.heights, 3).cursor_present);
        assert!(!marks(&plot.heights, 5).cursor_present);
        let zero = marks(&plot.heights, 4);
        assert!(zero.cursor_present);
        assert!((zero.cursor_y - 91.82).abs() < 0.005);
        let peak = marks(&plot.heights, 2);
        assert!(peak.cursor_present);
        assert!((peak.cursor_y - 8.18).abs() < 0.005);
    }
}
