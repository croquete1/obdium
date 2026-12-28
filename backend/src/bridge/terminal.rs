//! Live terminal replies belong to one page, source and ordered request.
//! No adapter or OS error string crosses this presentation boundary.
use super::custom_pid::Registry;
use super::session_request::SessionRequest;
use obdium::{Error, RequestMode, Response};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const MAX_REQUEST_BYTES: usize = 256;
const MAX_REPLY_BYTES: usize = 2048;
// Leave the core's five-second transaction budget inside the UI's ten-second
// acknowledgement window. Never begin a long-delayed read after queueing.
const MAX_QUEUE_AGE: Duration = Duration::from_secs(4);

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Input {
    page_id: String,
    request: SessionRequest,
    source_generation: u32,
    command: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Ticket {
    page_id: String,
    #[serde(flatten)]
    pub(super) request: SessionRequest,
    source_generation: u32,
}

#[derive(Clone, Serialize)]
pub(super) struct Output<'a> {
    #[serde(flatten)]
    ticket: &'a Ticket,
    #[serde(flatten)]
    reply: Reply,
}

#[derive(Clone, Serialize, Debug, PartialEq, Eq)]
#[serde(tag = "status", rename_all = "camelCase")]
pub(super) enum Reply {
    Raw { text: String },
    Busy,
    Expired,
    Disconnected,
    ReplayUnavailable,
    Timeout,
    NoData,
    InvalidResponse,
    TooLong,
    ReadFailed,
}

impl Ticket {
    pub(super) fn parse(payload: &str) -> Option<(Self, String)> {
        if payload.len() > MAX_REQUEST_BYTES
            || payload
                .bytes()
                .any(|b| b.is_ascii_whitespace() || b == b'\\')
        {
            return None;
        }
        let input: Input = serde_json::from_str(payload).ok()?;
        super::parse_request_id(&input.page_id)?;
        super::parse_request_id(&input.request.request_id)?;
        Some((
            Self {
                page_id: input.page_id,
                request: input.request,
                source_generation: input.source_generation,
            },
            input.command,
        ))
    }

    fn matches(&self, registry: &Registry) -> bool {
        registry
            .current_session(&self.page_id, &self.request, self.source_generation)
            .is_some()
    }

    pub(super) fn current(&self, registry: &Mutex<Registry>) -> bool {
        registry.lock().is_ok_and(|state| self.matches(&state))
    }

