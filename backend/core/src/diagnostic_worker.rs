//! Single-owner native diagnostic worker candidate.
//!
//! No automatic connection, polling, retry or ECU write. The caller must
//! authorize every operation. Dropping the client closes the command channel;
//! an in-flight OS operation is not interruptible by this API. No GUI wiring
//! until bounded physical I/O and session acceptance have been validated.

use crate::adapter_connection::{
    AdapterConnectionError, DtcRead, NativeAdapter, NativeReadError, VinRead,
};
use crate::adapter_discovery::ConnectionTarget;
use crate::custom_pid::{CustomPidDefinition, CustomPidRead, CustomPidReadRequest};
use crate::dtc_transaction::DtcService;
use crate::freeze_frame::FrameRead;
use crate::live_data::{ConfiguredLiveRead, LivePid, LiveRead};
use crate::obd::AdapterIdentity;
use crate::pid_collection::CollectionError;
use crate::pid_support::{EcuPid00, EcuSource, Pid00Inventory, PidInventory, PidSupport};
use crate::protocol::{ObdProtocol, ProtocolError};
use crate::readiness::ReadinessRead;
use crate::replay::RecordedRead;
use crate::runtime_paths::RuntimePaths;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError, TrySendError};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

#[derive(Debug)]
pub enum DiagnosticRequest {
    Connect(ConnectionTarget),
    Probe,
    CollectPidInventory,
    ReadAdapterIdentity,
    ReadLive(LivePid),
    ReadConfiguredLive(LivePid),
    ReadDtcs(DtcService),
    ReadReadiness,
    ReadFrame(Option<LivePid>),
    ReadVin,
    ReadCustomPid(CustomPidDefinition),
    ReadCustomPidWithSources(CustomPidReadRequest),
    Disconnect,
}

impl DiagnosticRequest {
    /// Adapter identification, VIN and custom PID identifiers are excluded.
    /// Never capture them, connection setup or teardown as ordinary reads.
    pub fn can_record(&self) -> bool {
        matches!(
            self,
            Self::Probe
                | Self::CollectPidInventory
                | Self::ReadLive(_)
                | Self::ReadConfiguredLive(_)
                | Self::ReadDtcs(_)
                | Self::ReadReadiness
                | Self::ReadFrame(_)
        )
    }

    // Conservative candidate budgets, not measured adapter performance.
    fn budget(&self) -> Duration {
        Duration::from_secs(match self {
            Self::Connect(_) => 30,
            Self::Probe | Self::CollectPidInventory | Self::ReadFrame(_) => 12,
            Self::ReadConfiguredLive(_) => 30,
            Self::ReadAdapterIdentity
            | Self::ReadLive(_)
            | Self::ReadDtcs(_)
            | Self::ReadReadiness
            | Self::ReadVin
            | Self::ReadCustomPid(_) => 6,
            Self::ReadCustomPidWithSources(_) => 6,
            Self::Disconnect => 5,
        })
    }
}

struct RequestEnvelope {
    sequence: u64,
    deadline: Instant,
    request: DiagnosticRequest,
    record: bool,
}

#[derive(Clone, Copy)]
struct Pending {
    sequence: u64,
    submitted: Instant,
    deadline: Instant,
}

/// Detached probe evidence, never a guarantee that the vehicle is still live.
#[derive(Debug)]
pub struct CapabilitySnapshot {
    pub protocol: ObdProtocol,
    ecus: Vec<EcuPid00>,
}

impl CapabilitySnapshot {
    /// Decode recorded automatic-probe replies without opening any adapter.
    /// This is detached evidence only, not a live checkpoint or authorization.
    pub fn from_offline_automatic_probe(
        protocol_reply: &str,
        pid00_reply: &str,
    ) -> Result<Self, ProtocolError> {
        let inventory = Pid00Inventory::from_offline_automatic_probe(protocol_reply, pid00_reply)?;
        Ok(Self::from(&inventory))
    }

    pub fn sources(&self) -> impl Iterator<Item = EcuSource> + '_ {
        self.ecus.iter().map(EcuPid00::source)
    }

    /// The detached report is sufficient for display, never for dispatch.
    pub fn supports_live(&self, pid: LivePid) -> bool {
        !pid.requires_verified_ecu_scale()
            && self
                .ecus
                .iter()
                .any(|ecu| ecu.support(pid.number()) == PidSupport::ReportedSupported)
    }

    /// Reported PID support for a scale-sensitive read. This is a UI
    /// availability hint only; dispatch still performs a fresh full inventory.
    pub fn supports_configured_live(&self, pid: LivePid) -> bool {
        pid.requires_verified_ecu_scale()
            && self.protocol.can_parameters().is_some()
            && self
                .ecus
                .iter()
                .any(|ecu| ecu.support(pid.number()) == PidSupport::ReportedSupported)
    }

    pub fn supports_readiness(&self) -> bool {
        self.ecus
            .iter()
            .any(|ecu| ecu.support(0x01) == PidSupport::ReportedSupported)
    }

    /// Reported PID support, not permission to dispatch or proof of liveness.
    pub fn reported_support(&self, source: EcuSource, pid: LivePid) -> PidSupport {
        self.reported_pid_support(source, pid.number())
    }

    /// Reported support for a Mode 01 PID, not permission to dispatch it.
    pub fn reported_pid_support(&self, source: EcuSource, pid: u8) -> PidSupport {
        self.ecus
            .iter()
            .find(|ecu| ecu.source() == source)
            .map_or(PidSupport::Unknown, |ecu| ecu.support(pid))
    }
}

