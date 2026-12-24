//! Presentation contract for one explicit DTC scan (services 03, 07 and 0A).
//! Keeps each service outcome so the UI never shows a failed read as "no codes".

use super::session_request::SessionRequest;
use obdium::diagnostics::{DtcStatus, TroubleCode};
use obdium::dtc_transaction::{DtcReadError, DtcService, EcuDtcReply};
use serde::Serialize;
use std::sync::{Arc, Mutex};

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
    pub name: String,
    pub location: String,
    pub status: &'static str,
    pub ecu: String,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(super) struct ServiceOutcome {
    pub service: &'static str,
    /// `read`, `no-data`, `unavailable` or `failed`.
    pub outcome: &'static str,
    /// ECUs that answered a successful read.
    pub ecus: usize,
    pub detail: String,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(super) struct DtcScan {
    pub codes: Vec<DtcRow>,
    pub services: Vec<ServiceOutcome>,
}

#[derive(Serialize, Debug, Clone)]
pub(super) struct DtcScanEnvelope {
    #[serde(flatten)]
    pub request: SessionRequest,
    #[serde(flatten)]
    pub scan: DtcScan,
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

fn row(code: TroubleCode) -> DtcRow {
    DtcRow {
        category: code.category.system_letter().to_string(),
        location: code.category.as_str().to_string(),
        status: status_name(code.status),
        ecu: code.ecu.unwrap_or_default(),
        name: code.dtc,
        description: code.description,
    }
}

pub(super) fn read_current_dtc_scan<T>(
    slot: &Mutex<Option<Arc<Mutex<T>>>>,
    owner: &Arc<Mutex<T>>,
    connected: impl Fn(&T) -> bool,
    mut read: impl FnMut(&mut T, DtcService) -> Result<Vec<EcuDtcReply>, DtcReadError>,
    publish: impl FnOnce(DtcScan),
) {
    let active_owner = || {
        let active = slot.lock().ok()?;
        if !Arc::ptr_eq(active.as_ref()?, owner) {
            return None;
        }
        Some(active)
    };
    let mut results = Vec::with_capacity(SCAN_SERVICES.len());
    {
        let Ok(mut transport) = owner.lock() else {
            return;
        };
        for service in SCAN_SERVICES {
            // Keep the three reads together, but never block a session transition
            // on adapter I/O. Revalidate before sending each subsequent request.
            if !connected(&transport) || active_owner().is_none() {
                return;
            }
            results.push((service, read(&mut transport, service)));
        }
        if !connected(&transport) || active_owner().is_none() {
            return;
        }
    }

    // Descriptions may require SQLite. Neither lock belongs around that work.
    let scan = build_dtc_scan(results);
    let Ok(transport) = owner.lock() else { return };
    let Some(_active) = active_owner() else {
        return;
    };
    if connected(&transport) {
        publish(scan);
    }
}

/// Build the scan from one result per requested service, in request order.
pub(super) fn build_dtc_scan(
    results: Vec<(DtcService, Result<Vec<EcuDtcReply>, DtcReadError>)>,
) -> DtcScan {
    let mut codes = Vec::new();
    let mut services = Vec::with_capacity(results.len());
    for (service, result) in results {
        let (outcome, ecus, detail) = match result {
            Ok(replies) => {
                let ecus = replies.len();
                for reply in &replies {
                    codes.extend(
                        reply
                            .codes
                            .iter()
                            .map(|code| row(TroubleCode::from_decoded(reply.ecu, code))),
                    );
                }
                ("read", ecus, String::new())
            }
            Err(DtcReadError::NoData) => ("no-data", 0, String::new()),
            Err(DtcReadError::ReplayUnavailable) => ("unavailable", 0, String::new()),
            Err(error) => ("failed", 0, error.to_string()),
        };
        services.push(ServiceOutcome {
            service: service_name(service),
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
    use obdium::dtc_transaction::DtcTransactionError;
    use obdium::isotp::CanId;

    #[test]
    fn loss_or_replacement_at_any_service_stops_reads_and_discards_the_batch() {
        for replace in [false, true] {
            for stop_after in 0..=SCAN_SERVICES.len() {
                let owner = Arc::new(Mutex::new(replace || stop_after > 0));
                let slot = Mutex::new(Some(Arc::clone(&owner)));
                if replace && stop_after == 0 {
                    *slot.lock().unwrap() = Some(Arc::new(Mutex::new(true)));
                }
                let mut reads = Vec::new();
                let mut published = Vec::new();
                read_current_dtc_scan(
                    &slot,
                    &owner,
                    |connected| *connected,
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
        read_current_dtc_scan(
            &slot,
            &owner,
            |connected| *connected,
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
                ("confirmed", "read"),
                ("pending", "no-data"),
                ("permanent", "unavailable")
            ]
        );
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
        let envelope = DtcScanEnvelope {
            request,
            scan: build_dtc_scan(Vec::new()),
        };
        assert_eq!(
            serde_json::to_value(envelope).unwrap(),
            serde_json::json!({
                "sessionId": "7", "requestId": request_id,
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
            .all(|s| s.outcome == "read" && s.ecus == 1));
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
                ("confirmed", "read", 1),
                ("pending", "no-data", 0),
                ("permanent", "failed", 0),
            ]
        );
        assert!(scan.services[2].detail.contains("0x7f"));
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
                    "ecus": 0,
                    "detail": ""
                }]
            })
        );
    }
}
