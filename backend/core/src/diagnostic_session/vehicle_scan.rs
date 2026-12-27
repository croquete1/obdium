//! One bounded pass over the standard reads that the current vehicle supports.
//! It only calls the session's existing read operations: no OEM request, no
//! retry and no repeated polling.

use super::{
    DiagnosticSession, DiagnosticSessionError, DiagnosticSessionFailure, DiagnosticSessionNotice,
    DiagnosticSessionPhase,
};
use crate::adapter_connection::{DtcFailureEvidence, DtcRead};
use crate::capability_cache::ObservedEcu;
use crate::dtc_transaction::DtcService;
use crate::live_data::{LivePid, LiveRead, LIVE_PIDS};
use crate::pid_support::EcuSource;
use crate::pid_support::PidSupport;
use crate::readiness::ReadinessRead;
use crate::vin_transaction::{VinReadStatus, VinValue};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

const SCAN_TIMEOUT: Duration = Duration::from_secs(90);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScanState {
    #[default]
    Idle,
    Running,
    Complete,
    /// The session ended first. The report keeps what was read before that.
    Interrupted,
    TimedOut,
}

#[derive(Clone, Copy, Debug)]
enum Step {
    Probe,
    /// Fresh capability evidence, for sessions that allow one read per probe.
    Reprobe,
    Vin,
    Readiness,
    Live(LivePid),
    /// Confirmed codes are read independently from the readiness result.
    Dtcs,
}

impl Step {
    fn is_available(self, session: &DiagnosticSession) -> bool {
        match self {
            Self::Probe | Self::Reprobe => session.can_probe(),
            Self::Vin => session.can_read_vin(),
            Self::Readiness => session.can_read_readiness(),
            Self::Live(pid) => session.can_read_live(pid),
            Self::Dtcs => session.can_read_dtc_service(DtcService::Confirmed),
        }
    }
}

/// Evidence from one scan. It is never a complete vehicle health report.
#[derive(Debug, Default)]
pub struct ScanReport {
    pub ecus: Vec<EcuSource>,
    /// Protocol number and Mode 01 support (PIDs 01 to 20) from the probe.
    pub protocol: Option<u8>,
    pub capabilities: Vec<ObservedEcu>,
    /// Adapter outcome, distinct from individual ECUs that did not reply.
    pub vin_status: Option<VinReadStatus>,
    pub missing_vin_sources: Vec<EcuSource>,
    pub missing_dtc_sources: Vec<EcuSource>,
    pub vins: Vec<(EcuSource, VinValue)>,
    pub readiness: Option<ReadinessRead>,
    pub live: Vec<LiveRead>,
    /// Confirmed codes per ECU; `None` when they were not read.
    pub trouble_codes: Option<Vec<(EcuSource, Vec<String>)>>,
    /// Typed Mode 03 result, with per-ECU payloads for successful reads.
    pub dtc_observation: Option<DtcScanObservation>,
    /// A planned read was skipped or returned no usable result.
    pub incomplete_read: bool,
    pub updated_at: Option<Instant>,
}

#[derive(Debug)]
pub struct DtcScanObservation {
    pub observed_at: Instant,
    pub outcome: DtcScanOutcome,
}

#[derive(Debug)]
pub enum DtcScanOutcome {
    Read(DtcRead),
    Failed(DiagnosticSessionFailure),
    FailedWithEvidence {
        failure: DiagnosticSessionFailure,
        evidence: DtcFailureEvidence,
    },
    Missing,
}

impl ScanReport {
    /// Completeness of planned reads, independent of the scan lifecycle.
    pub fn is_partial(&self) -> bool {
        self.incomplete_read
            || self
                .dtc_observation
                .as_ref()
                .is_some_and(|observation| !matches!(&observation.outcome, DtcScanOutcome::Read(_)))
            || self.has_conflicting_vins()
            || self.vin_status == Some(VinReadStatus::NoData)
            || !self.missing_vin_sources.is_empty()
            || !self.missing_dtc_sources.is_empty()
            || self
                .readiness
                .as_ref()
                .is_some_and(|read| !read.missing_sources.is_empty())
            || self
                .live
                .iter()
                .any(|read| !read.missing_sources.is_empty() || read.readings.is_empty())
    }

    pub fn has_conflicting_vins(&self) -> bool {
        self.vins.len() > 1 && self.vin().is_none()
    }

    /// `None` when no ECU reported a VIN or when ECUs disagree.
    pub fn vin(&self) -> Option<&str> {
        let (_, first) = self.vins.first()?;
        let same = self.vins.iter().all(|(_, vin)| vin == first);
        same.then(|| first.as_str())
    }
}

#[derive(Default)]
pub struct VehicleScan {
    state: ScanState,
    current: Option<Step>,
    queue: VecDeque<Step>,
    owner: std::sync::Weak<()>,
    generation: u64,
    deadline: Option<Instant>,
    report: ScanReport,
}

impl VehicleScan {
    pub fn state(&self) -> ScanState {
        self.state
    }

    pub fn report(&self) -> &ScanReport {
        &self.report
    }

    /// Start from a connected session, after one explicit user action.
    pub fn start(
        &mut self,
        session: &mut DiagnosticSession,
        now: Instant,
    ) -> Result<(), DiagnosticSessionError> {
        session.probe()?;
        *self = Self {
            state: ScanState::Running,
            current: Some(Step::Probe),
            owner: std::sync::Arc::downgrade(&session.identity),
            generation: session.generation,
            deadline: now.checked_add(SCAN_TIMEOUT),
            ..Self::default()
        };
        Ok(())
    }

