//! Bound a custom subscription to one accepted source and one editor row.
//! A copied polling list is only a set of candidates, never permission to publish.
use super::ports::Target;
use super::session_request::{SessionRequest, SessionRequestOrder};
use super::startup::{PageState, Ready};
use super::CustomPid;
use obdium::Command;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

const MAX_TRACKED: usize = 32;
const MAX_PAYLOAD_BYTES: usize = 2048;
const MAX_NAME_CHARS: usize = 55;

pub(crate) struct Registration {
    pub row_id: String,
    pub request_id: String,
    pub source_generation: u32,
    pub pid: CustomPid,
}

#[derive(Default)]
pub(crate) struct Registry {
    pub(super) page: PageState,
    source: Option<(u64, u32)>,
    target: Option<Target>,
    order: SessionRequestOrder,
    rows: BTreeMap<String, Arc<Registration>>,
    sequence: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Change {
    page_id: String,
    request: SessionRequest,
    source_generation: u32,
    row_id: String,
    definition: Option<CustomPid>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Status {
    #[serde(flatten)]
    request: SessionRequest,
    source_generation: u32,
    row_id: String,
    ok: bool,
}

#[derive(Clone, Copy)]
pub(super) enum Action {
    Track,
    Remove,
}

impl Registry {
    /// A WebView reload drops every editor. Retire its subscriptions even
    /// when the adapter stays connected, including work already in flight.
    pub(crate) fn page_loaded(&mut self, payload: &str, now: Instant) -> Option<Ready> {
        let previous = self.page.current();
        let reply = self.page.announce(payload, self.source.is_some(), now)?;
        if previous != self.page.current() {
            self.rows.clear();
        }
        Some(reply)
    }

    /// Called only by the backend while publishing an accepted session or mode.
    /// No user definition follows an adapter replacement or replay transition.
    pub(super) fn bind(&mut self, source: Option<(u64, u32)>) {
        if self.source.map(|s| s.0) != source.map(|s| s.0) {
            self.target = None;
        }
        if self.source != source {
            self.page.retire_automatic();
            self.rows.clear();
            self.sequence = 0;
            self.source = source;
        }
    }

    /// Keep the validated selection for this connection across reloads. A
    /// driver may return an alias or no name when asked about an open port.
    pub(super) fn connected(&mut self, session: u64, generation: u32, target: Target) {
        self.bind(Some((session, generation)));
        self.target = Some(target);
    }

    pub(super) fn target(&self, session: u64) -> Option<&Target> {
        self.target
            .as_ref()
            .filter(|_| self.source.is_some_and(|s| s.0 == session))
    }

    /// One authoritative page and source for both editor and terminal events.
    pub(super) fn current_session(
        &self,
        page_id: &str,
        request: &SessionRequest,
        source_generation: u32,
    ) -> Option<u64> {
        let (session, generation) = self.source?;
        (super::parse_request_id(page_id)? == self.page.current()?
            && request.session_id == session.to_string()
            && source_generation == generation)
            .then_some(session)
    }

    fn apply(&mut self, action: Action, change: Change) -> Option<Status> {
        let Change {
            page_id,
            request,
            source_generation,
            row_id,
            definition,
        } = change;
        let session = self.current_session(&page_id, &request, source_generation)?;
        let row = super::parse_request_id(&row_id)?;
        let version = super::parse_request_id(&request.request_id)?;
        if row > version || !self.order.accept(session, &request) {
            return None;
        }
        let ok = match (action, definition) {
            (Action::Track, Some(pid)) => validated_read(pid).is_some_and(|pid| {
                if (self.rows.len() >= MAX_TRACKED && !self.rows.contains_key(&row_id))
                    || self.rows.iter().any(|(key, current)| {
                        key != &row_id && current.pid.name.eq_ignore_ascii_case(&pid.name)
                    })
                {
                    return false;
                }
                let registration = Registration {
                    row_id: row_id.clone(),
                    request_id: request.request_id.clone(),
                    source_generation,
                    pid,
                };
                self.rows.insert(row_id.clone(), Arc::new(registration));
                true
            }),
            // An acknowledged removal also reconciles an earlier lost reply.
            (Action::Remove, None) => {
                self.rows.remove(&row_id);
                true
            }
            _ => false,
        };
        Some(Status {
            request,
            source_generation,
            row_id,
            ok,
        })
    }

    pub(crate) fn snapshot(&self, session_id: &str) -> Vec<Arc<Registration>> {
        if self.rows.is_empty()
            || self
                .source
                .is_none_or(|(id, _)| id.to_string() != session_id)
        {
            return Vec::new();
        }
        self.rows.values().cloned().collect()
    }

    pub(crate) fn contains(&self, candidate: &Arc<Registration>) -> bool {
        self.rows
            .get(&candidate.row_id)
            .is_some_and(|row| Arc::ptr_eq(row, candidate))
    }

    pub(crate) fn next_sample(&mut self, candidate: &Arc<Registration>) -> Option<u32> {
        if !self.contains(candidate) {
            return None;
        }
        self.sequence = self.sequence.checked_add(1)?;
        Some(self.sequence)
    }
}

pub(super) fn change(registry: &Mutex<Registry>, action: Action, payload: &str) -> Option<Status> {
    if payload.len() > MAX_PAYLOAD_BYTES {
        return None;
    }
    let change = serde_json::from_str(payload).ok()?;
    registry.lock().ok()?.apply(action, change)
}

fn valid_text(value: &str, max_chars: usize) -> bool {
    !value.is_empty()
        && value.trim() == value
        && value.chars().count() <= max_chars
        && !value.chars().any(char::is_control)
}

fn validated_read(mut pid: CustomPid) -> Option<CustomPid> {
    // The legacy equation evaluator accepts only 41 and 62 response headers.
    let mode = pid.mode.strip_prefix('$').unwrap_or(&pid.mode);
    if !matches!(mode, "01" | "22")
        || !valid_text(&pid.name, MAX_NAME_CHARS)
        || !valid_text(&pid.unit, 32)
        || !valid_text(&pid.equation, 128)
        || !pid.equation.is_ascii()
        || !matches!(pid.pid.len(), 2 | 4)
    {
        return None;
    }
    let command = format!("{mode}{}", pid.pid.to_ascii_uppercase());
    if !Command::is_parameter_read(command.as_bytes())
        || !pid.command.eq_ignore_ascii_case(&command)
    {
        return None;
    }
    pid.command = command;
    Some(pid)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn definition(mode: &str, pid: &str, command: &str) -> Value {
        json!({"name":"Engine", "mode":mode, "pid":pid, "command":command,
               "unit":"RPM", "equation":"A * 1.0"})
    }

    fn envelope(row: u64, id: u64, definition: Value) -> Value {
        json!({"pageId":format!("{:032x}", 1), "request":{"sessionId":"1", "requestId":format!("{id:032x}")},
            "sourceGeneration":0, "rowId":format!("{row:032x}"), "definition":definition})
    }

    pub(crate) fn registry() -> Mutex<Registry> {
        let mut registry = Registry::default();
        assert!(registry
            .page_loaded(&json!(format!("{:032x}", 1)).to_string(), Instant::now())
            .is_some());
        registry.bind(Some((1, 0)));
        Mutex::new(registry)
    }

    pub(crate) fn remove(tracked: &Mutex<Registry>, row: u64, id: u64) {
        assert!(
            change(
                tracked,
                Action::Remove,
                &envelope(row, id, Value::Null).to_string()
            )
            .unwrap()
            .ok
        );
    }

    pub(crate) fn track(tracked: &Mutex<Registry>, row: u64, id: u64, pid: Value) -> bool {
        change(tracked, Action::Track, &envelope(row, id, pid).to_string())
            .is_some_and(|status| status.ok)
    }

    #[test]
    fn reloading_the_editor_retires_queued_changes_and_in_flight_samples() {
        let tracked = registry();
        let pid = definition("01", "0C", "010C");
        assert!(track(&tracked, 1, 2, pid.clone()));
        let mut state = tracked.lock().unwrap();
        let original = state.snapshot("1").pop().unwrap();
        let page = format!("{:032x}", 4);
        assert!(state
            .page_loaded(&json!(page).to_string(), Instant::now())
            .is_some());
        assert!(state.next_sample(&original).is_none());
        assert!(state.snapshot("1").is_empty());
        drop(state);
        assert!(!track(&tracked, 1, 3, pid.clone()));
        let mut current = envelope(5, 5, pid);
        current["pageId"] = json!(page);
        assert!(
            change(&tracked, Action::Track, &current.to_string())
                .unwrap()
                .ok
        );
        let mut state = tracked.lock().unwrap();
        for duplicate in [1, 4] {
            assert_eq!(
                state
                    .page_loaded(
                        &json!(format!("{duplicate:032x}")).to_string(),
                        Instant::now()
                    )
                    .is_some(),
                duplicate == 4
            );
            assert_eq!(state.rows.len(), 1);
        }
        assert!(state
            .page_loaded(
                r#""manual-00000000000000010000000000000001""#,
                Instant::now()
            )
            .is_some());
        assert!(state.rows.is_empty());
        drop(state);
        current["request"]["requestId"] = json!(format!("{:032x}", 6));
        assert!(change(&tracked, Action::Track, &current.to_string()).is_none());
    }

    #[test]
    fn malformed_or_delayed_page_signals_cannot_retire_or_reactivate_an_editor() {
        let tracked = registry();
        let original = definition("01", "0C", "010C");
        assert!(track(&tracked, 1, 2, original.clone()));
        let mut state = tracked.lock().unwrap();
        for bad in [
            "",
            "false",
            "null",
            r#""manual-""#,
            r#""manual-00000000000000000000000000000000""#,
            "{}",
            "\"1\"",
            "\"00000000000000000000000000000000\"",
        ] {
            assert!(state.page_loaded(bad, Instant::now()).is_none());
            assert_eq!(state.rows.len(), 1, "bad page message {bad:?}");
        }
        assert!(state
            .page_loaded(
                r#""manual-00000000000000010000000000000001""#,
                Instant::now()
            )
            .is_some());
        assert!(state
            .page_loaded(&json!(format!("{:032x}", 1)).to_string(), Instant::now())
            .is_none());
        drop(state);
        assert!(!track(&tracked, 1, 3, original));
    }

    #[test]
    fn unscoped_definition_cannot_start_polling_a_future_session() {
        let tracked = registry();
        let valid = definition("01", "0C", "010C");
        let change_request = envelope(1, 1, valid.clone());
        let mut bad = vec![valid, json!("Engine")];
        for (field, value) in [
            ("sessionId", json!("01")),
            ("sessionId", json!("2")),
            ("sessionId", json!(1)),
            ("requestId", json!("0".repeat(32))),
            ("requestId", json!("abc")),
            ("extra", json!(true)),
        ] {
            let mut item = change_request.clone();
            item["request"][field] = value;
            bad.push(item);
        }
        for (field, value) in [
            ("rowId", json!("bad")),
            ("rowId", json!(format!("{:032x}", 2))),
            ("sourceGeneration", json!(1)),
            ("sourceGeneration", json!("0")),
            ("extra", json!(true)),
        ] {
            let mut item = change_request.clone();
            item[field] = value;
            bad.push(item);
        }
        for request in bad {
            assert!(change(&tracked, Action::Track, &request.to_string()).is_none());
        }
        tracked.lock().unwrap().bind(None);
        assert!(change(&tracked, Action::Track, &change_request.to_string()).is_none());
        assert!(tracked.lock().unwrap().rows.is_empty());
    }

    #[test]
    fn inconsistent_custom_reads_never_replace_a_valid_tracked_request() {
        let tracked = registry();
        let valid = definition("$01", "0C", "010C");
        assert!(track(&tracked, 1, 1, valid));
        let current = tracked.lock().unwrap().snapshot("1").pop().unwrap();
        for (id, invalid) in [
            definition("$01", "0C", "04"),
            definition("$01", "0C", "010D"),
            definition("$01", "0C", "010C\r"),
            definition("$22", "0100", "0100"),
            definition("$22", "F1", "22F1"),
            definition("$04", "00", "0400"),
            definition("$01", "GG", "01GG"),
            definition("$01", "0C", "ATI"),
        ]
        .into_iter()
        .enumerate()
        {
            assert!(!track(&tracked, 1, id as u64 + 2, invalid));
        }
        assert!(tracked.lock().unwrap().contains(&current));
        assert_eq!(current.pid.command, "010C");
        assert!(track(&tracked, 1, 10, definition("$22", "f40d", "22F40D")));
        assert!(!tracked.lock().unwrap().contains(&current));
        assert_eq!(
            tracked.lock().unwrap().snapshot("1")[0].pid.command,
            "22F40D"
        );
        let old_remove = envelope(1, 9, Value::Null);
        assert!(change(&tracked, Action::Remove, &old_remove.to_string()).is_none());
        let remove = envelope(1, 11, Value::Null);
        let status = change(&tracked, Action::Remove, &remove.to_string()).unwrap();
        assert_eq!(
            serde_json::to_value(status).unwrap(),
            json!({
                "requestId":remove["request"]["requestId"],"rowId":remove["rowId"],
                "sessionId":"1","sourceGeneration":0,"ok":true
            })
        );
        assert!(tracked.lock().unwrap().rows.is_empty());
        assert!(!track(&tracked, 1, 10, definition("01", "0c", "010c")));
    }

    #[test]
    fn bounded_registry_rejects_bad_envelopes_and_still_allows_removal_at_capacity() {
        let tracked = registry();
        let valid = definition("01", "0c", "010c");
        for (i, (field, value)) in [
            ("equation", "A".repeat(129)),
            ("unit", "rpm\n".into()),
            ("name", "a".repeat(56)),
            ("unexpected", "x".into()),
            ("pid", "1".repeat(MAX_PAYLOAD_BYTES)),
        ]
        .into_iter()
        .enumerate()
        {
            let mut invalid = valid.clone();
            invalid[field] = json!(value);
            assert!(!track(&tracked, 1, 1 + i as u64, invalid));
        }
        for index in 0..MAX_TRACKED {
            let mut item = valid.clone();
            item["name"] = json!(format!("item-{index}"));
            assert!(track(&tracked, index as u64 + 1, index as u64 + 10, item));
        }
        assert!(!track(&tracked, 90, 90, valid.clone()));
        for invalid in ["item-0", r#""item-0""#] {
            assert!(change(&tracked, Action::Remove, invalid).is_none());
        }
        assert_eq!(tracked.lock().unwrap().rows.len(), MAX_TRACKED);
        assert!(
            change(
                &tracked,
                Action::Remove,
                &envelope(1, 91, Value::Null).to_string()
            )
            .unwrap()
            .ok
        );
        assert!(track(&tracked, 90, 92, valid));
        assert!(track(&tracked, 90, 93, definition("$22", "f40d", "22f40d")));
        assert_eq!(
            tracked.lock().unwrap().rows[&format!("{:032x}", 90)]
                .pid
                .command,
            "22F40D"
        );
        assert_eq!(tracked.lock().unwrap().rows.len(), MAX_TRACKED);
    }

    #[test]
    fn stale_requests_and_snapshots_cannot_cross_rows_sessions_or_sources() {
        let tracked = registry();
        let valid = definition("01", "0c", "010c");
        for session in 1..=100 {
            let mut item = envelope(1, 1, valid.clone());
            item["request"]["sessionId"] = json!(session.to_string());
            tracked.lock().unwrap().bind(Some((session, 0)));
            assert!(
                change(&tracked, Action::Track, &item.to_string())
                    .unwrap()
                    .ok
            );
            assert!(change(&tracked, Action::Track, &item.to_string()).is_none());
            let mut duplicate = item.clone();
            duplicate["rowId"] = json!(format!("{:032x}", 2));
            duplicate["request"]["requestId"] = duplicate["rowId"].clone();
            assert!(
                !change(&tracked, Action::Track, &duplicate.to_string())
                    .unwrap()
                    .ok
            );
            let session_id = session.to_string();
            let entry = tracked.lock().unwrap().snapshot(&session_id).pop().unwrap();
            let mut state = tracked.lock().unwrap();
            assert!(state.snapshot(&(session + 1).to_string()).is_empty());
            state.bind(Some((session, 0)));
            assert!(state.contains(&entry));
            assert_eq!(state.next_sample(&entry), Some(1));
            state.bind(Some((session, 1)));
            assert!(state.snapshot(&session_id).is_empty());
            assert!(state.next_sample(&entry).is_none());
            drop(state);
            item["request"]["requestId"] = json!(format!("{:032x}", 3));
            assert!(change(&tracked, Action::Track, &item.to_string()).is_none());
            item["sourceGeneration"] = json!(1);
            assert!(
                change(&tracked, Action::Track, &item.to_string())
                    .unwrap()
                    .ok
            );
            let mut state = tracked.lock().unwrap();
            assert!(!state.contains(&entry));
            state.bind(None);
            assert!(state.rows.is_empty());
        }
    }
}
