//! Presentation contract for one explicit DTC scan (services 03, 07 and 0A).
//! Keeps each service outcome so the UI never shows a failed read as "no codes".

use obdium::diagnostics::{DtcStatus, TroubleCode};
use obdium::dtc_transaction::{DtcReadError, DtcService, EcuDtcReply};
use serde::{Deserialize, Serialize};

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

/// Opaque request identity is used for correlation, not authorization.
#[derive(Deserialize, Serialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct DtcRequest {
    pub session_id: String,
    pub request_id: String,
}

impl DtcRequest {
    pub(super) fn parse(payload: &str) -> Option<(u64, Self)> {
        if payload.len() > 256 {
            return None;
        }
        let request: Self = serde_json::from_str(payload).ok()?;
        let session_id = request.session_id.parse::<u64>().ok()?;
        if session_id == 0
            || request.session_id != session_id.to_string()
            || request.request_id.len() != 32
            || request.request_id == "00000000000000000000000000000000"
            || !request
                .request_id
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            return None;
        }
        Some((session_id, request))
    }
}

/// Reject duplicate or reordered IPC delivery before it replaces pending work.
/// Session IDs are allocated by the backend; request IDs are ordered by the
/// issuing main WebView. Neither is authorization for vehicle I/O.
#[derive(Default)]
pub(super) struct DtcRequestOrder {
    last: Option<(u64, u128)>,
}

impl DtcRequestOrder {
    pub(super) fn accept(&mut self, session_id: u64, request: &DtcRequest) -> bool {
        let Ok(request_id) = u128::from_str_radix(&request.request_id, 16) else {
            return false;
        };
        let next = (session_id, request_id);
        if session_id == 0 || request_id == 0 || self.last.is_some_and(|last| next <= last) {
            return false;
        }
        self.last = Some(next);
        true
    }
}

#[derive(Serialize, Debug, Clone)]
pub(super) struct DtcScanEnvelope {
    #[serde(flatten)]
    pub request: DtcRequest,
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
    use obdium::diagnostics::DecodedDtc;
    use obdium::dtc_transaction::DtcTransactionError;
    use obdium::isotp::CanId;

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
        let (id, request) = DtcRequest::parse(&payload("7", request_id)).unwrap();
        assert_eq!(id, 7);
        assert_eq!(request.request_id, request_id);
        for id in ["0", "07", "-1", "18446744073709551616"] {
            assert!(DtcRequest::parse(&payload(id, request_id)).is_none());
        }
        for request_id in ["", "xyz", "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"] {
            assert!(DtcRequest::parse(&payload("7", request_id)).is_none());
        }
        assert!(DtcRequest::parse("{}").is_none());
        assert!(DtcRequest::parse(&" ".repeat(257)).is_none());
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
        let request = |session_id: u64, sequence: u64| DtcRequest {
            session_id: session_id.to_string(),
            request_id: format!("{sequence:016x}0000000000000001"),
        };
        let mut order = DtcRequestOrder::default();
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