impl From<&Pid00Inventory> for CapabilitySnapshot {
    fn from(inventory: &Pid00Inventory) -> Self {
        Self {
            protocol: inventory.protocol(),
            ecus: inventory.ecus().to_vec(),
        }
    }
}

#[derive(Debug)]
pub enum DiagnosticResult {
    Connect(Result<(), AdapterConnectionError>),
    Probe(Result<CapabilitySnapshot, NativeReadError>),
    PidInventory(Result<PidInventory, CollectionError>),
    AdapterIdentity(Result<AdapterIdentity, NativeReadError>),
    Live(Result<LiveRead, NativeReadError>),
    ConfiguredLive(Result<ConfiguredLiveRead, NativeReadError>),
    Dtcs(Result<DtcRead, NativeReadError>),
    Readiness(Result<ReadinessRead, NativeReadError>),
    Frame(Result<FrameRead, NativeReadError>),
    Vin(Result<VinRead, NativeReadError>),
    CustomPid(Result<CustomPidRead, NativeReadError>),
    Disconnected,
}

impl DiagnosticResult {
    fn accepts_recording(&self) -> bool {
        matches!(
            self,
            Self::Probe(Ok(_))
                | Self::Live(Ok(_))
                | Self::Dtcs(Ok(_))
                | Self::Readiness(Ok(_))
                | Self::Frame(Ok(_))
        ) || matches!(self, Self::PidInventory(Ok(inventory)) if inventory.next_base().is_none())
    }
}

/// A recording travels in the same bounded reply as its completion. Consumers
/// must check session ownership and the requested operation before using either.
pub struct DiagnosticDelivery {
    pub completion: DiagnosticCompletion,
    pub recording: Option<RecordedRead>,
}

impl std::fmt::Debug for DiagnosticDelivery {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DiagnosticDelivery")
            .field("sequence", &self.completion.sequence)
            .field("recording", &self.recording)
            .finish_non_exhaustive()
    }
}

#[derive(Debug)]
pub struct DiagnosticCompletion {
    pub sequence: u64,
    /// Start time is a conservative freshness bound.
    pub started: Instant,
    pub finished: Instant,
    pub result: DiagnosticResult,
}

#[derive(Debug, PartialEq, Eq)]
pub enum SubmitError {
    Busy,
    Unavailable,
    Exhausted,
    TimedOut,
}

pub struct DiagnosticWorker {
    commands: Option<SyncSender<RequestEnvelope>>,
    stopping: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    shutdown_panicked: bool,
    completions: Receiver<DiagnosticDelivery>,
    sequence: u64,
    pending: Option<Pending>,
    unavailable: bool,
}

impl DiagnosticWorker {
    /// The adapter exists only on this worker thread. Shutdown revokes queued
    /// work and suppresses late results; an in-flight OS call may still block.
    pub fn spawn() -> io::Result<Self> {
        Self::spawn_with_optional_runtime_paths(None)
    }

    pub fn spawn_with_runtime_paths(runtime_paths: RuntimePaths) -> io::Result<Self> {
        Self::spawn_with_optional_runtime_paths(Some(runtime_paths))
    }

    fn spawn_with_optional_runtime_paths(runtime_paths: Option<RuntimePaths>) -> io::Result<Self> {
        Self::spawn_for_adapter(move |shutdown| match runtime_paths {
            Some(paths) => NativeAdapter::with_shutdown_and_runtime_paths(shutdown, paths),
            None => NativeAdapter::with_shutdown(shutdown),
        })
    }

    pub(crate) fn spawn_for_adapter(
        factory: impl FnOnce(Arc<AtomicBool>) -> NativeAdapter + Send + 'static,
    ) -> io::Result<Self> {
        spawn_worker(move |shutdown| {
            let mut adapter = factory(shutdown);
            let mut next_transaction_id = Some(0_u64);
            move |request, deadline, record| {
                let capture = record && request.can_record();
                let run = |adapter: &mut NativeAdapter| Self::execute(adapter, request, deadline);
                if !capture {
                    return (run(&mut adapter), None);
                }
                let transaction_id = next_transaction_id;
                next_transaction_id = transaction_id.and_then(|id| id.checked_add(1));
                let (result, recording) = match transaction_id {
                    Some(id) => adapter.capture_read_for_transaction(id, run),
                    None => adapter.capture_read(run),
                };
                let recording = recording.filter(|_| result.accepts_recording());
                (result, recording)
            }
        })
    }

