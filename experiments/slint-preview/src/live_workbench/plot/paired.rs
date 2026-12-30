//! Same-PID comparison on the exact observation times used by the cursor.
//! A missing or ambiguous observation has no numeric difference.
use super::{Lane, Sample, View};
use crate::{ChartPair, PairPoint};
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
    let values = slots.into_iter().map(difference).collect::<Vec<_>>();
    let mut extent = 0.;
    let mut signed_sum = 0.;
    let mut absolute_sum = 0.;
    for (index, value) in values.iter().enumerate() {
        let Some(value) = value else { continue };
        signed_sum += value;
        absolute_sum += value.abs();
        if value.abs() > extent {
            extent = value.abs();
            pair.peak = (instants.len() - index) as i32;
            pair.peak_value = super::number(*value).into();
        }
    }
    if extent > 0. {
        pair.extent = super::number(extent).into();
    }
    let mut marks = Vec::with_capacity(instants.len());
    for (index, value) in values.into_iter().enumerate() {
        // Cursor 1 is the newest instant. Zero means no target.
        let cursor = instants.len() - index;
        let mut point = PairPoint::default();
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
