//! A connection is an exclusive, cancellable operation, never a queued retry.
//! A ticket identifies a page and an attempt. Only the backend owns the adapter.
use super::{custom_pid::Registry, ports::Target, ConnectPayload};
use obdium::{adapter_discovery::SerialPortInventory, Error};
use serde::{Deserialize, Serialize};
use std::num::NonZeroU32;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::time::{Duration, Instant};

const QUEUE_LIMIT: Duration = Duration::from_secs(4);
// Four setup commands and one protocol selection each have a five-second
// transaction deadline. Leave room for admission, OS opening and cleanup.
const OPEN_LIMIT: Duration = Duration::from_secs(35);

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Ticket {
    page_generation: NonZeroU32,
    request_id: NonZeroU32,
}

impl Ticket {
    pub(super) fn parse(payload: &str) -> Option<Self> {
        if payload.len() > 96 {
            return None;
        }
        serde_json::from_str(payload).ok()
    }
}

impl ConnectPayload {
    pub(super) fn parse(payload: &str) -> Option<Self> {
        if payload.len() > 2048 {
            return None;
        }
        let request: Self = serde_json::from_str(payload).ok()?;
        if let Some(page) = &request.automatic_page {
            super::parse_request_id(page)?;
        }
        Some(request)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Failure {
    Expired,
    Invalid,
    Unavailable,
    Missing,
    Active,
    Busy,
    Cancelled,
    OpenFailed,
    Timeout,
    WriteUnconfirmed,
    InitializationFailed,
}

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        match error {
            Error::Cancelled => Self::Cancelled,
            Error::InvalidProtocol(_) => Self::Invalid,
            Error::ConnectionFailed => Self::OpenFailed,
            Error::CommandWriteTimeout => Self::WriteUnconfirmed,
            Error::SerialSetupTimeout | Error::ReplyIdleTimeout | Error::ReplyDeadlineExceeded => {
                Self::Timeout
            }
            _ => Self::InitializationFailed,
        }
    }
}

#[derive(Clone, Serialize)]
pub(super) struct Declined {
    pub ticket: Ticket,
    pub reason: Failure,
}

struct Pending {
    ticket: Ticket,
    stop: Arc<AtomicBool>,
}

#[derive(Default)]
pub(super) struct Attempts {
    generation: u32,
    latest: u32,
    pending: Option<Pending>,
}

impl Attempts {
    pub(super) fn new_page(&mut self) -> Option<()> {
        self.generation = self.generation.checked_add(1)?;
        self.latest = 0;
        if let Some(pending) = &self.pending {
            pending.stop.store(true, Ordering::Release);
        }
        Some(())
    }

    pub(super) fn generation(&self) -> u32 {
        self.generation
    }

    pub(super) fn busy(&self) -> bool {
        self.pending.is_some()
    }

    pub(super) fn cancel(&mut self, ticket: Ticket) {
        if ticket.page_generation.get() != self.generation {
            return;
        }
        // A cancellation can arrive before the corresponding dispatch.
        self.latest = self.latest.max(ticket.request_id.get());
        if let Some(pending) = &self.pending {
            if pending.ticket == ticket {
                pending.stop.store(true, Ordering::Release);
            }
        }
    }

    fn release(&mut self, ticket: Ticket) {
        if self.pending.as_ref().is_some_and(|p| p.ticket == ticket) {
            self.pending = None;
        }
    }
}

pub(super) struct Attempt<'a> {
    registry: &'a Mutex<Registry>,
    request: ConnectPayload,
    stop: Arc<AtomicBool>,
    received: Instant,
    automatic_until: Option<Instant>,
    expiry: Option<tauri::async_runtime::JoinHandle<()>>,
}

pub(super) enum Admission<'a> {
    Start(Attempt<'a>),
    Refuse(Failure),
    Ignore,
}

