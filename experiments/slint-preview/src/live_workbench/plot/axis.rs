//! Index an overlay by observation time. Each trace retains its own units,
//! gaps and polling rate.
use super::{seconds, Bounds, Sample, TimeAxis, View};
use slint::{ModelRc, SharedString, VecModel};
use std::time::{Duration, Instant};

pub(in crate::live_workbench) fn label(elapsed: Duration) -> SharedString {
    let text = format!("{}.{:09}", elapsed.as_secs(), elapsed.subsec_nanos());
    text.trim_end_matches('0').trim_end_matches('.').into()
}

pub(in crate::live_workbench) fn ticks(offset: Duration, span: Duration) -> ModelRc<SharedString> {
    let parts = match span.as_nanos() {
        0 => 0,
        1..=3 => 1,
        _ => 4,
    };
    let mut labels = (0..=parts)
        .map(|i| label(offset + span.mul_f64(f64::from(i) / f64::from(parts.max(1)))))
        .collect::<Vec<_>>();
    // Leave room for precise labels on narrow screens.
    if labels.len() > 2 && labels.iter().any(|label| label.len() > 10) {
        labels.remove(3);
        labels.remove(1);
    }
    ModelRc::new(VecModel::from(labels))
}

pub(super) fn horizontal(at: Instant, start: Instant, span: Duration) -> f64 {
    position(at.saturating_duration_since(start), span)
}

pub(in crate::live_workbench) fn position(elapsed: Duration, span: Duration) -> f64 {
    let fraction = if span.is_zero() {
        0.5
    } else {
        elapsed.as_secs_f64() / span.as_secs_f64()
    };
    2.0 + 96.0 * fraction
}

impl TimeAxis {
    pub(in crate::live_workbench) fn sync(&self, view: &mut View) {
        view.update_limit(self.steps);
        view.inspected_at = self.bounds.and_then(|bounds| bounds.selected);
        view.pinned_at = self.bounds.and_then(|bounds| bounds.pinned);
        view.interval_table = self.time_pin.show_table;
        view.interval_row = self.time_pin.detail as usize;
    }

    pub(super) fn new<S: PartialEq>(
        lanes: &[super::Lane<S>],
        windows: &[Option<Vec<Sample>>],
        view: &View,
        epoch: Option<Instant>,
        scale: Option<super::Scale>,
    ) -> Self {
        let mut times = windows
            .iter()
            .enumerate()
            .filter(|(index, _)| view.displays(*index))
            .flat_map(|(_, window)| window.iter().flatten().flatten())
            .map(|point| point.observed_at);
        let Some(first) = times.next() else {
            return Self {
                span: "0".into(),
                ..Self::default()
            };
        };

        // At most six visible traces of 60 measurements each. Only compare
        // needs sorted unique times. A discontinuity has no timestamp.
        let mut inspection_times = Vec::new();
        let mut positions = ModelRc::default();
        let mut pair = Default::default();
        let (start, end, steps, selected) = if view.mode == 1 {
            let mut instants = std::iter::once(first).chain(times).collect::<Vec<_>>();
            instants.sort_unstable();
            instants.dedup();
            let start = instants.first().copied().unwrap_or(first);
            let end = instants.last().copied().unwrap_or(first);
            let selected = view
                .cursor
                .checked_sub(1)
                .and_then(|i| instants.iter().rev().nth(i))
                .copied();
            let steps = instants.len();
            if selected.is_some() {
                pair = super::paired::project(lanes, windows, &instants, view, scale);
                let span = end.saturating_duration_since(start);
                positions = ModelRc::new(VecModel::from(
                    instants
                        .iter()
                        .map(|&at| horizontal(at, start, span) as f32)
                        .collect::<Vec<_>>(),
                ));
                inspection_times = instants;
            }
            (start, end, steps, selected)
        } else {
            let (start, end) =
                times.fold((first, first), |(min, max), at| (min.min(at), max.max(at)));
            // A panel cursor includes explicit missing slots. The limits
            // belong to the same validated windows as the displayed data.
            let count = windows
                .iter()
                .enumerate()
                .filter(|(index, _)| view.displays(*index))
                .filter_map(|(_, window)| window.as_ref())
                .map(Vec::len)
                .max()
                .unwrap_or_default();
            (start, end, count.saturating_sub(1), None)
        };
        let duration = end.saturating_duration_since(start);
        // File time survives filtering and zoom. A live plot is relative
        // to the first visible reading, including in an isolated PNG.
        let origin = epoch.unwrap_or(start);
        let offset = start.saturating_duration_since(origin);
        let pinned = view.pinned_at.filter(|at| {
            view.stacked() && selected.is_some() && inspection_times.binary_search(at).is_ok()
        });
        let time_pin = match (pinned, selected) {
            (Some(at), Some(cursor)) => crate::TimePin {
                time: label(at.saturating_duration_since(origin)),
                show_table: view.interval_table,
                detail: if view.interval_table && view.interval_row <= windows.len() {
                    view.interval_row as i32
                } else {
                    0
                },
                x: horizontal(at, start, duration) as f32,
                span: label(cursor.max(at).duration_since(cursor.min(at))),
            },
            _ => Default::default(),
        };
        Self {
            time_pin,
            span: seconds(duration),
            pair,
            ticks: ticks(offset, duration),
            steps,
            positions,
            inspection_times,
            cursor_time: selected
                .map(|at| label(at.saturating_duration_since(origin)))
                .unwrap_or_default(),
            cursor_x: selected.map_or(0.0, |at| horizontal(at, start, duration) as f32),
            bounds: Some(Bounds {
                start,
                duration,
                selected,
                pinned,
                file_origin: epoch,
            }),
        }
    }
}
