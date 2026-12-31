//! Same-PID comparison on the exact observation times used by the cursor.
//! A missing or ambiguous observation has no numeric difference.
use super::{Lane, Sample, View};
use crate::{ChartPair, PairPoint, PairStatus};
use obdium::live_history::LiveHistorySample;
use slint::{ModelRc, VecModel};
use std::time::Instant;

#[derive(Clone, Copy, Default)]
pub(super) enum Observation {
    #[default]
    Missing,
    Unique(LiveHistorySample),
    Ambiguous,
}

impl Observation {
    fn status(self) -> PairStatus {
        match self {
            Self::Missing => PairStatus::Missing,
            Self::Unique(_) => PairStatus::Unique,
            Self::Ambiguous => PairStatus::Ambiguous,
        }
    }

    fn record(&mut self, sample: LiveHistorySample) {
        *self = match self {
            Self::Missing => Self::Unique(sample),
            _ => Self::Ambiguous,
        };
    }

    pub(super) fn at(points: &[Sample], at: Instant) -> Self {
        let mut found = Self::Missing;
        for &sample in points.iter().flatten().filter(|p| p.observed_at == at) {
            found.record(sample);
        }
        found
    }
}

fn difference(observations: [Observation; 2]) -> Option<f64> {
    let [Observation::Unique(a), Observation::Unique(b)] = observations else {
        return None;
    };
    // Subtract before display rounding. The signed value always follows
    // the order in the visible source list.
    Some(f64::from(a.value) - f64::from(b.value))
}

