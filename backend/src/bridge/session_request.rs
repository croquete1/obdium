//! Correlate coalesced reads and preferences with their original session.

use obdium::scalar::UnitPreferences;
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
        super::parse_request_id(&request.request_id)?;
        Some((request.session_number()?, request))
    }

    fn session_number(&self) -> Option<u64> {
        let session_id = self.session_id.parse::<u64>().ok()?;
        (session_id != 0 && self.session_id == session_id.to_string()).then_some(session_id)
    }

    pub(super) fn capture_owner<T>(
        &self,
        order: &Mutex<SessionRequestOrder>,
        slot: &Mutex<Option<Arc<Mutex<T>>>>,
        current: &AtomicU64,
    ) -> Option<Arc<Mutex<T>>> {
        self.capture_when(slot, current, |id| {
            order.lock().is_ok_and(|mut order| order.accept(id, self))
        })
    }

    /// Keep owner capture and a bounded admission decision atomic. The
    /// callback must follow slot -> page -> request order and perform no I/O.
    pub(super) fn capture_when<T>(
        &self,
        slot: &Mutex<Option<Arc<Mutex<T>>>>,
        current: &AtomicU64,
        admit: impl FnOnce(u64) -> bool,
    ) -> Option<Arc<Mutex<T>>> {
        let session_id = self.session_number()?;
        let active = slot.lock().ok()?;
        if session_id != current.load(Ordering::Relaxed) {
            return None;
        }
        let owner = active.as_ref()?;
        admit(session_id).then(|| Arc::clone(owner))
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
    let (_, request) = SessionRequest::parse(payload)?;
    let owner = request.capture_owner(order, slot, current)?;
    Some((owner, request))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct UnitRequest {
    pub request: SessionRequest,
    pub preferences: UnitPreferences,
}

impl UnitRequest {
    pub(super) fn capture<T>(
        payload: &str,
        order: &Mutex<SessionRequestOrder>,
        slot: &Mutex<Option<Arc<Mutex<T>>>>,
        current: &AtomicU64,
    ) -> Option<(Arc<Mutex<T>>, Self)> {
        if payload.len() > 1024 {
            return None;
        }
        let change: Self = serde_json::from_str(payload).ok()?;
        if !change.preferences.has_matching_quantities() {
            return None;
        }
        let owner = change.request.capture_owner(order, slot, current)?;
        Some((owner, change))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::read_owned_session;

    #[test]
    fn unit_changes_require_the_right_owner_order_and_quantities() {
        use obdium::scalar::Unit;
        use serde_json::json;
        let current = AtomicU64::new(1);
        let old = Arc::new(Mutex::new(UnitPreferences::default()));
        let active = Mutex::new(Some(Arc::clone(&old)));
        let order = Mutex::new(SessionRequestOrder::default());
        let capture = |payload: &str| UnitRequest::capture(payload, &order, &active, &current);
        let mut units = UnitPreferences::default();
        units.set_pressure(Unit::PSI);
        let request = |session: &str, id: u64| {
            json!({
                "request": {"sessionId":session, "requestId":format!("{id:032x}")},
                "preferences":units
            })
        };
        assert!(capture(&serde_json::to_string(&units).unwrap()).is_none());
        assert!(capture(&" ".repeat(1025)).is_none());
        for field in [
            "speed",
            "distance",
            "temperature",
            "torque",
            "pressure",
            "flowRate",
        ] {
            let mut bad = request("1", 10);
            bad["preferences"][field] = json!("RPM");
            assert!(capture(&bad.to_string()).is_none());
        }
        let pending = capture(&request("1", 2).to_string()).unwrap();
        assert!(capture(&request("1", 1).to_string()).is_none());
        assert!(capture(&request("1", 2).to_string()).is_none());
        let new = Arc::new(Mutex::new(UnitPreferences::default()));
        {
            let mut slot = active.lock().unwrap();
            *slot = Some(Arc::clone(&new));
            current.store(2, Ordering::Relaxed);
        }
        assert!(capture(&request("1", 3).to_string()).is_none());
        let mut applied = Vec::new();
        let latest = capture(&request("2", 1).to_string()).unwrap();
        for (owner, change) in [pending, latest] {
            read_owned_session(
                &active,
                &owner,
                |value| *value = change.preferences,
                |()| applied.push(change.request.session_id),
            );
        }
        assert_eq!(applied, vec!["2"]);
        assert_eq!(*old.lock().unwrap(), UnitPreferences::default());
        assert_eq!(*new.lock().unwrap(), units);
    }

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
