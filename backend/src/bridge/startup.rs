//! Page announcements are idempotent. Only a fresh, idle page may initiate
//! its one automatic connection. Manual attempts also retire that opportunity.
use super::{custom_pid::Registry, parse_request_id};
use serde::Serialize;
use std::sync::{Mutex, MutexGuard, TryLockError};
use std::time::{Duration, Instant};

const AUTO_WINDOW: Duration = Duration::from_secs(5);

#[derive(Default)]
pub(super) struct PageState {
    highest: u128,
    current: Option<u128>,
    automatic_since: Option<Instant>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Ready {
    page_id: Option<String>,
    occupied: bool,
}

impl PageState {
    pub(super) fn current(&self) -> Option<u128> {
        self.current
    }

    pub(super) fn announce(
        &mut self,
        payload: &str,
        occupied: bool,
        now: Instant,
    ) -> Option<Ready> {
        // If session storage is unavailable, the page has no ordered ID. It
        // can still use the manual connection controls, never a saved request.
        if payload == "null" {
            self.current = None;
            self.automatic_since = None;
            return Some(Ready {
                page_id: None,
                occupied,
            });
        }
        let page = payload.strip_prefix('"')?.strip_suffix('"')?;
        let id = parse_request_id(page)?;
        if id > self.highest {
            self.highest = id;
            self.current = Some(id);
            self.automatic_since = (!occupied).then_some(now);
        } else if self.current != Some(id) {
            return None;
        }
        if occupied {
            self.automatic_since = None;
        }
        Some(Ready {
            page_id: Some(page.to_owned()),
            occupied,
        })
    }

    pub(super) fn retire_automatic(&mut self) {
        self.automatic_since = None;
    }

    pub(super) fn take_request(&mut self, automatic_page: Option<&str>, now: Instant) -> bool {
        let Some(page) = automatic_page else {
            self.retire_automatic();
            return true;
        };
        if !parse_request_id(page).is_some_and(|id| self.current == Some(id)) {
            return false;
        }
        self.automatic_since
            .take()
            .and_then(|start| now.checked_duration_since(start))
            .is_some_and(|age| age < AUTO_WINDOW)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Skip {
    Active,
    Busy,
    Expired,
    Unavailable,
}

// Never block a second worker on the adapter opening. The dedicated flight
// guard spans only that attempt, not VIN queries or the lifetime of a session.
pub(super) fn reserve<'a, T>(
    flight: &'a Mutex<()>,
    active: &Mutex<Option<T>>,
    registry: &Mutex<Registry>,
    automatic_page: Option<&str>,
    now: impl FnOnce() -> Instant,
) -> Result<MutexGuard<'a, ()>, Skip> {
    let permit = flight.try_lock().map_err(|error| match error {
        TryLockError::WouldBlock => Skip::Busy,
        TryLockError::Poisoned(_) => Skip::Unavailable,
    })?;
    let slot = active.lock().map_err(|_| Skip::Unavailable)?;
    if slot.is_some() {
        return Err(Skip::Active);
    }
    let mut registry = registry.lock().map_err(|_| Skip::Unavailable)?;
    if !registry.page.take_request(automatic_page, now()) {
        return Err(Skip::Expired);
    }
    Ok(permit)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const FIRST: &str = "00000000000000010000000000000001";
    const SECOND: &str = "00000000000000020000000000000001";

    #[test]
    fn only_a_current_idle_page_receives_one_short_lived_attempt() {
        let start = Instant::now();
        for occupied in [false, true] {
            for delay in [
                Duration::ZERO,
                AUTO_WINDOW - Duration::from_millis(1),
                AUTO_WINDOW,
            ] {
                let mut page = PageState::default();
                let signal = json!(FIRST).to_string();
                let reply = page.announce(&signal, occupied, start).unwrap();
                assert_eq!(
                    serde_json::to_value(reply).unwrap(),
                    json!({"pageId": FIRST, "occupied": occupied})
                );
                let at = start + delay;
                assert!(page.announce(&signal, false, at).is_some());
                assert!(!page.take_request(Some(SECOND), at));
                assert_eq!(
                    page.take_request(Some(FIRST), at),
                    !occupied && delay < AUTO_WINDOW
                );
                assert!(page.announce(&signal, false, at).is_some());
                assert!(!page.take_request(Some(FIRST), at));
            }
        }
    }

