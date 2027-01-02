//! A detached projection. The playhead selects a prefix of each track before
//! calculating values, extrema, gaps, cursor positions or shared time limits.
use super::super::{plot, presentation, Lane, View};
use super::archive::{Archive, Origin, Source, Track};
use super::clock::Transport;
use crate::{
    diagnostic_view, localized_live_pid_name, ChartData, PlaybackPanel, PreviewWindow,
    RecordingKind, WatchPanel,
};
use obdium::live_history::LiveHistorySample;
use obdium::scalar::{Scalar, UnitPreferences};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub(super) struct Player {
    pub file: Arc<Archive>,
    pub clock: Transport,
    pub longest: Option<(u64, u64)>,
    pub view: View,
    pub(super) cards: super::super::cards::Cards<(Lane<Source>, u64)>,
    // Only the differences are meaningful. Never compare this time base to
    // the session or use any file timestamp to refresh a live reading.
    epoch: Instant,
    frame: Option<Frame>,
    next_age: Option<u64>,
}

struct Frame {
    position: u64,
    instant: usize,
    units: UnitPreferences,
    language: i32,
}

impl Archive {
    fn kind(&self) -> RecordingKind {
        match (self.origin, self.shared) {
            (Origin::Demo, _) => RecordingKind::Example,
            (Origin::DeclaredDemo, false) => RecordingKind::Simulated,
            (Origin::DeclaredDemo, true) => RecordingKind::SharedSimulated,
            (Origin::DeclaredSession, false) => RecordingKind::Recorded,
            (Origin::DeclaredSession, true) => RecordingKind::SharedRecorded,
        }
    }
}

fn label(ui: &PreviewWindow, source: Source) -> SharedString {
    match source {
        Source::Address(address) => presentation::source_text(ui, address),
        Source::Alias(n) => format!("ECU {n}").into(),
    }
}

fn timestamp(ui: &PreviewWindow, ns: u64) -> SharedString {
    let time = Duration::from_nanos(ns);
    let minutes = time.as_secs() / 60;
    let seconds = time.as_secs() % 60;
    let millis = time.subsec_millis();
    let value = format!("{seconds:02}.{millis:03}");
    let seconds = ui.invoke_measurement_text(value.into(), ui.get_language_index());
    format!("{minutes:02}:{seconds}").into()
}

// Use the full file's ordered, unique observation times, independent of
// PID selection. A quiet interval is not evidence of an ECU failure.
fn density(instants: &[u64]) -> Vec<i32> {
    let Some(&end) = instants.last().filter(|&&t| t > 0) else {
        return Vec::new();
    };
    let count = instants.len().clamp(1, 36);
    let mut bins = vec![0; count];
    for &time in instants {
        let index = u128::from(time) * count as u128 / u128::from(end);
        bins[(index as usize).min(count - 1)] += 1;
    }
    bins
}

fn longest_interval(instants: &[u64]) -> Option<(u64, u64)> {
    // Resolve equal durations to the first occurrence.
    instants
        .windows(2)
        .rev()
        .filter(|w| w[1] > w[0])
        .max_by_key(|w| w[1] - w[0])
        .map(|w| (w[0], w[1]))
}

#[test]
fn overview_keeps_empty_periods_and_the_exact_last_instant() {
    assert!(density(&[0]).is_empty());
    assert_eq!(longest_interval(&[0]), None);
    assert_eq!(density(&[0, 1, 2, 99, 100]), [3, 0, 0, 0, 2]);
    assert_eq!(density(&[0, 1, u64::MAX]), [2, 0, 1]);
    assert_eq!(longest_interval(&[0, 1, 2, 99, 100]), Some((2, 99)));
    assert_eq!(longest_interval(&[0, 5, 10]), Some((0, 5)));
}

