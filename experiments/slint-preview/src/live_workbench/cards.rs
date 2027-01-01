//! A card is a view of one immutable run channel or archive track.
//! Never address a sensor by its translated label or filtered position.
use super::{plot, presentation, Board, Lane, View};
use crate::{
    diagnostic_view, localized_live_pid_name, search::search_label, CardAction, CardPage,
    CardPanel, DashboardCard, PreviewWindow, WatchState,
};
use obdium::live_history::{
    LiveHistory, LiveHistorySeries, MAX_LIVE_HISTORY_SAMPLES_PER_SERIES, MAX_LIVE_HISTORY_SERIES,
};
use obdium::scalar::UnitPreferences;
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

const PAGE_SIZE: usize = 6;
const MAX_QUERY_BYTES: usize = 256;

pub(super) type LiveCards = Cards<(Lane, Option<LiveHistorySeries>)>;

// Both producers fix their (PID, source) order at creation. A new monitor
// or a successful file replacement always constructs a new deck.
pub(super) struct Cards<H> {
    pub(super) active: bool,
    query: SharedString,
    rejected: bool,
    page: usize,
    only_priority: bool,
    priority: BTreeSet<usize>,
    held: BTreeMap<usize, H>,
    visible: Vec<usize>,
    matches: usize,
    model: std::rc::Rc<VecModel<DashboardCard>>,
}

impl<H> Default for Cards<H> {
    fn default() -> Self {
        Self {
            active: false,
            query: SharedString::default(),
            rejected: false,
            page: 0,
            only_priority: false,
            priority: BTreeSet::new(),
            held: BTreeMap::new(),
            visible: Vec::new(),
            matches: 0,
            model: Default::default(),
        }
    }
}

impl<H> Cards<H> {
    pub(super) fn retain(&mut self, keep: impl Fn(&H) -> bool) {
        self.held.retain(|_, value| keep(value));
    }

    pub(super) fn command(
        &mut self,
        view: &mut View,
        action: CardAction,
        key: i32,
        query: SharedString,
        capture: impl FnOnce(usize) -> Option<H>,
    ) {
        use CardAction::*;
        if action == Open {
            self.active = true;
            return;
        }
        if !self.active {
            return;
        }
        match action {
            Back => self.active = false,
            Search => {
                self.rejected = query.len() > MAX_QUERY_BYTES;
                self.query = if self.rejected {
                    SharedString::default()
                } else {
                    query
                };
                self.page = 0;
            }
            PriorityOnly => {
                self.only_priority = !self.only_priority;
                self.page = 0;
            }
            ReleaseAll => self.held.clear(),
            Previous => self.page = self.page.saturating_sub(1),
            Next if (self.page + 1) * PAGE_SIZE < self.matches => self.page += 1,
            Hold | Prioritize | Chart => {
                let Some(id) = usize::try_from(key)
                    .ok()
                    .and_then(|i| i.checked_sub(1))
                    .filter(|i| self.visible.contains(i))
                else {
                    return;
                };
                if action == Hold {
                    use std::collections::btree_map::Entry;
                    match self.held.entry(id) {
                        Entry::Occupied(entry) => {
                            entry.remove();
                        }
                        Entry::Vacant(entry) => {
                            if let Some(sample) = capture(id) {
                                entry.insert(sample);
                            }
                        }
                    }
                } else if action == Prioritize {
                    if !self.priority.remove(&id) {
                        self.priority.insert(id);
                    }
                    self.page = 0;
                } else {
                    // Open the current trace in the original order, independent of
                    // the held reading, the text filter and the previous overlay.
                    view.mode = 0;
                    view.compare_pid = None;
                    view.filter = 0;
                    view.select_page(id / view.per_page());
                    view.isolated = 1 + id % view.per_page();
                    self.active = false;
                }
            }
            _ => {}
        }
    }