    #[test]
    fn retired_manual_or_unidentified_pages_never_connect_automatically() {
        let mut page = PageState::default();
        let now = Instant::now();
        let first = json!(FIRST).to_string();
        let second = json!(SECOND).to_string();
        assert!(page.announce(&first, false, now).is_some());
        assert!(page.take_request(None, now));
        assert!(!page.take_request(Some(FIRST), now));
        assert!(page.announce(&second, false, now).is_some());
        assert!(page.announce(&first, false, now).is_none());
        assert!(!page.take_request(Some(FIRST), now));
        let reply = page.announce("null", false, now).unwrap();
        assert_eq!(
            serde_json::to_value(reply).unwrap(),
            json!({"pageId":null,"occupied":false})
        );
        assert!(page.announce(&second, false, now).is_none());
        assert!(!page.take_request(Some(SECOND), now));
        assert!(page.take_request(None, now));
    }

    #[test]
    fn opening_or_retiring_a_session_cannot_rearm_the_same_page() {
        let start = Instant::now();
        for busy in [true, false] {
            let mut registry = Registry::default();
            let hello = json!(FIRST).to_string();
            let initial = registry.page_loaded(&hello, busy, start).unwrap();
            assert_eq!(initial.occupied, busy);
            if !busy {
                registry.bind(Some((5, 0)));
                let status = registry.page_loaded(&hello, false, start).unwrap();
                assert!(status.occupied);
                registry.bind(None);
            }
            assert!(!registry.page_loaded(&hello, false, start).unwrap().occupied);
            assert!(!registry.page.take_request(Some(FIRST), start));
            assert!(registry.page.take_request(None, start));
        }
    }

    #[test]
    fn a_queued_request_rechecks_the_page_at_dispatch() {
        let registry = Mutex::new(Registry::default());
        let flight = Mutex::new(());
        let slot = Mutex::new(None::<usize>);
        let now = Instant::now();
        let automatic = serde_json::from_value::<crate::bridge::ConnectPayload>(json!({
            "serialPort":"SIMULATED", "baudRate":38400, "protocol":0, "automaticPage":FIRST
        }))
        .unwrap();
        assert_eq!(automatic.automatic_page.as_deref(), Some(FIRST));
        for page in [FIRST, SECOND] {
            registry
                .lock()
                .unwrap()
                .page_loaded(&json!(page).to_string(), false, now)
                .unwrap();
        }
        let mut dispatched = 0;
        for (page, age) in [
            (automatic.automatic_page.as_deref(), Duration::ZERO),
            (Some(SECOND), AUTO_WINDOW),
            (None, Duration::ZERO),
        ] {
            if let Ok(_permit) = reserve(&flight, &slot, &registry, page, || now + age) {
                dispatched += 1;
                assert_eq!(page, None);
            }
        }
        assert_eq!(dispatched, 1);
        assert!(
            serde_json::from_value::<crate::bridge::ConnectPayload>(json!({
                "serialPort":"SIMULATED","baudRate":38400,"protocol":0,"automatic":true
            }))
            .is_err()
        );
    }

    #[test]
    fn simultaneous_manual_and_automatic_requests_cannot_replace_the_active_session() {
        let registry = Mutex::new(Registry::default());
        let flight = Mutex::new(());
        let slot = Mutex::new(None);
        let now = Instant::now();
        registry
            .lock()
            .unwrap()
            .page_loaded(&json!(FIRST).to_string(), false, now)
            .unwrap();
        let begin = |auto| reserve(&flight, &slot, &registry, auto, || now);
        let pending = begin(Some(FIRST)).unwrap();
        assert_eq!(begin(None).unwrap_err(), Skip::Busy);
        assert!(registry.try_lock().is_ok());
        *slot.try_lock().unwrap() = Some(42);
        drop(pending);
        assert_eq!(begin(Some(FIRST)).unwrap_err(), Skip::Active);
        assert_eq!(begin(None).unwrap_err(), Skip::Active);
        assert_eq!(slot.lock().unwrap().take(), Some(42));
        assert_eq!(begin(Some(FIRST)).unwrap_err(), Skip::Expired);
        assert!(begin(None).is_ok());
    }
}
