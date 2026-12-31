//! Detached, file-wide view. A marker is an index into actual recorded
//! instants. Moving it never supplies a value to the live or playback plots.
use super::super::{plot::axis, COMPARISON_ROWS};
use super::archive::{Archive, Track};
use super::projection::Player;
use crate::{
    FileHit, FileHitKind, FileMarker, FilePage, PlaybackPanel, PreviewWindow, ReadingState,
    WatchTrace,
};
use obdium::scalar::UnitPreferences;
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use std::time::Duration;

#[derive(Clone, Copy, PartialEq)]
struct PageKey {
    page: usize,
    units: UnitPreferences,
    language: i32,
}

pub(super) struct LaneView {
    pub row: WatchTrace,
    pub minimum: i32,
    pub maximum: i32,
}

#[derive(Default)]
pub(super) struct Overview {
    index: usize,
    page: usize,
    focused: usize,
    painted: Option<(PageKey, usize, usize)>,
    lines: Vec<LaneView>,
    breaks: Vec<usize>,
}

fn position(file: &Archive, ns: u64) -> f64 {
    axis::position(Duration::from_nanos(ns), Duration::from_nanos(file.end()))
}

fn hit(file: &Archive, track: &Track, row: &WatchTrace, age: u64) -> FileHit {
    let absent = |kind| FileHit {
        kind,
        ..Default::default()
    };
    if row.status == ReadingState::Invalid {
        return absent(FileHitKind::Invalid);
    }
    let previous = track.samples.partition_point(|s| s.age_ns > age);
    if let Some(sample) = track.samples.get(previous).filter(|s| s.age_ns == age) {
        // The interval model inserts one marker per bounded break. Neither
        // a formatted time nor a rounded pixel coordinate is an identity.
        let gaps = track.samples[..previous]
            .iter()
            .filter(|s| s.gap_after)
            .count();
        let Some(point) = row
            .interval_plot
            .marks
            .row_data(previous + gaps)
            .filter(|p| !p.gap)
        else {
            return absent(FileHitKind::Invalid);
        };
        return FileHit {
            kind: FileHitKind::Sample,
            reading: point.reading,
            y: point.y,
            before_gap: sample.gap_after,
        };
    }
    if file.latest(track, age) == Some(age) {
        return absent(FileHitKind::Missing);
    }
    if track.samples.is_empty() && track.last_read.is_none() {
        return absent(FileHitKind::Waiting);
    }
    if previous < track.samples.len() && previous > 0 && track.samples[previous - 1].gap_after {
        return absent(FileHitKind::Gap);
    }
    absent(FileHitKind::Unsampled)
}

impl Overview {
    pub fn new(player: &Player) -> Self {
        let index = player
            .file
            .instants
            .partition_point(|&ns| ns <= player.clock.position())
            .saturating_sub(1);
        Self {
            index,
            ..Self::default()
        }
    }

    pub fn time(&self, file: &Archive) -> Option<u64> {
        file.instants.get(self.index).copied()
    }

    pub fn select(&mut self, file: &Archive, ordinal: i32) -> bool {
        let Ok(next) = usize::try_from(ordinal) else {
            return false;
        };
        if !(1..=file.instants.len()).contains(&next) || self.index == next - 1 {
            return false;
        }
        self.index = next - 1;
        true
    }

    pub fn change_page(&mut self, file: &Archive, page: i32) -> bool {
        let Ok(page) = usize::try_from(page) else {
            return false;
        };
        if !(1..=file.tracks.len().div_ceil(COMPARISON_ROWS)).contains(&page)
            || self.page == page - 1
        {
            return false;
        }
        self.page = page - 1;
        self.focused = 0;
        true
    }

    pub fn focus(&mut self, ordinal: i32) -> bool {
        let Ok(next) = usize::try_from(ordinal) else {
            return false;
        };
        if next > self.lines.len() || next == self.focused {
            return false;
        }
        self.focused = next;
        true
    }

