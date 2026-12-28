//! Page announcements are idempotent. Only a fresh, idle page may initiate
//! its one automatic connection. Manual attempts also retire that opportunity.
use super::{connection::Attempts, parse_request_id};
use serde::Serialize;
use std::time::{Duration, Instant};

const AUTO_WINDOW: Duration = Duration::from_secs(5);

#[derive(Default)]
pub(super) struct PageState {
    pub(super) attempts: Attempts,
    highest: u128,
    manual_highest: u128,
    current: Option<u128>,
    automatic_since: Option<Instant>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Ready {
    page_generation: u32,
    page_id: String,
    occupied: bool,
}

impl PageState {
    pub(super) fn current(&self) -> Option<u128> {
        self.current
    }

    /// Port discovery is passive. An ephemeral ID can correlate a listing,
    /// but is never an editor, terminal or automatic connection grant.
    pub(super) fn matches_announcement(&self, page: &str) -> bool {
        if let Some(raw) = page.strip_prefix("manual-") {
            return self.current.is_none() && parse_request_id(raw) == Some(self.manual_highest);
        }
        parse_request_id(page).is_some_and(|id| self.current == Some(id))
    }

    pub(super) fn announce(
        &mut self,
        payload: &str,
        occupied: bool,
        now: Instant,
    ) -> Option<Ready> {
        let page = payload.strip_prefix('"')?.strip_suffix('"')?;
        let occupied = occupied || self.attempts.busy();
        if !self.matches_announcement(page) {
            // Keep the two high-water marks separate. Retrying a lost
            // announcement must not cancel an in-flight manual connection.
            let manual = page.strip_prefix("manual-");
            let id = parse_request_id(manual.unwrap_or(page))?;
            let highest = if manual.is_some() {
                &mut self.manual_highest
            } else {
                &mut self.highest
            };
            if id <= *highest {
                return None;
            }
            self.attempts.new_page()?;
            *highest = id;
            self.current = manual.is_none().then_some(id);
            self.automatic_since = (self.current.is_some() && !occupied).then_some(now);
        }
        if occupied {
            self.automatic_since = None;
        }
        Some(Ready {
            page_generation: self.attempts.generation(),
            page_id: page.to_owned(),
            occupied,
        })
    }

    pub(super) fn automatic_deadline(&self) -> Option<Instant> {
        self.automatic_since?.checked_add(AUTO_WINDOW)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::{
        connection::{reserve, Admission, Failure},
        custom_pid::Registry,
        ConnectPayload,
    };
    use serde_json::json;
    use std::sync::Mutex;

    const MANUAL: &str = "manual-00000000000000010000000000000001";
    const NEW_MANUAL: &str = "manual-00000000000000020000000000000001";
    const FIRST: &str = "00000000000000010000000000000001";
    const SECOND: &str = "00000000000000020000000000000001";

    #[test]
    fn legacy_unscoped_connection_cannot_be_queued() {
        for automatic in [false, true] {
            let mut payload = json!({"serialPort":"SIMULATED","baudRate":38400,"protocol":6});
            if automatic {
                payload["automaticPage"] = json!(FIRST);
            }
            assert!(serde_json::from_value::<crate::bridge::ConnectPayload>(payload).is_err());
        }
    }

    #[test]
    fn a_new_document_gets_an_independent_manual_scope_even_without_session_storage() {
        let start = Instant::now();
        let mut state = PageState::default();
        for (page, generation) in [
            (FIRST, 1),
            (FIRST, 1),
            (SECOND, 2),
            (MANUAL, 3),
            (MANUAL, 3),
            (NEW_MANUAL, 4),
        ] {
            let payload = json!(page).to_string();
            let ready = state.announce(&payload, false, start).unwrap();
            assert_eq!(
                serde_json::to_value(ready).unwrap()["pageGeneration"],
                generation
            );
        }
    }

    #[test]
    fn repeating_a_manual_page_announcement_does_not_cancel_its_pending_open() {
        let start = Instant::now();
        let registry = Mutex::new(Registry::default());
        let slot: Mutex<Option<u8>> = Mutex::new(None);
        let hello = json!(MANUAL).to_string();
        let announce = || registry.lock().unwrap().page_loaded(&hello, start).unwrap();
        let first = announce();
        let request = serde_json::from_value::<ConnectPayload>(json!({
            "ticket":{"pageGeneration":first.page_generation,"requestId":1},
            "serialPort":"DEMO MODE", "baudRate":0, "protocol":0
        }))
        .unwrap();
        let Admission::Start(attempt) = reserve(&slot, &registry, request, start) else {
            panic!("expected manual attempt")
        };
        let duplicate = announce();
        assert!(duplicate.occupied);
        assert_eq!(duplicate.page_generation, first.page_generation);
        assert_eq!(attempt.install(|| start, |_| Ok(12)), Ok(12));
    }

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
                    json!({"pageId": FIRST, "pageGeneration": 1, "occupied": occupied})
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
        let reply = page
            .announce(&json!(MANUAL).to_string(), false, now)
            .unwrap();
        assert_eq!(
            serde_json::to_value(reply).unwrap(),
            json!({"pageId":MANUAL,"occupied":false,"pageGeneration":3})
        );
        assert!(page.announce(&second, false, now).is_none());
        assert!(!page.take_request(Some(SECOND), now));
        assert!(!page.take_request(Some(FIRST), now));
        assert!(!page.take_request(Some(MANUAL), now));
        assert!(page.take_request(None, now));
    }