impl Player {
    pub fn new(file: Archive, now: Instant) -> Option<Self> {
        now.checked_add(Duration::from_nanos(file.end()))?;
        Some(Self {
            clock: Transport::new(file.end()),
            longest: longest_interval(&file.instants),
            file: Arc::new(file),
            view: View::default(),
            cards: Default::default(),
            epoch: now,
            frame: None,
            next_age: None,
        })
    }

    fn instant(&self, age: u64) -> Option<Instant> {
        self.epoch
            .checked_add(Duration::from_nanos(self.file.oldest.checked_sub(age)?))
    }

    fn lanes(&self, cutoff: u64) -> Vec<Lane<Source>> {
        self.file
            .tracks
            .iter()
            .map(|track| {
                let at = track.last_read.filter(|&age| age >= cutoff);
                let latest = self.file.latest(track, cutoff);
                Lane {
                    pid: track.pid,
                    period: track.period,
                    source: track.source,
                    at: latest.and_then(|age| self.instant(age)),
                    latency: at.and(track.latency).map(Duration::from_nanos),
                }
            })
            .collect()
    }

    pub(super) fn compare_sources(&mut self, key: i32) {
        let lanes = self.lanes(self.file.oldest - self.clock.position());
        self.view.compare_sources(key, &lanes);
    }

    fn window(
        &self,
        track: &Track,
        latest: Option<Instant>,
        cutoff: u64,
        units: UnitPreferences,
        limit: usize,
    ) -> Option<Vec<Option<LiveHistorySample>>> {
        let target = diagnostic_view::preferred_live_unit(track.pid, units);
        let count = track.samples.partition_point(|s| s.age_ns >= cutoff);
        let window = &track.samples[count.saturating_sub(limit)..count];
        let mut points = Vec::with_capacity(window.len() * 2);
        for (i, sample) in window.iter().enumerate() {
            let source = Scalar {
                value: sample.value,
                unit: track.pid.canonical_unit(),
            };
            let value = if source.unit == target {
                source
            } else {
                source.convert(target)?
            };
            let observed_at = self.instant(sample.age_ns)?;
            points.push(Some(LiveHistorySample {
                observed_at,
                value: value.value,
                unit: value.unit,
            }));
            // A gap alone has no timestamp. A later observation in the
            // window or another ECU on the same PID can date the break.
            let reported_missing = latest.is_some_and(|at| at > observed_at);
            if sample.gap_after
                && (i + 1 < window.len()
                    || reported_missing
                    || cutoff == self.file.oldest - self.file.end())
            {
                points.push(None);
            }
        }
        Some(points)
    }

    pub(super) fn overview_row(
        &self,
        ui: &PreviewWindow,
        track: &Track,
        units: UnitPreferences,
    ) -> super::overview::LaneView {
        let span = Duration::from_nanos(self.file.end());
        let cutoff = self.file.oldest - self.file.end();
        let latest = self
            .file
            .latest(track, cutoff)
            .and_then(|at| self.instant(at));
        let points = self.window(
            track,
            latest,
            cutoff,
            units,
            obdium::live_history::MAX_LIVE_HISTORY_SAMPLES_PER_SERIES,
        );
        let (mut row, extrema) = plot::whole_trace(points.as_deref(), self.epoch, span, latest);
        let ordinal = |at: Instant| {
            let time = at.checked_duration_since(self.epoch)?;
            let index = self
                .file
                .instants
                .binary_search(&u64::try_from(time.as_nanos()).ok()?)
                .ok()?;
            Some((index + 1) as i32)
        };
        let [minimum, maximum] = extrema
            .map(|pair| pair.map(|at| ordinal(at).unwrap_or_default()))
            .unwrap_or_default();
        row.title = localized_live_pid_name(ui, track.pid);
        row.source = label(ui, track.source);
        row.code = format!("01{:02X}", track.pid.number()).into();
        super::overview::LaneView {
            row,
            minimum,
            maximum,
        }
    }

