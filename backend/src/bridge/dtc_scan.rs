//! Presentation contract for one explicit DTC scan (services 03, 07 and 0A).
//! Keeps each service outcome so the UI never shows a failed read as "no codes".

use super::diagnostic_read::{Pending, Reads, Ticket};
use super::dtc_descriptions::{Descriptions, Provenance};
use super::session_request::SessionRequest;
use obdium::diagnostics::{DtcStatus, TroubleCode};
use obdium::dtc_transaction::{DtcReadError, DtcService, DtcTransactionError, EcuDtcReply};
use serde::Serialize;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

// At most three five-second transactions, plus queue and presentation work.
// A deadline can stop subsequent reads but cannot recall a sent request.
const QUEUE_LIMIT: Duration = Duration::from_secs(4);
const DISPATCH_LIMIT: Duration = Duration::from_secs(15);
const SCAN_LIMIT: Duration = Duration::from_secs(20);

/// Services in the order they are requested.
pub(super) const SCAN_SERVICES: [DtcService; 3] = [
    DtcService::Confirmed,
    DtcService::Pending,
    DtcService::Permanent,
];

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(super) struct DtcRow {
    pub category: String,
    pub description: String,
    reference: Provenance,
    code_bytes: [u8; 2],
    pub name: String,
    pub location: String,
    pub status: &'static str,
    pub ecu: String,
}

#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
enum Outcome {
    Read,
    NoData,
    Unavailable,
    Timeout,
    WriteUnconfirmed,
    Disconnected,
    Invalid,
    Rejected,
    Mixed,
    Failed,
}

fn failure(error: DtcReadError) -> (Outcome, String) {
    use obdium::Error;
    // Keep diagnostic evidence for decoded, bounded protocol errors only.
    // OS and driver errors can contain arbitrary local or adapter details.
    let outcome = match error {
        DtcReadError::NoData | DtcReadError::Transport(Error::NoData) => Outcome::NoData,
        DtcReadError::ReplayUnavailable => Outcome::Unavailable,
        DtcReadError::Transport(
            Error::SerialSetupTimeout | Error::ReplyIdleTimeout | Error::ReplyDeadlineExceeded,
        ) => Outcome::Timeout,
        DtcReadError::Transport(Error::CommandWriteTimeout) => Outcome::WriteUnconfirmed,
        DtcReadError::Transport(Error::NoConnection) => Outcome::Disconnected,
        DtcReadError::Transport(Error::InvalidResponse) => Outcome::Invalid,
        DtcReadError::Transport(_) => Outcome::Failed,
        DtcReadError::Decode(error) => {
            let outcome = match &error {
                DtcTransactionError::NegativeResponse { .. } => Outcome::Rejected,
                DtcTransactionError::MultipleResponses { positives, .. }
                    if positives.is_empty() =>
                {
                    Outcome::Rejected
                }
                DtcTransactionError::MultipleResponses { .. } => Outcome::Mixed,
                _ => Outcome::Failed,
            };
            return (outcome, error.to_string());
        }
    };
    (outcome, String::new())
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(super) struct ServiceOutcome {
    pub service: &'static str,
    outcome: Outcome,
    /// ECUs that answered a successful read.
    pub ecus: usize,
    pub detail: String,
    /// Host completion of this read, independent of the monotonic deadline.
    completed_at_unix_ms: Option<u64>,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(super) struct DtcScan {
    pub codes: Vec<DtcRow>,
    pub services: Vec<ServiceOutcome>,
}

#[derive(Serialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub(super) struct DtcScanEnvelope {
    #[serde(flatten)]
    request: SessionRequest,
    page_id: String,
    source_generation: u32,
    #[serde(flatten)]
    result: ScanResult,
}

#[derive(Serialize, Debug, Clone)]
#[serde(tag = "status", rename_all = "camelCase")]
enum ScanResult {
    Scan {
        #[serde(flatten)]
        scan: DtcScan,
    },
    Expired,
}

impl DtcScanEnvelope {
    fn new(ticket: &Ticket, result: ScanResult) -> Self {
        Self {
            request: ticket.request.clone(),
            page_id: ticket.page_id.clone(),
            source_generation: ticket.source_generation,
            result,
        }
    }
}

fn service_name(service: DtcService) -> &'static str {
    match service {
        DtcService::Confirmed => "confirmed",
        DtcService::Pending => "pending",
        DtcService::Permanent => "permanent",
    }
}