    /// Call after every session poll. Returns whether the scan changed.
    pub fn advance(&mut self, session: &mut DiagnosticSession, now: Instant) -> bool {
        if self.state != ScanState::Running {
            return false;
        }
        let same_session = self
            .owner
            .ptr_eq(&std::sync::Arc::downgrade(&session.identity));
        if self.generation != session.generation || !same_session {
            let outcome = if same_session {
                Self::session_dtc_outcome(session)
            } else {
                DtcScanOutcome::Missing
            };
            self.record_dtc_outcome(now, outcome);
            self.state = ScanState::Interrupted;
            return true;
        }
        let expired = self.deadline.is_none_or(|deadline| now >= deadline);
        match session.phase() {
            DiagnosticSessionPhase::Connected if expired => {
                // poll() may already have published a late completion. Discard it
                // without collecting it or issuing the next request.
                self.record_dtc_outcome(
                    now,
                    DtcScanOutcome::Failed(DiagnosticSessionFailure::TimedOut),
                );
                session.start_shutdown(DiagnosticSessionNotice::Disconnected);
                self.state = ScanState::TimedOut;
                true
            }
            DiagnosticSessionPhase::Connected => {
                // A fresh probe may arrive while the adapter still belongs to
                // this session but the responding vehicle network has changed.
                if matches!(self.current, Some(Step::Reprobe))
                    && session.capabilities().is_some_and(|snapshot| {
                        self.report.protocol != Some(snapshot.protocol as u8)
                            || snapshot.sources().count() != self.report.ecus.len()
                            || snapshot
                                .sources()
                                .any(|source| !self.report.ecus.contains(&source))
                    })
                {
                    self.report.incomplete_read = true;
                    session.capability_checkpoint_available = false;
                    self.state = ScanState::Interrupted;
                    return true;
                }
                self.collect(session, now);
                self.state = match self.next(session) {
                    Ok(true) => ScanState::Running,
                    Ok(false) => ScanState::Complete,
                    Err(_) => ScanState::Interrupted,
                };
                true
            }
            DiagnosticSessionPhase::Probing
            | DiagnosticSessionPhase::ReadingVin
            | DiagnosticSessionPhase::ReadingReadiness
            | DiagnosticSessionPhase::ReadingLive
            | DiagnosticSessionPhase::ReadingDtcs => {
                if !expired {
                    return false;
                }
                // Cancelling also suppresses the late result.
                let cancelled = session.cancel().is_ok();
                if matches!(self.current, Some(Step::Dtcs)) {
                    let outcome = if cancelled {
                        DtcScanOutcome::Failed(DiagnosticSessionFailure::TimedOut)
                    } else {
                        Self::session_dtc_outcome(session)
                    };
                    self.record_dtc_outcome(now, outcome);
                }
                self.state = if cancelled {
                    ScanState::TimedOut
                } else {
                    ScanState::Interrupted
                };
                true
            }
            DiagnosticSessionPhase::Disconnecting | DiagnosticSessionPhase::Disconnected
                if matches!(self.current, Some(Step::Dtcs)) =>
            {
                self.collect(session, now);
                self.state = ScanState::Interrupted;
                true
            }
            _ => {
                let outcome = Self::session_dtc_outcome(session);
                self.record_dtc_outcome(now, outcome);
                self.state = ScanState::Interrupted;
                true
            }
        }
    }

    fn session_dtc_outcome(session: &DiagnosticSession) -> DtcScanOutcome {
        let Some(failure) = session.failure() else {
            return DtcScanOutcome::Missing;
        };
        match session.dtc_failure_evidence() {
            Some(evidence) => DtcScanOutcome::FailedWithEvidence {
                failure,
                evidence: evidence.clone(),
            },
            None => DtcScanOutcome::Failed(failure),
        }
    }

    fn record_dtc_outcome(&mut self, now: Instant, outcome: DtcScanOutcome) {
        if !matches!(self.current, Some(Step::Dtcs)) {
            return;
        }
        self.report.trouble_codes = None;
        self.report.dtc_observation = Some(DtcScanObservation {
            observed_at: now,
            outcome,
        });
        self.report.incomplete_read = true;
        self.report.updated_at = Some(now);
    }

