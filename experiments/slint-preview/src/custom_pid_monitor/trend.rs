//! The chart only reads the tracked monitor. Its cursor never requests data.
mod example;
mod projection;
pub(super) use projection::Key;

use super::{CustomPidMonitor, Entry};
use crate::{diagnostic_view, CustomTrendAction, CustomTrendPanel, PreviewWindow};
use obdium::pid_support::EcuSource;
use slint::ComponentHandle;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Selection {
    pub(super) id: u64,
    source: Option<EcuSource>,
    second: Option<EcuSource>,
    pinned: Option<Instant>,
    reference: Option<Instant>,
    zoom: Option<(Instant, Instant)>,
}

impl Selection {
    fn new(entry: &Entry) -> Self {
        Self {
            id: entry.id,
            source: entry.history.sources().first().copied(),
            second: None,
            pinned: None,
            reference: None,
            zoom: None,
        }
    }

    // Keep both bounds tied to requests, never to moving deque offsets.
    fn window(self, entry: &Entry) -> Option<std::ops::RangeInclusive<usize>> {
        let (a, b) = self.zoom?;
        let frames = &entry.history.frames;
        let start = frames.iter().position(|f| f.at == a)?;
        let end = frames.iter().position(|f| f.at == b)?;
        (start < end).then_some(start..=end)
    }

    fn frames(self, entry: &Entry) -> Vec<&super::history::Frame> {
        let all = &entry.history.frames;
        match self.window(entry) {
            Some(range) => all.range(range).collect(),
            None => all.iter().collect(),
        }
    }

    fn sources(&self, entry: &Entry) -> Vec<EcuSource> {
        let mut sources = entry.history.sources();
        // Keep the address even if the last attempt involving this ECU expires.
        for source in [self.source, self.second].into_iter().flatten() {
            if let Err(index) = sources.binary_search(&source) {
                sources.insert(index, source);
            }
        }
        sources
    }
}

impl CustomPidMonitor {
    fn selected(&self) -> Option<(&Entry, Selection)> {
        let selection = self.selection?;
        let entry = self.entries.iter().find(|entry| entry.id == selection.id)?;
        Some((entry, selection))
    }

    pub(super) fn refresh_selection(&mut self) {
        if let Some((entry, selection)) = self.selected() {
            if selection.source.is_none() {
                self.selection = Some(Selection {
                    source: entry.history.sources().first().copied(),
                    ..selection
                });
            }
        }
    }