    pub(super) fn publish(
        &self,
        registry: &Mutex<Registry>,
        reply: Reply,
        emit: impl FnOnce(Output<'_>),
    ) {
        let Ok(state) = registry.lock() else { return };
        if self.matches(&state) {
            emit(Output {
                ticket: self,
                reply,
            });
        }
    }

    // Only the owner lock is held during I/O. Recheck the page before
    // starting, and again under the active slot at publication.
    pub(super) fn run<T>(
        &self,
        slot: &Mutex<Option<Arc<Mutex<T>>>>,
        owner: &Arc<Mutex<T>>,
        registry: &Mutex<Registry>,
        state: impl FnOnce(&T) -> (bool, u32, RequestMode, Duration),
        read: impl FnOnce(&mut T) -> Result<Response, Error>,
        emit: impl FnOnce(Output<'_>),
    ) {
        super::read_owned_session(
            slot,
            owner,
            |transport| {
                if !self.current(registry) {
                    return None;
                }
                let (connected, generation, mode, age) = state(transport);
                if generation != self.source_generation {
                    return None;
                }
                Some(if !connected {
                    Reply::Disconnected
                } else if mode == RequestMode::Replay {
                    Reply::ReplayUnavailable
                } else if age >= MAX_QUEUE_AGE {
                    Reply::Expired
                } else {
                    Reply::from_read(read(transport))
                })
            },
            |reply| {
                if let Some(reply) = reply {
                    self.publish(registry, reply, emit);
                }
            },
        );
    }
}

impl Reply {
    fn from_read(result: Result<Response, Error>) -> Self {
        match result {
            Err(Error::NoConnection | Error::Cancelled) => Self::Disconnected,
            Err(
                Error::SerialSetupTimeout
                | Error::CommandWriteTimeout
                | Error::ReplyIdleTimeout
                | Error::ReplyDeadlineExceeded,
            ) => Self::Timeout,
            Err(Error::NoData) => Self::NoData,
            Err(Error::InvalidResponse | Error::AdapterBufferFull) => Self::InvalidResponse,
            Err(_) => Self::ReadFailed,
            Ok(response) => {
                let Some(text) = response.raw_response() else {
                    return Self::InvalidResponse;
                };
                if text.len() > MAX_REPLY_BYTES {
                    return Self::TooLong;
                }
                if text.trim_ascii().is_empty()
                    || !text
                        .bytes()
                        .all(|b| b.is_ascii_graphic() || matches!(b, b' ' | b'\r' | b'\n' | b'\t'))
                {
                    return Self::InvalidResponse;
                }
                if text.trim_ascii().eq_ignore_ascii_case("NO DATA")
                    || text.trim_ascii().eq_ignore_ascii_case("NODATA")
                {
                    return Self::NoData;
                }
                Self::Raw { text }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::{custom_pid::tests::registry, session_request::SessionRequestOrder};
    use serde_json::{json, Value};
    use std::sync::atomic::AtomicU64;

    fn message(id: u64) -> Value {
        json!({
            "request": {"sessionId":"1", "requestId":format!("{id:032x}")},
            "sourceGeneration":0,
            "pageId":format!("{:032x}", 1),
            "command":"010C"
        })
    }

    fn ticket(id: u64) -> Ticket {
        Ticket::parse(&message(id).to_string()).unwrap().0
    }

    #[test]
    fn terminal_scope_and_order_are_validated_before_queueing() {
        let session = AtomicU64::new(1);
        let active = Mutex::new(Some(Arc::new(Mutex::new(0))));
        let order = Mutex::new(SessionRequestOrder::default());
        let registry = registry();
        let capture = |value: Value| {
            let (ticket, _) = Ticket::parse(&value.to_string())?;
            if !ticket.current(&registry) {
                return None;
            }
            ticket.request.capture_owner(&order, &active, &session)
        };
        let mut bad = message(10);
        for (field, value) in [
            ("extra", json!(false)),
            ("pageId", json!(format!("{:032x}", 2))),
            ("pageId", json!("1")),
            ("sourceGeneration", json!(1)),
            ("sourceGeneration", json!(-1)),
            ("sourceGeneration", json!("0")),
            ("sourceGeneration", json!(u64::MAX)),
        ] {
            bad[field] = value;
            assert!(capture(bad).is_none());
            bad = message(10);
        }
        for field in ["pageId", "request", "sourceGeneration", "command"] {
            let mut missing = message(10);
            missing.as_object_mut().unwrap().remove(field);
            assert!(capture(missing).is_none());
        }
        for session_id in ["0", "01", "2", "18446744073709551616"] {
            let mut old = message(10);
            old["request"]["sessionId"] = json!(session_id);
            assert!(capture(old).is_none());
        }
        assert!(capture(message(0)).is_none());
        assert!(capture(message(2)).is_some());
        assert!(capture(message(2)).is_none());
        assert!(capture(message(1)).is_none());
        assert!(capture(message(3)).is_some());
        assert!(Ticket::parse(&"a".repeat(MAX_REQUEST_BYTES + 1)).is_none());
    }

    #[test]
    fn terminal_emits_one_bounded_typed_reply_for_the_exact_request() {
        let owner = Arc::new(Mutex::new(0));
        let active = Mutex::new(Some(Arc::clone(&owner)));
        let registry = registry();
        let mut events = Vec::new();
        ticket(42).run(
            &active,
            &owner,
            &registry,
            |_| {
                (
                    true,
                    0,
                    RequestMode::Record,
                    MAX_QUEUE_AGE - Duration::from_millis(1),
                )
            },
            |count| {
                assert!(active.try_lock().is_ok());
                assert!(registry.try_lock().is_ok());
                *count += 1;
                Ok(Response::new(
                    String::new(),
                    "7E8 04 41 0C 00 00".to_string(),
                ))
            },
            |reply| events.push(serde_json::to_value(reply).unwrap()),
        );
        assert_eq!(*owner.lock().unwrap(), 1);
        assert_eq!(
            events,
            vec![json!({
                "pageId":format!("{:032x}",1), "requestId":format!("{:032x}",42),
                "sessionId":"1", "sourceGeneration":0, "status":"raw",
                "text":"7E8 04 41 0C 00 00"
            })]
        );
    }

    #[test]
    fn terminal_never_reads_or_reports_for_a_retired_owner_page_or_generation() {
        for during_read in [false, true] {
            for change in ["owner", "page", "source"] {
                let owner = Arc::new(Mutex::new(0));
                let active = Mutex::new(Some(Arc::clone(&owner)));
                let registry = registry();
                let replace = || match change {
                    "owner" => *active.lock().unwrap() = Some(Arc::new(Mutex::new(0))),
                    "page" => {
                        registry
                            .lock()
                            .unwrap()
                            .page_loaded(
                                &json!(format!("{:032x}", 2)).to_string(),
                                false,
                                std::time::Instant::now(),
                            )
                            .unwrap();
                    }
                    _ => registry.lock().unwrap().bind(Some((1, 1))),
                };
                if !during_read {
                    replace();
                }
                ticket(42).run(
                    &active,
                    &owner,
                    &registry,
                    |_| (true, 0, RequestMode::Live, Duration::ZERO),
                    |count| {
                        *count += 1;
                        replace();
                        Ok(Response::new(String::new(), "41 0C 00 00".to_string()))
                    },
                    |_| panic!("retired terminal published after {change}"),
                );
                assert_eq!(*owner.lock().unwrap(), i32::from(during_read), "{change}");
            }
        }
    }

    #[test]
    fn terminal_distinguishes_queue_expiry_replay_and_disconnect_without_io() {
        for (state, expected) in [
            ((true, 0, RequestMode::Live, MAX_QUEUE_AGE), Some("expired")),
            (
                (true, 0, RequestMode::Replay, Duration::ZERO),
                Some("replayUnavailable"),
            ),
            (
                (false, 0, RequestMode::Live, Duration::ZERO),
                Some("disconnected"),
            ),
            ((true, 1, RequestMode::Live, Duration::ZERO), None),
        ] {
            let owner = Arc::new(Mutex::new(()));
            let active = Mutex::new(Some(Arc::clone(&owner)));
            let mut reply = None;
            ticket(42).run(
                &active,
                &owner,
                &registry(),
                |_| state,
                |_| panic!("unexpected adapter read"),
                |event| reply = Some(serde_json::to_value(event).unwrap()),
            );
            assert_eq!(
                reply.as_ref().and_then(|event| event["status"].as_str()),
                expected
            );
            if let Some(event) = reply {
                assert!(event.get("text").is_none());
                assert_eq!(event["requestId"], format!("{:032x}", 42));
            }
        }
    }

    #[test]
    fn terminal_never_publishes_partial_text_or_internal_errors() {
        let raw = |text: &str| Reply::from_read(Ok(Response::new(String::new(), text.to_string())));
        assert_eq!(
            raw(&"A".repeat(MAX_REPLY_BYTES)),
            Reply::Raw {
                text: "A".repeat(MAX_REPLY_BYTES)
            }
        );
        assert_eq!(raw(&"A".repeat(MAX_REPLY_BYTES + 1)), Reply::TooLong);
        for bad in ["", "  \r\n", "\0", "x\u{1b}", "x\u{7f}", "x\u{202e}"] {
            assert_eq!(raw(bad), Reply::InvalidResponse);
        }
        assert_eq!(raw("NO DATA\r"), Reply::NoData);
        for (error, reply) in [
            (Error::NoData, Reply::NoData),
            (Error::ReplyDeadlineExceeded, Reply::Timeout),
            (Error::ReplyIdleTimeout, Reply::Timeout),
            (Error::NoConnection, Reply::Disconnected),
            (Error::InvalidResponse, Reply::InvalidResponse),
            (
                Error::AdapterReadWriteError("local detail".into()),
                Reply::ReadFailed,
            ),
        ] {
            assert_eq!(Reply::from_read(Err(error)), reply);
        }
        assert_eq!(
            Reply::from_read(Ok(Response::default())),
            Reply::InvalidResponse
        );
    }
}
