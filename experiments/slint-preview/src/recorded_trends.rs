//! A replay window is owned by one ReplayWorker. Each PID advances independently.
use super::{
    diagnostic_view::{
        can_source, chart_slots, live_display_sample_with_scale, preferred_live_unit, source_text,
    },
    recording::{recorded_number, replay_rows, MAX_FRAME_ROWS},
    RecordedHistory, RecordedTrend, ReplayRow,
};
use obdium::{
    isotp::CanId,
    live_data::LivePid,
    live_history::MAX_LIVE_HISTORY_SAMPLES_PER_SERIES,
    replay::{RecordedLiveOutcome, RecordedLiveRead, RecordedLiveValue},
    scalar::{Scalar, Unit, UnitPreferences},
    ReplayError,
};
use slint::{ModelRc, VecModel};
use std::collections::{BTreeMap, VecDeque};

#[derive(Default)]
pub(super) struct History {
    streams: Vec<Stream>,
}

struct Stream {
    pid: LivePid,
    steps: VecDeque<Step>,
    truncated: bool,
}

struct RecordedSample {
    value: Scalar,
    verified_scale: bool,
}

struct Step {
    entry: usize,
    measurements: BTreeMap<CanId, RecordedSample>,
    anonymous: bool,
}

impl History {
    pub(super) fn receive(
        &mut self,
        pid: LivePid,
        result: Result<RecordedLiveRead, ReplayError>,
    ) -> Result<Vec<ReplayRow>, ReplayError> {
        let response = result.and_then(|read| {
            let rows = replay_rows(pid, &read)?;
            let step = Step::from_read(read)?;
            if let Some(stream) = self.streams.iter_mut().find(|stream| stream.pid == pid) {
                stream.push(step)?;
            } else {
                self.streams.push(Stream {
                    pid,
                    steps: VecDeque::from([step]),
                    truncated: false,
                });
            }
            Ok(rows)
        });
        // A corrupt entry can advance the cursor without a usable position.
        // Never bridge it. Reaching the end consumes no entry.
        if let Err(error) = response {
            if error != ReplayError::EndOfRequestStream {
                self.streams.retain(|stream| stream.pid != pid);
            }
        }
        response
    }

    pub(super) fn display(&self, pid: LivePid, preferences: UnitPreferences) -> RecordedHistory {
        self.streams
            .iter()
            .find(|stream| stream.pid == pid)
            .map(|stream| stream.display(preferences))
            .unwrap_or_default()
    }
}

impl Step {
    fn from_read(read: RecordedLiveRead) -> Result<Self, ReplayError> {
        let mut measurements = BTreeMap::new();
        let mut anonymous = false;
        if let RecordedLiveOutcome::Replies(replies) = read.outcome {
            for reply in replies {
                let value = match reply.value {
                    RecordedLiveValue::Measurement(value) => RecordedSample {
                        value,
                        verified_scale: false,
                    },
                    // replay_rows has already checked the configuration PID
                    // for this response. Preserve the evidence through redraws.
                    RecordedLiveValue::ConfiguredMeasurement { value, .. } => RecordedSample {
                        value,
                        verified_scale: true,
                    },
                    RecordedLiveValue::Negative { .. } | RecordedLiveValue::ScaleRequired => {
                        continue;
                    }
                };
                if let Some(id) = reply.source {
                    if measurements.insert(id, value).is_some() {
                        return Err(ReplayError::InvalidResponse);
                    }
                } else {
                    anonymous = true;
                }
            }
        }
        Ok(Self {
            entry: read.entry,
            measurements,
            anonymous,
        })
    }
}

impl Stream {
    fn push(&mut self, step: Step) -> Result<(), ReplayError> {
        if self
            .steps
            .back()
            .is_some_and(|last| last.entry >= step.entry)
        {
            return Err(ReplayError::InvalidResponse);
        }
        if self.steps.len() == MAX_LIVE_HISTORY_SAMPLES_PER_SERIES {
            self.steps.pop_front();
            self.truncated = true;
        }
        self.steps.push_back(step);
        Ok(())
    }