    fn execute(
        adapter: &mut NativeAdapter,
        request: DiagnosticRequest,
        deadline: Instant,
    ) -> DiagnosticResult {
        match request {
            DiagnosticRequest::Connect(target) => {
                DiagnosticResult::Connect(adapter.connect(&target))
            }
            DiagnosticRequest::Probe => {
                DiagnosticResult::Probe(adapter.probe_capabilities().map(CapabilitySnapshot::from))
            }
            DiagnosticRequest::CollectPidInventory => {
                DiagnosticResult::PidInventory(adapter.collect_pid_inventory())
            }
            DiagnosticRequest::ReadAdapterIdentity => {
                DiagnosticResult::AdapterIdentity(adapter.read_adapter_identity())
            }
            DiagnosticRequest::ReadLive(pid) => {
                DiagnosticResult::Live(adapter.read_live(pid, || Instant::now() < deadline))
            }
            DiagnosticRequest::ReadConfiguredLive(pid) => DiagnosticResult::ConfiguredLive(
                adapter.read_can_configured_live(pid, || Instant::now() < deadline),
            ),
            DiagnosticRequest::ReadDtcs(service) => {
                DiagnosticResult::Dtcs(adapter.read_dtcs(service, || Instant::now() < deadline))
            }
            DiagnosticRequest::ReadReadiness => DiagnosticResult::Readiness(
                adapter.read_readiness_while(|| Instant::now() < deadline),
            ),
            DiagnosticRequest::ReadFrame(requested) => {
                DiagnosticResult::Frame(adapter.read_frame(requested, || Instant::now() < deadline))
            }
            DiagnosticRequest::ReadVin => {
                DiagnosticResult::Vin(adapter.read_vin(|| Instant::now() < deadline))
            }
            DiagnosticRequest::ReadCustomPid(definition) => {
                DiagnosticResult::CustomPid(adapter.read_can_custom_pid(&definition))
            }
            DiagnosticRequest::ReadCustomPidWithSources(definition) => {
                DiagnosticResult::CustomPid(adapter.read_can_custom_pid_request(&definition))
            }
            DiagnosticRequest::Disconnect => {
                adapter.disconnect();
                DiagnosticResult::Disconnected
            }
        }
    }

    /// At most one outstanding request, including an unread completion.
    pub fn submit(&mut self, request: DiagnosticRequest) -> Result<u64, SubmitError> {
        self.submit_with_recording(request, false)
    }

    /// Opt in for this request only. The flag never grants permission to
    /// execute an operation and is ignored for requests outside can_record().
    pub fn submit_with_recording(
        &mut self,
        request: DiagnosticRequest,
        record: bool,
    ) -> Result<u64, SubmitError> {
        if self.unavailable {
            return Err(SubmitError::Unavailable);
        }
        if self.pending.is_some() {
            return Err(SubmitError::Busy);
        }
        let sequence = self.sequence.checked_add(1).ok_or(SubmitError::Exhausted)?;
        let Some(commands) = self.commands.as_ref() else {
            return Err(SubmitError::Unavailable);
        };
        let submitted = Instant::now();
        let deadline = submitted
            .checked_add(request.budget())
            .ok_or(SubmitError::Exhausted)?;
        match commands.try_send(RequestEnvelope {
            sequence,
            deadline,
            request,
            record,
        }) {
            Ok(()) => {
                self.sequence = sequence;
                self.pending = Some(Pending {
                    sequence,
                    submitted,
                    deadline,
                });
                Ok(sequence)
            }
            Err(TrySendError::Full(_)) => Err(SubmitError::Busy),
            Err(TrySendError::Disconnected(_)) => {
                self.begin_shutdown();
                Err(SubmitError::Unavailable)
            }
        }
    }

    /// Nonblocking. Any channel loss or mismatched sequence fails closed.
    pub fn poll(&mut self) -> Result<Option<DiagnosticCompletion>, SubmitError> {
        Ok(self
            .poll_with_recording()?
            .map(|delivery| delivery.completion))
    }

    /// Apply the same deadline, sequence and cancellation checks to both parts.
    pub fn poll_with_recording(&mut self) -> Result<Option<DiagnosticDelivery>, SubmitError> {
        self.poll_with_clock(Instant::now)
    }