    fn collect(&mut self, session: &DiagnosticSession, now: Instant) {
        match self.current.take() {
            Some(Step::Probe) => {
                if let Some(snapshot) = session.capabilities() {
                    self.report.ecus = snapshot.sources().collect();
                    self.report.protocol = Some(snapshot.protocol as u8);
                    let supported = |source| {
                        (0x01..=0x20)
                            .filter(|pid| {
                                snapshot.reported_pid_support(source, *pid)
                                    == PidSupport::ReportedSupported
                            })
                            .collect()
                    };
                    self.report.capabilities = snapshot
                        .sources()
                        .map(|source| ObservedEcu {
                            source,
                            supported_pids: supported(source),
                        })
                        .collect();
                }
                self.report.incomplete_read |= self.report.ecus.is_empty();
                // The new legacy measurements are individual requests only.
                // Keep identification (including auto-start) at probe-only scope.
                if session
                    .capabilities()
                    .is_some_and(|snapshot| snapshot.protocol.can_parameters().is_none())
                {
                    self.report.incomplete_read = true;
                    self.report.updated_at = Some(now);
                    return;
                }
                if session.can_read_vin() {
                    self.queue.push_back(Step::Vin);
                }
                if session.can_read_readiness() {
                    self.queue.push_back(Step::Readiness);
                }
                let supported = LIVE_PIDS
                    .into_iter()
                    .filter(|pid| session.can_read_live(*pid));
                self.queue.extend(supported.map(Step::Live));
                if session.can_read_dtc_service(DtcService::Confirmed) {
                    self.queue.push_back(Step::Dtcs);
                }
            }
            Some(Step::Vin) => {
                if let Some(read) = session.vin_read() {
                    self.report.vin_status = Some(read.status());
                    self.report.missing_vin_sources = read.missing_sources().to_vec();
                    let replies = read.replies().iter();
                    self.report.vins = replies
                        .map(|reply| (reply.source(), reply.vin().clone()))
                        .collect();
                }
                self.report.incomplete_read |= self.report.vins.is_empty();
            }
            Some(Step::Readiness) => {
                self.report.readiness = session.readiness_read().cloned();
                self.report.incomplete_read |= self
                    .report
                    .readiness
                    .as_ref()
                    .is_none_or(|read| read.replies.is_empty());
            }
            Some(Step::Dtcs) => {
                let (outcome, trouble_codes) = match session.dtc_read().cloned() {
                    Some(read) => {
                        self.report
                            .missing_dtc_sources
                            .clone_from(&read.missing_sources);
                        let trouble_codes = read
                            .replies
                            .iter()
                            .map(|reply| {
                                let source = reply.ecu;
                                let codes = reply.codes.iter().map(|code| code.code.clone());
                                (source, codes.collect())
                            })
                            .collect();
                        (DtcScanOutcome::Read(read), Some(trouble_codes))
                    }
                    None => (Self::session_dtc_outcome(session), None),
                };
                self.report.trouble_codes = trouble_codes;
                self.report.dtc_observation = Some(DtcScanObservation {
                    observed_at: session.dtc_observed_at().unwrap_or(now),
                    outcome,
                });
                self.report.incomplete_read |=
                    self.report.trouble_codes.as_ref().is_none_or(Vec::is_empty);
            }
            Some(Step::Live(_)) => {
                if let Some(read) = session.live_read() {
                    self.report.live.push(read.clone());
                } else {
                    self.report.incomplete_read = true;
                }
            }
            Some(Step::Reprobe) => {
                // Never probe twice for the same read.
                let readable = |step: &Step| step.is_available(session);
                if !self.queue.front().is_some_and(readable) {
                    self.report.incomplete_read = true;
                    self.queue.pop_front();
                }
            }
            None => {}
        }
        self.report.updated_at = Some(now);
    }

