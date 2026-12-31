//! Bounded, explicit Mode 01 and Mode 22 monitoring for the native Slint preview.

mod history;
mod trend;

use super::diagnostic_view::{custom_pid_display_rows, CustomPidDisplayRow};
use history::History;
use obdium::custom_pid::{CustomPidDefinition, CustomPidRead, CustomPidReadStatus};
use obdium::scalar::UnitPreferences;
use std::time::{Duration, Instant};
pub(crate) use trend::attach;
use trend::Selection;

pub(crate) const MAX_TRACKED: usize = 32;
pub(crate) const MIN_REQUEST_INTERVAL: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum EntryStatus {
    Waiting,
    Reading,
    Observed,
    AdapterNoData,
    NoEcuReply,
    Failed,
    Disconnected,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum AddError {
    DuplicateName,
    Full,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RemoveError {
    Missing,
    Pending,
}

pub(crate) struct Entry {
    pub(crate) id: u64,
    pub(crate) definition: CustomPidDefinition,
    pub(crate) status: EntryStatus,
    pub(crate) observed_at: Option<Instant>,
    pub(crate) rows: Vec<CustomPidDisplayRow>,
    history: History,
}

impl Entry {
    pub(crate) fn has_history(&self) -> bool {
        !self.history.frames.is_empty()
    }
}

#[derive(Clone, Copy)]
struct PendingRead {
    started: Instant,
    id: u64,
}

pub(crate) struct CustomPidMonitor {
    entries: Vec<Entry>,
    selection: Option<Selection>,
    projected: std::cell::Cell<Option<trend::Key>>,
    preferences: UnitPreferences,
    next_id: u64,
    next_index: usize,
    next_due: Option<Instant>,
    pending: Option<PendingRead>,
    running: bool,
}

impl Default for CustomPidMonitor {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            selection: None,
            projected: Default::default(),
            preferences: UnitPreferences::default(),
            next_id: 1,
            next_index: 0,
            next_due: None,
            pending: None,
            running: false,
        }
    }
}