    fn poll_with_clock(
        &mut self,
        mut clock: impl FnMut() -> Instant,
    ) -> Result<Option<DiagnosticDelivery>, SubmitError> {
        if self.unavailable {
            return Err(SubmitError::Unavailable);
        }
        let before = clock();
        if self
            .pending
            .is_some_and(|pending| before >= pending.deadline)
        {
            self.begin_shutdown();
            return Err(SubmitError::TimedOut);
        }
        let result = self.completions.try_recv();
        // A preemption during receive must not allow expired data to publish.
        let received = clock();
        if received < before {
            self.begin_shutdown();
            return Err(SubmitError::Unavailable);
        }
        if self
            .pending
            .is_some_and(|pending| received >= pending.deadline)
        {
            self.begin_shutdown();
            return Err(SubmitError::TimedOut);
        }
        match result {
            Ok(delivery)
                if self.pending.is_some_and(|pending| {
                    let completion = &delivery.completion;
                    pending.sequence == completion.sequence
                        && pending.submitted <= completion.started
                        && completion.started <= completion.finished
                        && completion.finished <= received
                }) =>
            {
                self.pending = None;
                Ok(Some(delivery))
            }
            Ok(_) | Err(TryRecvError::Disconnected) => {
                self.begin_shutdown();
                Err(SubmitError::Unavailable)
            }
            Err(TryRecvError::Empty) => Ok(None),
        }
    }

    /// Revoke this worker permanently. Queued commands not yet admitted by
    /// the worker are skipped, and all unread results become inaccessible.
    /// A command admitted concurrently is in flight, not forcibly cancelled.
    /// Callers must wait for shutdown completion before replacing the worker.
    pub fn begin_shutdown(&mut self) {
        self.stopping.store(true, Ordering::Release);
        self.unavailable = true;
        self.pending = None;
        self.commands.take();
    }

    /// Nonblocking confirmation of actual thread termination. A panic is an
    /// error, not successful shutdown. The caller must initiate shutdown first.
    pub fn poll_shutdown(&mut self) -> io::Result<bool> {
        if !self.stopping.load(Ordering::Acquire) {
            return Err(io::Error::other("shutdown not requested"));
        }
        if self.shutdown_panicked {
            return Err(io::Error::other("diagnostic worker panicked"));
        }
        let Some(thread) = self.thread.take() else {
            return Ok(true);
        };
        if !thread.is_finished() {
            self.thread = Some(thread);
            return Ok(false);
        }
        if thread.join().is_err() {
            self.shutdown_panicked = true;
            return Err(io::Error::other("diagnostic worker panicked"));
        }
        Ok(true)
    }
}

impl Drop for DiagnosticWorker {
    fn drop(&mut self) {
        // Never wait for a potentially blocked OS call in Drop.
        self.begin_shutdown();
    }
}

// The same timestamp defines admission and the completion's start bound.
// Scheduling after this point can still delay actual I/O.
fn admission_start(stopping: &AtomicBool, deadline: Instant, now: Instant) -> Option<Instant> {
    (!stopping.load(Ordering::Acquire) && now < deadline).then_some(now)
}