pub(super) fn project<S: PartialEq>(
    lanes: &[Lane<S>],
    windows: &[Option<Vec<Sample>>],
    instants: &[Instant],
    view: &View,
    scale: Option<super::Scale>,
) -> ChartPair {
    let ([first, second], [Some(left), Some(right)]) = (lanes, windows) else {
        return Default::default();
    };
    if view.mode != 1
        || view.isolated != 0
        || view.compare_pid != Some(first.pid)
        || second.pid != first.pid
        || first.source == second.source
        || !(1..=instants.len()).contains(&view.cursor)
    {
        return Default::default();
    }
    let Some(unit) = left.iter().chain(right).flatten().next().map(|p| p.unit) else {
        return Default::default();
    };

    // The overlay has already sorted and deduplicated the visible times.
    // Index at most two windows of 60 readings, without comparing rounded
    // labels, screen coordinates or adjacent requests.
    let mut slots = vec![[Observation::Missing; 2]; instants.len()];
    for (side, samples) in [left, right].into_iter().enumerate() {
        for &sample in samples.iter().flatten() {
            if sample.unit != unit {
                return Default::default();
            }
            let Ok(index) = instants.binary_search(&sample.observed_at) else {
                return Default::default();
            };
            slots[index][side].record(sample);
        }
    }

    let mut pair = ChartPair {
        applicable: true,
        unit: unit.as_str().into(),
        ..ChartPair::default()
    };
    // Choose the earliest absolute maximum, before rounding. Keep the
    // sign for the annotation and the chronological index for navigation.
    if let (Some(scale), Some(&start), Some(&end)) = (scale, instants.first(), instants.last()) {
        use std::fmt::Write;
        let span = end.saturating_duration_since(start);
        let mut spread = String::new();
        // Each stem belongs to one exact instant. Never connect across gaps.
        for slot in &slots {
            let [Observation::Unique(a), Observation::Unique(b)] = slot else {
                continue;
            };
            if a.value != b.value {
                let (x, y) = super::coordinates(a, scale, start, span);
                let (_, other) = super::coordinates(b, scale, start, span);
                let _ = write!(spread, "M{x:.3} {y:.3} V{other:.3} ");
            }
        }
        pair.spread = spread.into();
    }
    let values = slots.iter().copied().map(difference).collect::<Vec<_>>();
    mark_runs(&mut pair, &values, instants, view.cursor);
    mark_largest_step(&mut pair, &values, instants);
    let mut extent = 0.;
    let (mut highest, mut lowest) = (0., 0.);
    let mut signed_sum = 0.;
    let mut absolute_sum = 0.;
    for (index, value) in values.iter().enumerate() {
        let Some(value) = value else { continue };
        signed_sum += value;
        absolute_sum += value.abs();
        // Strict comparisons retain the earliest observation on ties.
        // Equal pairs cannot be a peak in either direction.
        let back = (instants.len() - index) as i32;
        if *value > highest {
            highest = *value;
            pair.positive_peak = back;
        } else if *value < lowest {
            lowest = *value;
            pair.negative_peak = back;
        }
        if value.abs() > extent {
            extent = value.abs();
            pair.peak = back;
            pair.peak_value = super::number(*value).into();
        }
    }
    if pair.positive_peak > 0 {
        pair.positive_value = super::number(highest).into();
    }
    if pair.negative_peak > 0 {
        pair.negative_value = super::number(lowest).into();
    }
    if extent > 0. {
        pair.extent = super::number(extent).into();
    }
    let mut previous = None;
    let mut marks = Vec::with_capacity(instants.len());
    for (index, value) in values.into_iter().enumerate() {
        // Cursor 1 is the newest instant. Zero means no target.
        let cursor = instants.len() - index;
        let [first, second] = slots[index].map(Observation::status);
        pair.first_count += i32::from(first == PairStatus::Unique);
        pair.second_count += i32::from(second == PairStatus::Unique);
        pair.first_missing += i32::from(first == PairStatus::Missing);
        pair.second_missing += i32::from(second == PairStatus::Missing);
        // Iterate oldest to newest. Keep the first issue for wraparound
        // until we reach the first issue strictly after the cursor.
        for (status, target) in [
            (first, &mut pair.first_issue),
            (second, &mut pair.second_issue),
        ] {
            if status != PairStatus::Unique
                && cursor != view.cursor
                && (*target == 0 || (cursor < view.cursor && *target as usize > view.cursor))
            {
                *target = cursor as i32;
            }
        }
        let mut point = PairPoint {
            first,
            second,
            ..Default::default()
        };
        // A missing, non-unique or equal pair breaks direction. Never infer
        // a crossing time between two recorded observations.
        point.reversal = mark_reversal(&mut pair, previous, value, cursor, view.cursor);
        previous = value;
        if let Some(value) = value {
            pair.matched += 1;
            point.paired = true;
            point.equal = value == 0.;
            if point.equal {
                pair.equal += 1;
            } else {
                pair.positive += i32::from(value > 0.);
                point.level = (value / extent) as f32;
                if cursor > view.cursor {
                    pair.previous_difference = cursor as i32;
                } else if cursor < view.cursor && pair.next_difference == 0 {
                    pair.next_difference = cursor as i32;
                }
            }
            if cursor == view.cursor {
                pair.difference = super::number(value).into();
            }
        } else if cursor > view.cursor {
            pair.earlier = cursor as i32;
        } else if cursor < view.cursor && pair.later == 0 {
            pair.later = cursor as i32;
        }
        marks.push(point);
    }
    // Equal readings contribute zero. Unpaired instants have no weight.
    if pair.matched > 0 {
        let count = f64::from(pair.matched);
        let mean = signed_sum / count;
        let magnitude = absolute_sum / count;
        pair.mean = super::number(mean).into();
        pair.mean_absolute = super::number(magnitude).into();
        if extent > 0. {
            pair.mean_level = (mean / extent) as f32;
            pair.absolute_level = (magnitude / extent) as f32;
        }
    }
    pair.points = ModelRc::new(VecModel::from(marks));
    pair
}

// Compare before display rounding. Missing pairs split even identical signs.
// Compare consecutive signed differences, never the magnitudes or the
// rounded captions. A missing or ambiguous observation breaks adjacency.
fn mark_largest_step(pair: &mut ChartPair, values: &[Option<f64>], instants: &[Instant]) {
    let mut largest = 0.0;
    for (index, window) in values.windows(2).enumerate() {
        let [Some(before), Some(after)] = window else {
            continue;
        };
        let change = after - before;
        if change.abs() > largest {
            largest = change.abs();
            pair.step_start = (values.len() - index) as i32;
            pair.step_value = super::number(change).into();
            let elapsed = instants[index + 1].saturating_duration_since(instants[index]);
            pair.step_seconds = super::number(elapsed.as_secs_f64()).into();
        }
    }
}