impl CustomPidMonitor {
    pub(crate) fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub(crate) fn is_running(&self) -> bool {
        self.running
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub(crate) fn is_full(&self) -> bool {
        self.entries.len() >= MAX_TRACKED
    }

    pub(crate) fn pending_id(&self) -> Option<u64> {
        self.pending.map(|pending| pending.id)
    }

    pub(crate) fn add(&mut self, definition: CustomPidDefinition) -> Result<u64, AddError> {
        if self
            .entries
            .iter()
            .any(|entry| entry.definition.name() == definition.name())
        {
            return Err(AddError::DuplicateName);
        }
        if self.is_full() {
            return Err(AddError::Full);
        }
        let id = self.next_id;
        self.next_id = self.next_id.checked_add(1).ok_or(AddError::Full)?;
        self.entries.push(Entry {
            id,
            definition,
            status: EntryStatus::Waiting,
            observed_at: None,
            rows: Vec::new(),
            history: History::default(),
        });
        Ok(id)
    }

    pub(crate) fn remove(&mut self, id: u64) -> Result<(), RemoveError> {
        if self.pending_id() == Some(id) {
            return Err(RemoveError::Pending);
        }
        let Some(index) = self.entries.iter().position(|entry| entry.id == id) else {
            return Err(RemoveError::Missing);
        };
        self.entries.remove(index);
        if self.selection.is_some_and(|s| s.id == id) {
            self.selection = None;
        }
        if self.entries.is_empty() {
            self.next_index = 0;
            self.running = false;
            self.next_due = None;
        } else if index < self.next_index {
            self.next_index -= 1;
        } else if self.next_index >= self.entries.len() {
            self.next_index = 0;
        }
        Ok(())
    }

    pub(crate) fn start(&mut self, now: Instant) -> bool {
        if self.entries.is_empty() {
            return false;
        }
        for entry in &mut self.entries {
            if entry.status == EntryStatus::Disconnected {
                entry.status = EntryStatus::Waiting;
            }
        }
        self.running = true;
        if self.next_due.is_none_or(|due| now >= due) {
            self.next_due = Some(now);
        }
        true
    }

    pub(crate) fn stop(&mut self) {
        self.running = false;
    }

    pub(crate) fn begin_due_request(
        &mut self,
        now: Instant,
        session_ready: bool,
    ) -> Option<(u64, CustomPidDefinition)> {
        if !self.running || self.pending.is_some() || !session_ready {
            return None;
        }
        if self.next_due.is_some_and(|due| now < due) || self.entries.is_empty() {
            return None;
        }

        let index = self.next_index % self.entries.len();
        let entry = &mut self.entries[index];
        entry.status = EntryStatus::Reading;
        let id = entry.id;
        let definition = entry.definition.clone();
        self.pending = Some(PendingRead { id, started: now });
        self.next_index = (index + 1) % self.entries.len();
        self.next_due = Some(now + MIN_REQUEST_INTERVAL);
        Some((id, definition))
    }

    pub(crate) fn complete(
        &mut self,
        id: u64,
        read: &CustomPidRead,
        preferences: UnitPreferences,
        observed_at: Instant,
        now: Instant,
    ) -> bool {
        let Some(pending) = self.pending.filter(|pending| pending.id == id) else {
            return false;
        };
        if self.preferences != preferences {
            self.apply_preferences(preferences);
        }
        let Some(entry) = self.entries.iter_mut().find(|entry| entry.id == id) else {
            self.pending = None;
            return false;
        };
        if read.definition != entry.definition
            || observed_at < pending.started
            || observed_at > now
            || !entry.history.record(observed_at, read)
        {
            return self.fail(id, now);
        }
        entry.status = match read.status {
            CustomPidReadStatus::Observed => EntryStatus::Observed,
            CustomPidReadStatus::AdapterNoData => EntryStatus::AdapterNoData,
            CustomPidReadStatus::NoEcuReply => EntryStatus::NoEcuReply,
        };
        entry.observed_at = Some(observed_at);
        entry.rows = custom_pid_display_rows(read, preferences);
        self.pending = None;
        self.refresh_selection();
        true
    }

    pub(crate) fn fail(&mut self, id: u64, now: Instant) -> bool {
        let Some(pending) = self.pending.filter(|pending| pending.id == id) else {
            return false;
        };
        if let Some(entry) = self.entries.iter_mut().find(|entry| entry.id == id) {
            entry.status = EntryStatus::Failed;
            entry.rows.clear();
            entry.observed_at = None;
            if now >= pending.started {
                entry.history.failed(now);
            }
        }
        self.pending = None;
        self.refresh_selection();
        true
    }

    pub(crate) fn apply_preferences(&mut self, preferences: UnitPreferences) {
        self.preferences = preferences;
        for entry in &mut self.entries {
            for row in &mut entry.rows {
                row.set_preferences(preferences);
            }
        }
    }

    pub(crate) fn disconnect(&mut self) -> bool {
        if self.pending.is_none()
            && !self.running
            && self.selection.is_none()
            && self.entries.iter().all(|entry| {
                matches!(
                    entry.status,
                    EntryStatus::Waiting | EntryStatus::Disconnected
                )
            })
        {
            return false;
        }
        self.running = false;
        self.pending = None;
        self.selection = None;
        self.next_due = None;
        self.projected.set(None);
        self.next_index = 0;
        for entry in &mut self.entries {
            entry.status = EntryStatus::Disconnected;
            entry.observed_at = None;
            entry.rows.clear();
            entry.history = History::default();
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use obdium::custom_pid::CustomPidMode;

    fn definition(name: &str, did: &str) -> CustomPidDefinition {
        CustomPidDefinition::new(name, did, 1, "A", "RPM", "synthetic test definition")
            .expect("valid synthetic custom PID definition")
    }

    fn result(definition: &CustomPidDefinition) -> CustomPidRead {
        obdium::custom_pid::decode_custom_pid_response(
            "7E8 04 62 F1 00 2A",
            definition,
            &[obdium::pid_support::EcuSource::Can11(0x7e8)],
        )
        .unwrap()
    }

    #[test]
    fn tracking_is_bounded_and_names_are_unique() {
        let mut monitor = CustomPidMonitor::default();
        for index in 0..MAX_TRACKED {
            let name = format!("PID {index}");
            let did = format!("{index:04X}");
            monitor
                .add(definition(&name, &did))
                .expect("within capacity");
        }
        assert_eq!(monitor.entries().len(), MAX_TRACKED);
        assert_eq!(
            monitor.add(definition("PID 0", "F100")),
            Err(AddError::DuplicateName)
        );
        assert_eq!(
            monitor.add(definition("PID 32", "F120")),
            Err(AddError::Full)
        );
    }

    #[test]
    fn monitor_keeps_mode01_definition_identity() {
        let definition = CustomPidDefinition::new_for_mode(
            CustomPidMode::Mode01,
            "Engine speed",
            "0C",
            2,
            "(A * 256 + B) / 4",
            "RPM",
            "synthetic test definition",
        )
        .expect("valid synthetic Mode 01 definition");
        let mut monitor = CustomPidMonitor::default();
        monitor.add(definition.clone()).expect("definition tracked");

        assert_eq!(
            monitor.entries()[0].definition.mode(),
            CustomPidMode::Mode01
        );
        assert_eq!(monitor.entries()[0].definition.identifier(), 0x0C);
    }

    #[test]
    fn requests_are_single_flight_and_at_least_one_second_apart() {
        let start = Instant::now();
        let mut monitor = CustomPidMonitor::default();
        let first = monitor.add(definition("First", "F100")).unwrap();
        let second = monitor.add(definition("Second", "F101")).unwrap();
        assert!(monitor.start(start));

        assert!(monitor.begin_due_request(start, false).is_none());
        assert_eq!(
            monitor.begin_due_request(start, true).map(|(id, _)| id),
            Some(first)
        );
        assert!(monitor
            .begin_due_request(start + Duration::from_secs(2), true)
            .is_none());
        assert!(monitor.complete(
            first,
            &result(&monitor.entries()[0].definition),
            UnitPreferences::default(),
            start + Duration::from_millis(100),
            start + Duration::from_millis(100)
        ));
        assert!(monitor
            .begin_due_request(start + Duration::from_millis(999), true)
            .is_none());
        assert_eq!(
            monitor
                .begin_due_request(start + Duration::from_secs(1), true)
                .map(|(id, _)| id),
            Some(second)
        );
    }

    #[test]
    fn stopping_finishes_only_the_in_flight_read() {
        let start = Instant::now();
        let mut monitor = CustomPidMonitor::default();
        let id = monitor.add(definition("First", "F100")).unwrap();
        assert!(monitor.start(start));
        assert_eq!(
            monitor.begin_due_request(start, true).map(|(id, _)| id),
            Some(id)
        );
        monitor.stop();
        assert!(monitor
            .begin_due_request(start + Duration::from_secs(3), true)
            .is_none());
        assert!(monitor.complete(
            id,
            &result(&monitor.entries()[0].definition),
            UnitPreferences::default(),
            start + Duration::from_millis(200),
            start + Duration::from_millis(200)
        ));
        assert!(!monitor.is_running());
        assert!(monitor.pending_id().is_none());
        assert!(monitor.start(start + Duration::from_millis(500)));
        assert!(monitor
            .begin_due_request(start + Duration::from_millis(500), true)
            .is_none());
        assert_eq!(
            monitor
                .begin_due_request(start + Duration::from_secs(1), true)
                .map(|(next_id, _)| next_id),
            Some(id)
        );
    }

    #[test]
    fn disconnect_discards_pending_and_stale_observations() {
        let start = Instant::now();
        let mut monitor = CustomPidMonitor::default();
        let id = monitor.add(definition("First", "F100")).unwrap();
        assert!(monitor.start(start));
        assert_eq!(
            monitor.begin_due_request(start, true).map(|(id, _)| id),
            Some(id)
        );

        monitor.disconnect();

        let entry = &monitor.entries()[0];
        assert_eq!(entry.status, EntryStatus::Disconnected);
        assert!(entry.observed_at.is_none());
        assert!(entry.rows.is_empty());
        assert!(monitor.pending_id().is_none());
        assert!(!monitor.is_running());
        assert!(monitor
            .begin_due_request(start + Duration::from_secs(10), true)
            .is_none());
    }

    #[test]
    fn pending_definition_cannot_be_removed() {
        let start = Instant::now();
        let mut monitor = CustomPidMonitor::default();
        let id = monitor.add(definition("First", "F100")).unwrap();
        assert!(monitor.start(start));
        assert_eq!(
            monitor.begin_due_request(start, true).map(|(id, _)| id),
            Some(id)
        );
        assert_eq!(monitor.remove(id), Err(RemoveError::Pending));
        assert!(monitor.fail(id, start));
        assert_eq!(monitor.remove(id), Ok(()));
        assert!(monitor.is_empty());
    }
}