    pub(super) fn page<S: Copy>(
        &mut self,
        ui: &PreviewWindow,
        lanes: &[Lane<S>],
        source: impl Fn(S) -> SharedString,
        mut read: impl FnMut(usize, &Lane<S>, Option<&H>) -> plot::CardDraft,
    ) -> CardPage {
        if lanes.len() > MAX_LIVE_HISTORY_SERIES {
            self.visible.clear();
            return CardPage {
                active: true,
                unavailable: true,
                ..Default::default()
            };
        }
        let query = search_label(&self.query);
        let mut matches = Vec::new();
        if !self.rejected {
            for (id, lane) in lanes.iter().enumerate() {
                let priority = self.priority.contains(&id);
                if self.only_priority && !priority {
                    continue;
                }
                let title = localized_live_pid_name(ui, lane.pid);
                let label = source(lane.source);
                let code = format!("01{:02X}", lane.pid.number());
                if !query.is_empty() {
                    let text = search_label(&format!("{title} {code} {label}"));
                    if !query.split_whitespace().all(|term| text.contains(term)) {
                        continue;
                    }
                }
                matches.push((id, priority, title, code, label));
            }
        }
        matches.sort_by_key(|(_, priority, ..)| !priority);
        self.matches = matches.len();
        let pages = self.matches.div_ceil(PAGE_SIZE).max(1);
        self.page = self.page.min(pages - 1);
        self.visible.clear();
        let mut drafts = Vec::new();
        for (id, priority, title, code, label) in matches
            .into_iter()
            .skip(self.page * PAGE_SIZE)
            .take(PAGE_SIZE)
        {
            let held = self.held.get(&id);
            let mut draft = read(id, &lanes[id], held);
            draft.card.key = (id + 1) as i32;
            draft.card.title = title;
            draft.card.code = code.into();
            draft.card.source = label;
            draft.card.priority = priority;
            draft.card.held = held.is_some();
            self.visible.push(id);
            drafts.push(draft);
        }
        plot::align_cards(&mut drafts);
        let mut rows = Vec::with_capacity(drafts.len());
        for draft in drafts {
            let mut item = draft.card;
            for value in [
                &mut item.value,
                &mut item.span,
                &mut item.axis_low,
                &mut item.axis_high,
                &mut item.axis_start,
                &mut item.axis_end,
                &mut item.file_time,
                &mut item.low,
                &mut item.high,
                &mut item.mean,
                &mut item.change_scale,
                &mut item.peak_delta,
            ] {
                if !value.is_empty() {
                    *value = ui.invoke_measurement_text(value.clone(), ui.get_language_index());
                }
            }
            rows.push(item);
        }
        // Keep the focused button and the editor alive across acquisition ticks.
        if self.model.row_count() == rows.len() {
            for (index, row) in rows.into_iter().enumerate() {
                if self.model.row_data(index).as_ref() != Some(&row) {
                    self.model.set_row_data(index, row);
                }
            }
        } else {
            self.model.set_vec(rows);
        }
        CardPage {
            active: true,
            unavailable: false,
            query: self.query.clone(),
            invalid: self.rejected,
            only_priority: self.only_priority,
            total: lanes.len() as i32,
            matched: self.matches as i32,
            page: self.page as i32,
            pages: pages as i32,
            held: self.held.len() as i32,
            priorities: self.priority.len() as i32,
            rows: ModelRc::from(self.model.clone()),
        }
    }
}

impl Board {
    pub(super) fn card_action(&mut self, action: CardAction, key: i32, query: SharedString) {
        let Some(run) = &self.run else { return };
        let (lanes, history, _) = run.data();
        self.cards
            .command(&mut self.view, action, key, query, |index| {
                let lane = lanes.get(index)?;
                lane.at?;
                let series = history
                    .series_for(lane.pid)
                    .find(|s| s.source == lane.source);
                Some((lane.clone(), series.cloned()))
            });
    }
}

impl LiveCards {
    pub(super) fn present(
        &mut self,
        lanes: &[Lane],
        history: &LiveHistory,
        ui: &PreviewWindow,
        units: UnitPreferences,
        now: Instant,
        state: WatchState,
    ) {
        let page = self.page(
            ui,
            lanes,
            |id| presentation::source_text(ui, id),
            |_, lane, hold| {
                let (lane, samples) = match hold {
                    Some((lane, Some(series))) => {
                        (lane, diagnostic_view::history_samples(series, units))
                    }
                    Some((lane, None)) => (lane, Some(Vec::new())),
                    None => (
                        lane,
                        plot::window(history, lane, units, MAX_LIVE_HISTORY_SAMPLES_PER_SERIES),
                    ),
                };
                plot::prepare_card(
                    lane,
                    samples,
                    now,
                    state == WatchState::Running,
                    None,
                    hold.map(|_| ui.get_language_index()),
                )
            },
        );
        ui.global::<CardPanel>().set_live(page);
    }
}
