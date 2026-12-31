//! UI-independent ownership and publication rules for one native diagnostic session.
//!
//! All vehicle-facing requests are explicit and read-only. A successful adapter
//! connection is not proof of ECU communication; a capability probe is required
//! before vehicle reads in each session. Its support evidence remains scoped to that
//! session until another probe, disconnect or failure clears it. Any failed
//! request closes the session before another connection can be attempted.

pub mod recording;
pub mod report;
use recording::{RecordingPhase, SessionRecording};
pub mod vehicle_scan;

use crate::adapter_connection::{
    AdapterConnectionError, DtcFailureEvidence, DtcRead, NativeReadError, VinRead,
};
use crate::adapter_discovery::ConnectionTarget;
use crate::custom_pid::{
    CustomPidDefinition, CustomPidMode, CustomPidRead, CustomPidReadError, CustomPidReadRequest,
};
use crate::diagnostic_worker::{
    CapabilitySnapshot, DiagnosticCompletion, DiagnosticDelivery, DiagnosticRequest,
    DiagnosticResult, DiagnosticWorker, SubmitError,
};
use crate::dtc_transaction::{DtcService, DtcTransactionError};
use crate::freeze_frame::{FrameError, FrameRead};
use crate::live_data::{ConfiguredLiveRead, LivePid, LiveRead, LiveReadError};
use crate::live_history::LiveHistory;
pub use crate::obd::AdapterFailureKind;
use crate::obd::{AdapterIdentity, Error as AdapterError};
use crate::pid::scaling::ScalingError;
use crate::pid_collection::CollectionError;
use crate::pid_support::{EcuSource, PidInventory, PidSupport};
use crate::readiness::{ReadinessDecodeError, ReadinessRead};
use crate::runtime_paths::RuntimePaths;
use std::io;
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiagnosticSessionPhase {
    Disconnected,
    Connecting,
    Connected,
    Probing,
    ReadingAdapterIdentity,
    ReadingLive,
    ReadingDtcs,
    ReadingReadiness,
    ReadingFrame,
    ReadingVin,
    ReadingCustomPid,
    Disconnecting,
    Stopping,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiagnosticSessionNotice {
    Idle,
    Connecting,
    ConnectedNeedsProbe,
    Probing,
    ProbeComplete,
    CollectingInventory,
    InventoryComplete,
    ProtocolUnsupported,
    Reading,
    ReadComplete,
    AdapterIdentified,
    Disconnecting,
    Disconnected,
    CleaningUp,
    OperationFailed,
    AdapterFailure(AdapterFailureKind),
    Cancelling,
    WaitingForShutdown,
    WorkerUnavailable,
}

fn adapter_failure_notice(error: &AdapterError) -> DiagnosticSessionNotice {
    error.adapter_failure_kind().map_or(
        DiagnosticSessionNotice::OperationFailed,
        DiagnosticSessionNotice::AdapterFailure,
    )
}

fn read_failure_notice(error: &NativeReadError) -> DiagnosticSessionNotice {
    match error {
        NativeReadError::Transport(error) => adapter_failure_notice(error),
        NativeReadError::Inventory(
            CollectionError::Initial(error)
            | CollectionError::Transport { error, .. }
            | CollectionError::Protocol(error),
        ) => adapter_failure_notice(error),
        _ => DiagnosticSessionNotice::OperationFailed,
    }
}

fn connect_failure_notice(error: &AdapterConnectionError) -> DiagnosticSessionNotice {
    match error {
        AdapterConnectionError::Initialization(error) => adapter_failure_notice(error),
        _ => DiagnosticSessionNotice::OperationFailed,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiagnosticSessionError {
    InvalidState,
    Busy,
    WorkerUnavailable,
    SequenceExhausted,
    MissingCapabilitySnapshot,
    CapabilityProbeRequired,
    UnsupportedProtocol,
    UnsupportedMeasurement,
    UnresolvedLiveScale,
    UnsupportedReadiness,
    UnsupportedCustomPid,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiagnosticSessionFailure {
    ConnectionFailed,
    InvalidConnection,
    AdapterUnavailable,
    Disconnected,
    ProbeRequired,
    UnsupportedProtocol,
    UnsupportedMeasurement,
    InvalidInventoryRange(u8),
    InventoryProtocolChanged,
    UnresolvedLiveScale,
    NoData,
    TransportFailure,
    NegativeResponse {
        source: EcuSource,
        code: u8,
    },
    /// Correlated `7F <service> <NRC>` for a DTC request: the echoed service
    /// is kept so the DTC category that was refused can be reported.
    DtcNegativeResponse {
        source: EcuSource,
        service: u8,
        code: u8,
    },
    UnexpectedSource(EcuSource),
    UnexpectedService {
        source: EcuSource,
        expected: u8,
        actual: u8,
    },
    MultipleMode01Responses {
        pid: u8,
        refusals: std::sync::Arc<[(EcuSource, u8)]>,
        positives: std::sync::Arc<[EcuSource]>,
    },
    CustomPidPending(EcuSource),
    InvalidPayload(EcuSource),
    DtcCountMismatch(EcuSource),
    VinRefusals {
        request: crate::vin_transaction::VinRequest,
        replies: std::sync::Arc<[(EcuSource, u8)]>,
        positives: std::sync::Arc<[EcuSource]>,
    },
    MultipleDtcResponses {
        service: u8,
        refusals: std::sync::Arc<[(EcuSource, u8)]>,
        positives: std::sync::Arc<[EcuSource]>,
    },
    InvalidResponse,
    ReplyPending,
    NoPendingCommand,
    SerialSetupTimeout,
    CommandWriteTimeout,
    TimedOut,
    WorkerUnavailable,
    WorkerBusy,
    RequestLimitReached,
    StaleResponse,
}

trait DiagnosticWorkerClient {
    fn submit(&mut self, request: DiagnosticRequest, record: bool) -> Result<u64, SubmitError>;
    fn poll(&mut self) -> Result<Option<DiagnosticDelivery>, SubmitError>;
    fn begin_shutdown(&mut self);
    fn poll_shutdown(&mut self) -> io::Result<bool>;
}

/// Worker contract exposed only to deterministic downstream test harnesses.
#[cfg(feature = "test-support")]
#[doc(hidden)]
pub trait DiagnosticSessionTestWorker {
    fn submit(&mut self, request: DiagnosticRequest) -> Result<u64, SubmitError>;
    fn poll(&mut self) -> Result<Option<DiagnosticCompletion>, SubmitError>;
    fn take_recording(&mut self, _sequence: u64) -> Option<crate::replay::RecordedRead> {
        None
    }
    fn begin_shutdown(&mut self);
    fn poll_shutdown(&mut self) -> io::Result<bool>;
}

#[cfg(feature = "test-support")]
struct TestWorkerAdapter(Box<dyn DiagnosticSessionTestWorker>);

#[cfg(feature = "test-support")]
impl DiagnosticWorkerClient for TestWorkerAdapter {
    fn submit(&mut self, request: DiagnosticRequest, _record: bool) -> Result<u64, SubmitError> {
        self.0.submit(request)
    }

    fn poll(&mut self) -> Result<Option<DiagnosticDelivery>, SubmitError> {
        Ok(self.0.poll()?.map(|completion| DiagnosticDelivery {
            recording: self.0.take_recording(completion.sequence),
            completion,
        }))
    }

    fn begin_shutdown(&mut self) {
        self.0.begin_shutdown();
    }

    fn poll_shutdown(&mut self) -> io::Result<bool> {
        self.0.poll_shutdown()
    }
}

impl DiagnosticWorkerClient for DiagnosticWorker {
    fn submit(&mut self, request: DiagnosticRequest, record: bool) -> Result<u64, SubmitError> {
        DiagnosticWorker::submit_with_recording(self, request, record)
    }

    fn poll(&mut self) -> Result<Option<DiagnosticDelivery>, SubmitError> {
        DiagnosticWorker::poll_with_recording(self)
    }

    fn begin_shutdown(&mut self) {
        DiagnosticWorker::begin_shutdown(self);
    }

    fn poll_shutdown(&mut self) -> io::Result<bool> {
        DiagnosticWorker::poll_shutdown(self)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DisconnectKind {
    User,
    Cleanup(DiagnosticSessionNotice),
}

enum Operation {
    Connect,
    Probe,
    CollectPidInventory,
    AdapterIdentity,
    Live(LivePid),
    ConfiguredLive(LivePid),
    Dtcs(DtcService),
    Readiness,
    Frame(Option<LivePid>),
    Vin,
    CustomPid(CustomPidDefinition),
    Disconnect(DisconnectKind),
}

struct Pending {
    sequence: u64,
    generation: u64,
    record: bool,
    operation: Operation,
}

/// Owns the native worker and gates request ordering and result publication.
/// The worker is created lazily after an explicit connection request.
pub struct DiagnosticSession {
    identity: std::sync::Arc<()>,
    worker_factory: Box<dyn FnMut() -> io::Result<Box<dyn DiagnosticWorkerClient>>>,
    worker: Option<Box<dyn DiagnosticWorkerClient>>,
    phase: DiagnosticSessionPhase,
    notice: DiagnosticSessionNotice,
    generation: u64,
    pending: Option<Pending>,
    failure: Option<DiagnosticSessionFailure>,
    capability_checkpoint_available: bool,
    capabilities: Option<CapabilitySnapshot>,
    capabilities_observed_at: Option<Instant>,
    pid_inventory: Option<(PidInventory, Instant)>,
    adapter_identity: Option<(AdapterIdentity, Instant)>,
    live_read: Option<LiveRead>,
    configured_live_read: Option<ConfiguredLiveRead>,
    live_observed_at: Option<Instant>,
    live_history: LiveHistory,
    recording: SessionRecording,
    report_owner: Option<std::sync::Arc<()>>,
    dtc_read: Option<DtcRead>,
    dtc_observed_at: Option<Instant>,
    dtc_failure_evidence: Option<DtcFailureEvidence>,
    readiness_read: Option<ReadinessRead>,
    readiness_observed_at: Option<Instant>,
    frame_read: Option<(FrameRead, Instant)>,
    vin_read: Option<VinRead>,
    vin_observed_at: Option<Instant>,
    custom_pid_read: Option<CustomPidRead>,
    custom_pid_observed_at: Option<Instant>,
    after_shutdown: DiagnosticSessionNotice,
    closing: bool,
}

impl DiagnosticSession {
    pub fn new() -> Self {
        Self::with_factory(|| {
            let worker = DiagnosticWorker::spawn()?;
            Ok(Box::new(worker))
        })
    }

    pub fn new_with_runtime_paths(runtime_paths: RuntimePaths) -> Self {
        Self::with_factory(move || {
            let worker = DiagnosticWorker::spawn_with_runtime_paths(runtime_paths.clone())?;
            Ok(Box::new(worker))
        })
    }

    fn with_factory(
        worker_factory: impl FnMut() -> io::Result<Box<dyn DiagnosticWorkerClient>> + 'static,
    ) -> Self {
        Self {
            worker_factory: Box::new(worker_factory),
            worker: None,
            phase: DiagnosticSessionPhase::Disconnected,
            notice: DiagnosticSessionNotice::Idle,
            identity: std::sync::Arc::new(()),
            generation: 0,
            pending: None,
            failure: None,
            capability_checkpoint_available: false,
            capabilities: None,
            capabilities_observed_at: None,
            pid_inventory: None,
            adapter_identity: None,
            live_read: None,
            configured_live_read: None,
            live_observed_at: None,
            live_history: LiveHistory::default(),
            recording: SessionRecording::default(),
            report_owner: None,
            dtc_read: None,
            dtc_observed_at: None,
            dtc_failure_evidence: None,
            readiness_read: None,
            readiness_observed_at: None,
            frame_read: None,
            vin_read: None,
            vin_observed_at: None,
            custom_pid_read: None,
            custom_pid_observed_at: None,
            after_shutdown: DiagnosticSessionNotice::Disconnected,
            closing: false,
        }
    }

    /// Construct a session with an injected worker for deterministic tests.
    #[cfg(feature = "test-support")]
    #[doc(hidden)]
    pub fn with_test_worker_factory(
        mut worker_factory: impl FnMut() -> io::Result<Box<dyn DiagnosticSessionTestWorker>> + 'static,
    ) -> Self {
        Self::with_factory(move || {
            worker_factory().map(|worker| {
                Box::new(TestWorkerAdapter(worker)) as Box<dyn DiagnosticWorkerClient>
            })
        })
    }

    pub fn phase(&self) -> DiagnosticSessionPhase {
        self.phase
    }

    pub fn notice(&self) -> DiagnosticSessionNotice {
        self.notice
    }

    pub fn failure(&self) -> Option<DiagnosticSessionFailure> {
        self.failure.clone()
    }

    pub fn capabilities(&self) -> Option<&CapabilitySnapshot> {
        self.capabilities.as_ref()
    }

    pub fn capabilities_observed_at(&self) -> Option<Instant> {
        self.capabilities_observed_at
    }

    /// Last completed discovery on this session, never a read checkpoint.
    pub fn pid_inventory(&self) -> Option<(&PidInventory, Instant)> {
        self.pid_inventory
            .as_ref()
            .map(|(inventory, at)| (inventory, *at))
    }

    pub fn adapter_identity(&self) -> Option<(&AdapterIdentity, Instant)> {
        self.adapter_identity
            .as_ref()
            .map(|(value, time)| (value, *time))
    }

    pub fn live_read(&self) -> Option<&LiveRead> {
        self.configured_live_read
            .as_ref()
            .map(ConfiguredLiveRead::read)
            .or(self.live_read.as_ref())
    }

    pub fn configured_live_read(&self) -> Option<&ConfiguredLiveRead> {
        self.configured_live_read.as_ref()
    }

    pub fn live_observed_at(&self) -> Option<Instant> {
        self.live_observed_at
    }

    pub fn live_history(&self) -> &LiveHistory {
        &self.live_history
    }

    pub fn dtc_read(&self) -> Option<&DtcRead> {
        self.dtc_read.as_ref()
    }

    pub fn dtc_observed_at(&self) -> Option<Instant> {
        self.dtc_observed_at
    }

    pub fn dtc_failure_evidence(&self) -> Option<&DtcFailureEvidence> {
        self.dtc_failure_evidence.as_ref()
    }

    pub fn readiness_read(&self) -> Option<&ReadinessRead> {
        self.readiness_read.as_ref()
    }

    pub fn readiness_observed_at(&self) -> Option<Instant> {
        self.readiness_observed_at
    }

    pub fn frame_read(&self) -> Option<(&FrameRead, Instant)> {
        self.frame_read.as_ref().map(|(read, at)| (read, *at))
    }

    pub fn vin_read(&self) -> Option<&VinRead> {
        self.vin_read.as_ref()
    }

    pub fn vin_observed_at(&self) -> Option<Instant> {
        self.vin_observed_at
    }

    pub fn custom_pid_read(&self) -> Option<&CustomPidRead> {
        self.custom_pid_read.as_ref()
    }

    pub fn custom_pid_observed_at(&self) -> Option<Instant> {
        self.custom_pid_observed_at
    }

    pub fn is_closing(&self) -> bool {
        self.closing
    }

    pub fn close_ready(&self) -> bool {
        self.closing && self.worker.is_none()
    }

    pub fn can_connect(&self) -> bool {
        !self.closing && self.phase == DiagnosticSessionPhase::Disconnected
    }

    pub fn can_probe(&self) -> bool {
        !self.closing && self.phase == DiagnosticSessionPhase::Connected && self.pending.is_none()
    }

    pub fn can_read_live(&self, pid: LivePid) -> bool {
        self.has_current_probe()
            && self.capabilities.as_ref().is_some_and(|snapshot| {
                snapshot.supports_live(pid) || snapshot.supports_configured_live(pid)
            })
    }

    pub fn can_read_dtc_service(&self, service: DtcService) -> bool {
        if !self.has_current_probe() {
            return false;
        }
        self.capabilities.as_ref().is_some_and(|snapshot| {
            snapshot.protocol.can_parameters().is_some()
                || match service {
                    DtcService::Confirmed => snapshot.supports_readiness(),
                    DtcService::Pending => snapshot.sources().next().is_some(),
                    DtcService::Permanent => false,
                }
        })
    }

    /// Whether all three standard DTC services are available.
    pub fn can_read_dtcs(&self) -> bool {
        self.can_read_dtc_service(DtcService::Permanent)
    }

    /// The displayed capabilities outlive permission to use a one-shot probe.
    pub fn has_current_probe(&self) -> bool {
        self.can_probe() && self.capability_checkpoint_available && self.capabilities.is_some()
    }

    pub fn can_read_readiness(&self) -> bool {
        self.has_current_probe()
            && self
                .capabilities
                .as_ref()
                .is_some_and(CapabilitySnapshot::supports_readiness)
    }

    pub fn can_read_vin(&self) -> bool {
        self.has_current_probe()
            && self
                .capabilities
                .as_ref()
                .is_some_and(|snapshot| snapshot.sources().next().is_some())
    }

    /// Mode 22 has no Mode 01 support bitmap. Use the mode-aware method for
    /// Mode 01 definitions, which require the completed same-session inventory.
    pub fn can_read_custom_pid(&self) -> bool {
        self.can_read_custom_pid_mode(CustomPidMode::Mode22)
    }

    pub fn can_read_custom_pid_mode(&self, mode: CustomPidMode) -> bool {
        if self.phase != DiagnosticSessionPhase::Connected || self.pending.is_some() {
            return false;
        }
        match mode {
            CustomPidMode::Mode01 => self.pid_inventory.as_ref().is_some_and(|(inventory, _)| {
                inventory.protocol().can_parameters().is_some()
                    && inventory.sources().next().is_some()
            }),
            CustomPidMode::Mode22 => self.capabilities.as_ref().is_some_and(|snapshot| {
                snapshot.protocol.can_parameters().is_some() && snapshot.sources().next().is_some()
            }),
        }
    }

    pub fn can_read_custom_pid_definition(&self, definition: &CustomPidDefinition) -> bool {
        self.custom_pid_expected_sources(definition)
            .is_some_and(|sources| !sources.is_empty())
    }

    fn custom_pid_expected_sources(
        &self,
        definition: &CustomPidDefinition,
    ) -> Option<Vec<EcuSource>> {
        if !self.can_read_custom_pid_mode(definition.mode()) {
            return None;
        }
        match definition.mode() {
            CustomPidMode::Mode01 => {
                let pid = definition.mode01_pid()?;
                let (inventory, _) = self.pid_inventory.as_ref()?;
                Some(
                    inventory
                        .sources()
                        .filter(|source| {
                            inventory.support(*source, pid) == PidSupport::ReportedSupported
                        })
                        .collect(),
                )
            }
            CustomPidMode::Mode22 => Some(self.capabilities.as_ref()?.sources().collect()),
        }
    }

    pub fn can_disconnect(&self) -> bool {
        !self.closing && self.phase == DiagnosticSessionPhase::Connected && self.pending.is_none()
    }

    pub fn can_cancel(&self) -> bool {
        !self.closing && self.pending.is_some() && self.phase != DiagnosticSessionPhase::Stopping
    }

    pub fn connect(&mut self, target: ConnectionTarget) -> Result<(), DiagnosticSessionError> {
        if !self.can_connect() {
            return Err(DiagnosticSessionError::InvalidState);
        }
        self.failure = None;
        self.advance_generation()?;
        self.clear_results();
        if self.worker.is_none() {
            match (self.worker_factory)() {
                Ok(worker) => self.worker = Some(worker),
                Err(_) => {
                    self.failure = Some(DiagnosticSessionFailure::WorkerUnavailable);
                    self.notice = DiagnosticSessionNotice::WorkerUnavailable;
                    return Err(DiagnosticSessionError::WorkerUnavailable);
                }
            }
        }
        self.dispatch(
            DiagnosticRequest::Connect(target),
            Operation::Connect,
            DiagnosticSessionPhase::Connecting,
            DiagnosticSessionNotice::Connecting,
        )
    }

    /// One local command, with the same ordering and cancellation rules as a probe.
    pub fn read_adapter_identity(&mut self) -> Result<(), DiagnosticSessionError> {
        self.require_phase(DiagnosticSessionPhase::Connected)?;
        self.failure = None;
        self.clear_capabilities();
        self.clear_read_results();
        self.dispatch(
            DiagnosticRequest::ReadAdapterIdentity,
            Operation::AdapterIdentity,
            DiagnosticSessionPhase::ReadingAdapterIdentity,
            DiagnosticSessionNotice::Reading,
        )
    }

    pub fn collect_pid_inventory(&mut self) -> Result<(), DiagnosticSessionError> {
        self.require_phase(DiagnosticSessionPhase::Connected)?;
        self.failure = None;
        self.clear_capabilities();
        self.clear_read_results();
        self.dispatch(
            DiagnosticRequest::CollectPidInventory,
            Operation::CollectPidInventory,
            DiagnosticSessionPhase::Probing,
            DiagnosticSessionNotice::CollectingInventory,
        )
    }

    pub fn probe(&mut self) -> Result<(), DiagnosticSessionError> {
        self.require_phase(DiagnosticSessionPhase::Connected)?;
        self.failure = None;
        self.clear_capabilities();
        self.clear_read_results();
        // Keep trends across refreshes while the observed protocol stays the same.
        self.dispatch(
            DiagnosticRequest::Probe,
            Operation::Probe,
            DiagnosticSessionPhase::Probing,
            DiagnosticSessionNotice::Probing,
        )
    }

    pub fn read_live(&mut self, pid: LivePid) -> Result<(), DiagnosticSessionError> {
        self.require_phase(DiagnosticSessionPhase::Connected)?;
        let Some(snapshot) = self.capabilities.as_ref() else {
            return Err(DiagnosticSessionError::MissingCapabilitySnapshot);
        };
        if !self.capability_checkpoint_available {
            return Err(DiagnosticSessionError::CapabilityProbeRequired);
        }
        if pid.requires_verified_ecu_scale() && !snapshot.supports_configured_live(pid) {
            return Err(DiagnosticSessionError::UnsupportedMeasurement);
        }
        if !pid.requires_verified_ecu_scale() && !snapshot.supports_live(pid) {
            return Err(DiagnosticSessionError::UnsupportedMeasurement);
        }
        self.failure = None;
        self.clear_read_results();
        let (request, operation) = if pid.requires_verified_ecu_scale() {
            (
                DiagnosticRequest::ReadConfiguredLive(pid),
                Operation::ConfiguredLive(pid),
            )
        } else {
            (DiagnosticRequest::ReadLive(pid), Operation::Live(pid))
        };
        let result = self.dispatch(
            request,
            operation,
            DiagnosticSessionPhase::ReadingLive,
            DiagnosticSessionNotice::Reading,
        );
        if result.is_ok() {
            self.capability_checkpoint_available = false;
        }
        result
    }

    pub fn read_dtcs(&mut self, service: DtcService) -> Result<(), DiagnosticSessionError> {
        self.require_phase(DiagnosticSessionPhase::Connected)?;
        let Some(snapshot) = self.capabilities.as_ref() else {
            return Err(DiagnosticSessionError::MissingCapabilitySnapshot);
        };
        if !self.capability_checkpoint_available {
            return Err(DiagnosticSessionError::CapabilityProbeRequired);
        }
        if !self.can_read_dtc_service(service) {
            if service == DtcService::Confirmed && !snapshot.supports_readiness() {
                return Err(DiagnosticSessionError::UnsupportedReadiness);
            }
            return Err(DiagnosticSessionError::UnsupportedProtocol);
        }
        self.failure = None;
        self.clear_read_results();
        let result = self.dispatch(
            DiagnosticRequest::ReadDtcs(service),
            Operation::Dtcs(service),
            DiagnosticSessionPhase::ReadingDtcs,
            DiagnosticSessionNotice::Reading,
        );
        if result.is_ok() {
            self.capability_checkpoint_available = false;
        }
        result
    }

    pub fn read_readiness(&mut self) -> Result<(), DiagnosticSessionError> {
        self.require_phase(DiagnosticSessionPhase::Connected)?;
        let Some(snapshot) = self.capabilities.as_ref() else {
            return Err(DiagnosticSessionError::MissingCapabilitySnapshot);
        };
        if !self.capability_checkpoint_available {
            return Err(DiagnosticSessionError::CapabilityProbeRequired);
        }
        if !snapshot.supports_readiness() {
            return Err(DiagnosticSessionError::UnsupportedReadiness);
        }
        self.failure = None;
        self.clear_read_results();
        let result = self.dispatch(
            DiagnosticRequest::ReadReadiness,
            Operation::Readiness,
            DiagnosticSessionPhase::ReadingReadiness,
            DiagnosticSessionNotice::Reading,
        );
        if result.is_ok() {
            self.capability_checkpoint_available = false;
        }
        result
    }

    fn frame_checkpoint(&self, requested: Option<LivePid>) -> Result<(), DiagnosticSessionError> {
        self.require_phase(DiagnosticSessionPhase::Connected)?;
        let snapshot = self
            .capabilities
            .as_ref()
            .ok_or(DiagnosticSessionError::MissingCapabilitySnapshot)?;
        if !self.capability_checkpoint_available {
            return Err(DiagnosticSessionError::CapabilityProbeRequired);
        }
        if snapshot.protocol.can_parameters().is_none() || snapshot.sources().next().is_none() {
            return Err(DiagnosticSessionError::UnsupportedProtocol);
        }
        if requested.is_some_and(|pid| {
            crate::diagnostics::recorded_measurement_pid(pid.number()) != Some(pid)
        }) {
            return Err(DiagnosticSessionError::UnresolvedLiveScale);
        }
        Ok(())
    }

    /// The Mode 01 probe supplies addressing only. Support is checked in Mode 02.
    pub fn can_read_frame(&self, requested: Option<LivePid>) -> bool {
        self.frame_checkpoint(requested).is_ok()
    }

    pub fn read_frame(&mut self, requested: Option<LivePid>) -> Result<(), DiagnosticSessionError> {
        self.frame_checkpoint(requested)?;
        self.failure = None;
        self.clear_read_results();
        self.dispatch(
            DiagnosticRequest::ReadFrame(requested),
            Operation::Frame(requested),
            DiagnosticSessionPhase::ReadingFrame,
            DiagnosticSessionNotice::Reading,
        )?;
        self.capability_checkpoint_available = false;
        Ok(())
    }

    pub fn read_vin(&mut self) -> Result<(), DiagnosticSessionError> {
        self.require_phase(DiagnosticSessionPhase::Connected)?;
        let Some(snapshot) = self.capabilities.as_ref() else {
            return Err(DiagnosticSessionError::MissingCapabilitySnapshot);
        };
        if !self.capability_checkpoint_available {
            return Err(DiagnosticSessionError::CapabilityProbeRequired);
        }
        if snapshot.sources().next().is_none() {
            return Err(DiagnosticSessionError::UnsupportedProtocol);
        }
        self.failure = None;
        self.clear_read_results();
        let result = self.dispatch(
            DiagnosticRequest::ReadVin,
            Operation::Vin,
            DiagnosticSessionPhase::ReadingVin,
            DiagnosticSessionNotice::Reading,
        );
        if result.is_ok() {
            self.capability_checkpoint_available = false;
        }
        result
    }

    pub fn read_custom_pid(
        &mut self,
        definition: CustomPidDefinition,
    ) -> Result<(), DiagnosticSessionError> {
        self.read_custom_pid_inner(definition, true)
    }

    /// Read one explicitly tracked custom PID while retaining unrelated session evidence.
    /// The caller still owns the opt-in monitor cadence and keeps its own bounded results.
    pub fn read_custom_pid_monitor(
        &mut self,
        definition: CustomPidDefinition,
    ) -> Result<(), DiagnosticSessionError> {
        self.read_custom_pid_inner(definition, false)
    }

    fn read_custom_pid_inner(
        &mut self,
        definition: CustomPidDefinition,
        clear_other_results: bool,
    ) -> Result<(), DiagnosticSessionError> {
        self.require_phase(DiagnosticSessionPhase::Connected)?;
        if definition.mode() == CustomPidMode::Mode22 {
            let Some(snapshot) = self.capabilities.as_ref() else {
                return Err(DiagnosticSessionError::MissingCapabilitySnapshot);
            };
            if snapshot.protocol.can_parameters().is_none() {
                return Err(DiagnosticSessionError::UnsupportedProtocol);
            }
            if snapshot.sources().next().is_none() {
                return Err(DiagnosticSessionError::UnsupportedCustomPid);
            }
        } else if !self.can_read_custom_pid_mode(definition.mode()) {
            return Err(DiagnosticSessionError::UnsupportedCustomPid);
        }
        let Some(expected_sources) = self.custom_pid_expected_sources(&definition) else {
            return Err(DiagnosticSessionError::UnsupportedCustomPid);
        };
        if expected_sources.is_empty() {
            return Err(DiagnosticSessionError::UnsupportedCustomPid);
        }
        self.failure = None;
        if clear_other_results {
            let pid_inventory = self.pid_inventory.take();
            self.clear_read_results();
            self.pid_inventory = pid_inventory;
        } else {
            self.clear_custom_pid_result();
        }
        // The same identifier can have different formulas, units and provenance.
        let request = CustomPidReadRequest::new(definition.clone(), expected_sources);
        self.dispatch(
            DiagnosticRequest::ReadCustomPidWithSources(request),
            Operation::CustomPid(definition),
            DiagnosticSessionPhase::ReadingCustomPid,
            DiagnosticSessionNotice::Reading,
        )
    }

    pub fn disconnect(&mut self) -> Result<(), DiagnosticSessionError> {
        if !self.can_disconnect() {
            return Err(DiagnosticSessionError::InvalidState);
        }
        self.failure = None;
        self.advance_generation()?;
        self.recording.finish(RecordingPhase::Stopped);
        self.clear_results();
        self.dispatch(
            DiagnosticRequest::Disconnect,
            Operation::Disconnect(DisconnectKind::User),
            DiagnosticSessionPhase::Disconnecting,
            DiagnosticSessionNotice::Disconnecting,
        )
    }

    /// Cancel an in-flight operation and suppress every result from that worker.
    /// Reconnection remains disabled until its thread has actually stopped.
    pub fn cancel(&mut self) -> Result<(), DiagnosticSessionError> {
        if !self.can_cancel() {
            return Err(DiagnosticSessionError::InvalidState);
        }
        self.generation = self.generation.saturating_add(1);
        // Cancelling failure cleanup must not erase the primary diagnostic cause.
        let terminal_notice = self.terminal_shutdown_notice();
        self.start_shutdown(terminal_notice);
        self.notice = DiagnosticSessionNotice::Cancelling;
        Ok(())
    }

    /// Begin nonblocking shutdown before allowing the native window to close.
    pub fn begin_shutdown(&mut self) {
        if self.closing {
            return;
        }
        self.closing = true;
        self.recording.revoke_export();
        self.generation = self.generation.saturating_add(1);
        let terminal_notice = self.terminal_shutdown_notice();
        self.start_shutdown(terminal_notice);
        if self.worker.is_some() {
            self.notice = DiagnosticSessionNotice::WaitingForShutdown;
        }
    }

    /// Poll the worker or shutdown handle without blocking the UI event loop.
    pub fn poll(&mut self) -> bool {
        if self.phase == DiagnosticSessionPhase::Stopping {
            return self.poll_shutdown();
        }
        let result = match self.worker.as_mut() {
            Some(worker) => worker.poll(),
            None if self.pending.is_none() => return false,
            None => Err(SubmitError::Unavailable),
        };
        match result {
            Ok(Some(delivery)) => {
                self.accept_completion(delivery.completion, delivery.recording);
                true
            }
            Ok(None) => false,
            Err(error) => {
                self.failure.get_or_insert_with(|| submit_failure(error));
                self.clear_results();
                self.start_shutdown(DiagnosticSessionNotice::WorkerUnavailable);
                true
            }
        }
    }

    fn require_phase(
        &self,
        required: DiagnosticSessionPhase,
    ) -> Result<(), DiagnosticSessionError> {
        if self.phase == required && self.pending.is_none() && !self.closing {
            Ok(())
        } else {
            Err(DiagnosticSessionError::InvalidState)
        }
    }

    fn advance_generation(&mut self) -> Result<(), DiagnosticSessionError> {
        match self.generation.checked_add(1) {
            Some(generation) => {
                self.generation = generation;
                Ok(())
            }
            None => {
                self.failure = Some(DiagnosticSessionFailure::RequestLimitReached);
                self.clear_results();
                self.start_shutdown(DiagnosticSessionNotice::WorkerUnavailable);
                Err(DiagnosticSessionError::SequenceExhausted)
            }
        }
    }

    fn dispatch(
        &mut self,
        request: DiagnosticRequest,
        operation: Operation,
        phase: DiagnosticSessionPhase,
        notice: DiagnosticSessionNotice,
    ) -> Result<(), DiagnosticSessionError> {
        let Some(worker) = self.worker.as_mut() else {
            self.failure
                .get_or_insert(DiagnosticSessionFailure::WorkerUnavailable);
            self.start_shutdown(DiagnosticSessionNotice::WorkerUnavailable);
            return Err(DiagnosticSessionError::WorkerUnavailable);
        };
        let record = self.recording.active(self.generation) && request.can_record();
        match worker.submit(request, record) {
            Ok(sequence) => {
                self.pending = Some(Pending {
                    sequence,
                    generation: self.generation,
                    record,
                    operation,
                });
                self.phase = phase;
                self.notice = notice;
                Ok(())
            }
            Err(SubmitError::Busy) => {
                self.failure
                    .get_or_insert(DiagnosticSessionFailure::WorkerBusy);
                self.start_shutdown(DiagnosticSessionNotice::OperationFailed);
                Err(DiagnosticSessionError::Busy)
            }
            Err(error @ (SubmitError::Unavailable | SubmitError::TimedOut)) => {
                self.failure.get_or_insert_with(|| submit_failure(error));
                self.start_shutdown(DiagnosticSessionNotice::WorkerUnavailable);
                Err(DiagnosticSessionError::WorkerUnavailable)
            }
            Err(SubmitError::Exhausted) => {
                self.failure
                    .get_or_insert(DiagnosticSessionFailure::RequestLimitReached);
                self.start_shutdown(DiagnosticSessionNotice::WorkerUnavailable);
                Err(DiagnosticSessionError::SequenceExhausted)
            }
        }
    }

    fn accept_completion(
        &mut self,
        completion: DiagnosticCompletion,
        recording: Option<crate::replay::RecordedRead>,
    ) {
        let Some(pending) = self.pending.take() else {
            self.failure
                .get_or_insert(DiagnosticSessionFailure::WorkerUnavailable);
            self.start_shutdown(DiagnosticSessionNotice::WorkerUnavailable);
            return;
        };
        if pending.sequence != completion.sequence
            || pending.generation != self.generation
            || completion.started > completion.finished
            || completion.finished > Instant::now()
        {
            self.failure
                .get_or_insert(DiagnosticSessionFailure::StaleResponse);
            self.start_shutdown(DiagnosticSessionNotice::WorkerUnavailable);
            return;
        }

        let observed_at = completion.finished;
        match (pending.operation, completion.result) {
            (Operation::Connect, DiagnosticResult::Connect(Ok(()))) => {
                self.failure = None;
                self.phase = DiagnosticSessionPhase::Connected;
                self.notice = DiagnosticSessionNotice::ConnectedNeedsProbe;
            }
            (Operation::Connect, DiagnosticResult::Connect(Err(error))) => {
                let notice = connect_failure_notice(&error);
                self.failure = Some(connection_failure(error));
                self.cleanup_failure(notice);
            }
            (Operation::AdapterIdentity, DiagnosticResult::AdapterIdentity(Ok(identity))) => {
                self.adapter_identity = Some((identity, observed_at));
                self.phase = DiagnosticSessionPhase::Connected;
                self.notice = DiagnosticSessionNotice::AdapterIdentified;
            }
            (Operation::AdapterIdentity, DiagnosticResult::AdapterIdentity(Err(error))) => {
                self.cleanup_read_failure(error);
            }
            (Operation::CollectPidInventory, DiagnosticResult::PidInventory(Ok(inventory))) => {
                if let Some(base) = inventory.next_base() {
                    self.failure = Some(DiagnosticSessionFailure::InvalidInventoryRange(base));
                    self.cleanup_failure(DiagnosticSessionNotice::OperationFailed);
                } else {
                    self.live_history.observe_protocol(inventory.protocol());
                    self.pid_inventory = Some((inventory, observed_at));
                    self.phase = DiagnosticSessionPhase::Connected;
                    self.notice = DiagnosticSessionNotice::InventoryComplete;
                }
            }
            (Operation::CollectPidInventory, DiagnosticResult::PidInventory(Err(error))) => {
                self.cleanup_inventory_failure(error);
            }
            (Operation::Probe, DiagnosticResult::Probe(Ok(snapshot))) => {
                self.failure = None;
                self.notice = if snapshot.protocol.can_parameters().is_some()
                    || snapshot.supports_readiness()
                    || crate::live_data::LIVE_PIDS
                        .into_iter()
                        .any(|pid| snapshot.supports_live(pid))
                {
                    DiagnosticSessionNotice::ProbeComplete
                } else {
                    DiagnosticSessionNotice::ProtocolUnsupported
                };
                self.live_history.observe_protocol(snapshot.protocol);
                self.capabilities = Some(snapshot);
                self.capabilities_observed_at = Some(observed_at);
                self.capability_checkpoint_available = true;
                self.phase = DiagnosticSessionPhase::Connected;
            }
            (Operation::Probe, DiagnosticResult::Probe(Err(error))) => {
                self.cleanup_read_failure(error);
            }
            (Operation::Live(pid), DiagnosticResult::Live(Ok(read))) if read.pid == pid => {
                self.failure = None;
                self.capability_checkpoint_available = false;
                self.live_history.record(&read, observed_at);
                self.configured_live_read = None;
                self.live_read = Some(read);
                self.live_observed_at = Some(observed_at);
                self.phase = DiagnosticSessionPhase::Connected;
                self.notice = DiagnosticSessionNotice::ReadComplete;
            }
            (Operation::Live(_), DiagnosticResult::Live(Err(error))) => {
                self.cleanup_read_failure(error);
            }
            (Operation::ConfiguredLive(pid), DiagnosticResult::ConfiguredLive(Ok(read)))
                if read.read().pid == pid =>
            {
                self.failure = None;
                self.capability_checkpoint_available = false;
                self.live_history.record_configured(&read, observed_at);
                self.live_read = None;
                self.configured_live_read = Some(read);
                self.live_observed_at = Some(observed_at);
                self.phase = DiagnosticSessionPhase::Connected;
                self.notice = DiagnosticSessionNotice::ReadComplete;
            }
            (Operation::ConfiguredLive(_), DiagnosticResult::ConfiguredLive(Err(error))) => {
                self.cleanup_read_failure(error);
            }
            (Operation::Dtcs(service), DiagnosticResult::Dtcs(Ok(read)))
                if read.service == service =>
            {
                self.failure = None;
                self.dtc_failure_evidence = None;
                self.capability_checkpoint_available = false;
                self.report_owner = Some(std::sync::Arc::new(()));
                self.dtc_read = Some(read);
                self.dtc_observed_at = Some(observed_at);
                self.phase = DiagnosticSessionPhase::Connected;
                self.notice = DiagnosticSessionNotice::ReadComplete;
            }
            (Operation::Dtcs(_), DiagnosticResult::Dtcs(Err(error))) => {
                if let NativeReadError::DtcResponse { evidence, .. } = &error {
                    self.dtc_failure_evidence = Some(evidence.clone());
                }
                self.cleanup_read_failure(error);
            }
            (Operation::Readiness, DiagnosticResult::Readiness(Ok(read))) => {
                self.report_owner = Some(std::sync::Arc::new(()));
                self.readiness_read = Some(read);
                self.readiness_observed_at = Some(observed_at);
                self.phase = DiagnosticSessionPhase::Connected;
                self.notice = DiagnosticSessionNotice::ReadComplete;
            }
            (Operation::Readiness, DiagnosticResult::Readiness(Err(error))) => {
                self.cleanup_read_failure(error);
            }
            (Operation::Frame(requested), DiagnosticResult::Frame(Ok(read)))
                if read.requested() == requested
                    && self.capabilities.as_ref().is_some_and(|snapshot| {
                        snapshot.protocol == read.protocol()
                            && snapshot.sources().count() == read.sources().len()
                            && snapshot
                                .sources()
                                .all(|source| read.sources().contains_key(&source))
                    }) =>
            {
                // A frame spans multiple requests. Bound its age by the start,
                // and invalidate the adapter checkpoint consumed by this read.
                self.clear_capabilities();
                self.frame_read = Some((read, completion.started));
                self.phase = DiagnosticSessionPhase::Connected;
                self.notice = DiagnosticSessionNotice::ReadComplete;
            }
            (Operation::Frame(_), DiagnosticResult::Frame(Err(error))) => {
                self.cleanup_read_failure(error);
            }
            (Operation::Vin, DiagnosticResult::Vin(Ok(read))) => {
                self.vin_read = Some(read);
                self.vin_observed_at = Some(observed_at);
                self.phase = DiagnosticSessionPhase::Connected;
                self.notice = DiagnosticSessionNotice::ReadComplete;
            }
            (Operation::Vin, DiagnosticResult::Vin(Err(error))) => {
                self.cleanup_read_failure(error);
            }
            (Operation::CustomPid(definition), DiagnosticResult::CustomPid(Ok(read)))
                if read.definition == definition =>
            {
                self.custom_pid_read = Some(read);
                self.custom_pid_observed_at = Some(observed_at);
                self.phase = DiagnosticSessionPhase::Connected;
                self.notice = DiagnosticSessionNotice::ReadComplete;
            }
            (Operation::CustomPid(_), DiagnosticResult::CustomPid(Err(error))) => {
                self.cleanup_read_failure(error);
            }
            (Operation::Disconnect(kind), DiagnosticResult::Disconnected) => {
                let dtc_failure_evidence = match kind {
                    DisconnectKind::User => None,
                    DisconnectKind::Cleanup(_) => self.dtc_failure_evidence.take(),
                };
                self.clear_results();
                if kind == DisconnectKind::User {
                    self.failure = None;
                }
                self.dtc_failure_evidence = dtc_failure_evidence;
                self.phase = DiagnosticSessionPhase::Disconnected;
                self.notice = match kind {
                    DisconnectKind::User => DiagnosticSessionNotice::Disconnected,
                    DisconnectKind::Cleanup(notice) => notice,
                };
            }
            _ => {
                self.failure
                    .get_or_insert(DiagnosticSessionFailure::InvalidResponse);
                self.start_shutdown(DiagnosticSessionNotice::WorkerUnavailable);
            }
        }
        // Only a matching, accepted operation can return this owner to Connected.
        if pending.record && self.phase == DiagnosticSessionPhase::Connected {
            self.recording.accept(self.generation, recording);
        }
    }

    fn cleanup_inventory_failure(&mut self, error: CollectionError) {
        let failure = match error {
            CollectionError::Initial(error)
            | CollectionError::Transport { error, .. }
            | CollectionError::Protocol(error) => {
                self.cleanup_read_failure(NativeReadError::Transport(error));
                return;
            }
            CollectionError::InvalidRange { base, .. } => {
                DiagnosticSessionFailure::InvalidInventoryRange(base)
            }
            CollectionError::ProtocolChanged => DiagnosticSessionFailure::InventoryProtocolChanged,
        };
        self.failure = Some(failure);
        self.cleanup_failure(DiagnosticSessionNotice::OperationFailed);
    }

    fn cleanup_read_failure(&mut self, error: NativeReadError) {
        let notice = read_failure_notice(&error);
        let dtc_failure_evidence = self.dtc_failure_evidence.take();
        self.failure = Some(read_failure(error));
        self.cleanup_failure(notice);
        self.dtc_failure_evidence = dtc_failure_evidence;
    }

    fn cleanup_failure(&mut self, notice: DiagnosticSessionNotice) {
        self.clear_results();
        // Dispatch already starts fail-closed shutdown on failure. Preserve
        // both the primary diagnostic cause and its shutdown notice.
        let _ = self.dispatch(
            DiagnosticRequest::Disconnect,
            Operation::Disconnect(DisconnectKind::Cleanup(notice)),
            DiagnosticSessionPhase::Disconnecting,
            DiagnosticSessionNotice::CleaningUp,
        );
    }

    fn clear_results(&mut self) {
        self.recording.finish(RecordingPhase::Interrupted);
        self.clear_capabilities();
        self.clear_read_results();
        self.live_history.clear();
    }

    fn clear_capabilities(&mut self) {
        self.capability_checkpoint_available = false;
        self.capabilities = None;
        self.capabilities_observed_at = None;
    }

    fn clear_read_results(&mut self) {
        self.pid_inventory = None;
        self.adapter_identity = None;
        self.live_read = None;
        self.configured_live_read = None;
        self.live_observed_at = None;
        self.report_owner = None;
        self.dtc_read = None;
        self.dtc_observed_at = None;
        self.dtc_failure_evidence = None;
        self.readiness_read = None;
        self.readiness_observed_at = None;
        self.frame_read = None;
        self.vin_read = None;
        self.vin_observed_at = None;
        self.clear_custom_pid_result();
    }

    fn clear_custom_pid_result(&mut self) {
        self.custom_pid_read = None;
        self.custom_pid_observed_at = None;
    }

    fn terminal_shutdown_notice(&self) -> DiagnosticSessionNotice {
        if self.phase == DiagnosticSessionPhase::Stopping {
            self.after_shutdown
        } else if self.failure.is_some() {
            DiagnosticSessionNotice::OperationFailed
        } else {
            DiagnosticSessionNotice::Disconnected
        }
    }

    fn start_shutdown(&mut self, after_shutdown: DiagnosticSessionNotice) {
        self.pending = None;
        self.clear_results();
        self.after_shutdown = after_shutdown;
        if let Some(worker) = self.worker.as_mut() {
            worker.begin_shutdown();
            self.phase = DiagnosticSessionPhase::Stopping;
            self.notice = DiagnosticSessionNotice::WaitingForShutdown;
        } else {
            self.phase = DiagnosticSessionPhase::Disconnected;
            self.notice = after_shutdown;
        }
    }

    fn poll_shutdown(&mut self) -> bool {
        let result = self.worker.as_mut().map(|worker| worker.poll_shutdown());
        match result {
            Some(Ok(false)) => false,
            Some(Ok(true)) => {
                self.worker = None;
                self.phase = DiagnosticSessionPhase::Disconnected;
                self.notice = self.after_shutdown;
                true
            }
            Some(Err(_)) => {
                self.worker = None;
                self.phase = DiagnosticSessionPhase::Disconnected;
                self.notice = DiagnosticSessionNotice::WorkerUnavailable;
                true
            }
            None => {
                self.phase = DiagnosticSessionPhase::Disconnected;
                self.notice = self.after_shutdown;
                true
            }
        }
    }
}

fn transport_failure(
    error: AdapterError,
    fallback: DiagnosticSessionFailure,
) -> DiagnosticSessionFailure {
    match error {
        AdapterError::NoConnection => DiagnosticSessionFailure::Disconnected,
        AdapterError::CommandWriteTimeout => DiagnosticSessionFailure::CommandWriteTimeout,
        AdapterError::ReplyPending => DiagnosticSessionFailure::ReplyPending,
        AdapterError::NoPendingCommand => DiagnosticSessionFailure::NoPendingCommand,
        AdapterError::SerialSetupTimeout => DiagnosticSessionFailure::SerialSetupTimeout,
        AdapterError::ReplyIdleTimeout | AdapterError::ReplyDeadlineExceeded => {
            DiagnosticSessionFailure::TimedOut
        }
        _ => fallback,
    }
}

fn connection_failure(error: AdapterConnectionError) -> DiagnosticSessionFailure {
    match error {
        AdapterConnectionError::AlreadyConfigured | AdapterConnectionError::SyntheticTarget => {
            DiagnosticSessionFailure::InvalidConnection
        }
        AdapterConnectionError::PortUnavailable => DiagnosticSessionFailure::AdapterUnavailable,
        AdapterConnectionError::Discovery(_) => DiagnosticSessionFailure::ConnectionFailed,
        AdapterConnectionError::Initialization(error) => {
            transport_failure(error, DiagnosticSessionFailure::ConnectionFailed)
        }
    }
}

fn read_failure(error: NativeReadError) -> DiagnosticSessionFailure {
    match error {
        NativeReadError::DtcResponse { source, .. } => read_failure(*source),
        NativeReadError::CustomPid(error) => match error {
            CustomPidReadError::NoExpectedSources | CustomPidReadError::SupportNotVerified => {
                DiagnosticSessionFailure::ProbeRequired
            }
            CustomPidReadError::Framing(_)
            | CustomPidReadError::InvalidResponse
            | CustomPidReadError::InvalidPayload => DiagnosticSessionFailure::InvalidResponse,
            CustomPidReadError::UnexpectedSource(source) => {
                DiagnosticSessionFailure::UnexpectedSource(source)
            }
            CustomPidReadError::DuplicateSource(source) => {
                DiagnosticSessionFailure::InvalidPayload(source)
            }
            CustomPidReadError::ResponsePending(source) => {
                DiagnosticSessionFailure::CustomPidPending(source)
            }
        },
        NativeReadError::Disconnected => DiagnosticSessionFailure::Disconnected,
        NativeReadError::ProbeRequired => DiagnosticSessionFailure::ProbeRequired,
        NativeReadError::UnsupportedProtocol => DiagnosticSessionFailure::UnsupportedProtocol,
        NativeReadError::UnresolvedLiveScale => DiagnosticSessionFailure::UnresolvedLiveScale,
        NativeReadError::Inventory(error) => match error {
            CollectionError::Initial(error)
            | CollectionError::Transport { error, .. }
            | CollectionError::Protocol(error) => {
                transport_failure(error, DiagnosticSessionFailure::TransportFailure)
            }
            CollectionError::InvalidRange { .. } => DiagnosticSessionFailure::InvalidResponse,
            CollectionError::ProtocolChanged => DiagnosticSessionFailure::InventoryProtocolChanged,
        },
        NativeReadError::Scaling(error) => match error {
            ScalingError::NoSupportedMeasurement(_) | ScalingError::UnsupportedPid(_) => {
                DiagnosticSessionFailure::UnsupportedMeasurement
            }
            ScalingError::NegativeMafConfiguration { ecu, code }
            | ScalingError::NegativeMeasurement { ecu, code } => {
                DiagnosticSessionFailure::NegativeResponse {
                    source: ecu.into(),
                    code,
                }
            }
            ScalingError::UnexpectedMeasurement(ecu)
            | ScalingError::UnexpectedConfiguration(ecu) => {
                DiagnosticSessionFailure::UnexpectedSource(ecu.into())
            }
            ScalingError::MissingConfiguration(_)
            | ScalingError::MissingMeasurement(_)
            | ScalingError::UnknownConfigurationSupport(_) => {
                DiagnosticSessionFailure::UnresolvedLiveScale
            }
            ScalingError::Maxima(_)
            | ScalingError::ConfigurationTransport(_)
            | ScalingError::MeasurementTransport(_)
            | ScalingError::InvalidMafConfiguration(_)
            | ScalingError::ReservedMafConfiguration(_)
            | ScalingError::MixedIdentifierWidths
            | ScalingError::InvalidMeasurement(_) => DiagnosticSessionFailure::InvalidResponse,
        },
        NativeReadError::Transport(AdapterError::NoData) | NativeReadError::NoDtcData => {
            DiagnosticSessionFailure::NoData
        }
        NativeReadError::Transport(AdapterError::InvalidResponse) => {
            DiagnosticSessionFailure::InvalidResponse
        }
        NativeReadError::Transport(error) => {
            transport_failure(error, DiagnosticSessionFailure::TransportFailure)
        }
        NativeReadError::Frame(FrameError::UnsupportedProbe) => {
            DiagnosticSessionFailure::UnsupportedProtocol
        }
        NativeReadError::Frame(FrameError::UnsupportedParameter) => {
            DiagnosticSessionFailure::UnresolvedLiveScale
        }
        NativeReadError::Frame(FrameError::InvalidReply(_)) => {
            DiagnosticSessionFailure::InvalidResponse
        }
        NativeReadError::Frame(FrameError::UnexpectedSource(source))
        | NativeReadError::UnexpectedSource(source) => {
            DiagnosticSessionFailure::UnexpectedSource(source)
        }
        NativeReadError::Dtc(error) => dtc_failure(error),
        NativeReadError::LegacyDtc(error) => dtc_failure(error),
        NativeReadError::Live(error) => match error {
            LiveReadError::NotReportedSupported => DiagnosticSessionFailure::UnsupportedMeasurement,
            LiveReadError::NoData => DiagnosticSessionFailure::NoData,
            LiveReadError::Framing(_) | LiveReadError::LegacyFraming => {
                DiagnosticSessionFailure::InvalidResponse
            }
            LiveReadError::UnexpectedSource(source) => {
                DiagnosticSessionFailure::UnexpectedSource(source)
            }
            LiveReadError::MultipleResponses {
                pid,
                refusals,
                positives,
            } => DiagnosticSessionFailure::MultipleMode01Responses {
                pid: pid.number(),
                refusals: refusals.into(),
                positives: positives.into(),
            },
            LiveReadError::NegativeResponse { source_ecu, code } => {
                DiagnosticSessionFailure::NegativeResponse {
                    source: source_ecu,
                    code,
                }
            }
            LiveReadError::InvalidPayload(source) => {
                DiagnosticSessionFailure::InvalidPayload(source)
            }
        },
        NativeReadError::Vin(error) => {
            use crate::vin_transaction::VinTransactionError;
            match error {
                VinTransactionError::Refusals {
                    request,
                    replies,
                    positives,
                } => DiagnosticSessionFailure::VinRefusals {
                    request,
                    replies: replies.into(),
                    positives: positives.into(),
                },
                VinTransactionError::InvalidMessage(ecu) => {
                    DiagnosticSessionFailure::InvalidPayload(ecu)
                }
                VinTransactionError::Framing(_) => DiagnosticSessionFailure::InvalidResponse,
                VinTransactionError::UnexpectedSource(source) => {
                    DiagnosticSessionFailure::UnexpectedSource(source)
                }
                VinTransactionError::NegativeResponse { ecu, code } => {
                    DiagnosticSessionFailure::NegativeResponse { source: ecu, code }
                }
                VinTransactionError::UnexpectedHeader { ecu, .. }
                | VinTransactionError::InvalidLength { ecu, .. }
                | VinTransactionError::UnexpectedRecord { ecu, .. }
                | VinTransactionError::InvalidCharacter { ecu, .. } => {
                    DiagnosticSessionFailure::InvalidPayload(ecu)
                }
            }
        }
        NativeReadError::Readiness(error) => readiness_failure(error),
        NativeReadError::LegacyReadiness(error) => readiness_failure(error),
    }
}

fn readiness_failure<S: Into<EcuSource>>(
    error: ReadinessDecodeError<S>,
) -> DiagnosticSessionFailure {
    match error {
        ReadinessDecodeError::Transport(_) => DiagnosticSessionFailure::TransportFailure,
        ReadinessDecodeError::MultipleResponses {
            refusals,
            positives,
        } => DiagnosticSessionFailure::MultipleMode01Responses {
            pid: 0x01,
            refusals: refusals
                .into_iter()
                .map(|(ecu, code)| (ecu.into(), code))
                .collect(),
            positives: positives.into(),
        },
        ReadinessDecodeError::NegativeResponse { ecu, code } => {
            DiagnosticSessionFailure::NegativeResponse {
                source: ecu.into(),
                code,
            }
        }
        ReadinessDecodeError::UnexpectedService { ecu, actual } => {
            DiagnosticSessionFailure::UnexpectedService {
                source: ecu.into(),
                expected: 0x41,
                actual,
            }
        }
        ReadinessDecodeError::InvalidNegativeResponse { ecu }
        | ReadinessDecodeError::UnexpectedPid { ecu, .. }
        | ReadinessDecodeError::InvalidLength { ecu, .. } => {
            DiagnosticSessionFailure::InvalidPayload(ecu.into())
        }
        ReadinessDecodeError::DuplicateEcu(source) => {
            DiagnosticSessionFailure::InvalidPayload(source)
        }
    }
}

fn submit_failure(error: SubmitError) -> DiagnosticSessionFailure {
    match error {
        SubmitError::Busy => DiagnosticSessionFailure::WorkerBusy,
        SubmitError::Unavailable => DiagnosticSessionFailure::WorkerUnavailable,
        SubmitError::Exhausted => DiagnosticSessionFailure::RequestLimitReached,
        SubmitError::TimedOut => DiagnosticSessionFailure::TimedOut,
    }
}

fn dtc_failure<S: Into<EcuSource>>(error: DtcTransactionError<S>) -> DiagnosticSessionFailure {
    match error {
        DtcTransactionError::Transport(_) => DiagnosticSessionFailure::TransportFailure,
        DtcTransactionError::MultipleResponses {
            service,
            refusals,
            positives,
        } => DiagnosticSessionFailure::MultipleDtcResponses {
            service,
            positives: positives.into_iter().map(Into::into).collect(),
            refusals: refusals
                .into_iter()
                .map(|(ecu, code)| (ecu.into(), code))
                .collect(),
        },
        DtcTransactionError::UnexpectedService {
            ecu,
            expected,
            actual,
        } => DiagnosticSessionFailure::UnexpectedService {
            source: ecu.into(),
            expected,
            actual,
        },
        DtcTransactionError::Payload {
            ecu,
            source: crate::diagnostics::DtcPayloadError::CountMismatch,
        } => DiagnosticSessionFailure::DtcCountMismatch(ecu.into()),
        DtcTransactionError::Payload { ecu, .. } => {
            DiagnosticSessionFailure::InvalidPayload(ecu.into())
        }
        DtcTransactionError::NegativeResponse { ecu, service, code } => {
            DiagnosticSessionFailure::DtcNegativeResponse {
                source: ecu.into(),
                service,
                code,
            }
        }
    }
}

impl Default for DiagnosticSession {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    mod freeze_frame;
    mod recording;

    use super::*;
    use crate::isotp::CanId;
    use crate::live_data::{
        ConfiguredLiveRead, EcuLiveReading, LiveRead, LiveScaleEvidence, LiveScaleEvidenceKind,
    };
    use crate::pid_support::{EcuSource, PidSupport};
    use crate::protocol::ProtocolSelection;
    use crate::scalar::{Scalar, Unit};
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::num::NonZeroU32;
    use std::rc::Rc;

    #[derive(Default)]
    struct FakeState {
        next_sequence: u64,
        pending: Option<u64>,
        requests: Vec<(u64, DiagnosticRequest)>,
        completions: VecDeque<DiagnosticCompletion>,
        record_requested: bool,
        recorded: Option<crate::replay::RecordedRead>,
        shutdown_requested: bool,
        shutdown_complete: bool,
        next_submit_error: Option<SubmitError>,
        next_poll_error: Option<SubmitError>,
    }

    struct FakeWorker(Rc<RefCell<FakeState>>);

    impl DiagnosticWorkerClient for FakeWorker {
        fn submit(&mut self, request: DiagnosticRequest, record: bool) -> Result<u64, SubmitError> {
            let mut state = self.0.borrow_mut();
            if let Some(error) = state.next_submit_error.take() {
                return Err(error);
            }
            if state.pending.is_some() {
                return Err(SubmitError::Busy);
            }
            let sequence = state
                .next_sequence
                .checked_add(1)
                .ok_or(SubmitError::Exhausted)?;
            state.next_sequence = sequence;
            state.pending = Some(sequence);
            state.record_requested = record;
            state.requests.push((sequence, request));
            Ok(sequence)
        }

        fn poll(&mut self) -> Result<Option<DiagnosticDelivery>, SubmitError> {
            let mut state = self.0.borrow_mut();
            if let Some(error) = state.next_poll_error.take() {
                return Err(error);
            }
            let completion = state.completions.pop_front();
            if completion.is_some() {
                state.pending = None;
            }
            Ok(completion.map(|completion| DiagnosticDelivery {
                completion,
                recording: state.recorded.take(),
            }))
        }

        fn begin_shutdown(&mut self) {
            self.0.borrow_mut().shutdown_requested = true;
        }

        fn poll_shutdown(&mut self) -> io::Result<bool> {
            let mut state = self.0.borrow_mut();
            if state.shutdown_complete {
                state.pending = None;
                state.completions.clear();
                state.recorded = None;
            }
            Ok(state.shutdown_complete)
        }
    }

    fn session_with_fake() -> (DiagnosticSession, Rc<RefCell<FakeState>>) {
        let state = Rc::new(RefCell::new(FakeState::default()));
        let factory_state = Rc::clone(&state);
        let session = DiagnosticSession::with_factory(move || {
            Ok(Box::new(FakeWorker(Rc::clone(&factory_state))))
        });
        (session, state)
    }

    fn target() -> ConnectionTarget {
        target_for(6)
    }

    fn target_for(protocol: u8) -> ConnectionTarget {
        let inventory = crate::adapter_discovery::discover_with(|| {
            Ok(vec![serialport::SerialPortInfo {
                port_name: "fixture-port".into(),
                port_type: serialport::SerialPortType::Unknown,
            }])
        })
        .expect("synthetic inventory");
        let baud = NonZeroU32::new(38_400).expect("nonzero fixture baud");
        let protocol = ProtocolSelection::try_from(protocol).expect("protocol fixture");
        inventory
            .select("fixture-port", baud, protocol)
            .expect("synthetic target")
    }

    fn complete(state: &Rc<RefCell<FakeState>>, sequence: u64, result: DiagnosticResult) {
        let now = Instant::now();
        state
            .borrow_mut()
            .completions
            .push_back(DiagnosticCompletion {
                sequence,
                started: now,
                finished: now,
                result,
            });
    }

    fn last_sequence(state: &Rc<RefCell<FakeState>>) -> u64 {
        state
            .borrow()
            .requests
            .last()
            .map(|(sequence, _)| *sequence)
            .expect("request exists")
    }

    fn can_snapshot() -> CapabilitySnapshot {
        CapabilitySnapshot::from_offline_automatic_probe("A6", "7E8 06 41 00 00 18 00 00")
            .expect("valid synthetic CAN capability evidence")
    }

    fn readiness_snapshot() -> CapabilitySnapshot {
        CapabilitySnapshot::from_offline_automatic_probe("A6", "7E8 06 41 00 80 18 00 00")
            .expect("valid synthetic CAN readiness capability evidence")
    }

    fn readiness_read() -> ReadinessRead {
        let replies =
            crate::readiness::decode_can_readiness_transaction("7E8 06 41 01 00 01 01 00")
                .expect("valid readiness fixture");
        ReadinessRead {
            status: crate::readiness::ReadinessReadStatus::Observed,
            replies,
            missing_sources: Vec::new(),
            unsupported_sources: Vec::new(),
        }
    }

    fn vin_read() -> VinRead {
        let mut payload = vec![0x49, 0x02, 0x01];
        payload.extend([b'A'; 17]);
        let raw = format!(
            "7E8 10 14 {}\r7E8 21 {}\r7E8 22 {}",
            payload[..6]
                .iter()
                .map(|byte| format!("{byte:02X}"))
                .collect::<Vec<_>>()
                .join(" "),
            payload[6..13]
                .iter()
                .map(|byte| format!("{byte:02X}"))
                .collect::<Vec<_>>()
                .join(" "),
            payload[13..]
                .iter()
                .map(|byte| format!("{byte:02X}"))
                .collect::<Vec<_>>()
                .join(" "),
        );
        crate::vin_transaction::decode_elm_vin_transaction(&raw, &[EcuSource::Can11(0x7E8)])
            .expect("synthetic VIN read")
    }

    fn rpm_read() -> LiveRead {
        LiveRead {
            pid: LivePid::EngineSpeed,
            readings: vec![EcuLiveReading {
                source: EcuSource::Can11(0x7E8),
                value: Scalar::new(0.0, Unit::RPM, None),
                payload: vec![0x41, 0x0C, 0, 0],
            }],
            missing_sources: Vec::new(),
        }
    }

    fn speed_read() -> LiveRead {
        LiveRead {
            pid: LivePid::VehicleSpeed,
            readings: vec![EcuLiveReading {
                source: EcuSource::Can11(0x7E8),
                value: Scalar::new(0.0, Unit::KilometersPerHour, None),
                payload: vec![0x41, 0x0D, 0],
            }],
            missing_sources: Vec::new(),
        }
    }

    fn configured_read(pid: LivePid) -> ConfiguredLiveRead {
        let source = EcuSource::Can11(0x7E8);
        let (value, unit, configuration_pid, configuration, payload) = match pid {
            LivePid::ManifoldAbsolutePressure => (
                100.0,
                Unit::KiloPascal,
                0x4F,
                [0, 0, 0, 10],
                vec![0x41, 0x0B, 255],
            ),
            LivePid::MassAirFlow => (
                10.0,
                Unit::GramsPerSecond,
                0x50,
                [10, 0, 0, 0],
                vec![0x41, 0x10, 0x19, 0x9A],
            ),
            _ => panic!("expected scale-sensitive live PID"),
        };
        ConfiguredLiveRead::new(
            LiveRead {
                pid,
                readings: vec![EcuLiveReading {
                    source,
                    value: Scalar::new(value, unit, None),
                    payload,
                }],
                missing_sources: Vec::new(),
            },
            vec![LiveScaleEvidence {
                source,
                configuration_pid,
                evidence: LiveScaleEvidenceKind::ExplicitConfiguration(configuration),
            }],
        )
    }

    fn complete_connect(session: &mut DiagnosticSession, state: &Rc<RefCell<FakeState>>) {
        let sequence = last_sequence(state);
        complete(state, sequence, DiagnosticResult::Connect(Ok(())));
        assert!(session.poll());
    }

    fn complete_probe(session: &mut DiagnosticSession, state: &Rc<RefCell<FakeState>>) {
        let sequence = last_sequence(state);
        complete(state, sequence, DiagnosticResult::Probe(Ok(can_snapshot())));
        assert!(session.poll());
    }

    #[test]
    fn legacy_live_history_never_joins_identical_addresses_from_different_protocols() {
        let (mut session, state) = session_with_fake();
        session.connect(target_for(0)).unwrap();
        complete_connect(&mut session, &state);
        let pid = LivePid::VehicleSpeed;
        let probe = |session: &mut DiagnosticSession, report: &str| {
            session.probe().unwrap();
            let snapshot = CapabilitySnapshot::from_offline_automatic_probe(
                report,
                "86 F1 10 41 00 00 18 00 00 E0",
            )
            .unwrap();
            complete(
                &state,
                last_sequence(&state),
                DiagnosticResult::Probe(Ok(snapshot)),
            );
            assert!(session.poll());
        };
        let read_speed = |session: &mut DiagnosticSession| {
            session.read_live(pid).unwrap();
            let mut observed = speed_read();
            observed.readings[0].source = EcuSource::Legacy(0x10);
            complete(
                &state,
                last_sequence(&state),
                DiagnosticResult::Live(Ok(observed)),
            );
            assert!(session.poll());
        };
        probe(&mut session, "A4");
        read_speed(&mut session);
        probe(&mut session, "A4");
        assert_eq!(session.live_history().series_for(pid).count(), 1);
        probe(&mut session, "A5");
        assert!(session.live_history().series_for(pid).next().is_none());
        assert!(session.can_read_live(pid));
        read_speed(&mut session);
        assert_eq!(session.live_history().series_for(pid).count(), 1);
        session.collect_pid_inventory().unwrap();
        complete(&state, last_sequence(&state), inventory_result(true));
        assert!(session.poll());
        assert!(session.pid_inventory().is_some());
        assert!(session.live_history().series_for(pid).next().is_none());
        assert!(!session.has_current_probe());
    }

    #[test]
    fn legacy_vin_requires_an_explicit_action_and_consumes_one_probe() {
        let (mut session, state) = session_with_fake();
        session.connect(target_for(0)).unwrap();
        complete_connect(&mut session, &state);
        assert!(session.read_vin().is_err());
        session.probe().unwrap();
        let snapshot =
            CapabilitySnapshot::from_offline_automatic_probe("A3", "48 6B 10 41 00 80 00 00 00 84")
                .unwrap();
        complete(
            &state,
            last_sequence(&state),
            DiagnosticResult::Probe(Ok(snapshot)),
        );
        assert!(session.poll());
        assert_eq!(state.borrow().requests.len(), 2);
        assert!(session.can_read_vin());
        assert_eq!(session.read_vin(), Ok(()));
        assert!(matches!(
            state.borrow().requests[2].1,
            DiagnosticRequest::ReadVin
        ));
        assert!(!session.can_read_vin());
        assert!(session.read_vin().is_err());
        assert_eq!(state.borrow().requests.len(), 3);
    }

    #[test]
    fn legacy_dtcs_require_explicit_supported_service_and_never_repeat() {
        for service in [DtcService::Confirmed, DtcService::Pending] {
            let (mut session, state) = session_with_fake();
            session.connect(target_for(0)).unwrap();
            complete_connect(&mut session, &state);
            assert!(session.read_dtcs(service).is_err());
            session.probe().unwrap();
            let snapshot = CapabilitySnapshot::from_offline_automatic_probe(
                "A3",
                "48 6B 10 41 00 80 00 00 00 84",
            )
            .unwrap();
            complete(
                &state,
                last_sequence(&state),
                DiagnosticResult::Probe(Ok(snapshot)),
            );
            assert!(session.poll());
            assert_eq!(
                session.read_dtcs(DtcService::Permanent),
                Err(DiagnosticSessionError::UnsupportedProtocol)
            );
            assert_eq!(state.borrow().requests.len(), 2);
            assert_eq!(session.read_dtcs(service), Ok(()), "{service:?}");
            assert!(
                matches!(state.borrow().requests[2].1, DiagnosticRequest::ReadDtcs(actual) if actual == service)
            );
            assert!(session.read_dtcs(service).is_err());
            assert_eq!(state.borrow().requests.len(), 3);
        }
    }

    #[test]
    fn legacy_readiness_requires_a_fresh_announced_pid_before_dispatch() {
        for (report, raw) in [
            ("A1", "41 6B 10 41 00 80 00 00 00 A9"),
            ("A2", "48 6B 10 41 00 80 00 00 00 C3"),
            ("A3", "48 6B 10 41 00 80 00 00 00 84"),
            ("A4", "86 F1 10 41 00 80 00 00 00 48"),
            ("A5", "86 F1 10 41 00 80 00 00 00 48"),
        ] {
            let (mut session, state) = session_with_fake();
            session.connect(target_for(0)).unwrap();
            complete_connect(&mut session, &state);
            assert!(!session.can_read_readiness());
            session.probe().unwrap();
            let snapshot = CapabilitySnapshot::from_offline_automatic_probe(report, raw).unwrap();
            complete(
                &state,
                last_sequence(&state),
                DiagnosticResult::Probe(Ok(snapshot)),
            );
            assert!(session.poll());
            assert!(session.can_read_readiness(), "{report}");
            assert_eq!(session.notice(), DiagnosticSessionNotice::ProbeComplete);
            assert!(!session.can_read_dtcs());
            assert!(session.can_read_vin());
            assert!(!session.can_read_custom_pid());
            assert_eq!(state.borrow().requests.len(), 2);
            session.read_readiness().unwrap();
            assert!(matches!(
                state.borrow().requests[2].1,
                DiagnosticRequest::ReadReadiness
            ));
            assert!(!session.can_read_readiness());
            let mut observed = readiness_read();
            observed.replies[0].source = EcuSource::Legacy(0x10);
            complete(
                &state,
                last_sequence(&state),
                DiagnosticResult::Readiness(Ok(observed.clone())),
            );
            assert!(session.poll());
            assert_eq!(session.readiness_read(), Some(&observed));
            assert!(session.readiness_observed_at().is_some());
            assert!(session.read_readiness().is_err());
            assert_eq!(state.borrow().requests.len(), 3);
            session.probe().unwrap();
            assert!(session.readiness_read().is_none());
            assert!(session.readiness_observed_at().is_none());
        }
    }

    #[test]
    fn legacy_live_requires_fresh_evidence_and_preserves_a_real_zero() {
        for (report, raw) in [
            ("A1", "41 6B 10 41 00 00 18 00 00 88"),
            ("A2", "48 6B 10 41 00 00 18 00 00 E2"),
            ("A3", "48 6B 10 41 00 00 18 00 00 1C"),
            ("A4", "86 F1 10 41 00 00 18 00 00 E0"),
            ("A5", "86 F1 10 41 00 00 18 00 00 E0"),
        ] {
            let (mut session, state) = session_with_fake();
            session.connect(target_for(0)).unwrap();
            complete_connect(&mut session, &state);
            session.probe().unwrap();
            let snapshot = CapabilitySnapshot::from_offline_automatic_probe(report, raw).unwrap();
            complete(
                &state,
                last_sequence(&state),
                DiagnosticResult::Probe(Ok(snapshot)),
            );
            assert!(session.poll());
            let pid = LivePid::VehicleSpeed;
            assert_eq!(session.notice(), DiagnosticSessionNotice::ProbeComplete);
            assert!(session.can_read_live(pid), "{report}");
            assert!(session.can_read_live(LivePid::EngineSpeed));
            assert!(!session.can_read_dtcs());
            assert!(session.can_read_vin());
            assert!(!session.can_read_custom_pid());
            assert_eq!(
                session.read_live(LivePid::EngineLoad),
                Err(DiagnosticSessionError::UnsupportedMeasurement)
            );
            assert_eq!(
                session.read_live(LivePid::MassAirFlow),
                Err(DiagnosticSessionError::UnsupportedMeasurement)
            );
            assert_eq!(state.borrow().requests.len(), 2);
            session.read_live(pid).unwrap();
            assert!(!session.can_read_live(pid));
            assert!(matches!(
                state.borrow().requests[2].1,
                DiagnosticRequest::ReadLive(LivePid::VehicleSpeed)
            ));
            let mut observed = speed_read();
            observed.readings[0].source = EcuSource::Legacy(0x10);
            complete(
                &state,
                last_sequence(&state),
                DiagnosticResult::Live(Ok(observed)),
            );
            assert!(session.poll());
            let sample = &session.live_read().unwrap().readings[0];
            assert_eq!(sample.source, EcuSource::Legacy(0x10));
            assert_eq!(sample.value.value, 0.0);
            assert!(session.live_observed_at().is_some());
            assert_eq!(
                session
                    .live_history()
                    .series_for(pid)
                    .next()
                    .unwrap()
                    .samples()
                    .count(),
                1
            );
            assert_eq!(
                session.read_live(pid),
                Err(DiagnosticSessionError::CapabilityProbeRequired)
            );
            session.disconnect().unwrap();
            assert!(session.live_read().is_none());
            assert!(session.live_history().series_for(pid).next().is_none());
            assert!(!session.can_read_live(pid));
        }
    }

    #[test]
    fn reads_require_explicit_connection_and_fresh_capability_evidence() {
        let (mut session, state) = session_with_fake();
        assert_eq!(
            session.read_live(LivePid::EngineSpeed),
            Err(DiagnosticSessionError::InvalidState)
        );
        session.connect(target()).expect("connect request");
        assert!(matches!(
            &state.borrow().requests[0].1,
            DiagnosticRequest::Connect(_)
        ));
        complete_connect(&mut session, &state);
        assert_eq!(
            session.notice(),
            DiagnosticSessionNotice::ConnectedNeedsProbe
        );
        assert_eq!(
            session.read_live(LivePid::EngineSpeed),
            Err(DiagnosticSessionError::MissingCapabilitySnapshot)
        );
        session.probe().expect("explicit capability probe");
        assert!(matches!(
            &state.borrow().requests[1].1,
            DiagnosticRequest::Probe
        ));
        complete_probe(&mut session, &state);
        assert!(session.capabilities_observed_at().is_some());
        assert!(session.can_read_live(LivePid::EngineSpeed));
        assert!(!session.can_read_live(LivePid::EngineLoad));
        assert_eq!(
            session.read_live(LivePid::EngineLoad),
            Err(DiagnosticSessionError::UnsupportedMeasurement)
        );
        session
            .read_live(LivePid::EngineSpeed)
            .expect("supported read request");
        assert!(session.capabilities().is_some());
        assert!(matches!(
            &state.borrow().requests[2].1,
            DiagnosticRequest::ReadLive(LivePid::EngineSpeed)
        ));
        let sequence = last_sequence(&state);
        complete(&state, sequence, DiagnosticResult::Live(Ok(rpm_read())));
        assert!(session.poll());
        assert_eq!(session.phase(), DiagnosticSessionPhase::Connected);
        assert!(session.live_read().is_some());
        assert!(session.live_observed_at().is_some());
        assert_eq!(
            session
                .live_history()
                .series_for(LivePid::EngineSpeed)
                .next()
                .map(|series| series.samples().count()),
            Some(1)
        );
        assert!(session.capabilities().is_some());
        assert!(session.capabilities_observed_at().is_some());
        assert!(session.can_probe());
        assert!(!session.can_read_live(LivePid::EngineSpeed));
        assert!(!session.can_read_dtcs());
        assert_eq!(
            session.read_live(LivePid::VehicleSpeed),
            Err(DiagnosticSessionError::CapabilityProbeRequired)
        );
        session.probe().expect("fresh explicit capability probe");
        complete_probe(&mut session, &state);
        assert!(session.can_read_live(LivePid::VehicleSpeed));
        assert_eq!(
            session
                .live_history()
                .series_for(LivePid::EngineSpeed)
                .next()
                .map(|series| series.samples().count()),
            Some(1),
            "re-probe retains aged trend samples in this connection"
        );
        session
            .read_live(LivePid::VehicleSpeed)
            .expect("second explicitly selected measurement");
        assert!(session.live_read().is_none());
        assert!(session.live_observed_at().is_none());
        assert_eq!(
            session
                .live_history()
                .series_for(LivePid::EngineSpeed)
                .next()
                .map(|series| series.samples().count()),
            Some(1),
            "a new one-shot read keeps earlier trend samples"
        );
        assert!(session.capabilities().is_some());
        assert!(session.capabilities_observed_at().is_some());
        assert!(matches!(
            &state.borrow().requests[3].1,
            DiagnosticRequest::Probe
        ));
        assert!(matches!(
            &state.borrow().requests[4].1,
            DiagnosticRequest::ReadLive(LivePid::VehicleSpeed)
        ));
        let sequence = last_sequence(&state);
        complete(&state, sequence, DiagnosticResult::Live(Ok(speed_read())));
        assert!(session.poll());
        assert_eq!(
            session
                .live_history()
                .series_for(LivePid::VehicleSpeed)
                .next()
                .and_then(|series| series.samples().next())
                .map(|sample| sample.value),
            Some(0.0),
            "a real zero is retained in history"
        );
        assert_eq!(
            session
                .live_history()
                .series_for(LivePid::EngineSpeed)
                .count(),
            1
        );

        session.probe().expect("explicit re-probe");
        assert_eq!(
            session
                .live_history()
                .series_for(LivePid::EngineSpeed)
                .count(),
            1,
            "an explicit re-probe retains history within this connection"
        );
    }

    #[test]
    fn added_live_pids_are_capability_gated_through_session_worker_and_history() {
        let (mut session, state) = session_with_fake();
        session.connect(target()).expect("connect request");
        complete_connect(&mut session, &state);
        session.probe().expect("explicit capability probe");

        let snapshot =
            CapabilitySnapshot::from_offline_automatic_probe("A6", "7E8 06 41 00 00 23 80 00")
                .expect("only the four added PIDs are advertised");
        let sequence = last_sequence(&state);
        complete(&state, sequence, DiagnosticResult::Probe(Ok(snapshot)));
        assert!(session.poll());

        assert!(!session.can_read_live(LivePid::EngineSpeed));
        assert_eq!(
            session.read_live(LivePid::EngineSpeed),
            Err(DiagnosticSessionError::UnsupportedMeasurement)
        );

        for (pid, value, unit, payload) in [
            (
                LivePid::IntakeAirTemperature,
                24.0,
                Unit::Celsius,
                vec![0x41, 0x0F, 0x40],
            ),
            (
                LivePid::ThrottlePosition,
                50.196_08,
                Unit::Percent,
                vec![0x41, 0x11, 0x80],
            ),
        ] {
            if !session.can_read_live(pid) {
                session.probe().expect("explicit refreshed probe");
                let snapshot = CapabilitySnapshot::from_offline_automatic_probe(
                    "A6",
                    "7E8 06 41 00 00 23 80 00",
                )
                .unwrap();
                complete(
                    &state,
                    last_sequence(&state),
                    DiagnosticResult::Probe(Ok(snapshot)),
                );
                assert!(session.poll());
            }
            assert!(session.can_read_live(pid));
            session.read_live(pid).expect("supported read request");
            assert!(matches!(
                state.borrow().requests.last().map(|(_, request)| request),
                Some(DiagnosticRequest::ReadLive(requested)) if *requested == pid
            ));

            let sequence = last_sequence(&state);
            let read = LiveRead {
                pid,
                readings: vec![EcuLiveReading {
                    source: EcuSource::Can11(0x7E8),
                    value: Scalar::new(value, unit, None),
                    payload,
                }],
                missing_sources: Vec::new(),
            };
            complete(&state, sequence, DiagnosticResult::Live(Ok(read)));
            assert!(session.poll());
            assert_eq!(session.live_read().map(|read| read.pid), Some(pid));
            assert_eq!(
                session
                    .live_history()
                    .series_for(pid)
                    .next()
                    .and_then(|series| series.samples().next())
                    .map(|sample| sample.unit),
                Some(unit)
            );
        }

        session.probe().expect("explicit refreshed probe");
        let snapshot =
            CapabilitySnapshot::from_offline_automatic_probe("A6", "7E8 06 41 00 00 23 80 00")
                .unwrap();
        complete(
            &state,
            last_sequence(&state),
            DiagnosticResult::Probe(Ok(snapshot)),
        );
        assert!(session.poll());
        for pid in [LivePid::ManifoldAbsolutePressure, LivePid::MassAirFlow] {
            assert!(session.can_read_live(pid));
            session.read_live(pid).expect("explicit configured read");
            assert!(matches!(
                state.borrow().requests.last().map(|(_, request)| request),
                Some(DiagnosticRequest::ReadConfiguredLive(requested)) if *requested == pid
            ));
            assert!(session.live_read().is_none());
            assert!(session.live_observed_at().is_none());
            assert!(session.live_history().series_for(pid).next().is_none());

            complete(
                &state,
                last_sequence(&state),
                DiagnosticResult::ConfiguredLive(Ok(configured_read(pid))),
            );
            assert!(session.poll());
            assert_eq!(session.live_read().map(|read| read.pid), Some(pid));
            assert_eq!(
                session
                    .configured_live_read()
                    .map(|read| read.evidence().len()),
                Some(1)
            );
            assert_eq!(
                session
                    .live_history()
                    .series_for(pid)
                    .next()
                    .and_then(|series| series.samples().next())
                    .map(|sample| sample.unit),
                Some(if pid == LivePid::ManifoldAbsolutePressure {
                    Unit::KiloPascal
                } else {
                    Unit::GramsPerSecond
                })
            );
            if pid == LivePid::ManifoldAbsolutePressure {
                session
                    .probe()
                    .expect("fresh configured capability evidence");
                let snapshot = CapabilitySnapshot::from_offline_automatic_probe(
                    "A6",
                    "7E8 06 41 00 00 23 80 00",
                )
                .expect("both scale-sensitive readings are reported");
                complete(
                    &state,
                    last_sequence(&state),
                    DiagnosticResult::Probe(Ok(snapshot)),
                );
                assert!(session.poll());
            }
        }
    }

    #[test]
    fn configured_live_waits_for_same_operation_scale_evidence() {
        let (mut session, state) = session_with_fake();
        session.connect(target()).expect("connect request");
        complete_connect(&mut session, &state);
        session.probe().expect("explicit capability probe");

        let snapshot =
            CapabilitySnapshot::from_offline_automatic_probe("A6", "7E8 06 41 00 00 23 80 00")
                .expect("the ECU reports both readings, but no scale evidence");
        let sequence = last_sequence(&state);
        complete(&state, sequence, DiagnosticResult::Probe(Ok(snapshot)));
        assert!(session.poll());

        for pid in [LivePid::ManifoldAbsolutePressure, LivePid::MassAirFlow] {
            assert!(session.can_read_live(pid), "{pid:?} is reported supported");
            session
                .read_live(pid)
                .expect("dispatch explicit scale read");
            assert!(matches!(
                state.borrow().requests.last().map(|(_, request)| request),
                Some(DiagnosticRequest::ReadConfiguredLive(requested)) if *requested == pid
            ));
            assert!(session.live_read().is_none());
            assert!(session.live_history().series_for(pid).next().is_none());
            if pid == LivePid::ManifoldAbsolutePressure {
                complete(
                    &state,
                    last_sequence(&state),
                    DiagnosticResult::ConfiguredLive(Ok(configured_read(pid))),
                );
                assert!(session.poll());
                session
                    .probe()
                    .expect("refresh one-shot capability evidence");
                let snapshot = CapabilitySnapshot::from_offline_automatic_probe(
                    "A6",
                    "7E8 06 41 00 00 23 80 00",
                )
                .unwrap();
                complete(
                    &state,
                    last_sequence(&state),
                    DiagnosticResult::Probe(Ok(snapshot)),
                );
                assert!(session.poll());
            }
        }
    }

    #[test]
    fn diagnostic_export_tracks_the_read_and_rejects_replaced_or_empty_evidence() {
        use super::report::ReportKind;
        use crate::dtc_transaction::decode_elm_dtc_transaction;
        let (mut session, state) = session_with_fake();
        let kind = ReportKind::Dtcs;
        assert!(session.prepare_report(kind).is_none());
        session.connect(target()).unwrap();
        complete_connect(&mut session, &state);
        session.probe().unwrap();
        complete(
            &state,
            last_sequence(&state),
            DiagnosticResult::Probe(Ok(CapabilitySnapshot::from_offline_automatic_probe(
                "A6",
                "7E8 06 41 00 80 00 00 00\r7E9 06 41 00 80 00 00 00\r7EA 06 41 00 00 00 00 00",
            )
            .unwrap())),
        );
        assert!(session.poll());
        let service = DtcService::Permanent;
        session.read_dtcs(service).unwrap();
        assert!(session.prepare_report(kind).is_none());
        let replies =
            decode_elm_dtc_transaction("7E8 04 4A 01 03 00\r7E9 02 4A 00", service).unwrap();
        complete(
            &state,
            last_sequence(&state),
            DiagnosticResult::Dtcs(Ok(DtcRead::from_can(
                service,
                replies,
                vec![EcuSource::Can11(0x7EA)],
            ))),
        );
        assert!(session.poll());
        assert!(session.prepare_report(ReportKind::Readiness).is_none());
        let report = session.prepare_report(kind).unwrap();
        let data: serde_json::Value = serde_json::from_slice(report.json().unwrap()).unwrap();
        assert_eq!(data["format"], "obdium-diagnostic-observation");
        assert_eq!(data["version"], 1);
        assert!(data["requested_at_unix_ms"].is_u64());
        assert!(data["observation_age_ms"].is_u64());
        assert_eq!(
            data["observation"],
            serde_json::json!({
                "kind":"dtcs","service":"0A","category":"permanent",
                "replies":[
                    {"source":{"kind":"can11","identifier":0x7E8},"codes":["P0300"]},
                    {"source":{"kind":"can11","identifier":0x7E9},"codes":[]}
                ],
                "missing_sources":[{"kind":"can11","identifier":0x7EA}]
            })
        );
        assert_eq!(data.as_object().unwrap().len(), 5);
        assert_eq!(state.borrow().requests.len(), 3);
        session.probe().unwrap();
        assert!(report.json().is_none());
        complete_probe(&mut session, &state);
        session.read_dtcs(service).unwrap();
        complete(
            &state,
            last_sequence(&state),
            DiagnosticResult::Dtcs(Ok(DtcRead {
                service,
                replies: vec![],
                missing_sources: vec![EcuSource::Can11(0x7E8)],
            })),
        );
        assert!(session.poll());
        assert!(session.prepare_report(kind).is_none());
        assert!(report.json().is_none());
    }

    #[test]
    fn diagnostic_export_separates_readiness_sources_and_expires_on_disconnect() {
        use super::report::ReportKind;
        let (mut session, state) = session_with_fake();
        session.connect(target()).unwrap();
        complete_connect(&mut session, &state);
        session.probe().unwrap();
        let snapshot = CapabilitySnapshot::from_offline_automatic_probe(
            "A6",
            "7E8 06 41 00 80 00 00 00\r7E9 06 41 00 80 00 00 00\r7EA 06 41 00 00 00 00 00",
        )
        .unwrap();
        complete(
            &state,
            last_sequence(&state),
            DiagnosticResult::Probe(Ok(snapshot)),
        );
        assert!(session.poll());
        session.read_readiness().unwrap();
        let read = ReadinessRead {
            missing_sources: vec![EcuSource::Can11(0x7E9)],
            unsupported_sources: vec![EcuSource::Can11(0x7EA)],
            ..readiness_read()
        };
        complete(
            &state,
            last_sequence(&state),
            DiagnosticResult::Readiness(Ok(read)),
        );
        assert!(session.poll());
        let report = session.prepare_report(ReportKind::Readiness).unwrap();
        let data: serde_json::Value = serde_json::from_slice(report.json().unwrap()).unwrap();
        let observation = &data["observation"];
        assert_eq!(observation["kind"], "readiness");
        assert_eq!(observation["service"], "0101");
        assert_eq!(observation["replies"][0]["mil_on"], false);
        assert_eq!(observation["replies"][0]["reported_dtc_count"], 0);
        assert_eq!(
            observation["replies"][0]["monitors"]
                .as_array()
                .unwrap()
                .len(),
            11
        );
        assert_eq!(
            observation["replies"][0]["monitors"][2],
            serde_json::json!({"name":"Misfire","availability":"supported","completeness":"complete"})
        );
        assert_eq!(observation["missing_sources"][0]["identifier"], 0x7E9);
        assert_eq!(observation["unsupported_sources"][0]["identifier"], 0x7EA);
        assert_eq!(state.borrow().requests.len(), 3);
        session.disconnect().unwrap();
        assert!(report.json().is_none());
        assert!(session.prepare_report(ReportKind::Readiness).is_none());
    }

    #[test]
    fn legacy_dtcs_export_distinguishes_missing_sources_and_invalidates_on_mixed_failure() {
        use super::report::ReportKind;
        use crate::dtc_transaction::decode_legacy_dtc_replies;
        use crate::protocol::LegacyReply;
        let (mut session, state) = session_with_fake();
        session.connect(target_for(0)).unwrap();
        complete_connect(&mut session, &state);
        let service = DtcService::Pending;
        let request = |session: &mut DiagnosticSession| {
            session.probe().unwrap();
            let snapshot = CapabilitySnapshot::from_offline_automatic_probe(
                "A3",
                "48 6B 10 41 00 80 00 00 00 84\r48 6B 11 41 00 80 00 00 00 85",
            )
            .unwrap();
            complete(
                &state,
                last_sequence(&state),
                DiagnosticResult::Probe(Ok(snapshot)),
            );
            assert!(session.poll());
            session.read_dtcs(service).unwrap();
        };
        let observed = || LegacyReply {
            source: 0x10,
            payload: vec![0x47, 0x03, 0, 0, 0, 0, 0],
        };
        request(&mut session);
        complete(
            &state,
            last_sequence(&state),
            DiagnosticResult::Dtcs(Ok(DtcRead {
                service,
                replies: decode_legacy_dtc_replies(vec![observed()], service).unwrap(),
                missing_sources: vec![EcuSource::Legacy(0x11)],
            })),
        );
        assert!(session.poll());
        let report = session.prepare_report(ReportKind::Dtcs).unwrap();
        let data: serde_json::Value = serde_json::from_slice(report.json().unwrap()).unwrap();
        assert_eq!(
            data["observation"],
            serde_json::json!({
                "kind":"dtcs", "service":"07", "category":"pending",
                "replies":[{"source":{"kind":"legacy","identifier":16},"codes":["P0300"]}],
                "missing_sources":[{"kind":"legacy","identifier":17}]
            })
        );
        request(&mut session);
        let refusal = LegacyReply {
            source: 0x11,
            payload: vec![0x7F, 0x07, 0x78],
        };
        let error = decode_legacy_dtc_replies(vec![refusal, observed()], service).unwrap_err();
        complete(
            &state,
            last_sequence(&state),
            DiagnosticResult::Dtcs(Err(NativeReadError::LegacyDtc(error))),
        );
        assert!(session.poll());
        assert_eq!(
            session.failure(),
            Some(DiagnosticSessionFailure::MultipleDtcResponses {
                service: 7,
                refusals: [(EcuSource::Legacy(0x11), 0x78)].into(),
                positives: [EcuSource::Legacy(0x10)].into(),
            })
        );
        assert!(report.json().is_none());
        assert!(session.prepare_report(ReportKind::Dtcs).is_none());
    }

    #[test]
    fn dtc_read_is_user_triggered_and_preserves_service_in_the_result() {
        let (mut session, state) = session_with_fake();
        session.connect(target()).expect("connect request");
        complete_connect(&mut session, &state);
        session.probe().expect("explicit probe");
        complete_probe(&mut session, &state);
        session
            .read_dtcs(DtcService::Pending)
            .expect("explicit pending DTC request");
        assert!(matches!(
            &state.borrow().requests[2].1,
            DiagnosticRequest::ReadDtcs(DtcService::Pending)
        ));
        let sequence = last_sequence(&state);
        complete(
            &state,
            sequence,
            DiagnosticResult::Dtcs(Ok(DtcRead {
                service: DtcService::Pending,
                replies: Vec::new(),
                missing_sources: vec![EcuSource::Can11(0x7E8)],
            })),
        );
        assert!(session.poll());
        assert_eq!(
            session.dtc_read().map(|read| read.service),
            Some(DtcService::Pending)
        );
        assert!(session.dtc_observed_at().is_some());
        assert!(session.capabilities().is_some());
        assert!(session.capabilities_observed_at().is_some());
        assert!(session.can_probe());
        assert!(!session.can_read_dtcs());
        assert_eq!(
            session.read_dtcs(DtcService::Confirmed),
            Err(DiagnosticSessionError::CapabilityProbeRequired)
        );
    }

    #[test]
    fn failure_classification_distinguishes_no_data_timeout_and_negative_response() {
        for (error, expected) in [
            (AdapterError::NoData, DiagnosticSessionFailure::NoData),
            (
                AdapterError::InvalidResponse,
                DiagnosticSessionFailure::InvalidResponse,
            ),
            (
                AdapterError::ReplyPending,
                DiagnosticSessionFailure::ReplyPending,
            ),
            (
                AdapterError::NoPendingCommand,
                DiagnosticSessionFailure::NoPendingCommand,
            ),
            (
                AdapterError::SerialSetupTimeout,
                DiagnosticSessionFailure::SerialSetupTimeout,
            ),
            (
                AdapterError::CommandWriteTimeout,
                DiagnosticSessionFailure::CommandWriteTimeout,
            ),
            (
                AdapterError::ReplyIdleTimeout,
                DiagnosticSessionFailure::TimedOut,
            ),
            (
                AdapterError::ReplyDeadlineExceeded,
                DiagnosticSessionFailure::TimedOut,
            ),
            (
                AdapterError::AdapterReadWriteError(String::new()),
                DiagnosticSessionFailure::TransportFailure,
            ),
        ] {
            assert_eq!(read_failure(NativeReadError::Transport(error)), expected);
        }
        let source = EcuSource::Can11(0x7E8);
        assert_eq!(
            read_failure(NativeReadError::NoDtcData),
            DiagnosticSessionFailure::NoData
        );
        assert_eq!(
            read_failure(NativeReadError::UnresolvedLiveScale),
            DiagnosticSessionFailure::UnresolvedLiveScale
        );
        assert_eq!(
            read_failure(NativeReadError::Dtc(DtcTransactionError::Transport(
                crate::isotp::IsoTpError::NoFrames,
            ))),
            DiagnosticSessionFailure::TransportFailure
        );
        assert_eq!(
            read_failure(NativeReadError::Readiness(ReadinessDecodeError::Transport(
                crate::isotp::IsoTpError::NoFrames,
            ))),
            DiagnosticSessionFailure::TransportFailure
        );
        assert_eq!(
            read_failure(NativeReadError::Live(LiveReadError::NoData)),
            DiagnosticSessionFailure::NoData
        );
        assert_eq!(
            read_failure(NativeReadError::Live(LiveReadError::NegativeResponse {
                source_ecu: source,
                code: 0x11,
            })),
            DiagnosticSessionFailure::NegativeResponse { source, code: 0x11 }
        );
        assert_eq!(
            submit_failure(SubmitError::TimedOut),
            DiagnosticSessionFailure::TimedOut
        );
        assert_eq!(
            read_failure(NativeReadError::CustomPid(
                CustomPidReadError::NoExpectedSources
            )),
            DiagnosticSessionFailure::ProbeRequired
        );
        assert_eq!(
            read_failure(NativeReadError::CustomPid(
                CustomPidReadError::ResponsePending(source)
            )),
            DiagnosticSessionFailure::CustomPidPending(source)
        );
    }

    #[test]
    fn negative_response_failure_survives_fail_closed_cleanup() {
        let (mut session, state) = session_with_fake();
        session.connect(target()).expect("connect request");
        complete_connect(&mut session, &state);
        session.probe().expect("explicit capability probe");
        complete_probe(&mut session, &state);
        session
            .read_live(LivePid::EngineSpeed)
            .expect("explicit live read");

        let source = EcuSource::Can11(0x7E8);
        complete(
            &state,
            last_sequence(&state),
            DiagnosticResult::Live(Err(NativeReadError::Live(
                LiveReadError::NegativeResponse {
                    source_ecu: source,
                    code: 0x11,
                },
            ))),
        );
        assert!(session.poll());
        assert_eq!(session.phase(), DiagnosticSessionPhase::Disconnecting);
        assert_eq!(
            session.failure(),
            Some(DiagnosticSessionFailure::NegativeResponse { source, code: 0x11 })
        );
        assert!(session.live_read().is_none());
        assert!(matches!(
            &state.borrow().requests[3].1,
            DiagnosticRequest::Disconnect
        ));

        complete(
            &state,
            last_sequence(&state),
            DiagnosticResult::Disconnected,
        );
        assert!(session.poll());
        assert_eq!(session.phase(), DiagnosticSessionPhase::Disconnected);
        assert_eq!(
            session.failure(),
            Some(DiagnosticSessionFailure::NegativeResponse { source, code: 0x11 })
        );
    }

    #[test]
    fn cancel_or_close_during_cleanup_preserves_primary_negative_response() {
        for (cancel, close_window) in [(true, false), (true, true), (false, true)] {
            let (mut session, state) = session_with_fake();
            session.connect(target()).unwrap();
            complete_connect(&mut session, &state);
            session.probe().unwrap();
            complete_probe(&mut session, &state);
            session.read_live(LivePid::EngineSpeed).unwrap();
            let source = EcuSource::Can11(0x7E8);
            let failure = Some(DiagnosticSessionFailure::NegativeResponse { source, code: 0x11 });
            complete(
                &state,
                last_sequence(&state),
                DiagnosticResult::Live(Err(NativeReadError::Live(
                    LiveReadError::NegativeResponse {
                        source_ecu: source,
                        code: 0x11,
                    },
                ))),
            );
            assert!(session.poll());
            assert_eq!(session.phase(), DiagnosticSessionPhase::Disconnecting);
            assert_eq!(session.failure(), failure);
            let cleanup_sequence = last_sequence(&state);

            if cancel {
                assert!(session.can_cancel());
                session.cancel().unwrap();
            }
            if close_window {
                session.begin_shutdown();
            }
            assert_eq!(session.phase(), DiagnosticSessionPhase::Stopping);
            assert_eq!(session.failure(), failure);
            assert!(!session.can_connect());
            assert!(session.capabilities().is_none());
            assert!(session.live_read().is_none());
            assert!(state.borrow().shutdown_requested);

            complete(&state, cleanup_sequence, DiagnosticResult::Disconnected);
            assert!(!session.poll());
            assert_eq!(session.failure(), failure);
            state.borrow_mut().shutdown_complete = true;
            assert!(session.poll());
            assert_eq!(session.phase(), DiagnosticSessionPhase::Disconnected);
            assert_eq!(session.notice(), DiagnosticSessionNotice::OperationFailed);
            assert_eq!(session.failure(), failure);
            assert_eq!(session.can_connect(), !close_window);
        }
    }

    #[test]
    fn primary_negative_response_survives_cleanup_submit_failure() {
        for error in [
            SubmitError::Busy,
            SubmitError::Unavailable,
            SubmitError::TimedOut,
            SubmitError::Exhausted,
        ] {
            let (mut session, state) = session_with_fake();
            session.connect(target()).unwrap();
            complete_connect(&mut session, &state);
            session.probe().unwrap();
            complete_probe(&mut session, &state);
            session.read_live(LivePid::EngineSpeed).unwrap();
            let source = EcuSource::Can11(0x7E8);
            complete(
                &state,
                last_sequence(&state),
                DiagnosticResult::Live(Err(NativeReadError::Live(
                    LiveReadError::NegativeResponse {
                        source_ecu: source,
                        code: 0x11,
                    },
                ))),
            );
            state.borrow_mut().next_submit_error = Some(error);
            assert!(session.poll());
            assert_eq!(session.phase(), DiagnosticSessionPhase::Stopping);
            assert!(!session.can_connect());
            assert_eq!(
                session.failure(),
                Some(DiagnosticSessionFailure::NegativeResponse { source, code: 0x11 })
            );
            assert!(session.capabilities().is_none());
            assert!(session.live_read().is_none());
            assert!(session.dtc_read().is_none());
            assert_eq!(state.borrow().requests.len(), 3);
            assert!(state.borrow().shutdown_requested);
            assert!(!session.poll());
            state.borrow_mut().shutdown_complete = true;
            assert!(session.poll());
            assert_eq!(session.phase(), DiagnosticSessionPhase::Disconnected);
            assert_eq!(
                session.failure(),
                Some(DiagnosticSessionFailure::NegativeResponse { source, code: 0x11 })
            );
        }
    }

    #[test]
    fn primary_negative_response_survives_cleanup_poll_or_mismatch() {
        for poll_error in [true, false] {
            let (mut session, state) = session_with_fake();
            session.connect(target()).unwrap();
            complete_connect(&mut session, &state);
            session.probe().unwrap();
            complete_probe(&mut session, &state);
            session.read_live(LivePid::EngineSpeed).unwrap();
            let source = EcuSource::Can11(0x7E8);
            complete(
                &state,
                last_sequence(&state),
                DiagnosticResult::Live(Err(NativeReadError::Live(
                    LiveReadError::NegativeResponse {
                        source_ecu: source,
                        code: 0x11,
                    },
                ))),
            );
            assert!(session.poll());
            assert_eq!(session.phase(), DiagnosticSessionPhase::Disconnecting);
            if poll_error {
                state.borrow_mut().next_poll_error = Some(SubmitError::Unavailable);
            } else {
                complete(
                    &state,
                    last_sequence(&state),
                    DiagnosticResult::Live(Ok(rpm_read())),
                );
            }
            assert!(session.poll());
            assert_eq!(session.phase(), DiagnosticSessionPhase::Stopping);
            assert!(!session.can_connect());
            assert_eq!(
                session.failure(),
                Some(DiagnosticSessionFailure::NegativeResponse { source, code: 0x11 })
            );
            assert!(session.capabilities().is_none());
            assert!(session.live_read().is_none());
            assert!(session.dtc_read().is_none());
            assert_eq!(state.borrow().requests.len(), 4);
            assert!(state.borrow().shutdown_requested);
            assert!(!session.poll());
            state.borrow_mut().shutdown_complete = true;
            assert!(session.poll());
            assert_eq!(session.notice(), DiagnosticSessionNotice::WorkerUnavailable);
            assert_eq!(
                session.failure(),
                Some(DiagnosticSessionFailure::NegativeResponse { source, code: 0x11 })
            );
        }
    }

    #[test]
    fn legacy_readiness_retains_the_pending_ecu_through_disconnect() {
        let source = EcuSource::Legacy(0x10);
        let peer = EcuSource::Legacy(0x11);
        for (raw, pending, expected) in [
            (
                "48 6B 10 41 00 80 00 00 00 84",
                ReadinessDecodeError::NegativeResponse {
                    ecu: source,
                    code: 0x78,
                },
                DiagnosticSessionFailure::NegativeResponse { source, code: 0x78 },
            ),
            (
                "48 6B 10 41 00 80 00 00 00 84\r48 6B 11 41 00 80 00 00 00 85",
                ReadinessDecodeError::MultipleResponses {
                    refusals: vec![(source, 0x78)],
                    positives: vec![peer],
                },
                DiagnosticSessionFailure::MultipleMode01Responses {
                    pid: 1,
                    refusals: [(source, 0x78)].into(),
                    positives: [peer].into(),
                },
            ),
        ] {
            let (mut session, state) = session_with_fake();
            session.connect(target_for(0)).unwrap();
            complete_connect(&mut session, &state);
            session.probe().unwrap();
            let snapshot = CapabilitySnapshot::from_offline_automatic_probe("A3", raw).unwrap();
            complete(
                &state,
                last_sequence(&state),
                DiagnosticResult::Probe(Ok(snapshot)),
            );
            assert!(session.poll());
            session.read_readiness().unwrap();
            complete(
                &state,
                last_sequence(&state),
                DiagnosticResult::Readiness(Err(NativeReadError::LegacyReadiness(pending))),
            );
            assert!(session.poll());
            assert!(session.readiness_read().is_none());
            assert!(matches!(
                state.borrow().requests[3].1,
                DiagnosticRequest::Disconnect
            ));
            complete(
                &state,
                last_sequence(&state),
                DiagnosticResult::Disconnected,
            );
            assert!(session.poll());
            assert_eq!(session.phase(), DiagnosticSessionPhase::Disconnected);
            assert_eq!(session.failure(), Some(expected));
            assert_eq!(state.borrow().requests.len(), 4);
        }
    }

    #[test]
    fn readiness_negative_response_is_attributed_and_survives_cleanup() {
        let (mut session, state) = session_with_fake();
        session.connect(target()).expect("connect request");
        complete_connect(&mut session, &state);
        session.probe().expect("explicit capability probe");
        let probe_sequence = last_sequence(&state);
        complete(
            &state,
            probe_sequence,
            DiagnosticResult::Probe(Ok(readiness_snapshot())),
        );
        assert!(session.poll());
        session.read_readiness().expect("explicit readiness read");

        let source = EcuSource::Can11(0x7E8);
        complete(
            &state,
            last_sequence(&state),
            DiagnosticResult::Readiness(Err(NativeReadError::Readiness(
                ReadinessDecodeError::NegativeResponse {
                    ecu: CanId::Standard(0x7E8),
                    code: 0x12,
                },
            ))),
        );
        assert!(session.poll());
        assert_eq!(session.phase(), DiagnosticSessionPhase::Disconnecting);
        assert_eq!(
            session.failure(),
            Some(DiagnosticSessionFailure::NegativeResponse { source, code: 0x12 })
        );
        assert!(session.readiness_read().is_none());
        assert!(matches!(
            &state.borrow().requests[3].1,
            DiagnosticRequest::Disconnect
        ));

        complete(
            &state,
            last_sequence(&state),
            DiagnosticResult::Disconnected,
        );
        assert!(session.poll());
        assert_eq!(session.phase(), DiagnosticSessionPhase::Disconnected);
        assert_eq!(
            session.failure(),
            Some(DiagnosticSessionFailure::NegativeResponse { source, code: 0x12 })
        );
    }

    #[test]
    fn dtc_negative_response_preserves_ecu_service_and_code_without_retry() {
        let (mut session, state) = session_with_fake();
        session.connect(target()).expect("connect request");
        complete_connect(&mut session, &state);
        session.probe().expect("explicit probe");
        complete_probe(&mut session, &state);
        session
            .read_dtcs(DtcService::Confirmed)
            .expect("explicit confirmed DTC request");

        let failure = DiagnosticResult::Dtcs(Err(NativeReadError::Dtc(
            DtcTransactionError::NegativeResponse {
                ecu: CanId::Standard(0x7E8),
                service: 0x03,
                code: 0x78,
            },
        )));
        complete(&state, last_sequence(&state), failure);
        assert!(session.poll());
        assert_eq!(session.notice(), DiagnosticSessionNotice::CleaningUp);
        assert!(session.dtc_read().is_none());
        assert!(matches!(
            state.borrow().requests.last().map(|(_, request)| request),
            Some(DiagnosticRequest::Disconnect)
        ));
        assert_eq!(state.borrow().requests.len(), 4);

        let cleanup_sequence = last_sequence(&state);
        complete(&state, cleanup_sequence, DiagnosticResult::Disconnected);
        assert!(session.poll());
        assert_eq!(
            session.failure(),
            Some(DiagnosticSessionFailure::DtcNegativeResponse {
                source: EcuSource::Can11(0x7E8),
                service: 0x03,
                code: 0x78,
            })
        );
        assert_eq!(session.phase(), DiagnosticSessionPhase::Disconnected);
        assert_eq!(state.borrow().requests.len(), 4);
    }

    #[test]
    fn readiness_read_is_explicit_requires_pid_support_and_keeps_observation_time() {
        let (mut session, state) = session_with_fake();
        session.connect(target()).expect("connect request");
        complete_connect(&mut session, &state);
        session.probe().expect("explicit capability probe");
        let probe_sequence = last_sequence(&state);
        complete(
            &state,
            probe_sequence,
            DiagnosticResult::Probe(Ok(can_snapshot())),
        );
        assert!(session.poll());
        assert!(!session.can_read_readiness());
        assert_eq!(
            session.read_readiness(),
            Err(DiagnosticSessionError::UnsupportedReadiness)
        );

        session.probe().expect("explicit refreshed probe");
        let probe_sequence = last_sequence(&state);
        complete(
            &state,
            probe_sequence,
            DiagnosticResult::Probe(Ok(readiness_snapshot())),
        );
        assert!(session.poll());
        assert!(session.can_read_readiness());
        session.read_readiness().expect("explicit PID 01 request");
        assert_eq!(session.phase(), DiagnosticSessionPhase::ReadingReadiness);
        assert!(matches!(
            &state.borrow().requests[3].1,
            DiagnosticRequest::ReadReadiness
        ));

        let sequence = last_sequence(&state);
        complete(
            &state,
            sequence,
            DiagnosticResult::Readiness(Ok(readiness_read())),
        );
        assert!(session.poll());
        assert_eq!(session.phase(), DiagnosticSessionPhase::Connected);
        assert_eq!(
            session.readiness_read().map(|read| read.replies[0].source),
            Some(EcuSource::Can11(0x7E8))
        );
        assert!(session.readiness_observed_at().is_some());
        assert!(session.capabilities().is_some());
        assert!(!session.can_read_readiness());
        assert_eq!(
            session.read_readiness(),
            Err(DiagnosticSessionError::CapabilityProbeRequired)
        );
        assert_eq!(state.borrow().requests.len(), 4);

        session.probe().expect("explicit refreshed probe");
        let probe_sequence = last_sequence(&state);
        complete(
            &state,
            probe_sequence,
            DiagnosticResult::Probe(Ok(readiness_snapshot())),
        );
        assert!(session.poll());
        assert!(session.can_read_readiness());
    }

    fn pending_custom_read() -> (
        DiagnosticSession,
        Rc<RefCell<FakeState>>,
        CustomPidDefinition,
    ) {
        let (mut session, state) = session_with_fake();
        session.connect(target()).unwrap();
        complete_connect(&mut session, &state);
        session.probe().unwrap();
        complete_probe(&mut session, &state);
        let definition = CustomPidDefinition::new("Test", "F40D", 1, "A", "V", "fixture").unwrap();
        session.read_custom_pid(definition.clone()).unwrap();
        (session, state, definition)
    }

    fn pending_custom_monitor_read() -> (
        DiagnosticSession,
        Rc<RefCell<FakeState>>,
        CustomPidDefinition,
    ) {
        let (mut session, state) = session_with_fake();
        session.connect(target()).unwrap();
        complete_connect(&mut session, &state);
        session.probe().unwrap();
        complete_probe(&mut session, &state);
        let definition = CustomPidDefinition::new("Test", "F40D", 1, "A", "V", "fixture").unwrap();
        session.read_custom_pid_monitor(definition.clone()).unwrap();
        (session, state, definition)
    }

    #[test]
    fn custom_pid_same_did_with_different_definition_cannot_publish() {
        for (name, formula, unit, source) in [
            ("Test", "A + 1", "V", "fixture"),
            ("Test", "A", "mA", "fixture"),
            ("Test", "A", "V", "other"),
            ("Other", "A", "V", "fixture"),
        ] {
            let (mut session, state, definition) = pending_custom_read();
            let other = CustomPidDefinition::new(name, "F40D", 1, formula, unit, source).unwrap();
            assert_eq!(other.did(), definition.did());
            let read = crate::custom_pid::decode_custom_pid_response(
                "7E8 04 62 F4 0D 00",
                &other,
                &[EcuSource::Can11(0x7E8)],
            )
            .unwrap();
            complete(
                &state,
                last_sequence(&state),
                DiagnosticResult::CustomPid(Ok(read)),
            );
            assert!(session.poll());
            assert!(session.custom_pid_read().is_none());
            assert!(session.custom_pid_observed_at().is_none());
            assert!(session.capabilities().is_none());
            assert_eq!(
                session.failure(),
                Some(DiagnosticSessionFailure::InvalidResponse)
            );
            assert_eq!(session.phase(), DiagnosticSessionPhase::Stopping);
            assert_eq!(state.borrow().requests.len(), 3);
        }
    }

    #[test]
    fn custom_pid_failures_survive_cleanup_without_retry() {
        use DiagnosticSessionFailure as Failure;
        let source = EcuSource::Can11(0x7E8);
        for (raw, expected) in [
            ("7E8 03 7F 22 78", Failure::CustomPidPending(source)),
            (
                "7E9 04 62 F4 0D 00",
                Failure::UnexpectedSource(EcuSource::Can11(0x7E9)),
            ),
            ("7E8 04 62 F4 0C 00", Failure::InvalidResponse),
        ] {
            let (mut session, state, definition) = pending_custom_read();
            let error = crate::custom_pid::decode_custom_pid_response(raw, &definition, &[source])
                .unwrap_err();
            complete(
                &state,
                last_sequence(&state),
                DiagnosticResult::CustomPid(Err(error.into())),
            );
            assert!(session.poll());
            assert_eq!(session.failure().as_ref(), Some(&expected));
            assert_eq!(session.phase(), DiagnosticSessionPhase::Disconnecting);
            assert!(session.custom_pid_read().is_none());
            assert!(session.custom_pid_observed_at().is_none());
            assert!(session.capabilities().is_none());
            assert!(matches!(
                state.borrow().requests[3].1,
                DiagnosticRequest::Disconnect
            ));
            complete(
                &state,
                last_sequence(&state),
                DiagnosticResult::Disconnected,
            );
            assert!(session.poll());
            assert_eq!(session.failure().as_ref(), Some(&expected));
            assert_eq!(session.phase(), DiagnosticSessionPhase::Disconnected);
            assert_eq!(state.borrow().requests.len(), 4);
        }
    }

    #[test]
    fn custom_pid_monitor_timeout_fails_closed_without_retry() {
        let (mut session, state, _) = pending_custom_monitor_read();
        complete(
            &state,
            last_sequence(&state),
            DiagnosticResult::CustomPid(Err(NativeReadError::Transport(
                AdapterError::ReplyDeadlineExceeded,
            ))),
        );

        assert!(session.poll());
        assert_eq!(session.failure(), Some(DiagnosticSessionFailure::TimedOut));
        assert_eq!(session.phase(), DiagnosticSessionPhase::Disconnecting);
        assert!(matches!(
            state.borrow().requests.last(),
            Some((_, DiagnosticRequest::Disconnect))
        ));
        assert_eq!(state.borrow().requests.len(), 4);
    }

    #[test]
    fn cancelled_custom_pid_monitor_read_cannot_publish_late_result() {
        let (mut session, state, definition) = pending_custom_monitor_read();
        let sequence = last_sequence(&state);
        session.cancel().expect("cancel in-flight monitor read");
        assert_eq!(session.phase(), DiagnosticSessionPhase::Stopping);

        let read = crate::custom_pid::decode_custom_pid_response(
            "7E8 04 62 F4 0D 28",
            &definition,
            &[EcuSource::Can11(0x7E8)],
        )
        .expect("validated synthetic ECU response");
        complete(&state, sequence, DiagnosticResult::CustomPid(Ok(read)));
        assert!(!session.poll());
        assert!(session.custom_pid_read().is_none());

        state.borrow_mut().shutdown_complete = true;
        assert!(session.poll());
        assert_eq!(session.phase(), DiagnosticSessionPhase::Disconnected);
        assert!(session.custom_pid_read().is_none());
    }

    #[test]
    fn custom_pid_read_requires_current_probe_and_publishes_one_explicit_definition() {
        let definition = CustomPidDefinition::new(
            "Oil temperature",
            "F40D",
            1,
            "A - 40",
            "°C",
            "Workshop manual p. 12",
        )
        .expect("valid user-defined definition");
        let (mut session, state) = session_with_fake();
        assert_eq!(
            session.read_custom_pid(definition.clone()),
            Err(DiagnosticSessionError::InvalidState)
        );

        session.connect(target()).expect("connect request");
        complete_connect(&mut session, &state);
        assert!(!session.can_read_custom_pid());
        assert_eq!(
            session.read_custom_pid(definition.clone()),
            Err(DiagnosticSessionError::MissingCapabilitySnapshot)
        );

        session.probe().expect("explicit capability probe");
        complete_probe(&mut session, &state);
        assert!(session.can_read_custom_pid());
        session
            .read_custom_pid(definition.clone())
            .expect("explicit single custom PID request");
        assert_eq!(session.phase(), DiagnosticSessionPhase::ReadingCustomPid);
        assert!(!session.can_read_custom_pid());
        assert!(matches!(
            &state.borrow().requests[2].1,
            DiagnosticRequest::ReadCustomPidWithSources(actual)
                if actual.definition() == &definition
        ));
        assert_eq!(state.borrow().requests.len(), 3);

        let read = crate::custom_pid::decode_custom_pid_response(
            "7E8 04 62 F4 0D 28",
            &definition,
            &[EcuSource::Can11(0x7E8)],
        )
        .expect("validated synthetic ECU response");
        let sequence = last_sequence(&state);
        complete(&state, sequence, DiagnosticResult::CustomPid(Ok(read)));
        assert!(session.poll());
        assert_eq!(session.phase(), DiagnosticSessionPhase::Connected);
        let observed = session.custom_pid_read().expect("published custom read");
        assert_eq!(observed.definition, definition);
        assert_eq!(observed.replies.len(), 1);
        assert_eq!(observed.replies[0].source, EcuSource::Can11(0x7E8));
        assert!(session.custom_pid_observed_at().is_some());
        assert!(session.can_read_custom_pid());

        session.disconnect().expect("explicit disconnect");
        assert!(session.custom_pid_read().is_none());
        assert!(session.custom_pid_observed_at().is_none());
    }

    #[test]
    fn custom_mode01_requires_reported_support_and_keeps_inventory_for_later_reads() {
        let definition = CustomPidDefinition::new_for_mode(
            CustomPidMode::Mode01,
            "Engine speed",
            "0C",
            2,
            "(A * 256 + B) / 4",
            "RPM",
            "SAE J1979",
        )
        .expect("valid Mode 01 definition");
        let unsupported = CustomPidDefinition::new_for_mode(
            CustomPidMode::Mode01,
            "Unsupported value",
            "0D",
            1,
            "A",
            "km/h",
            "SAE J1979",
        )
        .expect("valid Mode 01 definition");
        let (mut session, state) = session_with_fake();
        session.connect(target()).unwrap();
        complete_connect(&mut session, &state);
        assert!(!session.can_read_custom_pid_mode(CustomPidMode::Mode01));
        assert_eq!(
            session.read_custom_pid(definition.clone()),
            Err(DiagnosticSessionError::UnsupportedCustomPid)
        );

        session.collect_pid_inventory().unwrap();
        complete(&state, last_sequence(&state), inventory_result(true));
        assert!(session.poll());
        assert!(session.can_read_custom_pid_mode(CustomPidMode::Mode01));
        assert!(session.can_read_custom_pid_definition(&definition));
        assert!(!session.can_read_custom_pid_definition(&unsupported));
        assert_eq!(
            session.read_custom_pid(unsupported),
            Err(DiagnosticSessionError::UnsupportedCustomPid)
        );

        session.read_custom_pid(definition.clone()).unwrap();
        {
            let state = state.borrow();
            let request = &state.requests.last().unwrap().1;
            assert!(matches!(
                request,
                DiagnosticRequest::ReadCustomPidWithSources(actual)
                    if actual.definition() == &definition
                        && actual.expected_sources().len() == 1
                        && actual.expected_sources()[0] == EcuSource::Can11(0x7E8)
            ));
        }
        let read = crate::custom_pid::decode_custom_pid_response(
            "7E8 04 41 0C 1A F8",
            &definition,
            &[EcuSource::Can11(0x7E8)],
        )
        .expect("validated synthetic Mode 01 response");
        complete(
            &state,
            last_sequence(&state),
            DiagnosticResult::CustomPid(Ok(read)),
        );
        assert!(session.poll());
        assert!(session.pid_inventory().is_some());
        assert!(session.can_read_custom_pid_definition(&definition));
    }

    #[test]
    fn custom_pid_monitor_preserves_unrelated_session_evidence() {
        let definition = CustomPidDefinition::new(
            "Oil temperature",
            "F40D",
            1,
            "A - 40",
            "°C",
            "Synthetic test definition",
        )
        .expect("valid user-defined definition");
        let (mut session, state) = session_with_fake();
        session.connect(target()).expect("connect request");
        complete_connect(&mut session, &state);
        session.probe().expect("explicit capability probe");
        complete_probe(&mut session, &state);
        session.adapter_identity = Some((
            AdapterIdentity::from_ati_reply("ELM327 v1.5").expect("valid adapter response"),
            Instant::now(),
        ));

        session
            .read_custom_pid_monitor(definition.clone())
            .expect("explicit monitored custom PID request");
        assert!(session.adapter_identity().is_some());

        let read = crate::custom_pid::decode_custom_pid_response(
            "7E8 04 62 F4 0D 28",
            &definition,
            &[EcuSource::Can11(0x7E8)],
        )
        .expect("validated synthetic ECU response");
        complete(
            &state,
            last_sequence(&state),
            DiagnosticResult::CustomPid(Ok(read)),
        );
        assert!(session.poll());
        assert_eq!(
            session.custom_pid_read().map(|read| &read.definition),
            Some(&definition)
        );
        assert!(session.adapter_identity().is_some());
    }

    fn adapter_result() -> DiagnosticResult {
        DiagnosticResult::AdapterIdentity(Ok(
            AdapterIdentity::from_ati_reply("ELM327 v1.5").unwrap()
        ))
    }

    fn inventory_result(complete: bool) -> DiagnosticResult {
        let initial = crate::pid_support::Pid00Inventory::from_offline_automatic_probe(
            "A6",
            "7E8 06 41 00 80 10 00 01\r7E9 06 41 00 80 00 00 00",
        )
        .unwrap();
        let mut inventory = PidInventory::new(initial);
        if complete {
            inventory.append_reply("7E8 06 41 20 80 00 00 00").unwrap();
        }
        DiagnosticResult::PidInventory(Ok(inventory))
    }

    #[test]
    fn native_inventory_is_scoped_to_the_session_and_never_arms_a_read() {
        let (mut session, state) = session_with_fake();
        assert_eq!(
            session.collect_pid_inventory(),
            Err(DiagnosticSessionError::InvalidState)
        );
        session.connect(target()).unwrap();
        complete_connect(&mut session, &state);
        session.probe().unwrap();
        complete_probe(&mut session, &state);
        assert!(session.can_read_dtcs());
        session.collect_pid_inventory().unwrap();
        assert!(session.capabilities().is_none());
        assert_eq!(
            session.notice(),
            DiagnosticSessionNotice::CollectingInventory
        );
        assert!(matches!(
            state.borrow().requests.last(),
            Some((_, DiagnosticRequest::CollectPidInventory))
        ));
        assert_eq!(session.probe(), Err(DiagnosticSessionError::InvalidState));
        assert_eq!(
            session.collect_pid_inventory(),
            Err(DiagnosticSessionError::InvalidState)
        );
        complete(&state, last_sequence(&state), inventory_result(true));
        let at = state.borrow().completions.back().unwrap().finished;
        assert!(session.poll());
        let (inventory, observed) = session.pid_inventory().unwrap();
        assert_eq!(observed, at);
        assert_eq!(
            inventory.support(EcuSource::Can11(0x7E8), 0x21),
            PidSupport::ReportedSupported
        );
        assert_eq!(
            inventory.support(EcuSource::Can11(0x7E9), 0x21),
            PidSupport::Unknown
        );
        assert_eq!(session.notice(), DiagnosticSessionNotice::InventoryComplete);
        assert!(!session.can_read_dtcs());
        assert!(!session.can_read_live(LivePid::EngineSpeed));
        assert_eq!(
            session.read_vin(),
            Err(DiagnosticSessionError::MissingCapabilitySnapshot)
        );
        session.probe().unwrap();
        assert!(session.pid_inventory().is_none());
        complete_probe(&mut session, &state);
        session.collect_pid_inventory().unwrap();
        complete(&state, last_sequence(&state), inventory_result(true));
        assert!(session.poll());
        assert!(session.pid_inventory().is_some());
        session.disconnect().unwrap();
        assert!(session.pid_inventory().is_none());
        complete(
            &state,
            last_sequence(&state),
            DiagnosticResult::Disconnected,
        );
        assert!(session.poll());
        session.connect(target()).unwrap();
        complete_connect(&mut session, &state);
        assert!(session.pid_inventory().is_none());
        assert!(!session.can_read_dtcs());
    }

    #[test]
    fn native_inventory_rejects_unfinished_ranges_and_preserves_failure_during_cleanup() {
        for (result, failure) in [
            (
                inventory_result(false),
                DiagnosticSessionFailure::InvalidInventoryRange(0x20),
            ),
            (
                DiagnosticResult::PidInventory(Err(CollectionError::InvalidRange {
                    base: 0x40,
                    error: crate::pid_support::PidRangeError::MissingSource,
                })),
                DiagnosticSessionFailure::InvalidInventoryRange(0x40),
            ),
            (
                DiagnosticResult::PidInventory(Err(CollectionError::ProtocolChanged)),
                DiagnosticSessionFailure::InventoryProtocolChanged,
            ),
            (
                DiagnosticResult::PidInventory(Err(CollectionError::Transport {
                    base: 0x20,
                    error: AdapterError::NoData,
                })),
                DiagnosticSessionFailure::NoData,
            ),
            (
                DiagnosticResult::PidInventory(Err(CollectionError::Protocol(
                    AdapterError::ReplyDeadlineExceeded,
                ))),
                DiagnosticSessionFailure::TimedOut,
            ),
        ] {
            let (mut session, state) = session_with_fake();
            session.connect(target()).unwrap();
            complete_connect(&mut session, &state);
            session.collect_pid_inventory().unwrap();
            complete(&state, last_sequence(&state), inventory_result(true));
            assert!(session.poll());
            assert!(session.pid_inventory().is_some());
            session.collect_pid_inventory().unwrap();
            assert!(session.pid_inventory().is_none());
            complete(&state, last_sequence(&state), result);
            assert!(session.poll());
            assert_eq!(session.failure().as_ref(), Some(&failure));
            assert!(matches!(
                state.borrow().requests.last(),
                Some((_, DiagnosticRequest::Disconnect))
            ));
            complete(
                &state,
                last_sequence(&state),
                DiagnosticResult::Disconnected,
            );
            assert!(session.poll());
            assert_eq!(session.failure().as_ref(), Some(&failure));
            assert!(session.pid_inventory().is_none());
            assert_eq!(session.phase(), DiagnosticSessionPhase::Disconnected);
            assert_eq!(state.borrow().requests.len(), 4);
        }
    }

    #[test]
    fn native_inventory_cannot_publish_after_cancel_or_out_of_order_completion() {
        for cancelled in [true, false] {
            let (mut session, state) = session_with_fake();
            session.connect(target()).unwrap();
            complete_connect(&mut session, &state);
            session.collect_pid_inventory().unwrap();
            let sequence = last_sequence(&state);
            if cancelled {
                session.cancel().unwrap();
                complete(&state, sequence, inventory_result(true));
                assert!(!session.poll());
            } else {
                complete(&state, sequence + 1, inventory_result(true));
                assert!(session.poll());
                assert_eq!(
                    session.failure(),
                    Some(DiagnosticSessionFailure::StaleResponse)
                );
            }
            assert!(session.pid_inventory().is_none());
            assert!(!session.can_probe());
            state.borrow_mut().shutdown_complete = true;
            assert!(session.poll());
            assert_eq!(session.phase(), DiagnosticSessionPhase::Disconnected);
            assert!(session.pid_inventory().is_none());
        }
    }

    #[test]
    fn adapter_identity_does_not_authorize_an_ecu_read_and_is_scoped_to_the_session() {
        let (mut session, state) = session_with_fake();
        assert_eq!(
            session.read_adapter_identity(),
            Err(DiagnosticSessionError::InvalidState)
        );
        session.connect(target()).unwrap();
        complete_connect(&mut session, &state);
        session.read_adapter_identity().unwrap();
        assert_eq!(
            session.phase(),
            DiagnosticSessionPhase::ReadingAdapterIdentity
        );
        assert!(matches!(
            state.borrow().requests.last(),
            Some((_, DiagnosticRequest::ReadAdapterIdentity))
        ));
        assert_eq!(session.probe(), Err(DiagnosticSessionError::InvalidState));
        complete(&state, last_sequence(&state), adapter_result());
        let observed_at = state.borrow().completions.back().unwrap().finished;
        assert!(session.poll());
        let (identity, time) = session.adapter_identity().unwrap();
        assert_eq!(identity.as_str(), "ELM327 v1.5");
        assert_eq!(time, observed_at);
        assert_eq!(session.notice(), DiagnosticSessionNotice::AdapterIdentified);
        assert!(!session.can_read_dtcs());
        session.probe().unwrap();
        assert!(session.adapter_identity().is_none());
        complete_probe(&mut session, &state);
        assert!(session.can_read_dtcs());
        session.read_adapter_identity().unwrap();
        assert!(session.capabilities().is_none());
        complete(&state, last_sequence(&state), adapter_result());
        assert!(session.poll());
        assert!(session.adapter_identity().is_some());
        assert!(!session.can_read_dtcs());
        assert_eq!(
            session.read_vin(),
            Err(DiagnosticSessionError::MissingCapabilitySnapshot)
        );
        session.disconnect().unwrap();
        assert!(session.adapter_identity().is_none());
    }

    #[test]
    fn cancelled_or_mismatched_adapter_reads_cannot_publish() {
        for cancelled in [true, false] {
            let (mut session, state) = session_with_fake();
            session.connect(target()).unwrap();
            complete_connect(&mut session, &state);
            session.read_adapter_identity().unwrap();
            let sequence = last_sequence(&state);
            if cancelled {
                session.cancel().unwrap();
                complete(&state, sequence, adapter_result());
                assert!(!session.poll());
            } else {
                complete(&state, sequence + 1, adapter_result());
                assert!(session.poll());
                assert_eq!(
                    session.failure(),
                    Some(DiagnosticSessionFailure::StaleResponse)
                );
            }
            assert!(session.adapter_identity().is_none());
            assert!(!session.can_probe());
            state.borrow_mut().shutdown_complete = true;
            assert!(session.poll());
            assert_eq!(session.phase(), DiagnosticSessionPhase::Disconnected);
        }
    }

    #[test]
    fn adapter_read_failure_clears_earlier_observations_and_only_dispatches_cleanup() {
        let (mut session, state) = session_with_fake();
        session.connect(target()).unwrap();
        complete_connect(&mut session, &state);
        session.read_adapter_identity().unwrap();
        complete(&state, last_sequence(&state), adapter_result());
        assert!(session.poll());
        assert!(session.adapter_identity().is_some());
        session.read_adapter_identity().unwrap();
        assert!(session.adapter_identity().is_none());
        complete(
            &state,
            last_sequence(&state),
            DiagnosticResult::AdapterIdentity(Err(NativeReadError::Transport(
                AdapterError::NoData,
            ))),
        );
        assert!(session.poll());
        assert_eq!(session.failure(), Some(DiagnosticSessionFailure::NoData));
        assert_eq!(session.phase(), DiagnosticSessionPhase::Disconnecting);
        assert!(matches!(
            state.borrow().requests.last(),
            Some((_, DiagnosticRequest::Disconnect))
        ));
        assert_eq!(state.borrow().requests.len(), 4);
        assert!(session.adapter_identity().is_none());
    }

    #[test]
    fn vin_read_requires_probe_keeps_observation_then_clears_on_disconnect() {
        let (mut session, state) = session_with_fake();
        assert_eq!(
            session.read_vin(),
            Err(DiagnosticSessionError::InvalidState)
        );
        session.connect(target()).expect("connect request");
        complete_connect(&mut session, &state);
        assert!(!session.can_read_vin());
        assert_eq!(
            session.read_vin(),
            Err(DiagnosticSessionError::MissingCapabilitySnapshot)
        );

        session.probe().expect("explicit capability probe");
        complete_probe(&mut session, &state);
        assert!(session.can_read_vin());
        session.read_vin().expect("explicit Mode 09 request");
        assert_eq!(session.phase(), DiagnosticSessionPhase::ReadingVin);
        assert!(matches!(
            &state.borrow().requests[2].1,
            DiagnosticRequest::ReadVin
        ));

        let sequence = last_sequence(&state);
        complete(&state, sequence, DiagnosticResult::Vin(Ok(vin_read())));
        assert!(session.poll());
        let read = session.vin_read().expect("observed VIN result");
        assert_eq!(read.replies().len(), 1);
        assert_eq!(read.replies()[0].source(), EcuSource::Can11(0x7E8));
        assert!(session.vin_observed_at().is_some());
        assert!(!session.can_read_vin());
        assert_eq!(
            session.read_vin(),
            Err(DiagnosticSessionError::CapabilityProbeRequired)
        );

        session.disconnect().expect("explicit disconnect");
        assert!(session.vin_read().is_none());
        assert!(session.vin_observed_at().is_none());
        let sequence = last_sequence(&state);
        complete(&state, sequence, DiagnosticResult::Disconnected);
        assert!(session.poll());
        assert_eq!(session.phase(), DiagnosticSessionPhase::Disconnected);
    }

    #[test]
    fn vin_negative_response_survives_cleanup_without_retry() {
        use crate::vin_transaction::decode_elm_vin_transaction;

        let source = EcuSource::Can11(0x7E8);
        for code in [0x11, 0x78] {
            let (mut session, state) = session_with_fake();
            session.connect(target()).unwrap();
            complete_connect(&mut session, &state);
            session.probe().unwrap();
            complete_probe(&mut session, &state);
            session.read_vin().unwrap();
            let raw = format!("7E8 03 7F 09 {code:02X}");
            let error = decode_elm_vin_transaction(&raw, &[source]).unwrap_err();
            complete(
                &state,
                last_sequence(&state),
                DiagnosticResult::Vin(Err(NativeReadError::Vin(error))),
            );
            assert!(session.poll());
            assert_eq!(session.phase(), DiagnosticSessionPhase::Disconnecting);
            let failure = DiagnosticSessionFailure::NegativeResponse { source, code };
            assert_eq!(session.failure().as_ref(), Some(&failure));
            assert!(session.vin_read().is_none());
            assert!(session.vin_observed_at().is_none());
            assert!(!session.can_read_vin());
            assert_eq!(state.borrow().requests.len(), 4);
            assert!(matches!(
                &state.borrow().requests[3].1,
                DiagnosticRequest::Disconnect
            ));

            complete(
                &state,
                last_sequence(&state),
                DiagnosticResult::Disconnected,
            );
            assert!(session.poll());
            assert_eq!(session.phase(), DiagnosticSessionPhase::Disconnected);
            assert_eq!(session.failure().as_ref(), Some(&failure));
            assert!(session.vin_read().is_none());
            assert_eq!(state.borrow().requests.len(), 4);
        }
    }

    #[test]
    fn cancelled_vin_read_cannot_publish_its_late_result() {
        let (mut session, state) = session_with_fake();
        session.connect(target()).expect("connect request");
        complete_connect(&mut session, &state);
        session.probe().expect("explicit capability probe");
        complete_probe(&mut session, &state);
        session.read_vin().expect("explicit VIN read");
        let sequence = last_sequence(&state);

        session.cancel().expect("cancel VIN read");
        complete(&state, sequence, DiagnosticResult::Vin(Ok(vin_read())));
        assert!(session.vin_read().is_none());
        assert!(session.vin_observed_at().is_none());
        assert!(!session.poll());
        state.borrow_mut().shutdown_complete = true;
        assert!(session.poll());
        assert_eq!(session.phase(), DiagnosticSessionPhase::Disconnected);
    }

    #[test]
    fn failed_read_clears_evidence_and_disconnects_before_another_action() {
        let (mut session, state) = session_with_fake();
        session.connect(target()).expect("connect request");
        complete_connect(&mut session, &state);
        session.probe().expect("explicit probe");
        complete_probe(&mut session, &state);
        session
            .read_live(LivePid::EngineSpeed)
            .expect("first read request");
        let sequence = last_sequence(&state);
        complete(&state, sequence, DiagnosticResult::Live(Ok(rpm_read())));
        assert!(session.poll());
        assert_eq!(
            session
                .live_history()
                .series_for(LivePid::EngineSpeed)
                .count(),
            1
        );
        session.probe().expect("fresh probe before second read");
        complete_probe(&mut session, &state);
        assert_eq!(
            session
                .live_history()
                .series_for(LivePid::EngineSpeed)
                .count(),
            1,
            "successful re-probe preserves chart history"
        );
        session
            .read_live(LivePid::EngineSpeed)
            .expect("second read request");
        let sequence = last_sequence(&state);
        complete(
            &state,
            sequence,
            DiagnosticResult::Live(Err(NativeReadError::Disconnected)),
        );
        assert!(session.poll());
        assert_eq!(session.phase(), DiagnosticSessionPhase::Disconnecting);
        assert!(session.capabilities().is_none());
        assert!(session.live_read().is_none());
        assert!(session
            .live_history()
            .series_for(LivePid::EngineSpeed)
            .next()
            .is_none());
        assert!(matches!(
            &state.borrow().requests[5].1,
            DiagnosticRequest::Disconnect
        ));
        let cleanup_sequence = last_sequence(&state);
        complete(&state, cleanup_sequence, DiagnosticResult::Disconnected);
        assert!(session.poll());
        assert_eq!(session.phase(), DiagnosticSessionPhase::Disconnected);
        assert_eq!(session.notice(), DiagnosticSessionNotice::OperationFailed);
    }

    #[test]
    fn transport_disconnect_survives_probe_cleanup_without_retry() {
        let (mut session, state) = session_with_fake();
        session.connect(target()).unwrap();
        complete_connect(&mut session, &state);
        session.probe().unwrap();
        let sequence = last_sequence(&state);
        complete(
            &state,
            sequence,
            DiagnosticResult::Probe(Err(NativeReadError::Transport(AdapterError::NoConnection))),
        );
        assert!(session.poll());
        assert_eq!(
            session.failure(),
            Some(DiagnosticSessionFailure::Disconnected)
        );
        assert_eq!(session.phase(), DiagnosticSessionPhase::Disconnecting);
        assert!(session.capabilities().is_none());
        assert!(!session.can_connect());
        assert!(matches!(
            &state.borrow().requests[2].1,
            DiagnosticRequest::Disconnect
        ));

        let cleanup = last_sequence(&state);
        complete(&state, cleanup, DiagnosticResult::Disconnected);
        assert!(session.poll());
        assert_eq!(session.phase(), DiagnosticSessionPhase::Disconnected);
        assert_eq!(
            session.failure(),
            Some(DiagnosticSessionFailure::Disconnected)
        );
        assert_eq!(state.borrow().requests.len(), 3);
        assert!(session.can_connect());
    }

    #[test]
    fn typed_adapter_fault_survives_correlated_cleanup() {
        for (error, kind) in [
            (
                AdapterError::AdapterReset("ERR94"),
                AdapterFailureKind::Reset,
            ),
            (
                AdapterError::AdapterBufferFull,
                AdapterFailureKind::BufferFull,
            ),
            (AdapterError::AdapterBusBusy, AdapterFailureKind::BusBusy),
            (AdapterError::AdapterBusError, AdapterFailureKind::BusError),
            (AdapterError::AdapterCanError, AdapterFailureKind::CanError),
            (
                AdapterError::AdapterDataError,
                AdapterFailureKind::DataError,
            ),
            (AdapterError::AdapterRxError, AdapterFailureKind::RxError),
            (
                AdapterError::AdapterFeedbackError,
                AdapterFailureKind::FeedbackError,
            ),
            (AdapterError::AdapterStopped, AdapterFailureKind::Stopped),
        ] {
            let (mut session, state) = session_with_fake();
            session.connect(target()).unwrap();
            complete_connect(&mut session, &state);
            session.probe().unwrap();
            let sequence = last_sequence(&state);
            complete(
                &state,
                sequence,
                DiagnosticResult::Probe(Err(NativeReadError::Transport(error))),
            );
            assert!(session.poll());
            assert_eq!(session.phase(), DiagnosticSessionPhase::Disconnecting);
            assert_eq!(session.notice(), DiagnosticSessionNotice::CleaningUp);
            assert!(session.capabilities().is_none());
            assert!(session.live_read().is_none());
            assert!(!session.can_connect());
            let sequence = last_sequence(&state);
            complete(&state, sequence, DiagnosticResult::Disconnected);
            assert!(session.poll());
            assert_eq!(session.phase(), DiagnosticSessionPhase::Disconnected);
            assert_eq!(
                session.notice(),
                DiagnosticSessionNotice::AdapterFailure(kind)
            );
            assert_eq!(state.borrow().requests.len(), 3);
            assert!(session.connect(target()).is_ok());
            assert_eq!(session.notice(), DiagnosticSessionNotice::Connecting);
        }
    }

    #[test]
    fn init_transaction_failure_survives_session_cleanup() {
        use DiagnosticSessionFailure as Failure;
        for (error, expected) in [
            (
                AdapterError::SerialSetupTimeout,
                Failure::SerialSetupTimeout,
            ),
            (AdapterError::ReplyPending, Failure::ReplyPending),
            (AdapterError::NoPendingCommand, Failure::NoPendingCommand),
            (AdapterError::ReplyDeadlineExceeded, Failure::TimedOut),
            (AdapterError::ReplyIdleTimeout, Failure::TimedOut),
            (
                AdapterError::CommandWriteTimeout,
                Failure::CommandWriteTimeout,
            ),
            (AdapterError::NoConnection, Failure::Disconnected),
            (AdapterError::ConnectionFailed, Failure::ConnectionFailed),
        ] {
            let (mut session, state) = session_with_fake();
            session.connect(target()).unwrap();
            let sequence = last_sequence(&state);
            complete(
                &state,
                sequence,
                DiagnosticResult::Connect(Err(AdapterConnectionError::Initialization(error))),
            );
            assert!(session.poll());
            assert_eq!(session.failure().as_ref(), Some(&expected));
            assert!(!session.can_connect());
            let sequence = last_sequence(&state);
            complete(&state, sequence, DiagnosticResult::Disconnected);
            assert!(session.poll());
            assert_eq!(session.failure().as_ref(), Some(&expected));
            assert_eq!(state.borrow().requests.len(), 2);
        }
    }

    #[test]
    fn adapter_initialization_fault_survives_correlated_cleanup() {
        for (error, expected) in [
            (
                AdapterError::AdapterReset("ERR94"),
                Some(AdapterFailureKind::Reset),
            ),
            (
                AdapterError::AdapterBufferFull,
                Some(AdapterFailureKind::BufferFull),
            ),
            (
                AdapterError::AdapterBusBusy,
                Some(AdapterFailureKind::BusBusy),
            ),
            (AdapterError::ConnectionFailed, None),
        ] {
            let (mut session, state) = session_with_fake();
            session.connect(target()).unwrap();
            let sequence = last_sequence(&state);
            complete(
                &state,
                sequence,
                DiagnosticResult::Connect(Err(AdapterConnectionError::Initialization(error))),
            );

            assert!(session.poll());
            assert_eq!(session.phase(), DiagnosticSessionPhase::Disconnecting);
            assert_eq!(session.notice(), DiagnosticSessionNotice::CleaningUp);
            assert!(!session.can_connect());

            let sequence = last_sequence(&state);
            complete(&state, sequence, DiagnosticResult::Disconnected);
            assert!(session.poll());
            assert_eq!(session.phase(), DiagnosticSessionPhase::Disconnected);
            assert_eq!(
                session.notice(),
                expected.map_or(DiagnosticSessionNotice::OperationFailed, |kind| {
                    DiagnosticSessionNotice::AdapterFailure(kind)
                })
            );
            assert_eq!(state.borrow().requests.len(), 2);
        }
    }

    #[test]
    fn cancellation_suppresses_late_result_until_worker_termination() {
        let (mut session, state) = session_with_fake();
        session.connect(target()).expect("connect request");
        let sequence = last_sequence(&state);
        session.cancel().expect("cancel active connect");
        assert_eq!(session.phase(), DiagnosticSessionPhase::Stopping);
        assert!(!session.can_connect());
        complete(&state, sequence, DiagnosticResult::Connect(Ok(())));
        assert!(!session.poll());
        state.borrow_mut().shutdown_complete = true;
        assert!(session.poll());
        assert_eq!(session.phase(), DiagnosticSessionPhase::Disconnected);
        assert_eq!(session.notice(), DiagnosticSessionNotice::Disconnected);
        assert!(session.connect(target()).is_ok());
    }

    #[test]
    fn unexpected_busy_worker_fails_closed_before_reconnection() {
        let (mut session, state) = session_with_fake();
        state.borrow_mut().pending = Some(99);
        assert_eq!(session.connect(target()), Err(DiagnosticSessionError::Busy));
        assert_eq!(session.phase(), DiagnosticSessionPhase::Stopping);
        assert!(!session.can_connect());
        assert!(state.borrow().shutdown_requested);
        assert!(state.borrow().requests.is_empty());
        state.borrow_mut().shutdown_complete = true;
        assert!(session.poll());
        assert_eq!(session.phase(), DiagnosticSessionPhase::Disconnected);
        assert_eq!(session.notice(), DiagnosticSessionNotice::OperationFailed);
    }

    #[test]
    fn disconnect_clears_observations_before_the_worker_finishes() {
        let (mut session, state) = session_with_fake();
        session.connect(target()).expect("connect request");
        complete_connect(&mut session, &state);
        session.probe().expect("explicit capability probe");
        complete_probe(&mut session, &state);
        session
            .read_live(LivePid::EngineSpeed)
            .expect("explicit live read");
        let read_sequence = last_sequence(&state);
        complete(
            &state,
            read_sequence,
            DiagnosticResult::Live(Ok(rpm_read())),
        );
        assert!(session.poll());
        assert!(session.live_read().is_some());
        assert_eq!(
            session
                .live_history()
                .series_for(LivePid::EngineSpeed)
                .count(),
            1
        );

        session.disconnect().expect("explicit disconnect");
        assert_eq!(session.phase(), DiagnosticSessionPhase::Disconnecting);
        assert!(session
            .live_history()
            .series_for(LivePid::EngineSpeed)
            .next()
            .is_none());
        assert!(session.live_read().is_none());
        assert!(session.live_observed_at().is_none());
        assert!(session.capabilities_observed_at().is_none());
        assert!(matches!(
            &state.borrow().requests[3].1,
            DiagnosticRequest::Disconnect
        ));
        let disconnect_sequence = last_sequence(&state);
        complete(&state, disconnect_sequence, DiagnosticResult::Disconnected);
        assert!(session.poll());
        assert_eq!(session.phase(), DiagnosticSessionPhase::Disconnected);
        assert_eq!(session.notice(), DiagnosticSessionNotice::Disconnected);
    }

    #[test]
    fn window_close_waits_for_worker_shutdown() {
        let (mut session, state) = session_with_fake();
        session.connect(target()).expect("connect request");
        complete_connect(&mut session, &state);
        session.begin_shutdown();
        assert!(session.is_closing());
        assert!(!session.close_ready());
        assert!(!session.poll());
        state.borrow_mut().shutdown_complete = true;
        assert!(session.poll());
        assert!(session.close_ready());
    }

    #[test]
    fn no_ecu_write_request_exists_in_the_native_session_surface() {
        let (mut session, state) = session_with_fake();
        session.connect(target()).expect("connect request");
        assert!(state.borrow().requests.iter().all(|(_, request)| matches!(
            request,
            DiagnosticRequest::Connect(_)
                | DiagnosticRequest::Probe
                | DiagnosticRequest::ReadLive(_)
                | DiagnosticRequest::ReadDtcs(_)
                | DiagnosticRequest::ReadReadiness
                | DiagnosticRequest::ReadVin
                | DiagnosticRequest::Disconnect
        )));
    }
}