    fn display(&self, preferences: UnitPreferences) -> RecordedHistory {
        let (Some(first), Some(last)) = (self.steps.front(), self.steps.back()) else {
            return RecordedHistory::default();
        };
        let mut window = RecordedHistory {
            first_entry: first.entry.to_string().into(),
            last_entry: last.entry.to_string().into(),
            positions: self.steps.len().to_string().into(),
            truncated: self.truncated,
            anonymous: self.steps.iter().any(|step| step.anonymous),
            ..Default::default()
        };
        let target = preferred_live_unit(self.pid, preferences);
        let mut series = BTreeMap::new();
        for (index, step) in self.steps.iter().enumerate() {
            for (&source, row) in &step.measurements {
                let Some(sample) = live_display_sample_with_scale(
                    self.pid,
                    row.value.value,
                    row.value.unit,
                    target,
                    row.verified_scale,
                ) else {
                    window.conversion_failed = true;
                    continue;
                };
                if series.len() == MAX_FRAME_ROWS && !series.contains_key(&source) {
                    window.too_many_sources = true;
                    return window;
                }
                let slots = series
                    .entry(source)
                    .or_insert_with(|| vec![None; self.steps.len()]);
                slots[index] = Some(sample.value);
            }
        }
        let rows: Vec<_> = series
            .into_iter()
            .filter_map(|(source, values)| self.row(source, &values, target))
            .collect();
        window.charts = ModelRc::new(VecModel::from(rows));
        window
    }

    fn row(&self, source: CanId, values: &[Option<f32>], unit: Unit) -> Option<RecordedTrend> {
        let (last_index, latest) = values
            .iter()
            .enumerate()
            .rev()
            .find_map(|(index, value)| value.map(|sample| (index, sample)))?;
        let (minimum, maximum, count) = values
            .iter()
            .flatten()
            .fold((latest, latest, 0usize), |(low, high, n), &value| {
                (low.min(value), high.max(value), n + 1)
            });
        let plot = chart_slots(values.iter().copied())?;
        let [tick_top, tick_middle, tick_bottom] = plot.ticks;
        Some(RecordedTrend {
            source: source_text(can_source(source)).into(),
            sample_count: count.to_string().into(),
            gaps: (values.len() - count).to_string().into(),
            minimum: recorded_number(minimum, unit).into(),
            maximum: recorded_number(maximum, unit).into(),
            latest: recorded_number(latest, unit).into(),
            latest_entry: self.steps.get(last_index)?.entry.to_string().into(),
            unit: unit.as_str().into(),
            commands: plot.commands.into(),
            marks: crate::chart_markers::inspectable(
                &plot.heights,
                values.iter().zip(&self.steps).map(|(&value, step)| {
                    (value, crate::chart_markers::Reference::Entry(step.entry))
                }),
                unit,
            ),
            tick_top: tick_top.into(),
            tick_middle: tick_middle.into(),
            tick_bottom: tick_bottom.into(),
        })
    }
}

pub(super) fn verify_window(ui: &super::PreviewWindow) -> std::io::Result<()> {
    use super::{apply_ui_language, refresh_recording_replay_names, UiLanguage};
    use slint::Model;

    let window = ui.get_recorded_history();
    let Some(series) = window.charts.row_data(0) else {
        return Err(std::io::Error::other("Missing recorded trend"));
    };
    for (language, heading, summary, entry) in [
        (
            UiLanguage::PortuguesePortugal,
            "CAN 7E8 · Medições: 1 · Posições sem medição: 0",
            "Mínimo 1726 · Máximo 1726 · Última medição de 1726 RPM no registo 1",
            " · Registo 1",
        ),
        (
            UiLanguage::English,
            "CAN 7E8 · Measurements: 1 · Gaps: 0",
            "Minimum 1726 · Maximum 1726 · Last measurement 1726 RPM at entry 1",
            " · Entry 1",
        ),
    ] {
        apply_ui_language(ui, language).map_err(std::io::Error::other)?;
        refresh_recording_replay_names(ui);
        if window.charts.row_count() != 1
            || series.commands.is_empty()
            || ui.invoke_recorded_trend_heading(series.clone()) != heading
            || ui.invoke_recorded_trend_summary(series.clone()) != summary
            || !ui.get_recorded_history_range().ends_with(entry)
        {
            return Err(std::io::Error::other(
                "Recorded trend presentation mismatch",
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
