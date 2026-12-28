//! Recording and replay changes are scoped to one owner and acknowledged together.
use super::session_request::{SessionRequest, SessionRequestOrder};
use crate::OBD;
use obdium::RequestMode;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ModeRequest {
    request: SessionRequest,
    // An omitted mode is a read-only refresh after an uncertain delivery.
    mode: Option<RequestMode>,
    path: Option<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ModeStatus {
    pub(super) source_generation: u32,
    #[serde(flatten)]
    request: SessionRequest,
    mode: RequestMode,
    ok: bool,
}

impl ModeRequest {
    pub(super) fn capture<T>(
        payload: &str,
        order: &Mutex<SessionRequestOrder>,
        slot: &Mutex<Option<Arc<Mutex<T>>>>,
        current: &AtomicU64,
    ) -> Option<(Arc<Mutex<T>>, Self)> {
        if payload.len() > 8192 {
            return None;
        }
        let change: Self = serde_json::from_str(payload).ok()?;
        if let Some(path) = change.path.as_deref() {
            if !matches!(change.mode, Some(RequestMode::Record | RequestMode::Replay))
                || !valid_selection(path)
            {
                return None;
            }
        }
        let owner = change.request.capture_owner(order, slot, current)?;
        Some((owner, change))
    }

    pub(super) fn apply(self, obd: &mut OBD, allowed: impl FnOnce(&Path) -> bool) -> ModeStatus {
        let ok = obd.is_connected()
            && self.mode.is_none_or(|mode| {
                set_request_mode(obd, mode, self.path.as_deref().map(Path::new), allowed)
            });
        ModeStatus {
            request: self.request,
            source_generation: obd.source_generation(),
            mode: obd.request_mode(),
            ok,
        }
    }
}

fn valid_selection(value: &str) -> bool {
    let path = Path::new(value);
    value.len() <= 4096
        && !value.chars().any(char::is_control)
        && path.is_absolute()
        && !path
            .components()
            .any(|part| part == std::path::Component::ParentDir)
        && path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
        && !path
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("dtc_log.json"))
}

pub(super) fn set_request_mode(
    obd: &mut OBD,
    mode: RequestMode,
    selected: Option<&Path>,
    allowed: impl FnOnce(&Path) -> bool,
) -> bool {
    // Relative legacy defaults resolve through RuntimePaths, never the process directory.
    let path = selected.filter(|path| path.is_absolute());
    path.is_none_or(allowed) && obd.change_request_mode(mode, path).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::read_owned_session;
    use serde_json::json;
    use std::sync::atomic::Ordering;

    #[test]
    fn queued_mode_change_cannot_mutate_or_report_a_replacement_session() {
        let active = Mutex::new(Some(Arc::new(Mutex::new(0))));
        let current = AtomicU64::new(1);
        let order = Mutex::new(SessionRequestOrder::default());
        let capture = |session: &str, id: u64| {
            let payload = json!({
                "request":{"sessionId":session,"requestId":format!("{id:032x}")},
                "mode":"record"
            });
            ModeRequest::capture(&payload.to_string(), &order, &active, &current)
        };
        assert!(capture("2", 1).is_none());
        assert!(capture("01", 1).is_none());
        assert!(capture("1", 0).is_none());
        let (old, _) = capture("1", 2).unwrap();
        assert!(capture("1", 1).is_none());
        assert!(capture("1", 2).is_none());
        {
            let mut slot = active.lock().unwrap();
            *slot = Some(Arc::new(Mutex::new(10)));
            current.store(2, Ordering::Relaxed);
        }
        assert!(capture("1", 3).is_none());
        let (new, _) = capture("2", 1).unwrap();
        let mut published = Vec::new();
        for owner in [&old, &new] {
            read_owned_session(
                &active,
                owner,
                |count| {
                    *count += 1;
                    *count
                },
                |n| published.push(n),
            );
        }
        assert_eq!(*old.lock().unwrap(), 0);
        assert_eq!(*new.lock().unwrap(), 11);
        assert_eq!(published, vec![11]);
    }

    #[test]
    fn invalid_or_unscoped_settings_cannot_replace_pending_work() {
        let active = Mutex::new(Some(Arc::new(Mutex::new(OBD::new()))));
        let current = AtomicU64::new(1);
        let order = Mutex::new(SessionRequestOrder::default());
        let capture = |payload: &str| ModeRequest::capture(payload, &order, &active, &current);
        let request = json!({"sessionId":"1", "requestId":format!("{:032x}", 1)});
        let path = std::env::temp_dir().join("selected.json");
        for bad in [
            json!({"tId":"record-responses","checked":true}),
            json!({"request":request,"mode":"invalid"}),
            json!({"request":request,"mode":"live","path":path}),
            json!({"request":request,"path":path}),
            json!({"request":request,"mode":"record","path":"relative.json"}),
            json!({"request":request,"mode":"record","path":path.with_file_name("dtc_log.json")}),
            json!({"request":request,"mode":"record","path":path.with_extension("txt")}),
            json!({"request":request,"mode":"record","path":path.join("../nested.json")}),
            json!({"request":request,"mode":"record","unknown":true}),
        ] {
            assert!(capture(&bad.to_string()).is_none());
        }
        assert!(capture(&" ".repeat(8193)).is_none());
        let payload = json!({"request":request,"mode":"record","path":path});
        let (owner, change) = capture(&payload.to_string()).unwrap();
        let mut obd = owner.lock().unwrap();
        let status = change.apply(&mut obd, |_| true);
        assert_eq!(
            serde_json::to_value(status).unwrap(),
            json!({
                "sessionId":"1","requestId":request["requestId"],"mode":"live","sourceGeneration":0,"ok":false
            })
        );
        assert!(!obd.is_recording());
    }

    #[test]
    fn mode_refresh_observes_demo_without_reconfiguring_it() {
        let mut obd = OBD::new();
        obd.connect("DEMO MODE", 0, 0).unwrap();
        let active = Mutex::new(Some(Arc::new(Mutex::new(obd))));
        let current = AtomicU64::new(1);
        let order = Mutex::new(SessionRequestOrder::default());
        for (id, mode, ok) in [(1, Some("live"), false), (2, None, true)] {
            let payload = json!({
                "request":{"sessionId":"1", "requestId":format!("{id:032x}")}, "mode":mode
            });
            let (owner, change) =
                ModeRequest::capture(&payload.to_string(), &order, &active, &current).unwrap();
            let status = change.apply(&mut owner.lock().unwrap(), |_| false);
            assert_eq!(status.ok, ok);
            assert_eq!(status.mode, RequestMode::Replay);
        }
    }
}