/// Run on receipt before allocating a blocking worker. Follow the active
/// slot -> registry order. Neither lock is held during enumeration or I/O.
pub(super) fn reserve<'a, T>(
    active: &Mutex<Option<T>>,
    registry: &'a Mutex<Registry>,
    request: ConnectPayload,
    now: Instant,
) -> Admission<'a> {
    let slot = active.try_lock();
    // Without an order check this could be a duplicate. Do not send a
    // refusal that might prematurely finish the original request.
    let Ok(mut state) = registry.try_lock() else {
        return Admission::Ignore;
    };
    let ticket = request.ticket;
    let page = &mut state.page;
    let attempts = &mut page.attempts;
    if ticket.page_generation.get() != attempts.generation
        || ticket.request_id.get() <= attempts.latest
    {
        // A duplicated ticket must not finish the original pending request.
        return Admission::Ignore;
    }
    attempts.latest = ticket.request_id.get();
    let Ok(slot) = slot else {
        return Admission::Refuse(Failure::Unavailable);
    };
    if slot.is_some() {
        return Admission::Refuse(Failure::Active);
    }
    if attempts.busy() {
        return Admission::Refuse(Failure::Busy);
    }
    let automatic_until = request
        .automatic_page
        .as_ref()
        .and_then(|_| page.automatic_deadline());
    if !page.take_request(request.automatic_page.as_deref(), now) {
        return Admission::Refuse(Failure::Expired);
    }
    let stop = Arc::new(AtomicBool::new(false));
    page.attempts.pending = Some(Pending {
        ticket,
        stop: Arc::clone(&stop),
    });
    Admission::Start(Attempt {
        registry,
        request,
        stop,
        received: now,
        automatic_until,
        expiry: None,
    })
}

impl Attempt<'static> {
    /// Only the timer waits on the async runtime. Cancellation and the
    /// connection worker both run off the async executor.
    pub(super) fn arm(mut self) -> Self {
        let registry = self.registry;
        let ticket = self.request.ticket;
        let now = Instant::now();
        let until = now + self.remaining(now);
        self.expiry = Some(tauri::async_runtime::spawn(async move {
            tokio::time::sleep_until(until.into()).await;
            crate::blocking::dispatch_blocking(move || {
                if let Ok(mut state) = registry.lock() {
                    state.page.attempts.cancel(ticket);
                }
            });
        }));
        self
    }
}

impl Attempt<'_> {
    pub(super) fn ticket(&self) -> Ticket {
        self.request.ticket
    }

    pub(super) fn remaining(&self, now: Instant) -> Duration {
        now.checked_duration_since(self.received)
            .map(|age| OPEN_LIMIT.saturating_sub(age))
            .unwrap_or_default()
    }

    fn check(&self, now: Instant, before_open: bool) -> Result<(), Failure> {
        let age = now
            .checked_duration_since(self.received)
            .ok_or(Failure::Expired)?;
        if age >= OPEN_LIMIT
            || (before_open
                && (age >= QUEUE_LIMIT || self.automatic_until.is_some_and(|end| now >= end)))
        {
            return Err(Failure::Expired);
        }
        if self.stop.load(Ordering::Acquire) {
            return Err(Failure::Cancelled);
        }
        Ok(())
    }

    pub(super) fn open<T>(
        &self,
        now: impl Fn() -> Instant,
        discover: impl FnOnce() -> serialport::Result<SerialPortInventory>,
        connect: impl FnOnce(Target, u8, Arc<AtomicBool>) -> Result<T, Error>,
    ) -> Result<T, Failure> {
        self.check(now(), true)?;
        let target = self.request.target(discover);
        self.check(now(), true)?;
        let result = connect(target?, self.request.protocol, Arc::clone(&self.stop));
        self.check(now(), false)?;
        result.map_err(Failure::from)
    }

    /// The caller holds the active-slot lock. Retire cancellation atomically
    /// with installation so a late cancel can never close a live session.
    pub(super) fn install<T>(
        &self,
        now: impl FnOnce() -> Instant,
        publish: impl FnOnce(&mut Registry) -> Result<T, Failure>,
    ) -> Result<T, Failure> {
        let mut state = self.registry.lock().map_err(|_| Failure::Unavailable)?;
        self.check(now(), false)?;
        let attempts = &mut state.page.attempts;
        if !attempts
            .pending
            .as_ref()
            .is_some_and(|p| p.ticket == self.request.ticket)
        {
            return Err(Failure::Cancelled);
        }
        attempts.release(self.request.ticket);
        publish(&mut state)
    }
}

