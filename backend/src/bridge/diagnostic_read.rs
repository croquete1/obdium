//! One independent read lane per diagnostic operation. The active slot,
//! WebView page, data source and latest request must all still agree.
use super::custom_pid::Registry;
use super::session_request::{SessionRequest, SessionRequestOrder};
use serde::Deserialize;
use std::sync::{atomic::AtomicU64, Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Ticket {
    pub request: SessionRequest,
    pub page_id: String,
    pub source_generation: u32,
}

impl Ticket {
    fn parse(payload: &str) -> Option<Self> {
        if payload.len() > 256 {
            return None;
        }
        let ticket: Self = serde_json::from_str(payload).ok()?;
        super::parse_request_id(&ticket.request.request_id)?;
        super::parse_request_id(&ticket.page_id)?;
        Some(ticket)
    }

    fn session(&self, registry: &Registry) -> Option<u64> {
        registry.current_session(&self.page_id, &self.request, self.source_generation)
    }
}

#[derive(Default)]
struct State {
    order: SessionRequestOrder,
    pending: Option<Ticket>,
}

pub(super) struct Reads<'a> {
    registry: &'a Mutex<Registry>,
    state: Mutex<State>,
}

pub(super) struct Pending<T> {
    pub owner: Arc<Mutex<T>>,
    pub ticket: Ticket,
    received: Instant,
}

impl<T> Pending<T> {
    pub fn within(&self, now: Instant, limit: Duration) -> bool {
        now.checked_duration_since(self.received)
            .is_some_and(|age| age < limit)
    }
}

impl<'a> Reads<'a> {
    pub(super) fn new(registry: &'a Mutex<Registry>) -> Self {
        Self {
            registry,
            state: Mutex::default(),
        }
    }

    fn update<R>(&self, ticket: &Ticket, update: impl FnOnce(&mut State, u64) -> R) -> Option<R> {
        let registry = self.registry.lock().ok()?;
        let id = ticket.session(&registry)?;
        let mut state = self.state.lock().ok()?;
        Some(update(&mut state, id))
    }

    pub(super) fn capture<T>(
        &self,
        payload: &str,
        slot: &Mutex<Option<Arc<Mutex<T>>>>,
        current: &AtomicU64,
        received: Instant,
    ) -> Option<Pending<T>> {
        let ticket = Ticket::parse(payload)?;
        let owner = ticket.request.capture_when(slot, current, |session| {
            self.update(&ticket, |state, id| {
                if id != session || !state.order.accept(id, &ticket.request) {
                    return false;
                }
                state.pending = Some(ticket.clone());
                true
            }) == Some(true)
        })?;
        Some(Pending {
            owner,
            ticket,
            received,
        })
    }

    pub(super) fn cancel(&self, payload: &str) {
        let Some(ticket) = Ticket::parse(payload) else {
            return;
        };
        self.update(&ticket, |state, id| {
            // Cancellation can overtake dispatch. Retire that request ID
            // without permitting an old cancel to stop a newer read.
            if state.pending.as_ref() == Some(&ticket) {
                state.pending = None;
            } else {
                // A not-yet-dispatched cancellation advances only the order.
                // It cannot cancel an unrelated read that is already running.
                state.order.accept(id, &ticket.request);
            }
        });
    }

    pub(super) fn current(&self, ticket: &Ticket) -> bool {
        self.update(ticket, |state, _| state.pending.as_ref() == Some(ticket)) == Some(true)
    }

    /// Owner and active slot are still held by the caller. Serialize the
    /// final narrow notification with cancellation and page replacement.
    pub(super) fn finish(&self, ticket: &Ticket, emit: impl FnOnce()) {
        self.update(ticket, |state, _| {
            if state.pending.as_ref() == Some(ticket) {
                state.pending = None;
                emit();
            }
        });
    }
}