    fn update_breaks(&mut self, tracks: &[Track], file: &Archive) {
        // A flag identifies the last real point before a break, never
        // an independent observation time.
        self.breaks = tracks
            .iter()
            .enumerate()
            .filter(|(i, _)| self.focused == 0 || self.focused == i + 1)
            .flat_map(|(_, t)| &t.samples)
            .filter(|s| s.gap_after)
            .filter_map(|s| file.instants.binary_search(&(file.oldest - s.age_ns)).ok())
            .collect();
        self.breaks.sort_unstable();
        self.breaks.dedup();
    }

    pub fn nearest(file: &Archive, x: f32) -> i32 {
        if !x.is_finite() || !(0.0..=100.0).contains(&x) {
            return 0;
        }
        let x = f64::from(x);
        let times = &file.instants;
        let right = times.partition_point(|&t| position(file, t) < x);
        let i = if right == 0 {
            0
        } else if right == times.len()
            || x - position(file, times[right - 1]) <= position(file, times[right]) - x
        {
            right - 1
        } else {
            right
        };
        (times.len() - i) as i32
    }

    pub fn present(&mut self, player: &Player, ui: &PreviewWindow, units: UnitPreferences) {
        let file = &player.file;
        let Some(time) = self.time(file) else {
            return;
        };
        let panel = ui.global::<PlaybackPanel>();
        let key = PageKey {
            page: self.page,
            units,
            language: ui.get_language_index(),
        };
        let frame = Some((key, self.focused, self.index));
        if self.painted == frame {
            return;
        }
        let Some(tracks) = file.tracks.chunks(COMPARISON_ROWS).nth(self.page) else {
            return;
        };
        if self.painted.map(|(page, focus, _)| (page.page, focus)) != Some((key.page, self.focused))
        {
            self.update_breaks(tracks, file);
        }
        if self.painted.map(|(page, _, _)| page) != Some(key) {
            self.lines = tracks
                .iter()
                .map(|t| player.overview_row(ui, t, units))
                .collect();
            let rows: Vec<_> = self.lines.iter().map(|line| line.row.clone()).collect();
            panel.set_file_page(FilePage {
                rows: ModelRc::new(VecModel::from(rows)),
                ticks: axis::ticks(Duration::ZERO, Duration::from_nanos(file.end())),
                page: (self.page + 1) as i32,
                pages: file.tracks.len().div_ceil(COMPARISON_ROWS) as i32,
                total: file.instants.len() as i32,
                playhead: position(file, player.clock.position()) as f32,
            });
        }
        self.painted = frame;
        let focus = self.focused.checked_sub(1);
        let selected = focus.and_then(|i| self.lines.get(i));
        let hits: Vec<_> = tracks
            .iter()
            .zip(&self.lines)
            .map(|(track, line)| hit(file, track, &line.row, file.oldest - time))
            .collect();
        let back = |i: &usize| (file.instants.len() - *i) as i32;
        panel.set_file_marker(FileMarker {
            focused: self.focused as i32,
            minimum: selected.map_or(0, |row| row.minimum),
            maximum: selected.map_or(0, |row| row.maximum),
            instant: (self.index + 1) as i32,
            x: position(file, time) as f32,
            time: axis::label(Duration::from_nanos(time)),
            hits: ModelRc::new(VecModel::from(hits)),
            previous_break: self
                .breaks
                .iter()
                .rev()
                .find(|&&i| i < self.index)
                .map_or(0, back),
            next_break: self
                .breaks
                .iter()
                .find(|&&i| i > self.index)
                .map_or(0, back),
            any_break: !self.breaks.is_empty(),
        });
    }

    pub fn reset(ui: &PreviewWindow) {
        let panel = ui.global::<PlaybackPanel>();
        panel.set_file_page(FilePage::default());
        panel.set_file_marker(FileMarker::default());
    }
}