    pub(super) fn card_action(&mut self, action: crate::CardAction, key: i32, text: SharedString) {
        let position = self.clock.position();
        let lanes = self.lanes(self.file.oldest - position);
        self.cards
            .command(&mut self.view, action, key, text, |index| {
                let lane = lanes.get(index)?;
                lane.at?;
                Some((lane.clone(), position))
            });
    }

    fn present_cards(&mut self, ui: &PreviewWindow, units: UnitPreferences) {
        let position = self.clock.position();
        let cutoff = self.file.oldest - position;
        let lanes = self.lanes(cutoff);
        let mut cards = std::mem::take(&mut self.cards);
        let mut next = None;
        let now = self.instant(cutoff);
        let page = cards.page(
            ui,
            &lanes,
            |id| label(ui, id),
            |id, current, frozen| {
                let (lane, when) = frozen.map_or((current, position), |(lane, when)| (lane, *when));
                let Some(now) = now else {
                    let mut draft = plot::CardDraft::default();
                    draft.card.status = crate::ReadingState::Invalid;
                    return draft;
                };
                let points = self.file.tracks.get(id).and_then(|track| {
                    self.window(
                        track,
                        lane.at,
                        self.file.oldest - when,
                        units,
                        obdium::live_history::MAX_LIVE_HISTORY_SAMPLES_PER_SERIES,
                    )
                });
                if let Some(at) = lane.at {
                    let elapsed = now.saturating_duration_since(at);
                    let delay = 1_000_000_000 - u64::from(elapsed.subsec_nanos());
                    next = Some(next.map_or(delay, |x: u64| x.min(delay)));
                }
                plot::prepare_card(
                    lane,
                    points,
                    now,
                    false,
                    Some(self.epoch),
                    frozen.map(|_| ui.get_language_index()),
                )
            },
        );
        self.cards = cards;
        self.next_age = next.and_then(|delay| position.checked_add(delay));
        ui.global::<crate::CardPanel>().set_recorded(page);
    }

    fn chart(&mut self, ui: &PreviewWindow, units: UnitPreferences) -> ChartData {
        let cutoff = self.file.oldest - self.clock.position();
        let mut lanes = self.lanes(cutoff);
        let panel = ui.global::<PlaybackPanel>();
        let previous = panel.get_plot();
        let (layouts, layout) = presentation::layouts(ui, &lanes, &self.view, previous.layouts);
        panel.set_layout_index(layout);
        let page = self.view.page_of(&mut lanes, &self.file.sources);
        let windows = page
            .iter()
            .map(|lane| {
                let track = self
                    .file
                    .tracks
                    .iter()
                    .find(|t| t.pid == lane.pid && t.source == lane.source)?;
                self.window(track, lane.at, cutoff, units, self.view.limit())
            })
            .collect::<Vec<_>>();
        let Some(now) = self.instant(cutoff) else {
            return ChartData::default();
        };
        // A sample recorded at 2.5 s changes age at 3.5 s, even when the
        // timer has already moved the playhead label to the third second.
        let cursor = windows
            .iter()
            .flatten()
            .filter(|_| self.view.mode != 1)
            .filter_map(|points| {
                points
                    .iter()
                    .rev()
                    .nth(self.view.cursor)?
                    .as_ref()
                    .map(|p| p.observed_at)
            });
        self.next_age = page
            .iter()
            .filter_map(|lane| lane.at)
            .chain(cursor)
            .map(|at| 1_000_000_000 - now.saturating_duration_since(at).subsec_nanos())
            .min()
            .and_then(|delay| self.clock.position().checked_add(u64::from(delay)));
        let (mut rows, axis) =
            plot::project_windows(page, windows, &self.view, now, false, Some(self.epoch));
        for (row, lane) in rows.iter_mut().zip(page) {
            row.title = localized_live_pid_name(ui, lane.pid);
            row.source = label(ui, lane.source);
        }
        presentation::retain_percentiles(&mut rows, previous.traces);
        axis.sync(&mut self.view);
        let sources = std::iter::once(ui.global::<WatchPanel>().get_all_sources())
            .chain(self.file.sources.iter().map(|&id| label(ui, id)))
            .collect();
        let legend = if self.view.mode == 1 {
            presentation::model(previous.legend, presentation::line_names(ui, &rows))
        } else {
            ModelRc::default()
        };
        ChartData {
            stacked: self.view.stacked(),
            common_ticks: presentation::common_ticks(&rows),
            pair: axis.pair,
            time_pin: axis.time_pin,
            layouts,
            traces: ModelRc::new(VecModel::from(rows)),
            legend,
            sources: presentation::model(previous.sources, sources),
            time_ticks: axis.ticks,
            cursor_time: axis.cursor_time,
            cursor_x: axis.cursor_x,
            cursor_positions: axis.positions,
            cursor: self.view.cursor as i32,
            inspecting: self.view.inspecting(),
            max_cursor: self.view.max_cursor as i32,
            page: self.view.page as i32,
            pages: self.view.pages as i32,
        }
    }