impl Drop for Attempt<'_> {
    fn drop(&mut self) {
        if let Some(expiry) = self.expiry.take() {
            expiry.abort();
        }
        if let Ok(mut state) = self.registry.lock() {
            state.page.attempts.release(self.request.ticket);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use obdium::adapter_discovery::discover_with;
    use serde_json::json;
    use serialport::{SerialPortInfo, SerialPortType};
    use std::cell::Cell;

    const PAGE: &str = "00000000000000010000000000000001";

    fn payload(page: u32, id: u32) -> String {
        json!({
            "ticket": {"pageGeneration":page, "requestId":id},
            "serialPort":"SIMULATED", "baudRate":38_400, "protocol":6
        })
        .to_string()
    }

    fn request(page: u32, id: u32) -> ConnectPayload {
        ConnectPayload::parse(&payload(page, id)).unwrap()
    }

    fn inventory() -> serialport::Result<SerialPortInventory> {
        discover_with(|| {
            Ok(vec![SerialPortInfo {
                port_name: "SIMULATED".to_owned(),
                port_type: SerialPortType::Unknown,
            }])
        })
    }

    struct Fixture {
        registry: Mutex<Registry>,
        active: Mutex<Option<u32>>,
        now: Instant,
    }

    impl Fixture {
        fn new() -> Self {
            let now = Instant::now();
            let mut registry = Registry::default();
            registry.page_loaded(&json!(PAGE).to_string(), now).unwrap();
            Self {
                registry: Mutex::new(registry),
                active: Mutex::new(None),
                now,
            }
        }

        fn admit(&self, page: u32, id: u32) -> Admission<'_> {
            reserve(&self.active, &self.registry, request(page, id), self.now)
        }

        fn start(&self, id: u32) -> Attempt<'_> {
            let Admission::Start(attempt) = self.admit(1, id) else {
                panic!("expected a free slot")
            };
            attempt
        }

        fn cancel(&self, page: u32, id: u32) {
            self.registry
                .lock()
                .unwrap()
                .page
                .attempts
                .cancel(request(page, id).ticket);
        }

        fn replace(&self) {
            self.registry
                .lock()
                .unwrap()
                .page_loaded(
                    &json!("00000000000000020000000000000001").to_string(),
                    self.now,
                )
                .unwrap();
        }
    }

    #[test]
    fn only_a_bounded_typed_request_can_reserve_or_cancel() {
        for invalid in [
            payload(0, 1),
            payload(1, 0),
            payload(1, 1).replace("1", "4294967296"),
            payload(1, 1).replace("1", "\"1\""),
            payload(1, 1).replace("1", "true"),
            payload(1, 1).replace("\"ticket\":", "\"extra\":1,\"ticket\":"),
            payload(1, 1).replace("\"ticket\":", "\"automaticPage\":\"bad\",\"ticket\":"),
            format!("{}{}", payload(1, 1), " ".repeat(2048)),
        ] {
            assert!(ConnectPayload::parse(&invalid).is_none());
        }
        let value = json!({"pageGeneration": u32::MAX, "requestId":u32::MAX});
        assert_eq!(
            Ticket::parse(&value.to_string()),
            Some(request(u32::MAX, u32::MAX).ticket)
        );
        for raw in [
            "null",
            "{}",
            r#"{"pageGeneration":1,"requestId":0}"#,
            r#"{"pageGeneration":1,"requestId":1,"extra":false}"#,
            &format!("{}{}", value, " ".repeat(96)),
        ] {
            assert!(Ticket::parse(raw).is_none());
        }
    }

    #[test]
    fn lock_contention_never_completes_an_in_flight_duplicate_or_replays_a_refusal() {
        let f = Fixture::new();
        let pending = f.start(1);
        {
            let _slot = f.active.lock().unwrap();
            assert!(matches!(f.admit(1, 1), Admission::Ignore));
            assert!(matches!(
                f.admit(1, 2),
                Admission::Refuse(Failure::Unavailable)
            ));
        }
        {
            let _registry = f.registry.lock().unwrap();
            assert!(matches!(f.admit(1, 1), Admission::Ignore));
        }
        assert_eq!(pending.open(|| f.now, inventory, |_, _, _| Ok(1)), Ok(1));
        drop(pending);
        assert!(matches!(f.admit(1, 2), Admission::Ignore));
        assert!(matches!(f.admit(1, 3), Admission::Start(_)));
    }

    #[test]
    fn duplicates_busy_and_reordered_cancels_cannot_queue_or_replay_an_open() {
        let f = Fixture::new();
        f.cancel(1, 1);
        assert!(matches!(f.admit(1, 1), Admission::Ignore));
        let attempt = f.start(2);
        for id in 3..103 {
            assert!(matches!(f.admit(1, 2), Admission::Ignore));
            assert!(matches!(f.admit(1, id), Admission::Refuse(Failure::Busy)));
        }
        f.cancel(1, 1);
        f.cancel(2, 2);
        let mut opens = 0;
        let result = attempt.open(
            || f.now,
            || {
                assert!(f.active.try_lock().is_ok());
                assert!(f.registry.try_lock().is_ok());
                inventory()
            },
            |target, protocol, stop| {
                assert_eq!(
                    (target.port(), target.baud(), protocol),
                    ("SIMULATED", 38_400, 6)
                );
                assert!(!stop.load(Ordering::Acquire));
                assert!(f.active.try_lock().is_ok());
                assert!(f.registry.try_lock().is_ok());
                opens += 1;
                Err::<(), _>(Error::ConnectionFailed)
            },
        );
        assert_eq!(result, Err(Failure::OpenFailed));
        drop(attempt);
        assert_eq!(opens, 1);
        assert!(matches!(f.admit(1, 102), Admission::Ignore));
        assert!(matches!(f.admit(1, 103), Admission::Start(_)));
    }

    #[test]
    fn expiry_before_and_during_enumeration_prevents_physical_dispatch() {
        for (elapsed, after, automatic) in [
            (Duration::ZERO, QUEUE_LIMIT, false),
            (
                Duration::ZERO,
                QUEUE_LIMIT + Duration::from_millis(1),
                false,
            ),
            (Duration::from_secs(3), Duration::from_secs(2), true),
        ] {
            let f = Fixture::new();
            let mut command = request(1, 1);
            command.automatic_page = automatic.then(|| PAGE.into());
            let start = f.now + elapsed;
            let Admission::Start(attempt) = reserve(&f.active, &f.registry, command, start) else {
                panic!("expected admission")
            };
            let now = Cell::new(start);
            let result = attempt.open(
                || now.get(),
                || {
                    now.set(start + after);
                    inventory()
                },
                |_, _, _| -> Result<(), Error> { panic!("expired before opening") },
            );
            assert_eq!(result, Err(Failure::Expired));
        }
        let f = Fixture::new();
        let attempt = f.start(1);
        for at in [f.now - Duration::from_millis(1), f.now + QUEUE_LIMIT] {
            assert_eq!(
                attempt.open(
                    || at,
                    || panic!("must not enumerate"),
                    |_, _, _| -> Result<(), Error> { panic!("must not open") }
                ),
                Err(Failure::Expired)
            );
        }
    }

    #[test]
    fn replacing_or_cancelling_an_attempt_suppresses_io_and_installation_at_every_stage() {
        for replace in [true, false] {
            for stage in 0..4 {
                let f = Fixture::new();
                let attempt = f.start(1);
                let cancel = || {
                    if replace {
                        f.replace();
                    } else {
                        f.cancel(1, 1);
                    }
                };
                if stage == 0 {
                    cancel();
                }
                let mut enumerations = 0;
                let mut opens = 0;
                let mut installed = false;
                let value = attempt.open(
                    || f.now,
                    || {
                        enumerations += 1;
                        if stage == 1 {
                            cancel();
                        }
                        inventory()
                    },
                    |_, _, stop| {
                        opens += 1;
                        if stage == 2 {
                            cancel();
                        }
                        assert_eq!(stop.load(Ordering::Acquire), stage == 2);
                        Ok(77)
                    },
                );
                let result = value.and_then(|id| {
                    if stage == 3 {
                        cancel();
                    }
                    attempt.install(
                        || f.now,
                        |_| {
                            installed = true;
                            Ok(id)
                        },
                    )
                });
                assert_eq!(result, Err(Failure::Cancelled));
                assert_eq!(enumerations, usize::from(stage > 0));
                assert_eq!(opens, usize::from(stage > 1));
                assert!(!installed);
                drop(attempt);
                if replace {
                    assert!(matches!(f.admit(1, 2), Admission::Ignore));
                    assert!(matches!(f.admit(2, 1), Admission::Start(_)));
                } else {
                    assert!(matches!(f.admit(1, 2), Admission::Start(_)));
                }
            }
        }
    }

    #[test]
    fn open_deadline_includes_installation_and_never_promotes_a_late_result() {
        for during_open in [false, true] {
            let f = Fixture::new();
            let attempt = f.start(1);
            let end = f.now + OPEN_LIMIT;
            let clock = Cell::new(f.now);
            assert_eq!(attempt.remaining(end), Duration::ZERO);
            let result = attempt.open(
                || clock.get(),
                inventory,
                |_, _, _| {
                    if during_open {
                        clock.set(end);
                    }
                    Ok(())
                },
            );
            assert_eq!(result.is_err(), during_open);
            let result = result.and_then(|()| {
                attempt.install(
                    || end,
                    |_| -> Result<(), Failure> { panic!("late install") },
                )
            });
            assert_eq!(result, Err(Failure::Expired));
        }
    }

    #[test]
    fn late_cancellation_cannot_stop_a_confirmed_connection_or_its_replacement() {
        let f = Fixture::new();
        let attempt = f.start(1);
        let stop = attempt
            .open(|| f.now, inventory, |_, _, stop| Ok(stop))
            .unwrap();
        let mut slot = f.active.lock().unwrap();
        let id = attempt
            .install(
                || f.now,
                |registry| {
                    *slot = Some(1);
                    registry.bind(Some((1, 0)));
                    Ok(1)
                },
            )
            .unwrap();
        assert_eq!(*slot, Some(id));
        drop(slot);
        f.cancel(1, 1);
        f.replace();
        assert!(!stop.load(Ordering::Acquire));
        assert!(matches!(f.admit(2, 1), Admission::Refuse(Failure::Active)));
        *f.active.lock().unwrap() = None;
        f.registry.lock().unwrap().bind(None);
        let Admission::Start(next) = f.admit(2, 2) else {
            panic!("expected replacement")
        };
        drop(attempt);
        f.cancel(1, 1);
        assert!(matches!(f.admit(2, 3), Admission::Refuse(Failure::Busy)));
        assert_eq!(next.open(|| f.now, inventory, |_, _, _| Ok(2)), Ok(2));
    }

    #[test]
    fn only_the_confirmed_owner_keeps_its_selection_across_page_and_source_changes() {
        let f = Fixture::new();
        let attempt = f.start(1);
        let target = attempt
            .open(|| f.now, inventory, |target, _, _| Ok(target))
            .unwrap();
        attempt
            .install(
                || f.now,
                |state| {
                    state.connected(9, 0, target);
                    Ok(())
                },
            )
            .unwrap();
        f.replace();
        let mut registry = f.registry.lock().unwrap();
        assert_eq!(registry.target(9).unwrap().port(), "SIMULATED");
        assert!(registry.target(10).is_none());
        registry.bind(Some((9, 1)));
        assert_eq!(registry.target(9).unwrap().baud(), 38_400);
        registry.bind(Some((10, 0)));
        assert!(registry.target(9).is_none());
        assert!(registry.target(10).is_none());
        registry.connected(10, 0, Target::Demo);
        assert_eq!(registry.target(10).unwrap().port(), "DEMO MODE");
        registry.bind(None);
        assert!(registry.target(10).is_none());
    }

    #[test]
    fn refusals_echo_the_ticket_without_leaking_adapter_or_driver_text() {
        let ticket = request(1, 2).ticket;
        for (error, reason) in [
            (Error::CommandWriteTimeout, "writeUnconfirmed"),
            (Error::ReplyDeadlineExceeded, "timeout"),
            (Error::ReplyIdleTimeout, "timeout"),
            (Error::Cancelled, "cancelled"),
            (Error::ConnectionFailed, "openFailed"),
            (
                Error::AdapterReadWriteError("private".to_owned()),
                "initializationFailed",
            ),
            (
                Error::InitFailedSendingCommand("private".to_owned()),
                "initializationFailed",
            ),
        ] {
            let reply = Declined {
                ticket,
                reason: error.into(),
            };
            assert_eq!(
                serde_json::to_value(reply).unwrap(),
                json!({
                    "ticket":{"pageGeneration":1,"requestId":2},"reason":reason
                })
            );
        }
    }
}