fn status_name(status: Option<DtcStatus>) -> &'static str {
    match status {
        Some(DtcStatus::Confirmed) => "confirmed",
        Some(DtcStatus::Pending) => "pending",
        Some(DtcStatus::Permanent) => "permanent",
        None => "unknown",
    }
}

fn row(code: TroubleCode, code_bytes: [u8; 2], descriptions: &Descriptions) -> DtcRow {
    let (reference, description) = descriptions.resolve(&code.dtc);
    DtcRow {
        category: code.category.system_letter().to_string(),
        location: code.category.as_str().to_string(),
        status: status_name(code.status),
        ecu: code.ecu.unwrap_or_default(),
        name: code.dtc,
        reference,
        description: description.to_owned(),
        code_bytes,
    }
}

pub(super) struct ScanContext<'a> {
    pub reads: &'a Reads<'a>,
    pub descriptions: &'a Descriptions,
}

struct Observation {
    service: DtcService,
    result: Result<Vec<EcuDtcReply>, DtcReadError>,
    completed_at_unix_ms: Option<u64>,
}

impl Observation {
    fn new(
        service: DtcService,
        result: Result<Vec<EcuDtcReply>, DtcReadError>,
        completed: SystemTime,
    ) -> Self {
        Self {
            service,
            result,
            completed_at_unix_ms: completed
                .duration_since(UNIX_EPOCH)
                .ok()
                .and_then(|elapsed| u64::try_from(elapsed.as_millis()).ok())
                .filter(|ms| *ms <= 8_640_000_000_000_000), // JavaScript Date range.
        }
    }
}

pub(super) fn read_current_dtc_scan<T>(
    slot: &Mutex<Option<Arc<Mutex<T>>>>,
    pending: Pending<T>,
    context: ScanContext<'_>,
    source: impl Fn(&T) -> Option<u32>,
    now: impl Fn() -> Instant,
    mut read: impl FnMut(&mut T, DtcService) -> Result<Vec<EcuDtcReply>, DtcReadError>,
    publish: impl FnOnce(DtcScanEnvelope),
) {
    let ScanContext {
        reads,
        descriptions,
    } = context;
    let owner = &pending.owner;
    let ticket = &pending.ticket;
    let active_owner = || {
        let active = slot.lock().ok()?;
        Arc::ptr_eq(active.as_ref()?, owner).then_some(active)
    };
    let current = |transport: &T| {
        source(transport) == Some(ticket.source_generation)
            && active_owner().is_some()
            && reads.current(ticket)
    };
    if !reads.current(ticket) || active_owner().is_none() {
        return;
    }
    let mut results = Vec::with_capacity(SCAN_SERVICES.len());
    {
        let Ok(mut transport) = owner.lock() else {
            return;
        };
        for service in SCAN_SERVICES {
            // Hold only the transport during serial I/O. Revalidate each
            // service, including when a page reloads without disconnecting.
            if !current(&transport) {
                return;
            }
            let limit = if results.is_empty() {
                QUEUE_LIMIT
            } else {
                DISPATCH_LIMIT
            };
            if !pending.within(now(), limit) {
                break;
            }
            let result = read(&mut transport, service);
            results.push(Observation::new(service, result, SystemTime::now()));
        }
        if !current(&transport) {
            return;
        }
    }

    // Descriptions may require SQLite. Neither lock belongs around that work.
    let complete = results.len() == SCAN_SERVICES.len() && pending.within(now(), SCAN_LIMIT);
    let scan = complete.then(|| present_dtc_scan(results, descriptions));
    let Ok(transport) = owner.lock() else { return };
    let Some(_active) = active_owner() else {
        return;
    };
    if source(&transport) != Some(ticket.source_generation) {
        return;
    }
    reads.finish(ticket, || {
        let result = match scan {
            Some(scan) if pending.within(now(), SCAN_LIMIT) => ScanResult::Scan { scan },
            _ => ScanResult::Expired,
        };
        publish(DtcScanEnvelope::new(ticket, result));
    });
}

/// The Tauri read path supplies already validated classic CAN application
/// payloads. Retain the original two bytes, never re-encode the display text.
fn append_observations(
    rows: &mut Vec<DtcRow>,
    replies: &[EcuDtcReply],
    descriptions: &Descriptions,
) -> Option<()> {
    if replies.is_empty() {
        return None;
    }
    for reply in replies {
        let (pairs, remainder) = reply.payload.get(2..)?.as_chunks::<2>();
        if !remainder.is_empty() || pairs.len() != reply.codes.len() {
            return None;
        }
        for (decoded, &bytes) in reply.codes.iter().zip(pairs) {
            let code = TroubleCode::from_decoded_without_description(reply.ecu, decoded);
            rows.push(row(code, bytes, descriptions));
        }
    }
    Some(())
}