    pub fn needs_first_frame(&self) -> bool {
        self.frame.is_none()
    }

    pub fn present(&mut self, ui: &PreviewWindow, units: UnitPreferences, force: bool) {
        let panel = ui.global::<PlaybackPanel>();
        if panel.get_playing() != self.clock.playing() {
            panel.set_playing(self.clock.playing());
        }
        let position = self.clock.position();
        let instant = self.file.instants.partition_point(|&v| v <= position);
        // A held card must never reveal an observation from the future,
        // even when the user rewinds outside the dashboard or via the map.
        if self
            .frame
            .as_ref()
            .is_some_and(|frame| frame.position > position)
        {
            self.cards.retain(|(_, at)| *at <= position);
        }
        if self.frame.is_none() {
            let bins = density(&self.file.instants);
            panel.set_density_peak(bins.iter().copied().max().unwrap_or_default());
            panel.set_density(ModelRc::new(VecModel::from(bins)));
        }
        let language = ui.get_language_index();
        let updated = self
            .frame
            .as_ref()
            .is_none_or(|frame| frame.units != units || frame.language != language);
        if updated {
            panel.set_kind(self.file.kind());
            panel.set_duration(timestamp(ui, self.file.end()));
            panel.set_longest_duration(
                self.longest
                    .map(|(a, b)| timestamp(ui, b - a))
                    .unwrap_or_default(),
            );
            panel.set_total(self.file.instants.len() as i32);
        }
        if force
            || updated
            || self
                .frame
                .as_ref()
                .is_none_or(|frame| frame.position != position)
        {
            panel.set_elapsed(timestamp(ui, position));
            panel.set_interval_start(self.longest.is_some_and(|(a, _)| position == a));
            panel.set_first(position == 0);
            panel.set_last(position == self.file.end());
            panel.set_instant(instant as i32);
            panel.set_position(self.clock.slider() as f32);
            panel.set_speed(self.clock.speed() as i32);
        }
        // Rebuild paths only for a new event, a visible age tick, or a
        // change to the requested view. Slider movement alone is cheap.
        if force
            || updated
            || self
                .frame
                .as_ref()
                .is_none_or(|frame| frame.instant != instant)
            || self.next_age.is_some_and(|due| position >= due)
        {
            if self.cards.active {
                if panel.get_plot().traces.row_count() > 0 {
                    panel.set_plot(ChartData::default());
                }
                self.present_cards(ui, units);
            } else {
                let cards = ui.global::<crate::CardPanel>();
                if cards.get_recorded().active {
                    cards.set_recorded(Default::default());
                }
                panel.set_plot(self.chart(ui, units));
            }
            panel.set_mode(self.view.mode);
            panel.set_filter(self.view.filter as i32);
            panel.set_isolated(self.view.isolated as i32);
            panel.set_window_index(self.view.window as i32);
        }
        self.frame = Some(Frame {
            position,
            instant,
            units,
            language,
        });
    }
}