fn spawn_worker<F, H>(factory: F) -> io::Result<DiagnosticWorker>
where
    F: FnOnce(Arc<AtomicBool>) -> H + Send + 'static,
    H: FnMut(DiagnosticRequest, Instant, bool) -> (DiagnosticResult, Option<RecordedRead>),
{
    let (commands, requests) = mpsc::sync_channel::<RequestEnvelope>(1);
    let (replies, completions) = mpsc::sync_channel(1);
    let stopping = Arc::new(AtomicBool::new(false));
    let worker_stopping = Arc::clone(&stopping);
    let thread = thread::Builder::new()
        .name("obdium-diagnostic-worker".into())
        .spawn(move || {
            let mut handle = factory(Arc::clone(&worker_stopping));
            while let Ok(envelope) = requests.recv() {
                let RequestEnvelope {
                    sequence,
                    deadline,
                    request,
                    record,
                } = envelope;
                let Some(started) = admission_start(&worker_stopping, deadline, Instant::now())
                else {
                    worker_stopping.store(true, Ordering::Release);
                    break;
                };
                let (result, recording) = handle(request, deadline, record);
                let finished = Instant::now();
                if worker_stopping.load(Ordering::Acquire) || finished >= deadline {
                    worker_stopping.store(true, Ordering::Release);
                    break;
                }
                let completion = DiagnosticCompletion {
                    sequence,
                    started,
                    finished,
                    result,
                };
                if replies
                    .send(DiagnosticDelivery {
                        completion,
                        recording,
                    })
                    .is_err()
                {
                    break;
                }
            }
        })?;
    Ok(DiagnosticWorker {
        commands: Some(commands),
        stopping,
        thread: Some(thread),
        shutdown_panicked: false,
        completions,
        sequence: 0,
        pending: None,
        unavailable: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn wait_for_shutdown(worker: &mut DiagnosticWorker) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !worker
            .thread
            .as_ref()
            .is_some_and(|worker_thread| worker_thread.is_finished())
        {
            assert!(Instant::now() < deadline, "worker did not stop");
            thread::yield_now();
        }
        let worker_thread = worker.thread.take().expect("worker thread");
        assert!(worker_thread.join().is_ok(), "worker panicked");
        assert!(worker.poll_shutdown().unwrap());
    }

    #[test]
    fn detached_capabilities_preserve_each_ecu_and_unknown_sources() {
        use crate::protocol::{confirm_automatic_probe, parse_reported_protocol};

        let report = parse_reported_protocol("A6").unwrap();
        let raw = "7E8 06 41 00 00 10 00 00\r7E9 06 41 00 00 08 00 00";
        let inventory = Pid00Inventory::from_probe(confirm_automatic_probe(report, raw).unwrap());
        let snapshot = CapabilitySnapshot::from(&inventory);
        drop(inventory);

        let first = EcuSource::Can11(0x7E8);
        let second = EcuSource::Can11(0x7E9);
        assert_eq!(snapshot.sources().collect::<Vec<_>>(), [first, second]);
        for (source, pid, expected) in [
            (first, LivePid::EngineSpeed, PidSupport::ReportedSupported),
            (
                first,
                LivePid::VehicleSpeed,
                PidSupport::ReportedUnsupported,
            ),
            (
                second,
                LivePid::EngineSpeed,
                PidSupport::ReportedUnsupported,
            ),
            (second, LivePid::VehicleSpeed, PidSupport::ReportedSupported),
            (
                EcuSource::Can11(0x7EA),
                LivePid::EngineSpeed,
                PidSupport::Unknown,
            ),
        ] {
            assert_eq!(snapshot.reported_support(source, pid), expected);
        }
    }

    #[test]
    fn legacy_capability_evidence_does_not_change_reported_protocol() {
        use crate::protocol::{LegacyProbe, ProtocolEvidence};

        let inventory = Pid00Inventory::from_probe(ProtocolEvidence::Legacy(
            ObdProtocol::Iso9141,
            vec![LegacyProbe {
                source: 0x10,
                bitmap: [0, 0x10, 0, 0],
            }],
        ));
        let snapshot = CapabilitySnapshot::from(&inventory);
        assert_eq!(snapshot.protocol, ObdProtocol::Iso9141);
        assert!(snapshot.protocol.can_parameters().is_none());
        assert_eq!(
            snapshot.reported_support(EcuSource::Legacy(0x10), LivePid::EngineSpeed),
            PidSupport::ReportedSupported
        );
        assert_eq!(
            snapshot.reported_support(EcuSource::Can11(0x7E8), LivePid::EngineSpeed),
            PidSupport::Unknown
        );
    }

    #[test]
    fn expired_unread_result_revokes_session_without_publication() {
        let (commands, _requests) = mpsc::sync_channel(1);
        let (replies, completions) = mpsc::sync_channel(1);
        let started = Instant::now();
        let deadline = started + Duration::from_secs(5);
        let mut worker = DiagnosticWorker {
            commands: Some(commands),
            stopping: Arc::new(AtomicBool::new(false)),
            thread: None,
            shutdown_panicked: false,
            completions,
            sequence: 1,
            pending: Some(Pending {
                sequence: 1,
                submitted: started,
                deadline,
            }),
            unavailable: false,
        };
        replies
            .send(DiagnosticDelivery {
                completion: DiagnosticCompletion {
                    sequence: 1,
                    started,
                    finished: started,
                    result: DiagnosticResult::Disconnected,
                },
                recording: None,
            })
            .unwrap();
        assert!(matches!(
            worker.poll_with_clock(|| deadline),
            Err(SubmitError::TimedOut)
        ));
        assert!(worker.stopping.load(Ordering::Acquire));
        assert_eq!(
            worker.submit(DiagnosticRequest::Probe),
            Err(SubmitError::Unavailable)
        );
    }

    fn recorded_probe() -> (DiagnosticResult, Option<RecordedRead>) {
        use crate::protocol::{confirm_automatic_probe, parse_reported_protocol};
        let raw = "7E8 06 41 00 80 10 00 00";
        let report = parse_reported_protocol("A6").unwrap();
        let inventory = Pid00Inventory::from_probe(confirm_automatic_probe(report, raw).unwrap());
        let mut capture = crate::replay::ReadCapture::default();
        capture.sent(&crate::Command::new_pid(b"0100"));
        capture.received(raw);
        capture.sent(&crate::Command::new_at(b"AT DPN"));
        capture.received("A6");
        (
            DiagnosticResult::Probe(Ok(CapabilitySnapshot::from(&inventory))),
            capture.finish(),
        )
    }

    #[test]
    fn revocation_drops_an_inflight_recording_with_its_result() {
        let (entered, admission) = mpsc::channel();
        let (release, finish) = mpsc::channel();
        let mut worker = spawn_worker(move |_| {
            move |request, _, record| {
                assert!(record && matches!(request, DiagnosticRequest::Probe));
                let reply = recorded_probe();
                assert!(reply.1.is_some());
                entered.send(()).unwrap();
                finish.recv().unwrap();
                reply
            }
        })
        .unwrap();
        worker
            .submit_with_recording(DiagnosticRequest::Probe, true)
            .unwrap();
        admission.recv_timeout(Duration::from_secs(5)).unwrap();
        worker.begin_shutdown();
        release.send(()).unwrap();
        wait_for_shutdown(&mut worker);
        assert!(matches!(
            worker.poll_with_recording(),
            Err(SubmitError::Unavailable)
        ));
        assert!(matches!(
            worker.completions.try_recv(),
            Err(TryRecvError::Disconnected)
        ));
    }

    #[test]
    fn receipt_time_rechecks_deadline_and_rejects_future_completion() {
        let started = Instant::now();
        let deadline = started + Duration::from_secs(5);
        let before = deadline - Duration::from_millis(2);
        let timely = deadline - Duration::from_millis(1);
        for (received, finished, expected) in [
            (timely, before, None),
            (deadline, before, Some(SubmitError::TimedOut)),
            (timely, deadline, Some(SubmitError::Unavailable)),
            (started, started, Some(SubmitError::Unavailable)),
        ] {
            let (commands, _requests) = mpsc::sync_channel(1);
            let (replies, completions) = mpsc::sync_channel(1);
            let mut worker = DiagnosticWorker {
                commands: Some(commands),
                stopping: Arc::new(AtomicBool::new(false)),
                thread: None,
                shutdown_panicked: false,
                completions,
                sequence: 1,
                pending: Some(Pending {
                    sequence: 1,
                    submitted: started,
                    deadline,
                }),
                unavailable: false,
            };
            let (result, recording) = recorded_probe();
            replies
                .send(DiagnosticDelivery {
                    completion: DiagnosticCompletion {
                        sequence: 1,
                        started,
                        finished,
                        result,
                    },
                    recording,
                })
                .unwrap();
            let mut times = [before, received].into_iter();
            let result = worker.poll_with_clock(|| times.next().unwrap());
            assert!(times.next().is_none());
            match expected {
                None => {
                    let delivery = result.unwrap().expect("timely result");
                    assert_eq!(delivery.completion.sequence, 1);
                    assert!(!format!("{delivery:?}").contains("7E8"));
                    assert_eq!(delivery.recording.unwrap().entry_count(), 2);
                    assert!(!worker.stopping.load(Ordering::Acquire));
                    assert!(worker.pending.is_none());
                }
                Some(error) => {
                    assert_eq!(result.unwrap_err(), error);
                    assert!(worker.stopping.load(Ordering::Acquire));
                    assert_eq!(
                        worker.submit(DiagnosticRequest::Probe),
                        Err(SubmitError::Unavailable)
                    );
                }
            }
        }
    }

    #[test]
    fn completion_cannot_predate_submission_even_with_matching_sequence() {
        let submitted = Instant::now();
        let earlier = submitted.checked_sub(Duration::from_millis(1)).unwrap();
        let received = submitted + Duration::from_millis(2);
        let deadline = submitted + Duration::from_secs(5);

        for (started, accepted) in [(earlier, false), (submitted, true)] {
            let (commands, _requests) = mpsc::sync_channel(1);
            let (replies, completions) = mpsc::sync_channel(1);
            let mut worker = DiagnosticWorker {
                commands: Some(commands),
                stopping: Arc::new(AtomicBool::new(false)),
                thread: None,
                shutdown_panicked: false,
                completions,
                sequence: 1,
                pending: Some(Pending {
                    sequence: 1,
                    submitted,
                    deadline,
                }),
                unavailable: false,
            };
            replies
                .send(DiagnosticDelivery {
                    completion: DiagnosticCompletion {
                        sequence: 1,
                        started,
                        finished: submitted,
                        result: DiagnosticResult::Disconnected,
                    },
                    recording: None,
                })
                .unwrap();

            let result = worker.poll_with_clock(|| received);
            if accepted {
                assert!(result.unwrap().is_some());
                assert!(worker.pending.is_none());
                assert!(!worker.stopping.load(Ordering::Acquire));
            } else {
                assert!(matches!(result, Err(SubmitError::Unavailable)));
                assert!(worker.stopping.load(Ordering::Acquire));
                assert_eq!(
                    worker.submit(DiagnosticRequest::Probe),
                    Err(SubmitError::Unavailable)
                );
            }
        }
    }

    #[test]
    fn admission_uses_the_same_timestamp_as_the_recorded_start() {
        let stopping = AtomicBool::new(false);
        let before = Instant::now();
        let deadline = before + Duration::from_secs(1);
        assert_eq!(admission_start(&stopping, deadline, before), Some(before));
        assert_eq!(admission_start(&stopping, deadline, deadline), None);
        assert_eq!(
            admission_start(&stopping, deadline, deadline + Duration::from_secs(1)),
            None
        );
        stopping.store(true, Ordering::Release);
        assert_eq!(admission_start(&stopping, deadline, before), None);
    }

    #[test]
    fn expired_envelope_never_reaches_handler() {
        let (release, ready) = mpsc::channel();
        let (executed, observed) = mpsc::channel();
        let mut worker = spawn_worker(move |_| {
            ready.recv().unwrap();
            move |_, _, _| {
                executed.send(()).unwrap();
                (DiagnosticResult::Disconnected, None)
            }
        })
        .unwrap();
        worker
            .commands
            .as_ref()
            .unwrap()
            .send(RequestEnvelope {
                sequence: 1,
                deadline: Instant::now(),
                request: DiagnosticRequest::Probe,
                record: false,
            })
            .unwrap();
        release.send(()).unwrap();
        wait_for_shutdown(&mut worker);
        assert!(worker.stopping.load(Ordering::Acquire));
        assert!(matches!(
            observed.try_recv(),
            Err(TryRecvError::Disconnected)
        ));
    }

    #[test]
    fn shutdown_revokes_queued_request_before_worker_admission() {
        let (release, ready) = mpsc::channel();
        let (executed, observed) = mpsc::channel();
        let mut worker = spawn_worker(move |_| {
            ready.recv().unwrap();
            move |_, _, _| {
                executed.send(()).unwrap();
                (DiagnosticResult::Disconnected, None)
            }
        })
        .unwrap();
        worker.submit(DiagnosticRequest::Disconnect).unwrap();
        worker.begin_shutdown();
        release.send(()).unwrap();
        wait_for_shutdown(&mut worker);
        assert!(matches!(
            observed.try_recv(),
            Err(TryRecvError::Disconnected)
        ));
        assert!(matches!(worker.poll(), Err(SubmitError::Unavailable)));
        assert_eq!(
            worker.submit(DiagnosticRequest::Probe),
            Err(SubmitError::Unavailable)
        );
    }

    #[test]
    fn shutdown_suppresses_inflight_reply_but_waits_for_real_exit() {
        let (entered, admission) = mpsc::channel();
        let (release, finish) = mpsc::channel();
        let mut worker = spawn_worker(move |_| {
            move |_, _, _| {
                entered.send(()).unwrap();
                finish.recv().unwrap();
                (DiagnosticResult::Disconnected, None)
            }
        })
        .unwrap();
        worker.submit(DiagnosticRequest::Disconnect).unwrap();
        admission.recv_timeout(Duration::from_secs(5)).unwrap();
        worker.begin_shutdown();
        let first_poll = worker.poll_shutdown();
        let second_poll = worker.poll_shutdown();
        assert!(matches!(worker.poll(), Err(SubmitError::Unavailable)));
        release.send(()).unwrap();
        assert!(matches!(first_poll, Ok(false)));
        assert!(matches!(second_poll, Ok(false)));
        wait_for_shutdown(&mut worker);
        assert!(worker.poll_shutdown().unwrap());
        assert!(matches!(worker.poll(), Err(SubmitError::Unavailable)));
    }

    #[test]
    fn worker_panic_remains_an_error_on_every_shutdown_poll() {
        let (entered, admission) = mpsc::channel();
        let mut worker = spawn_worker(move |_| {
            move |_, _, _| {
                entered.send(()).unwrap();
                panic!("synthetic worker failure");
            }
        })
        .unwrap();
        worker.submit(DiagnosticRequest::Probe).unwrap();
        admission.recv_timeout(Duration::from_secs(5)).unwrap();
        worker.begin_shutdown();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if worker
                .thread
                .as_ref()
                .is_some_and(|thread| thread.is_finished())
            {
                break;
            }
            assert!(Instant::now() < deadline, "worker did not stop");
            thread::yield_now();
        }
        match worker.poll_shutdown() {
            Err(_) => {}
            Ok(false) => panic!("finished worker was reported as running"),
            Ok(true) => panic!("panic must not be reported as success"),
        }
        assert!(worker.poll_shutdown().is_err());
    }

    #[test]
    fn shutdown_requires_explicit_request_and_is_idempotent() {
        let mut worker =
            spawn_worker(|_| |_, _, _| (DiagnosticResult::Disconnected, None)).unwrap();
        assert!(worker.poll_shutdown().is_err());
        worker.begin_shutdown();
        worker.begin_shutdown();
        wait_for_shutdown(&mut worker);
        assert!(worker.poll_shutdown().unwrap());
    }

    #[test]
    fn single_flight_rejects_second_request_until_completion_consumed() {
        let mut worker =
            spawn_worker(|_| |_, _, _| (DiagnosticResult::Disconnected, None)).unwrap();
        let first = worker.submit(DiagnosticRequest::Disconnect).unwrap();
        assert_eq!(
            worker.submit(DiagnosticRequest::Probe),
            Err(SubmitError::Busy)
        );
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(completion) = worker.poll().unwrap() {
                assert_eq!(completion.sequence, first);
                assert!(completion.finished >= completion.started);
                assert!(matches!(completion.result, DiagnosticResult::Disconnected));
                break;
            }
            assert!(Instant::now() < deadline, "worker did not complete");
            thread::yield_now();
        }
        assert_eq!(worker.submit(DiagnosticRequest::Disconnect), Ok(first + 1));
    }

    #[test]
    fn real_worker_constructor_and_disconnected_probe_do_not_open_a_port() {
        let mut worker = DiagnosticWorker::spawn().unwrap();
        let sequence = worker.submit(DiagnosticRequest::Probe).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(completion) = worker.poll().unwrap() {
                assert_eq!(completion.sequence, sequence);
                assert!(matches!(
                    completion.result,
                    DiagnosticResult::Probe(Err(NativeReadError::Disconnected))
                ));
                break;
            }
            assert!(Instant::now() < deadline, "worker did not complete");
            thread::yield_now();
        }
    }

    #[test]
    fn native_worker_rejects_a_frame_without_connecting_or_probing() {
        let mut worker = DiagnosticWorker::spawn().unwrap();
        let request = DiagnosticRequest::ReadFrame(Some(LivePid::VehicleSpeed));
        let deadline = Instant::now() + request.budget();
        let sequence = worker.submit(request).unwrap();
        assert_eq!(
            worker.submit(DiagnosticRequest::Probe),
            Err(SubmitError::Busy)
        );
        loop {
            if let Some(completion) = worker.poll().unwrap() {
                assert_eq!(completion.sequence, sequence);
                assert!(matches!(
                    completion.result,
                    DiagnosticResult::Frame(Err(NativeReadError::Disconnected))
                ));
                assert!(worker.poll().unwrap().is_none());
                break;
            }
            assert!(Instant::now() < deadline, "frame worker did not complete");
            thread::yield_now();
        }
        worker.begin_shutdown();
        wait_for_shutdown(&mut worker);
    }

    #[test]
    fn native_inventory_worker_checks_connection_before_any_probe() {
        let mut worker = DiagnosticWorker::spawn().unwrap();
        let sequence = worker
            .submit(DiagnosticRequest::CollectPidInventory)
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(completion) = worker.poll().unwrap() {
                assert_eq!(completion.sequence, sequence);
                assert!(matches!(
                    completion.result,
                    DiagnosticResult::PidInventory(Err(CollectionError::Initial(
                        crate::Error::NoConnection
                    )))
                ));
                assert!(worker.poll().unwrap().is_none());
                break;
            }
            assert!(
                Instant::now() < deadline,
                "inventory worker did not complete"
            );
            thread::yield_now();
        }
    }

    #[test]
    fn channel_loss_fails_closed_and_never_resubmits() {
        let (commands, requests) = mpsc::sync_channel(1);
        let (replies, completions) = mpsc::sync_channel(1);
        let mut worker = DiagnosticWorker {
            commands: Some(commands),
            stopping: Arc::new(AtomicBool::new(false)),
            thread: None,
            shutdown_panicked: false,
            completions,
            sequence: 0,
            pending: None,
            unavailable: false,
        };
        drop(requests);
        drop(replies);
        assert!(matches!(worker.poll(), Err(SubmitError::Unavailable)));
        assert_eq!(
            worker.submit(DiagnosticRequest::Disconnect),
            Err(SubmitError::Unavailable)
        );
    }

    #[test]
    fn unexpected_completion_is_not_published() {
        let (commands, _requests) = mpsc::sync_channel(1);
        let (replies, completions) = mpsc::sync_channel(1);
        let mut worker = DiagnosticWorker {
            commands: Some(commands),
            stopping: Arc::new(AtomicBool::new(false)),
            thread: None,
            shutdown_panicked: false,
            completions,
            sequence: 1,
            pending: Some(Pending {
                sequence: 1,
                submitted: Instant::now(),
                deadline: Instant::now() + Duration::from_secs(5),
            }),
            unavailable: false,
        };
        let now = Instant::now();
        replies
            .send(DiagnosticDelivery {
                completion: DiagnosticCompletion {
                    sequence: 2,
                    started: now,
                    finished: now,
                    result: DiagnosticResult::Disconnected,
                },
                recording: None,
            })
            .unwrap();
        assert!(matches!(worker.poll(), Err(SubmitError::Unavailable)));
        assert_eq!(
            worker.submit(DiagnosticRequest::Probe),
            Err(SubmitError::Unavailable)
        );
    }
}