    #[test]
    fn opening_or_retiring_a_session_cannot_rearm_the_same_page() {
        let start = Instant::now();
        for busy in [true, false] {
            let mut registry = Registry::default();
            let hello = json!(FIRST).to_string();
            if busy {
                registry.bind(Some((4, 0)));
            }
            let initial = registry.page_loaded(&hello, start).unwrap();
            assert_eq!(initial.occupied, busy);
            if busy {
                registry.bind(None);
            } else {
                registry.bind(Some((5, 0)));
                let status = registry.page_loaded(&hello, start).unwrap();
                assert!(status.occupied);
                registry.bind(None);
            }
            assert!(!registry.page_loaded(&hello, start).unwrap().occupied);
            assert!(!registry.page.take_request(Some(FIRST), start));
            assert!(registry.page.take_request(None, start));
        }
    }

    #[test]
    fn a_queued_request_rechecks_the_page_at_dispatch() {
        let registry = Mutex::new(Registry::default());
        let slot = Mutex::new(None::<usize>);
        let now = Instant::now();
        let automatic = serde_json::from_value::<crate::bridge::ConnectPayload>(json!({
            "ticket":{"pageGeneration":1,"requestId":1},
            "serialPort":"SIMULATED", "baudRate":38400, "protocol":0, "automaticPage":FIRST
        }))
        .unwrap();
        assert_eq!(automatic.automatic_page.as_deref(), Some(FIRST));
        for page in [FIRST, SECOND] {
            registry
                .lock()
                .unwrap()
                .page_loaded(&json!(page).to_string(), now)
                .unwrap();
        }
        let mut dispatched = 0;
        for (index, (page, age)) in [
            (automatic.automatic_page.as_deref(), Duration::ZERO),
            (Some(SECOND), AUTO_WINDOW),
            (None, Duration::ZERO),
        ]
        .into_iter()
        .enumerate()
        {
            let request = serde_json::from_value::<ConnectPayload>(json!({
                "ticket":{"pageGeneration":2,"requestId":index+1},
                "serialPort":"SIMULATED", "baudRate":38400, "protocol":0, "automaticPage":page
            }))
            .unwrap();
            if let Admission::Start(_permit) = reserve(&slot, &registry, request, now + age) {
                dispatched += 1;
                assert_eq!(page, None);
            }
        }
        assert_eq!(dispatched, 1);
        assert!(
            serde_json::from_value::<crate::bridge::ConnectPayload>(json!({
                "ticket":{"pageGeneration":2,"requestId":4},
                "serialPort":"SIMULATED","baudRate":38400,"protocol":0,"automatic":true
            }))
            .is_err()
        );
    }

    #[test]
    fn simultaneous_manual_and_automatic_requests_cannot_replace_the_active_session() {
        let registry = Mutex::new(Registry::default());
        let slot = Mutex::new(None);
        let now = Instant::now();
        registry
            .lock()
            .unwrap()
            .page_loaded(&json!(FIRST).to_string(), now)
            .unwrap();
        let begin = |id, auto: Option<&str>| {
            let request = serde_json::from_value::<ConnectPayload>(json!({
                "ticket":{"pageGeneration":1,"requestId":id},
                "serialPort":"SIMULATED", "baudRate":38400, "protocol":0, "automaticPage":auto
            }))
            .unwrap();
            reserve(&slot, &registry, request, now)
        };
        let Admission::Start(pending) = begin(1, Some(FIRST)) else {
            panic!("expected a free slot")
        };
        assert!(matches!(begin(2, None), Admission::Refuse(Failure::Busy)));
        assert!(registry.try_lock().is_ok());
        *slot.try_lock().unwrap() = Some(42);
        drop(pending);
        assert!(matches!(
            begin(3, Some(FIRST)),
            Admission::Refuse(Failure::Active)
        ));
        assert!(matches!(begin(4, None), Admission::Refuse(Failure::Active)));
        assert_eq!(slot.lock().unwrap().take(), Some(42));
        assert!(matches!(
            begin(5, Some(FIRST)),
            Admission::Refuse(Failure::Expired)
        ));
        assert!(matches!(begin(6, None), Admission::Start(_)));
    }
}