    fn next(&mut self, session: &mut DiagnosticSession) -> Result<bool, DiagnosticSessionError> {
        let Some(step) = self.queue.front().copied() else {
            return Ok(false);
        };
        if !step.is_available(session) {
            self.current = Some(Step::Reprobe);
            session.probe()?;
            return Ok(true);
        }
        self.current = self.queue.pop_front();
        match self.current {
            None => return Ok(false),
            Some(Step::Probe | Step::Reprobe) => session.probe()?,
            Some(Step::Vin) => session.read_vin()?,
            Some(Step::Readiness) => session.read_readiness()?,
            Some(Step::Live(pid)) => session.read_live(pid)?,
            Some(Step::Dtcs) => session.read_dtcs(DtcService::Confirmed)?,
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        CapabilitySnapshot, DiagnosticCompletion, DiagnosticDelivery, DiagnosticRequest,
        DiagnosticResult, DiagnosticWorkerClient, SubmitError,
    };
    use super::*;
    use crate::adapter_connection::{DtcRead, NativeReadError};
    use crate::diagnostics::DtcStatus;
    use crate::dtc_transaction::decode_elm_dtc_transaction;
    use crate::live_data::EcuLiveReading;
    use crate::readiness::{decode_can_readiness_transaction, ReadinessReadStatus};
    use crate::scalar::{Scalar, Unit};
    use crate::vin_transaction::decode_elm_vin_transaction;
    use std::cell::RefCell;
    use std::io;
    use std::rc::Rc;

    const ECU: EcuSource = EcuSource::Can11(0x7e8);
    const VIN_REPLY: &str = "7E8 10 14 49 02 01 54 53 54\r\
        7E8 21 5A 5A 5A 41 42 31 43\r7E8 22 44 30 30 30 30 30 31";

    /// Simulated vehicle: answers each typed request, or never answers.
    struct Vehicle {
        requests: Rc<RefCell<Vec<&'static str>>>,
        pending: Option<DiagnosticResult>,
        silent_vin: bool,
        silent_dtcs: bool,
        multi: bool,
        readiness: &'static str,
        dtcs: &'static str,
        sequence: u64,
    }

    impl DiagnosticWorkerClient for Vehicle {
        fn submit(&mut self, request: DiagnosticRequest, record: bool) -> Result<u64, SubmitError> {
            assert!(!record, "a scan never opts in to recording by itself");
            let missing = if self.multi {
                vec![EcuSource::Can11(0x7e9)]
            } else {
                Vec::new()
            };
            let (name, result) = match request {
                DiagnosticRequest::Probe => {
                    let snapshot = CapabilitySnapshot::from_offline_automatic_probe(
                        "A6",
                        if self.multi {
                            "7E8 06 41 00 80 18 00 00\r7E9 06 41 00 80 00 00 00"
                        } else {
                            "7E8 06 41 00 80 18 00 00"
                        },
                    );
                    ("probe", DiagnosticResult::Probe(Ok(snapshot.unwrap())))
                }
                DiagnosticRequest::ReadVin => {
                    let read = decode_elm_vin_transaction(
                        VIN_REPLY,
                        if self.multi {
                            &[ECU, EcuSource::Can11(0x7e9)]
                        } else {
                            &[ECU]
                        },
                    )
                    .unwrap();
                    ("vin", DiagnosticResult::Vin(Ok(read)))
                }
                DiagnosticRequest::ReadReadiness => {
                    let raw = self.readiness;
                    let read = ReadinessRead {
                        status: ReadinessReadStatus::Observed,
                        replies: decode_can_readiness_transaction(raw).unwrap(),
                        missing_sources: missing,
                        unsupported_sources: Vec::new(),
                    };
                    ("readiness", DiagnosticResult::Readiness(Ok(read)))
                }
                DiagnosticRequest::ReadLive(pid) => {
                    let read = LiveRead {
                        pid,
                        readings: vec![EcuLiveReading {
                            source: ECU,
                            value: Scalar::new(0.0, Unit::RPM, None),
                            payload: Vec::new(),
                        }],
                        missing_sources: Vec::new(),
                    };
                    ("live", DiagnosticResult::Live(Ok(read)))
                }
                DiagnosticRequest::ReadDtcs(DtcService::Confirmed) => {
                    if crate::response::is_explicit_no_data(self.dtcs) {
                        (
                            "dtcs",
                            DiagnosticResult::Dtcs(Err(NativeReadError::NoDtcData)),
                        )
                    } else {
                        match decode_elm_dtc_transaction(self.dtcs, DtcService::Confirmed) {
                            Ok(replies) => {
                                let read =
                                    DtcRead::from_can(DtcService::Confirmed, replies, missing);
                                ("dtcs", DiagnosticResult::Dtcs(Ok(read)))
                            }
                            Err(error) => (
                                "dtcs",
                                DiagnosticResult::Dtcs(Err(NativeReadError::DtcResponse {
                                    source: Box::new(NativeReadError::Dtc(error)),
                                    evidence: DtcFailureEvidence::from_response(self.dtcs),
                                })),
                            ),
                        }
                    }
                }
                DiagnosticRequest::Disconnect => ("disconnect", DiagnosticResult::Disconnected),
                other => panic!("unplanned request: {other:?}"),
            };
            self.requests.borrow_mut().push(name);
            self.pending = match name {
                "vin" if self.silent_vin => None,
                "dtcs" if self.silent_dtcs => None,
                _ => Some(result),
            };
            self.sequence += 1;
            Ok(self.sequence)
        }

        fn poll(&mut self) -> Result<Option<DiagnosticDelivery>, SubmitError> {
            let now = Instant::now();
            Ok(self.pending.take().map(|result| DiagnosticDelivery {
                recording: None,
                completion: DiagnosticCompletion {
                    sequence: self.sequence,
                    started: now,
                    finished: now,
                    result,
                },
            }))
        }

        fn begin_shutdown(&mut self) {}

        fn poll_shutdown(&mut self) -> io::Result<bool> {
            Ok(true)
        }
    }

    fn connected(silent_vin: bool) -> (DiagnosticSession, Rc<RefCell<Vec<&'static str>>>) {
        connected_with(silent_vin, "7E8 06 41 01 00 01 01 00")
    }

    fn connected_with(
        silent_vin: bool,
        readiness: &'static str,
    ) -> (DiagnosticSession, Rc<RefCell<Vec<&'static str>>>) {
        connected_with_dtc_reply(silent_vin, readiness, "7E8 04 43 01 01 33")
    }

    fn connected_with_dtc_reply(
        silent_vin: bool,
        readiness: &'static str,
        dtcs: &'static str,
    ) -> (DiagnosticSession, Rc<RefCell<Vec<&'static str>>>) {
        simulated_session_options(silent_vin, readiness, false, dtcs, false)
    }

    fn simulated_session(
        silent_vin: bool,
        readiness: &'static str,
        multi: bool,
        dtcs: &'static str,
    ) -> (DiagnosticSession, Rc<RefCell<Vec<&'static str>>>) {
        simulated_session_options(silent_vin, readiness, multi, dtcs, false)
    }

    fn simulated_session_options(
        silent_vin: bool,
        readiness: &'static str,
        multi: bool,
        dtcs: &'static str,
        silent_dtcs: bool,
    ) -> (DiagnosticSession, Rc<RefCell<Vec<&'static str>>>) {
        let requests = Rc::new(RefCell::new(Vec::new()));
        let mut session = DiagnosticSession::new();
        session.worker = Some(Box::new(Vehicle {
            requests: Rc::clone(&requests),
            pending: None,
            silent_vin,
            silent_dtcs,
            multi,
            readiness,
            dtcs,
            sequence: 0,
        }));
        session.phase = DiagnosticSessionPhase::Connected;
        (session, requests)
    }

    #[test]
    fn legacy_live_is_manual_even_after_an_identification_probe() {
        let (mut session, requests) = connected(false);
        let mut scan = VehicleScan::default();
        let now = Instant::now();
        scan.start(&mut session, now).unwrap();
        assert!(session.poll());
        session.capabilities = Some(
            CapabilitySnapshot::from_offline_automatic_probe("A3", "48 6B 10 41 00 80 18 00 00 9C")
                .unwrap(),
        );
        assert!(scan.advance(&mut session, now));
        assert_eq!(*requests.borrow(), ["probe"]);
        assert_eq!(scan.state(), ScanState::Complete);
        assert!(scan.report().is_partial());
        assert_eq!(scan.report().protocol, Some(3));
        assert_eq!(scan.report().ecus, [EcuSource::Legacy(0x10)]);
        assert!(session.can_read_live(LivePid::VehicleSpeed));
        assert!(scan.report().live.is_empty());
        assert!(session.can_read_readiness());
        assert!(scan.report().readiness.is_none());
    }

    #[test]
    fn legacy_live_and_other_protocol_changes_interrupt_queued_identification_reads() {
        for (report, response) in [
            ("A3", "48 6B 10 41 00 00 18 00 00 1C"),
            ("A8", "7E8 06 41 00 80 18 00 00"),
            ("A6", "7E9 06 41 00 80 18 00 00"),
        ] {
            let (mut session, requests) = connected(false);
            let mut scan = VehicleScan::default();
            let now = Instant::now();
            scan.start(&mut session, now).unwrap();
            for _ in 0..2 {
                assert!(session.poll());
                assert!(scan.advance(&mut session, now));
            }
            assert!(session.poll());
            session.capabilities =
                Some(CapabilitySnapshot::from_offline_automatic_probe(report, response).unwrap());
            assert!(scan.advance(&mut session, now));
            assert_eq!(scan.state(), ScanState::Interrupted);
            assert!(scan.report().is_partial());
            assert_eq!(*requests.borrow(), ["probe", "vin", "probe"]);
            assert!(!session.has_current_probe());
            assert!(!scan.advance(&mut session, now));
            assert!(scan.report().live.is_empty());
        }
    }

    #[test]
    fn one_action_reads_only_what_the_vehicle_supports() {
        let (mut session, requests) = connected(false);
        let mut scan = VehicleScan::default();
        let now = Instant::now();
        scan.start(&mut session, now).unwrap();
        for _ in 0..10 {
            session.poll();
            scan.advance(&mut session, now);
        }
        assert_eq!(scan.state(), ScanState::Complete);
        assert!(!scan.report().is_partial());
        // The simulated ECU supports only PIDs 01, 0C and 0D. The session
        // consumes capability evidence on every read, so the scan re-probes
        // once before each read; it never reads on stale evidence.
        assert_eq!(
            *requests.borrow(),
            [
                "probe",
                "vin",
                "probe",
                "readiness",
                "probe",
                "live",
                "probe",
                "live",
                "probe",
                "dtcs"
            ]
        );
        let report = scan.report();
        assert_eq!(report.ecus, [ECU]);
        assert_eq!(report.protocol, Some(6));
        assert_eq!(report.capabilities[0].supported_pids, [0x01, 0x0c, 0x0d]);
        assert_eq!(report.vin(), Some("TSTZZZAB1CD000001"));
        assert_eq!(report.vin_status, Some(VinReadStatus::Observed));
        assert!(report.readiness.is_some());
        assert_eq!(report.live.len(), 2);
        assert_eq!(report.live[0].readings[0].value.value, 0.0);
    }

    /// F23.08: one action, profile selection and capability memory together.
    #[test]
    fn identification_selects_a_profile_and_compares_sessions() {
        use crate::capability_cache::{CacheComparison, CapabilityCache};
        use crate::oem_offline::OemPackage;
        let registry = serde_json::json!({"version": 1, "profiles": [{
            "id": "simulated", "source": "synthetic", "revision": "1", "license": "GPL-3.0",
            "sha256": "0".repeat(64),
            "vins": [{"patterns": ["TSTZZZAB?????????"]}],
            "ecus": [{"request": "7E0", "software": ["*"]}]
        }]});
        let registry = serde_json::to_vec(&registry).unwrap();
        let package = OemPackage::new(&registry, Vec::new()).unwrap();
        let mut cache = CapabilityCache::default();
        let sessions = [(1, CacheComparison::New), (2, CacheComparison::Unchanged)];
        for (session_number, expected) in sessions {
            let (mut session, requests) = connected(false);
            let mut scan = VehicleScan::default();
            let now = Instant::now();
            scan.start(&mut session, now).unwrap();
            for _ in 0..10 {
                session.poll();
                scan.advance(&mut session, now);
            }
            assert_eq!(scan.state(), ScanState::Complete);
            // Only standard OBD requests, never an OEM one.
            assert!(requests.borrow().iter().all(|name| *name != "custom"));
            let report = scan.report();
            let vin = report.vin().unwrap();
            assert_eq!(package.select(vin, ECU, None), Ok("simulated"));
            let protocol = report.protocol.unwrap();
            let observed = &report.capabilities;
            let compared = cache.compare_and_store(vin, protocol, observed, session_number);
            assert_eq!(compared, [(ECU, expected)]);
        }
    }

    #[test]
    fn confirmed_trouble_codes_are_read_last_regardless_of_readiness_count() {
        // Warning lamp on, one confirmed code reported by readiness.
        let (mut session, requests) = connected_with(false, "7E8 06 41 01 81 01 01 00");
        let mut scan = VehicleScan::default();
        let now = Instant::now();
        scan.start(&mut session, now).unwrap();
        for _ in 0..20 {
            session.poll();
            scan.advance(&mut session, now);
        }
        assert_eq!(scan.state(), ScanState::Complete);
        assert_eq!(requests.borrow().last(), Some(&"dtcs"));
        let codes = scan.report().trouble_codes.as_ref().unwrap();
        assert_eq!(codes[0].0, ECU);
        assert_eq!(codes[0].1, ["P0133"]);
        let observation = scan.report().dtc_observation.as_ref().unwrap();
        assert_eq!(observation.observed_at, session.dtc_observed_at().unwrap());
        let DtcScanOutcome::Read(read) = &observation.outcome else {
            panic!("the completed DTC request must retain its read");
        };
        assert_eq!(read.service, DtcService::Confirmed);
        assert_eq!(read.replies[0].ecu, ECU);
        assert_eq!(read.replies[0].payload, [0x43, 0x01, 0x01, 0x33]);
        assert_eq!(read.replies[0].codes[0].status, DtcStatus::Confirmed);
        // A zero PID 01 count does not suppress the explicit Mode 03 read.
        let (mut session, requests) =
            connected_with_dtc_reply(false, "7E8 06 41 01 00 01 01 00", "7E8 02 43 00");
        let mut scan = VehicleScan::default();
        scan.start(&mut session, now).unwrap();
        for _ in 0..20 {
            session.poll();
            scan.advance(&mut session, now);
        }
        assert_eq!(requests.borrow().last(), Some(&"dtcs"));
        assert!(scan.report().trouble_codes.as_ref().unwrap()[0]
            .1
            .is_empty());
        let Some(DtcScanObservation {
            outcome: DtcScanOutcome::Read(read),
            ..
        }) = scan.report().dtc_observation.as_ref()
        else {
            panic!("the complete empty DTC reply must remain available");
        };
        assert_eq!(read.replies[0].payload, [0x43, 0x00]);
        assert!(read.replies[0].codes.is_empty());
    }

    #[test]
    fn scan_preserves_no_data_and_negative_dtc_outcomes() {
        for (raw, expected) in [
            ("NO DATA", DiagnosticSessionFailure::NoData),
            (
                "7E8 03 7F 03 11",
                DiagnosticSessionFailure::DtcNegativeResponse {
                    source: ECU,
                    service: 0x03,
                    code: 0x11,
                },
            ),
        ] {
            let (mut session, _) = connected_with_dtc_reply(false, "7E8 06 41 01 00 01 01 00", raw);
            let mut scan = VehicleScan::default();
            let now = Instant::now();
            scan.start(&mut session, now).unwrap();
            for _ in 0..20 {
                session.poll();
                scan.advance(&mut session, now);
                if scan.state() != ScanState::Running {
                    break;
                }
            }
            let observation = scan.report().dtc_observation.as_ref().unwrap();
            assert_eq!(observation.observed_at, now);
            match (&observation.outcome, raw) {
                (DtcScanOutcome::Failed(actual), "NO DATA") => assert_eq!(actual, &expected),
                (
                    DtcScanOutcome::FailedWithEvidence {
                        failure: actual,
                        evidence,
                    },
                    response,
                ) => {
                    assert_eq!(actual, &expected);
                    assert_eq!(evidence.raw_response, response.as_bytes());
                    assert!(!evidence.truncated);
                }
                _ => panic!("the DTC failure must preserve its typed evidence"),
            }
            assert!(scan.report().trouble_codes.is_none());
            assert!(scan.report().is_partial());
            assert_eq!(scan.state(), ScanState::Interrupted);
        }
    }

    #[test]
    fn scan_records_typed_dtc_timeout_without_accepting_late_data() {
        let (mut session, requests) = simulated_session_options(
            false,
            "7E8 06 41 01 00 01 01 00",
            false,
            "7E8 04 43 01 01 33",
            true,
        );
        let mut scan = VehicleScan::default();
        let now = Instant::now();
        scan.start(&mut session, now).unwrap();
        for _ in 0..24 {
            session.poll();
            scan.advance(&mut session, now);
            if session.phase() == DiagnosticSessionPhase::ReadingDtcs {
                break;
            }
        }
        assert_eq!(session.phase(), DiagnosticSessionPhase::ReadingDtcs);
        assert!(scan.advance(&mut session, now + SCAN_TIMEOUT));
        assert_eq!(scan.state(), ScanState::TimedOut);
        assert!(matches!(
            scan.report()
                .dtc_observation
                .as_ref()
                .map(|observation| &observation.outcome),
            Some(DtcScanOutcome::Failed(DiagnosticSessionFailure::TimedOut))
        ));
        assert!(scan.report().is_partial());
        assert_eq!(requests.borrow().last(), Some(&"dtcs"));
    }

    #[test]
    fn scan_records_missing_dtc_outcome_when_cancelled_during_the_read() {
        let (mut session, requests) = simulated_session_options(
            false,
            "7E8 06 41 01 00 01 01 00",
            false,
            "7E8 04 43 01 01 33",
            true,
        );
        let mut scan = VehicleScan::default();
        let now = Instant::now();
        scan.start(&mut session, now).unwrap();
        for _ in 0..24 {
            session.poll();
            scan.advance(&mut session, now);
            if session.phase() == DiagnosticSessionPhase::ReadingDtcs {
                break;
            }
        }
        assert_eq!(session.phase(), DiagnosticSessionPhase::ReadingDtcs);

        session.cancel().unwrap();
        assert!(scan.advance(&mut session, now));

        assert_eq!(scan.state(), ScanState::Interrupted);
        assert!(scan.report().is_partial());
        assert!(matches!(
            scan.report()
                .dtc_observation
                .as_ref()
                .map(|observation| &observation.outcome),
            Some(DtcScanOutcome::Missing)
        ));
        assert!(scan.report().trouble_codes.is_none());
        assert_eq!(requests.borrow().last(), Some(&"dtcs"));
    }

    #[test]
    fn simulated_scan_matches_only_the_responder_with_sufficient_evidence() {
        use crate::oem_offline::OemPackage;
        use crate::oem_registry::RegistryError;
        let profile = |id: &str, response: &str, version: &str| {
            serde_json::json!({
                "id": id, "source": "synthetic", "revision": "1", "license": "GPL-3.0",
                "sha256": "0".repeat(64), "vins": [{"patterns": ["TSTZZZAB?????????"]}],
                "ecus": [{"request": "7E0", "response": response, "software": [version]}]
            })
        };
        let registry = serde_json::json!({"version": 1, "profiles": [
            profile("engine", "7E8", "*"), profile("gearbox", "7E9", "0100")
        ]});
        let package = OemPackage::new(&serde_json::to_vec(&registry).unwrap(), Vec::new()).unwrap();
        let (mut session, requests) = simulated_session(
            false,
            "7E8 06 41 01 00 01 01 00",
            true,
            "7E8 04 43 01 01 33",
        );
        let mut scan = VehicleScan::default();
        let now = Instant::now();
        scan.start(&mut session, now).unwrap();
        for _ in 0..20 {
            session.poll();
            scan.advance(&mut session, now);
        }
        assert_eq!(scan.state(), ScanState::Complete);
        let report = scan.report();
        let vin = report.vin().unwrap();
        assert_eq!(report.ecus, [ECU, EcuSource::Can11(0x7e9)]);
        assert_eq!(package.select(vin, report.ecus[0], None), Ok("engine"));
        assert_eq!(
            package.select(vin, report.ecus[1], None),
            Err(RegistryError::IncompleteEvidence)
        );
        assert_eq!(
            package.select(vin, report.ecus[1], Some("0100")),
            Ok("gearbox")
        );
        assert_eq!(
            package.select(vin, EcuSource::Can11(0x7ea), None),
            Err(RegistryError::NotFound)
        );
        assert_eq!(
            *requests.borrow(),
            [
                "probe",
                "vin",
                "probe",
                "readiness",
                "probe",
                "live",
                "probe",
                "live",
                "probe",
                "dtcs"
            ]
        );
    }

    #[test]
    fn scan_preserves_missing_ecus_alongside_valid_replies() {
        let (mut session, _) = simulated_session(
            false,
            "7E8 06 41 01 81 01 01 00",
            true,
            "7E8 04 43 01 01 33",
        );
        let mut scan = VehicleScan::default();
        let now = Instant::now();
        scan.start(&mut session, now).unwrap();
        for _ in 0..20 {
            session.poll();
            scan.advance(&mut session, now);
        }
        let report = scan.report();
        let missing = EcuSource::Can11(0x7e9);
        assert_eq!(scan.state(), ScanState::Complete);
        assert!(report.is_partial());
        assert_eq!(report.ecus, [ECU, missing]);
        assert_eq!(report.vins[0].0, ECU);
        assert_eq!(report.vin_status, Some(VinReadStatus::Observed));
        assert_eq!(report.missing_vin_sources, [missing]);
        assert_eq!(
            report.readiness.as_ref().unwrap().missing_sources,
            [missing]
        );
        assert_eq!(report.missing_dtc_sources, [missing]);
        assert_eq!(report.trouble_codes.as_ref().unwrap()[0].1, ["P0133"]);
        let Some(DtcScanObservation {
            outcome: DtcScanOutcome::Read(read),
            ..
        }) = report.dtc_observation.as_ref()
        else {
            panic!("the DTC read must remain available");
        };
        assert_eq!(read.missing_sources, [missing]);
    }

    #[test]
    fn scan_keeps_adapter_no_data_distinct_from_a_missing_vin_reply() {
        let (mut session, requests) = connected(false);
        let mut scan = VehicleScan::default();
        let now = Instant::now();
        scan.start(&mut session, now).unwrap();
        session.poll();
        assert!(scan.advance(&mut session, now));
        assert_eq!(scan.report().vin_status, None);
        session.poll();
        session.vin_read = Some(crate::vin_transaction::VinRead::no_data(&[ECU]));
        assert!(scan.advance(&mut session, now));
        for _ in 0..10 {
            session.poll();
            scan.advance(&mut session, now);
        }
        assert_eq!(scan.state(), ScanState::Complete);
        let report = scan.report();
        assert_eq!(report.vin_status, Some(VinReadStatus::NoData));
        assert!(report.vin().is_none());
        assert_eq!(report.missing_vin_sources, [ECU]);
        assert!(report.is_partial());
        assert_eq!(report.live.len(), 2);
        assert_eq!(
            requests
                .borrow()
                .iter()
                .filter(|&&name| name == "vin")
                .count(),
            1
        );
    }

    #[test]
    fn conflicting_vins_keep_both_replies_but_cannot_complete_identification() {
        let other = EcuSource::Can11(0x7e9);
        for (last_byte, conflict) in [("31", false), ("32", true)] {
            let second = VIN_REPLY.replace("7E8", "7E9");
            let second = format!("{}{last_byte}", second.strip_suffix("31").unwrap());
            let replies =
                decode_elm_vin_transaction(&format!("{VIN_REPLY}\r{second}"), &[ECU, other])
                    .unwrap();
            let mut session = DiagnosticSession::new();
            session.vin_read = Some(replies);
            let mut scan = VehicleScan {
                current: Some(Step::Vin),
                ..VehicleScan::default()
            };
            scan.collect(&session, Instant::now());
            let report = scan.report();
            assert_eq!(report.vins.len(), 2);
            assert!(report.missing_vin_sources.is_empty());
            assert_eq!(report.vin().is_none(), conflict);
            assert_eq!(report.has_conflicting_vins(), conflict);
            assert_eq!(report.is_partial(), conflict);
        }
    }

    #[test]
    fn completed_vin_at_deadline_is_discarded_before_next_request() {
        let (mut session, requests) = connected(false);
        let mut scan = VehicleScan::default();
        let now = Instant::now();
        scan.start(&mut session, now).unwrap();
        session.poll();
        assert!(scan.advance(&mut session, now));
        session.poll();
        assert!(session.vin_read().is_some());
        assert!(scan.advance(&mut session, now + SCAN_TIMEOUT));
        assert_eq!(scan.state(), ScanState::TimedOut);
        assert_eq!(session.phase(), DiagnosticSessionPhase::Stopping);
        assert!(session.vin_read().is_none());
        assert_eq!(scan.report().ecus, [ECU]);
        assert_eq!(scan.report().updated_at, Some(now));
        assert_eq!(scan.report().vin_status, None);
        assert_eq!(scan.report().vin(), None);
        assert_eq!(*requests.borrow(), ["probe", "vin"]);
    }

    #[test]
    fn replacement_with_same_generation_cannot_advance_or_cancel_the_new_session() {
        let (mut session, requests) = connected(false);
        let mut scan = VehicleScan::default();
        let now = Instant::now();
        scan.start(&mut session, now).unwrap();
        let (mut replacement, replacement_requests) = connected(false);
        assert_eq!(replacement.generation, session.generation);
        replacement.probe().unwrap();
        assert!(scan.advance(&mut replacement, now + SCAN_TIMEOUT));
        assert_eq!(scan.state(), ScanState::Interrupted);
        assert_eq!(replacement.phase(), DiagnosticSessionPhase::Probing);
        assert_eq!(*requests.borrow(), ["probe"]);
        assert_eq!(*replacement_requests.borrow(), ["probe"]);
    }

    #[test]
    fn new_generation_is_not_cancelled_at_an_old_deadline() {
        let (mut session, requests) = connected(false);
        let mut scan = VehicleScan::default();
        let now = Instant::now();
        scan.start(&mut session, now).unwrap();
        session.poll();
        session.advance_generation().unwrap();
        session.probe().unwrap();
        assert!(scan.advance(&mut session, now + SCAN_TIMEOUT));
        assert_eq!(scan.state(), ScanState::Interrupted);
        assert_eq!(session.phase(), DiagnosticSessionPhase::Probing);
        assert_eq!(*requests.borrow(), ["probe", "probe"]);
    }

    #[test]
    fn deadline_cancels_the_scan_and_keeps_earlier_evidence() {
        let (mut session, requests) = connected(true);
        let mut scan = VehicleScan::default();
        let now = Instant::now();
        scan.start(&mut session, now).unwrap();
        session.poll();
        assert!(scan.advance(&mut session, now));
        assert!(!scan.advance(&mut session, now));
        assert!(scan.advance(&mut session, now + SCAN_TIMEOUT));
        assert_eq!(scan.state(), ScanState::TimedOut);
        assert_eq!(session.phase(), DiagnosticSessionPhase::Stopping);
        assert_eq!(*requests.borrow(), ["probe", "vin"]);
        assert_eq!(scan.report().ecus, [ECU]);
        assert_eq!(scan.report().vin(), None);
    }

    #[test]
    fn skipped_readiness_after_reprobe_keeps_later_measurements_partial() {
        let (mut session, requests) = connected(false);
        let mut scan = VehicleScan::default();
        let now = Instant::now();
        scan.start(&mut session, now).unwrap();
        for _ in 0..12 {
            session.poll();
            if requests.borrow().len() == 3 {
                session.capabilities = None;
            }
            scan.advance(&mut session, now);
        }
        assert_eq!(scan.state(), ScanState::Complete);
        assert_eq!(
            *requests.borrow(),
            ["probe", "vin", "probe", "probe", "live", "probe", "live", "probe", "dtcs"]
        );
        assert!(scan.report().readiness.is_none());
        assert_eq!(scan.report().live.len(), 2);
        assert!(scan.report().is_partial());
    }

    #[test]
    fn lost_capability_evidence_is_probed_once_before_the_next_read() {
        let (mut session, requests) = connected(false);
        let mut scan = VehicleScan::default();
        let now = Instant::now();
        scan.start(&mut session, now).unwrap();
        for _ in 0..10 {
            session.poll();
            if requests.borrow().len() == 2 {
                session.capabilities = None;
            }
            scan.advance(&mut session, now);
        }
        assert_eq!(scan.state(), ScanState::Complete);
        assert_eq!(
            *requests.borrow(),
            [
                "probe",
                "vin",
                "probe",
                "readiness",
                "probe",
                "live",
                "probe",
                "live",
                "probe",
                "dtcs"
            ]
        );
        // Lost evidence costs exactly one probe: never two in a row.
        assert!(!requests
            .borrow()
            .windows(2)
            .any(|pair| pair == ["probe", "probe"]));
        assert!(scan.report().vin().is_some());
    }

    #[test]
    fn user_cancellation_interrupts_the_scan() {
        let (mut session, requests) = connected(false);
        let mut scan = VehicleScan::default();
        let now = Instant::now();
        assert!(scan.start(&mut session, now).is_ok());
        session.cancel().unwrap();
        assert!(scan.advance(&mut session, now));
        assert_eq!(scan.state(), ScanState::Interrupted);
        assert_eq!(*requests.borrow(), ["probe"]);
        assert!(scan.start(&mut session, now).is_err());
    }
}