    fn select_trend(&mut self, action: CustomTrendAction, back: i32, key: &str) -> bool {
        use CustomTrendAction::*;
        match action {
            Open | Definition => {
                let found = self.entries.iter().find(|entry| {
                    entry.has_history()
                        && match action {
                            Open => !key.is_empty() && entry.id.to_string() == key,
                            _ => self.selection.is_some() && entry.definition.name() == key,
                        }
                });
                let Some(entry) = found else { return false };
                self.selection = Some(Selection::new(entry));
            }
            Ecu | Compare | Second | Inspect | Follow | Reference | Zoom => {
                let Some((entry, mut selection)) = self.selected() else {
                    return false;
                };
                match action {
                    Ecu | Second => {
                        let found = selection
                            .sources(entry)
                            .into_iter()
                            .find(|source| diagnostic_view::source_text(*source) == key);
                        let Some(source) = found else { return false };
                        if action == Second {
                            if selection.second.is_none() || Some(source) == selection.source {
                                return false;
                            }
                            selection.second = Some(source);
                        } else {
                            if selection.second == Some(source) {
                                selection.second = selection.source;
                            }
                            selection.source = Some(source);
                        }
                    }
                    Compare => {
                        selection.second = if selection.second.is_some() {
                            None
                        } else {
                            selection
                                .sources(entry)
                                .into_iter()
                                .find(|source| Some(*source) != selection.source)
                        };
                    }
                    Reference => {
                        if selection.reference.is_some() {
                            selection.reference = None;
                            selection.zoom = None;
                        } else {
                            let frames = &entry.history.frames;
                            let Some(at) = selection.pinned.or_else(|| frames.back().map(|f| f.at))
                            else {
                                return false;
                            };
                            // Never silently rebase a reference onto a newer request.
                            if !frames.iter().any(|frame| frame.at == at) {
                                return false;
                            }
                            selection.reference = Some(at);
                        }
                    }
                    Zoom => {
                        if selection.zoom.take().is_none() {
                            let frames = &entry.history.frames;
                            let Some(a) = selection.reference else {
                                return false;
                            };
                            let Some(b) = selection.pinned.or_else(|| frames.back().map(|f| f.at))
                            else {
                                return false;
                            };
                            selection.zoom = Some((a.min(b), a.max(b)));
                            if selection.window(entry).is_none() {
                                return false;
                            }
                            selection.pinned = Some(b);
                        }
                    }
                    Inspect => {
                        let frames = selection.frames(entry);
                        let Some(index) = usize::try_from(back)
                            .ok()
                            .and_then(|offset| frames.len().checked_sub(offset))
                        else {
                            return false;
                        };
                        let Some(frame) = frames.get(index) else {
                            return false;
                        };
                        selection.pinned = Some(frame.at);
                    }
                    _ => {
                        selection.pinned = None;
                        selection.zoom = None;
                    }
                }
                self.selection = Some(selection);
            }
            Back => self.selection = None,
            Example => return false,
        }
        true
    }

    pub(crate) fn present_trend(&self, ui: &PreviewWindow, now: Instant) {
        let panel = ui.global::<CustomTrendPanel>();
        if panel.get_example() && !ui.get_native_active() && !self.is_running() {
            return;
        }
        self.display(ui, now, false);
    }

    fn display(&self, ui: &PreviewWindow, now: Instant, example: bool) {
        let panel = ui.global::<CustomTrendPanel>();
        panel.set_example(example);
        let Some((entry, selection)) = self.selected() else {
            if panel.get_active() {
                panel.set_active(false);
                panel.set_curve(Default::default());
                panel.set_cursor(Default::default());
                panel.set_age(Default::default());
            }
            return;
        };
        let Some(last) = entry.history.frames.back() else {
            return;
        };
        panel.set_age(
            now.saturating_duration_since(last.at)
                .as_secs()
                .to_string()
                .into(),
        );
        panel.set_reading(entry.status == super::EntryStatus::Reading);
        let key = projection::Key::new(self, selection, last.at);
        if !panel.get_active() || self.projected.get() != Some(key) {
            let previous = panel.get_curve();
            let mut curve = projection::curve(self, entry, selection);
            // Slint closes a popup when its model is replaced. A new reading
            // changes the plot, but usually leaves all three choices intact.
            use slint::Model;
            for (current, old) in [
                (&mut curve.definitions, previous.definitions),
                (&mut curve.sources, previous.sources),
                (&mut curve.alternatives, previous.alternatives),
            ] {
                if current.iter().eq(old.iter()) {
                    *current = old;
                }
            }
            panel.set_curve(curve);
            self.projected.set(Some(key));
        }
        panel.set_cursor(projection::cursor(entry, selection));
        panel.set_active(true);
    }
}