/// Build the scan from one result per requested service, in request order.
fn present_dtc_scan(results: Vec<Observation>, descriptions: &Descriptions) -> DtcScan {
    let mut codes = Vec::new();
    let mut services = Vec::with_capacity(results.len());
    for Observation {
        service,
        result,
        completed_at_unix_ms,
    } in results
    {
        let (outcome, ecus, detail) = match result {
            Ok(replies) => {
                let previous = codes.len();
                if append_observations(&mut codes, &replies, descriptions).is_some() {
                    (Outcome::Read, replies.len(), String::new())
                } else {
                    codes.truncate(previous);
                    (Outcome::Invalid, 0, String::new())
                }
            }
            Err(error) => {
                let (outcome, detail) = failure(error);
                (outcome, 0, detail)
            }
        };
        services.push(ServiceOutcome {
            service: service_name(service),
            completed_at_unix_ms,
            outcome,
            ecus,
            detail,
        });
    }
    DtcScan { codes, services }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::session_request::SessionRequestOrder;
    use obdium::diagnostics::DecodedDtc;
    use obdium::isotp::CanId;

    use crate::bridge::custom_pid::Registry;
    use serde_json::json;
    use std::sync::atomic::AtomicU64;

    const PAGE: &str = "00000000000000010000000000000001";

    fn registry() -> Mutex<Registry> {
        let mut registry = Registry::default();
        registry
            .page_loaded(&json!(PAGE).to_string(), Instant::now())
            .unwrap();
        registry.bind(Some((1, 0)));
        Mutex::new(registry)
    }

    fn payload(id: u32) -> String {
        json!({"pageId":PAGE,"sourceGeneration":0,
            "request":{"sessionId":"1","requestId":format!("{id:032x}")}})
        .to_string()
    }

    fn capture<T>(
        queue: &Reads<'_>,
        slot: &Mutex<Option<Arc<Mutex<T>>>>,
        now: Instant,
    ) -> Pending<T> {
        queue
            .capture(&payload(1), slot, &AtomicU64::new(1), now)
            .unwrap()
    }

    #[test]
    fn unscoped_dtc_requests_must_not_consume_the_live_or_replay_source() {
        let registry = registry();
        let queue = Reads::new(&registry);
        let old = r#"{"sessionId":"1","requestId":"00000000000000000000000000000001"}"#;
        let slot = Mutex::new(Some(Arc::new(Mutex::new(true))));
        let current = AtomicU64::new(1);
        assert!(queue
            .capture(old, &slot, &current, Instant::now())
            .is_none());
        let scoped = capture(&queue, &slot, Instant::now());
        assert!(queue.current(&scoped.ticket));
    }

    #[test]
    fn a_source_change_stops_the_rest_of_a_scan_on_the_same_transport() {
        let owner = Arc::new(Mutex::new(0_u32));
        let slot = Mutex::new(Some(Arc::clone(&owner)));
        let mut reads = Vec::new();
        let mut sent = false;
        let registry = registry();
        let queue = Reads::new(&registry);
        read_current_dtc_scan(
            &slot,
            capture(&queue, &slot, Instant::now()),
            ScanContext {
                reads: &queue,
                descriptions: &Descriptions::new(resource_paths()),
            },
            |source| Some(*source),
            Instant::now,
            |source, service| {
                reads.push(service);
                *source += 1;
                Err(DtcReadError::NoData)
            },
            |_| sent = true,
        );
        assert_eq!(reads, [DtcService::Confirmed]);
        assert!(!sent);
    }

    #[test]
    fn rejected_or_replayed_tickets_cannot_supersede_the_pending_read() {
        let start = Instant::now();
        let registry = registry();
        let queue = Reads::new(&registry);
        let slot = Mutex::new(Some(Arc::new(Mutex::new(0))));
        let session = AtomicU64::new(1);
        let current = capture(&queue, &slot, start);
        let invalid = |raw: &str| {
            assert!(queue.capture(raw, &slot, &session, start).is_none());
            queue.cancel(raw);
            assert!(queue.current(&current.ticket));
        };
        for raw in [
            "",
            "{}",
            "null",
            &" ".repeat(257),
            &format!("{}{}", payload(2), " ".repeat(256)),
        ] {
            invalid(raw);
        }
        let valid: serde_json::Value = serde_json::from_str(&payload(2)).unwrap();
        for (path, value) in [
            ("/pageId", json!("7".repeat(32))),
            ("/pageId", json!(null)),
            ("/sourceGeneration", json!(1)),
            ("/sourceGeneration", json!(-1)),
            ("/sourceGeneration", json!("0")),
            ("/sourceGeneration", json!(4294967296u64)),
            ("/request/sessionId", json!("01")),
            ("/request/sessionId", json!("2")),
            ("/request/requestId", json!("0".repeat(32))),
            ("/request/requestId", json!("1".repeat(33))),
        ] {
            let mut item = valid.clone();
            *item.pointer_mut(path).unwrap() = value;
            invalid(&item.to_string());
        }
        for path in ["", "/request"] {
            let mut item = valid.clone();
            item.pointer_mut(path).unwrap()["unknown"] = json!(0);
            invalid(&item.to_string());
        }
        assert!(queue.capture(&payload(1), &slot, &session, start).is_none());
        assert!(queue
            .capture(&payload(2), &slot, &AtomicU64::new(2), start)
            .is_none());
        let next = queue.capture(&payload(2), &slot, &session, start).unwrap();
        queue.cancel(&payload(1));
        assert!(queue.current(&next.ticket));
        assert!(!queue.current(&current.ticket));
        queue.finish(&current.ticket, || panic!("retired read emitted"));
        queue.cancel(&payload(3));
        assert!(
            queue.current(&next.ticket),
            "a different ticket cannot cancel this read"
        );
        queue.cancel(&payload(2));
        assert!(!queue.current(&next.ticket));
        assert!(queue.capture(&payload(3), &slot, &session, start).is_none());
        let last = queue.capture(&payload(4), &slot, &session, start).unwrap();
        let mut count = 0;
        for _ in 0..2 {
            queue.finish(&last.ticket, || count += 1);
        }
        assert_eq!(count, 1);
    }

    #[test]
    fn cancellation_reload_or_a_newer_request_before_each_service_retires_the_scan() {
        for reason in ["cancel", "reload", "new", "source"] {
            for at in 0..=3 {
                let start = Instant::now();
                let registry = registry();
                let queue = Reads::new(&registry);
                let slot = Mutex::new(Some(Arc::new(Mutex::new(true))));
                let pending = capture(&queue, &slot, start);
                let stop = || match reason {
                    "cancel" => queue.cancel(&payload(1)),
                    "reload" => {
                        registry
                            .lock()
                            .unwrap()
                            .page_loaded(
                                &json!("00000000000000020000000000000001").to_string(),
                                start,
                            )
                            .unwrap();
                    }
                    "new" => {
                        queue
                            .capture(&payload(2), &slot, &AtomicU64::new(1), start)
                            .unwrap();
                    }
                    "source" => registry.lock().unwrap().bind(Some((1, 1))),
                    _ => unreachable!(),
                };
                if at == 0 {
                    stop();
                }
                let mut reads = Vec::new();
                read_current_dtc_scan(
                    &slot,
                    pending,
                    ScanContext {
                        reads: &queue,
                        descriptions: &Descriptions::new(resource_paths()),
                    },
                    |_| Some(0),
                    || start,
                    |_, service| {
                        assert!(registry.try_lock().is_ok());
                        assert!(slot.try_lock().is_ok());
                        reads.push(service);
                        if reads.len() == at {
                            stop();
                        }
                        Err(DtcReadError::NoData)
                    },
                    |_| panic!("retired batch must not publish"),
                );
                assert_eq!(reads, SCAN_SERVICES[..at], "{reason} at {at}");
            }
        }
    }

    #[test]
    fn deadlines_cover_queue_later_services_and_publication_without_reporting_absence() {
        use std::cell::Cell;
        // Use a microsecond boundary representable by Windows Instant.
        // The last two clock reads cover description lookup and final publication.
        for (late_at, limit, count) in [
            (0, QUEUE_LIMIT, 0),
            (1, DISPATCH_LIMIT, 1),
            (2, DISPATCH_LIMIT, 2),
            (3, SCAN_LIMIT, 3),
            (4, SCAN_LIMIT, 3),
        ] {
            for delay in [limit - Duration::from_micros(1), limit] {
                let start = Instant::now();
                let registry = registry();
                let queue = Reads::new(&registry);
                let slot = Mutex::new(Some(Arc::new(Mutex::new(true))));
                let pending = capture(&queue, &slot, start);
                assert!(!pending.within(start - Duration::from_micros(1), SCAN_LIMIT));
                let step = Cell::new(0);
                let mut reads = Vec::new();
                let mut events = Vec::new();
                read_current_dtc_scan(
                    &slot,
                    pending,
                    ScanContext {
                        reads: &queue,
                        descriptions: &Descriptions::new(resource_paths()),
                    },
                    |_| Some(0),
                    || {
                        let n = step.get();
                        step.set(n + 1);
                        if n >= late_at {
                            start + delay
                        } else {
                            start
                        }
                    },
                    |_, service| {
                        reads.push(service);
                        let raw = match service {
                            DtcService::Confirmed => "7E8 02 43 00",
                            DtcService::Pending => "7E8 02 47 00",
                            DtcService::Permanent => "7E8 02 4A 00",
                        };
                        obdium::dtc_transaction::decode_elm_dtc_transaction(raw, service)
                            .map_err(DtcReadError::Decode)
                    },
                    |event| events.push(serde_json::to_value(event).unwrap()),
                );
                assert_eq!(events.len(), 1);
                let event = &events[0];
                assert_eq!(event["pageId"], PAGE);
                assert_eq!(event["sourceGeneration"], 0);
                if delay == limit {
                    assert_eq!(reads, SCAN_SERVICES[..count]);
                    assert_eq!(event["status"], "expired");
                    assert!(event.get("codes").is_none());
                    assert!(event.get("services").is_none());
                } else {
                    assert_eq!(reads, SCAN_SERVICES);
                    assert_eq!(event["status"], "scan");
                    assert_eq!(event["services"].as_array().unwrap().len(), 3);
                }
            }
        }
    }

    #[test]
    fn loss_or_replacement_at_any_service_stops_reads_and_discards_the_batch() {
        for replace in [false, true] {
            for stop_after in 0..=SCAN_SERVICES.len() {
                let owner = Arc::new(Mutex::new(replace || stop_after > 0));
                let slot = Mutex::new(Some(Arc::clone(&owner)));
                let registry = registry();
                let queue = Reads::new(&registry);
                let pending = capture(&queue, &slot, Instant::now());
                if replace && stop_after == 0 {
                    *slot.lock().unwrap() = Some(Arc::new(Mutex::new(true)));
                }
                let mut reads = Vec::new();
                let mut published = Vec::new();
                read_current_dtc_scan(
                    &slot,
                    pending,
                    ScanContext {
                        reads: &queue,
                        descriptions: &Descriptions::new(resource_paths()),
                    },
                    |connected| connected.then_some(0),
                    Instant::now,
                    |connected, service| {
                        reads.push(service);
                        if reads.len() == stop_after {
                            if replace {
                                *slot.try_lock().unwrap() = Some(Arc::new(Mutex::new(true)));
                            } else {
                                *connected = false;
                            }
                        }
                        Err(DtcReadError::NoData)
                    },
                    |scan| published.push(scan),
                );
                assert_eq!(reads, SCAN_SERVICES[..stop_after]);
                assert!(published.is_empty());
            }
        }
    }

    #[test]
    fn connected_scan_publishes_all_typed_outcomes_under_the_original_owner() {
        let owner = Arc::new(Mutex::new(true));
        let slot = Mutex::new(Some(Arc::clone(&owner)));
        let mut published = Vec::new();
        let registry = registry();
        let queue = Reads::new(&registry);
        read_current_dtc_scan(
            &slot,
            capture(&queue, &slot, Instant::now()),
            ScanContext {
                reads: &queue,
                descriptions: &Descriptions::new(resource_paths()),
            },
            |connected| connected.then_some(0),
            Instant::now,
            |_, service| {
                assert!(slot.try_lock().is_ok(), "no slot lock during transport I/O");
                match service {
                    DtcService::Confirmed => Ok(vec![reply(0x7E8, &[0x43, 0], &[])]),
                    DtcService::Pending => Err(DtcReadError::NoData),
                    DtcService::Permanent => Err(DtcReadError::ReplayUnavailable),
                }
            },
            |scan| {
                assert!(
                    slot.try_lock().is_err(),
                    "session transition during publication"
                );
                let ScanResult::Scan { scan } = scan.result else {
                    panic!("unexpected expiry")
                };
                published.push(scan);
            },
        );
        assert_eq!(published.len(), 1);
        assert_eq!(
            published[0]
                .services
                .iter()
                .map(|s| (s.service, s.outcome))
                .collect::<Vec<_>>(),
            [
                ("confirmed", Outcome::Read),
                ("pending", Outcome::NoData),
                ("permanent", Outcome::Unavailable)
            ]
        );
    }

    fn build_dtc_scan(
        results: Vec<(DtcService, Result<Vec<EcuDtcReply>, DtcReadError>)>,
    ) -> DtcScan {
        let observations = results
            .into_iter()
            .map(|(service, result)| {
                Observation::new(
                    service,
                    result,
                    UNIX_EPOCH + Duration::from_millis(1_700_000_000_123),
                )
            })
            .collect();
        present_dtc_scan(observations, &Descriptions::new(resource_paths()))
    }

    fn reply(ecu: u16, payload: &[u8], codes: &[(&str, DtcStatus)]) -> EcuDtcReply {
        EcuDtcReply {
            ecu: CanId::Standard(ecu),
            payload: payload.to_vec(),
            codes: codes
                .iter()
                .map(|(code, status)| DecodedDtc {
                    code: (*code).to_string(),
                    status: *status,
                })
                .collect(),
        }
    }

    #[test]
    fn request_identity_is_bounded_canonical_and_required() {
        let request_id = "00000000000000000000000000000001";
        let payload = |session_id: &str, request_id: &str| {
            serde_json::json!({"sessionId": session_id, "requestId": request_id}).to_string()
        };
        let (id, request) = SessionRequest::parse(&payload("7", request_id)).unwrap();
        assert_eq!(id, 7);
        assert_eq!(request.request_id, request_id);
        for id in ["0", "07", "-1", "18446744073709551616"] {
            assert!(SessionRequest::parse(&payload(id, request_id)).is_none());
        }
        for request_id in ["", "xyz", "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"] {
            assert!(SessionRequest::parse(&payload("7", request_id)).is_none());
        }
        assert!(SessionRequest::parse("{}").is_none());
        assert!(SessionRequest::parse(&" ".repeat(257)).is_none());
        let envelope = DtcScanEnvelope::new(
            &Ticket {
                request,
                page_id: PAGE.into(),
                source_generation: 42,
            },
            ScanResult::Scan {
                scan: build_dtc_scan(Vec::new()),
            },
        );
        assert_eq!(
            serde_json::to_value(envelope).unwrap(),
            serde_json::json!({
                "sessionId": "7", "requestId": request_id,
                "pageId": PAGE, "sourceGeneration":42, "status":"scan",
                "codes": [], "services": []
            })
        );
    }

    #[test]
    fn delayed_or_duplicate_requests_cannot_replace_the_latest_work() {
        let request = |session_id: u64, sequence: u64| SessionRequest {
            session_id: session_id.to_string(),
            request_id: format!("{sequence:016x}0000000000000001"),
        };
        let mut order = SessionRequestOrder::default();
        assert!(order.accept(7, &request(7, 3)));
        assert!(!order.accept(7, &request(7, 1)));
        assert!(!order.accept(7, &request(7, 3)));
        assert!(order.accept(7, &request(7, 4)));
        assert!(order.accept(8, &request(8, 1)));
        assert!(!order.accept(7, &request(7, u64::MAX)));
        assert!(!order.accept(8, &request(8, 1)));
        assert!(order.accept(8, &request(8, 2)));
    }

    #[test]
    fn report_uses_packaged_data_and_requires_context_even_from_a_different_working_directory() {
        use obdium::dtc_reference::{DtcCatalog, DtcKey, Reference, RESOURCE_SHA256};
        let packaged = DtcCatalog::load(&resource_paths()).unwrap();
        let Reference::English(expected) = packaged.lookup(&DtcKey::parse("P0300").unwrap()) else {
            panic!("missing generic control")
        };
        let service = DtcService::Confirmed;
        let replies = obdium::dtc_transaction::decode_elm_dtc_transaction(
            "7E8 06 43 02 03 00 14 3C",
            service,
        )
        .unwrap();
        let scan = build_dtc_scan(vec![(service, Ok(replies))]);
        let result = serde_json::to_value(scan).unwrap();
        let generic = &result["codes"][0];
        let specific = &result["codes"][1];
        assert_ne!(generic["description"], "UNRELATED SAMPLE DATA");
        assert_eq!(generic["description"], expected);
        assert_eq!(generic["reference"]["kind"], "english");
        assert_eq!(generic["codeBytes"], json!([3, 0]));
        assert_eq!(specific["codeBytes"], json!([20, 60]));
        assert_eq!(generic["reference"]["revisionSha256"], RESOURCE_SHA256);
        assert_eq!(specific["name"], "P143C");
        assert_eq!(specific["ecu"], "7E8");
        assert_eq!(specific["reference"], json!({"kind":"contextRequired"}));
        assert_eq!(specific["description"], "");
    }

    fn resource_paths() -> obdium::RuntimePaths {
        let backend = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        obdium::RuntimePaths::new(
            backend.join("data"),
            backend.join("target/reference-fixture"),
        )
        .unwrap()
    }

    #[test]
    fn each_service_has_its_own_host_completion_and_a_missing_clock_is_not_epoch_zero() {
        let observations = [
            UNIX_EPOCH + Duration::from_millis(1_700_000_000_507),
            UNIX_EPOCH - Duration::from_secs(1),
            UNIX_EPOCH,
        ]
        .into_iter()
        .zip(SCAN_SERVICES)
        .map(|(time, service)| Observation::new(service, Err(DtcReadError::NoData), time))
        .collect();
        let event = serde_json::to_value(present_dtc_scan(
            observations,
            &Descriptions::new(resource_paths()),
        ))
        .unwrap();
        assert_eq!(
            event["services"][0]["completedAtUnixMs"],
            1_700_000_000_507u64
        );
        assert!(event["services"][1]["completedAtUnixMs"].is_null());
        assert_eq!(event["services"][2]["completedAtUnixMs"], 0);
    }

    #[test]
    fn a_missing_code_pair_rejects_that_whole_service_without_dropping_earlier_evidence() {
        for malformed in [
            vec![],
            vec![0x47, 1, 0x14],
            vec![0x47, 1],
            vec![0x47, 1, 0x14, 0x3C, 0],
        ] {
            let scan = build_dtc_scan(vec![
                (
                    DtcService::Confirmed,
                    Ok(vec![reply(
                        0x7E8,
                        &[0x43, 1, 0x14, 0x3C],
                        &[("P143C", DtcStatus::Confirmed)],
                    )]),
                ),
                (
                    DtcService::Pending,
                    Ok(vec![
                        reply(
                            0x7E8,
                            &[0x47, 1, 0x14, 0x3C],
                            &[("P143C", DtcStatus::Pending)],
                        ),
                        reply(0x7E9, &malformed, &[("P143C", DtcStatus::Pending)]),
                    ]),
                ),
                (DtcService::Permanent, Ok(Vec::new())),
            ]);
            assert_eq!(scan.codes.len(), 1);
            assert_eq!(scan.codes[0].status, "confirmed");
            assert_eq!(scan.codes[0].code_bytes, [0x14, 0x3C]);
            assert_eq!(scan.services[1].outcome, Outcome::Invalid);
            assert_eq!(scan.services[2].outcome, Outcome::Invalid);
        }
    }

    #[test]
    fn synthetic_can_services_match_the_shared_tauri_report_contract() {
        let expected: serde_json::Value =
            serde_json::from_str(include_str!("../../../tests/fixtures/tauri-dtc-scan.json"))
                .unwrap();
        let ticket = Ticket {
            request: SessionRequest {
                session_id: "7".into(),
                request_id: "0000000000000001000000000000000a".into(),
            },
            page_id: PAGE.into(),
            source_generation: 3,
        };
        let raw = [
            "7E8 04 43 01 14 3C\r7E9 02 43 00",
            "7E9 06 47 02 14 3C 0F FF",
            "7E8 04 4A 01 14 3C",
        ];
        let observed = SCAN_SERVICES
            .into_iter()
            .zip(raw)
            .enumerate()
            .map(|(index, (service, data))| {
                let replies =
                    obdium::dtc_transaction::decode_elm_dtc_transaction(data, service).unwrap();
                Observation::new(
                    service,
                    Ok(replies),
                    UNIX_EPOCH + Duration::from_millis(1_700_000_000_000 + index as u64),
                )
            })
            .collect();
        let scan = present_dtc_scan(observed, &Descriptions::new(resource_paths()));
        let actual = DtcScanEnvelope::new(&ticket, ScanResult::Scan { scan });
        assert_eq!(serde_json::to_value(actual).unwrap(), expected);
    }

    #[test]
    fn same_code_in_three_services_keeps_each_status_and_ecu() {
        let scan = build_dtc_scan(vec![
            (
                DtcService::Confirmed,
                Ok(vec![reply(
                    0x7E8,
                    &[0x43, 1, 0x14, 0x3C],
                    &[("P143C", DtcStatus::Confirmed)],
                )]),
            ),
            (
                DtcService::Pending,
                Ok(vec![reply(
                    0x7E9,
                    &[0x47, 1, 0x14, 0x3C],
                    &[("P143C", DtcStatus::Pending)],
                )]),
            ),
            (
                DtcService::Permanent,
                Ok(vec![reply(
                    0x7E8,
                    &[0x4A, 1, 0x14, 0x3C],
                    &[("P143C", DtcStatus::Permanent)],
                )]),
            ),
        ]);
        let summary: Vec<_> = scan
            .codes
            .iter()
            .map(|code| (code.name.as_str(), code.status, code.ecu.as_str()))
            .collect();
        assert_eq!(
            summary,
            [
                ("P143C", "confirmed", "7E8"),
                ("P143C", "pending", "7E9"),
                ("P143C", "permanent", "7E8"),
            ]
        );
        assert!(scan
            .services
            .iter()
            .all(|s| s.outcome == Outcome::Read && s.ecus == 1));
        assert_eq!(scan.codes[0].category, "P");
    }

    #[test]
    fn failures_are_reported_per_service_and_never_as_empty_reads() {
        let scan = build_dtc_scan(vec![
            (
                DtcService::Confirmed,
                Ok(vec![reply(0x7E8, &[0x43, 0], &[])]),
            ),
            (DtcService::Pending, Err(DtcReadError::NoData)),
            (
                DtcService::Permanent,
                Err(DtcReadError::Decode(
                    DtcTransactionError::UnexpectedService {
                        ecu: CanId::Standard(0x7E8),
                        expected: 0x4A,
                        actual: 0x7F,
                    },
                )),
            ),
        ]);
        assert!(scan.codes.is_empty());
        let outcomes: Vec<_> = scan
            .services
            .iter()
            .map(|s| (s.service, s.outcome, s.ecus))
            .collect();
        assert_eq!(
            outcomes,
            [
                ("confirmed", Outcome::Read, 1),
                ("pending", Outcome::NoData, 0),
                ("permanent", Outcome::Failed, 0),
            ]
        );
        assert!(scan.services[2].detail.contains("0x7f"));
    }

    #[test]
    fn negative_and_mixed_replies_cannot_become_success_or_absence() {
        use obdium::dtc_transaction::decode_elm_dtc_transaction;
        for (raw, outcome) in [
            ("7E8 03 7F 03 11", "rejected"),
            ("7E8 03 7F 03 11\r7E9 03 7F 03 11", "rejected"),
            ("7E8 02 43 00\r7E9 03 7F 03 11", "mixed"),
        ] {
            let service = DtcService::Confirmed;
            let response = decode_elm_dtc_transaction(raw, service).map_err(DtcReadError::Decode);
            let event = serde_json::to_value(build_dtc_scan(vec![(service, response)])).unwrap();
            assert_eq!(event["services"][0]["outcome"], outcome);
            assert_eq!(event["services"][0]["ecus"], 0);
            assert_eq!(event["codes"], json!([]));
        }
    }

    #[test]
    fn operational_failures_keep_a_safe_typed_cause_without_driver_messages() {
        use obdium::Error;
        for (error, expected) in [
            (
                Error::AdapterReadWriteError("synthetic driver detail".into()),
                "failed",
            ),
            (Error::ReplyDeadlineExceeded, "timeout"),
            (Error::ReplyIdleTimeout, "timeout"),
            (Error::CommandWriteTimeout, "write-unconfirmed"),
            (Error::InvalidResponse, "invalid"),
            (Error::NoConnection, "disconnected"),
            (Error::NoData, "no-data"),
        ] {
            let scan = build_dtc_scan(vec![(
                DtcService::Confirmed,
                Err(DtcReadError::Transport(error)),
            )]);
            let event = serde_json::to_value(scan).unwrap();
            assert_eq!(event["services"][0]["detail"], "");
            assert_eq!(event["services"][0]["outcome"], expected);
            assert_eq!(event["services"][0]["ecus"], 0);
            assert_eq!(event["codes"], json!([]));
        }
    }

    #[test]
    fn replay_is_unavailable_and_serializes_with_camel_case_contract() {
        let scan = build_dtc_scan(vec![(
            DtcService::Confirmed,
            Err(DtcReadError::ReplayUnavailable),
        )]);
        let json = serde_json::to_value(&scan).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "codes": [],
                "services": [{
                    "service": "confirmed",
                    "outcome": "unavailable",
                    "completedAtUnixMs": 1_700_000_000_123u64,
                    "ecus": 0,
                    "detail": ""
                }]
            })
        );
    }
}
