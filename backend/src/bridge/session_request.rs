//! Correlate coalesced diagnostic reads with their original session.

use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// Opaque request identity is used for correlation, not authorization.
#[derive(Deserialize, Serialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct SessionRequest {
    pub session_id: String,
    pub request_id: String,
}

impl SessionRequest {
    pub(super) fn parse(payload: &str) -> Option<(u64, Self)> {
        if payload.len() > 256 {
            return None;
        }
        let request: Self = serde_json::from_str(payload).ok()?;
        let session_id = request.session_id.parse::<u64>().ok()?;
        super::parse_request_id(&request.request_id)?;
        if session_id == 0 || request.session_id != session_id.to_string() {
            return None;
        }
        Some((session_id, request))
    }
}

/// Reject duplicate or reordered IPC delivery before it replaces pending work.
/// Session IDs are allocated by the backend; request IDs are ordered by the
/// issuing main WebView. Neither is authorization for vehicle I/O.
#[derive(Default)]
pub(super) struct SessionRequestOrder {
    last: Option<(u64, u128)>,
}

impl SessionRequestOrder {
    pub(super) fn accept(&mut self, session_id: u64, request: &SessionRequest) -> bool {
        let Some(request_id) = super::parse_request_id(&request.request_id) else {
            return false;
        };
        let next = (session_id, request_id);
        if session_id == 0 || self.last.is_some_and(|last| next <= last) {
            return false;
        }
        self.last = Some(next);
        true
    }
}

/// Read the identity and owner under the same lock as session publication.
/// A separate order per operation prevents a DTC scan from retiring readiness.
pub(super) fn capture_session_request<T>(
    payload: &str,
    order: &Mutex<SessionRequestOrder>,
    slot: &Mutex<Option<Arc<Mutex<T>>>>,
    current: &AtomicU64,
) -> Option<(Arc<Mutex<T>>, SessionRequest)> {
    let (session_id, request) = SessionRequest::parse(payload)?;
    let active = slot.lock().ok()?;
    if session_id != current.load(Ordering::Relaxed) {
        return None;
    }
    let owner = Arc::clone(active.as_ref()?);
    if !order.lock().ok()?.accept(session_id, &request) {
        return None;
    }
    Some((owner, request))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::read_owned_session;

    #[test]
    fn readiness_cannot_follow_a_replacement_or_suppress_a_parallel_dtc_scan() {
        let current = AtomicU64::new(1);
        let active = Mutex::new(Some(Arc::new(Mutex::new(1))));
        let readiness = Mutex::new(SessionRequestOrder::default());
        let dtc = Mutex::new(SessionRequestOrder::default());
        let payload = |session: &str| {
            serde_json::json!({"sessionId":session, "requestId":format!("{:032x}", 1)}).to_string()
        };
        let capture =
            |session, order| capture_session_request(&payload(session), order, &active, &current);
        assert!(capture("2", &readiness).is_none());
        let (old, _) = capture("1", &readiness).unwrap();
        assert!(capture("1", &readiness).is_none());
        assert!(capture("1", &dtc).is_some());
        {
            let mut slot = active.lock().unwrap();
            *slot = Some(Arc::new(Mutex::new(2)));
            current.store(2, Ordering::Relaxed);
        }
        assert!(capture("1", &readiness).is_none());
        let (new, _) = capture("2", &readiness).unwrap();
        let mut published = Vec::new();
        for owner in [old, new] {
            read_owned_session(&active, &owner, |id| *id, |value| published.push(value));
        }
        assert_eq!(published, vec![2]);
    }
}