pub(crate) fn attach(ui: &PreviewWindow, monitor: &Rc<RefCell<CustomPidMonitor>>) {
    let weak = ui.as_weak();
    // Offsets descend from oldest to newest. Never wrap at either edge.
    ui.global::<CustomTrendPanel>()
        .on_band_neighbor(|attempts, cursor, earlier| {
            use slint::Model;
            if earlier {
                attempts.iter().take_while(|back| *back > cursor).last()
            } else {
                attempts.iter().find(|back| *back < cursor)
            }
            .unwrap_or_default()
        });
    let monitor = Rc::clone(monitor);
    // Example readings have no path to the live scheduler, export or session.
    let preview = RefCell::new(None::<CustomPidMonitor>);
    ui.global::<CustomTrendPanel>()
        .on_control(move |action, back, key| {
            let Some(ui) = weak.upgrade() else { return };
            let panel = ui.global::<CustomTrendPanel>();
            let now = Instant::now();
            if action == CustomTrendAction::Back {
                preview.take();
                monitor.borrow_mut().selection = None;
                monitor.borrow().display(&ui, now, false);
                return;
            }
            if ui.get_workbench_page() != 2 {
                return;
            }
            if action == CustomTrendAction::Example {
                if ui.get_native_active() || monitor.borrow().is_running() || panel.get_active() {
                    return;
                }
                if let Some(mut example) = example::build(now) {
                    example.apply_preferences(monitor.borrow().preferences);
                    example.display(&ui, now, true);
                    preview.replace(Some(example));
                }
                return;
            }
            if panel.get_example() {
                if let Some(example) = preview.borrow_mut().as_mut() {
                    if !ui.get_native_active() && example.select_trend(action, back, &key) {
                        example.display(&ui, now, true);
                    }
                }
            } else {
                let mut monitor = monitor.borrow_mut();
                if monitor.select_trend(action, back, &key) {
                    monitor.display(&ui, now, false);
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn zoom_stays_fixed_until_the_first_endpoint_rolls_off() {
        use CustomTrendAction::*;
        let now = Instant::now();
        let mut monitor = example::build(now).unwrap();
        assert!(monitor.select_trend(Inspect, 27, ""));
        assert!(monitor.select_trend(Reference, 0, ""));
        assert!(monitor.select_trend(Follow, 0, ""));
        assert!(monitor.select_trend(Zoom, 0, ""));
        monitor.entries[0]
            .history
            .failed(now + Duration::from_secs(1));
        let (entry, selection) = monitor.selected().unwrap();
        assert_eq!(selection.frames(entry).len(), 27);
        let cursor = projection::cursor(entry, selection);
        assert_eq!(cursor.retained, 28);
        assert!(!cursor.following && !cursor.zoom_expired);
        for tick in 2..=34 {
            monitor.entries[0]
                .history
                .failed(now + Duration::from_secs(tick));
        }
        let (entry, selection) = monitor.selected().unwrap();
        let cursor = projection::cursor(entry, selection);
        assert!(cursor.zoom_expired && cursor.reference_expired);
        assert_eq!(cursor.back, 35);
        assert!(cursor.elapsed.is_empty());
        assert!(monitor.select_trend(Zoom, 0, ""));
        assert!(monitor.selection.unwrap().zoom.is_none());
    }

    #[test]
    fn reference_tracks_the_same_request_and_expires_without_rebasing() {
        let now = Instant::now();
        let mut monitor = example::build(now).unwrap();
        assert!(monitor.select_trend(CustomTrendAction::Inspect, 27, ""));
        assert!(monitor.select_trend(CustomTrendAction::Reference, 0, ""));
        assert!(monitor.select_trend(CustomTrendAction::Follow, 0, ""));
        monitor.entries[0]
            .history
            .failed(now + Duration::from_secs(1));
        let (entry, selection) = monitor.selected().unwrap();
        let cursor = projection::cursor(entry, selection);
        assert_eq!(cursor.reference_back, 28);
        assert!(cursor.primary_change.is_empty());
        for tick in 2..=61 {
            monitor.entries[0]
                .history
                .failed(now + Duration::from_secs(tick));
        }
        let (entry, selection) = monitor.selected().unwrap();
        let cursor = projection::cursor(entry, selection);
        assert_eq!(cursor.reference_back, 0);
        assert!(cursor.reference_expired && cursor.elapsed.is_empty());
        assert!(monitor.select_trend(CustomTrendAction::Reference, 0, ""));
        assert!(monitor.selection.unwrap().reference.is_none());
    }
}