#[test]
fn steps_preserve_direction_ignore_gaps_and_use_real_spacing() {
    let now = Instant::now();
    let times = [0, 1, 4, 8, 10, 15].map(|s| now + std::time::Duration::from_secs(s));
    for (values, expected) in [
        (
            [Some(80.), None, Some(3.), Some(-4.), Some(3.), Some(3.)],
            (4, "-7", "4"),
        ),
        (
            [None, Some(0.), Some(2.), None, Some(-2.), Some(4.)],
            (2, "6", "5"),
        ),
        (
            [Some(0.), Some(0.), None, Some(5.), None, Some(-1.)],
            (0, "", ""),
        ),
    ] {
        let mut pair = ChartPair::default();
        mark_largest_step(&mut pair, &values, &times);
        assert_eq!(
            (
                pair.step_start,
                pair.step_value.as_str(),
                pair.step_seconds.as_str()
            ),
            expected
        );
    }
}

fn mark_reversal(
    pair: &mut ChartPair,
    previous: Option<f64>,
    current: Option<f64>,
    back: usize,
    cursor: usize,
) -> bool {
    let (Some(a), Some(b)) = (previous, current) else {
        return false;
    };
    if a == 0. || b == 0. || a.is_sign_positive() == b.is_sign_positive() {
        return false;
    }
    pair.reversals += 1;
    if back > cursor {
        pair.previous_reversal = back as i32;
    } else if back < cursor && pair.next_reversal == 0 {
        pair.next_reversal = back as i32;
    }
    true
}

fn mark_runs(pair: &mut ChartPair, values: &[Option<f64>], instants: &[Instant], cursor: usize) {
    let sign = |v: &Option<f64>| v.and_then(|n| n.partial_cmp(&0.0));
    let mut offset = 0;
    for run in values.chunk_by(|a, b| sign(a) == sign(b)) {
        let start = offset;
        offset += run.len();
        if run[0].is_none() {
            continue;
        }
        let first = values.len() - start;
        let last = values.len() - offset + 1;
        if last > cursor {
            pair.previous_run = first as i32;
        } else if first < cursor {
            pair.next_run = first as i32;
            break;
        } else {
            pair.run_first = first as i32;
            pair.run_last = last as i32;
            if run.len() > 1 {
                if let Some(duration) = instants[offset - 1].checked_duration_since(instants[start])
                {
                    pair.run_seconds = super::number(duration.as_secs_f64()).into();
                }
            }
        }
    }
}

#[test]
fn reversal_navigation_stops_at_gaps_and_equal_pairs() {
    let values = [
        Some(-1.),
        Some(0.00001),
        Some(-2.),
        None,
        Some(1.),
        Some(-0.),
        Some(-3.),
        Some(2.),
    ];
    let mut pair = ChartPair::default();
    let mut previous = None;
    for (index, value) in values.into_iter().enumerate() {
        let marked = mark_reversal(&mut pair, previous, value, values.len() - index, 6);
        assert_eq!(marked, matches!(index, 1 | 2 | 7));
        previous = value;
    }
    assert_eq!(
        (pair.reversals, pair.previous_reversal, pair.next_reversal),
        (3, 7, 1)
    );
}

#[test]
fn runs_split_on_gaps_equality_and_unrounded_reversals() {
    use std::time::Duration;
    let now = Instant::now();
    let times = [0, 1, 4, 5, 7, 9, 10, 12].map(|s| now + Duration::from_secs(s));
    let values = [
        Some(-1.),
        Some(0.001),
        Some(2.),
        None,
        Some(3.),
        Some(-0.),
        Some(0.),
        Some(-0.001),
    ];
    for (cursor, expected) in [
        (6, (8, 7, 6, 4, "3")),
        (5, (7, 0, 0, 4, "")),
        (4, (7, 4, 4, 3, "")),
        (2, (4, 3, 2, 1, "1")),
        (1, (3, 1, 1, 0, "")),
    ] {
        let mut p = ChartPair::default();
        mark_runs(&mut p, &values, &times, cursor);
        assert_eq!(
            (
                p.previous_run,
                p.run_first,
                p.run_last,
                p.next_run,
                p.run_seconds.as_str()
            ),
            expected
        );
    }
}
