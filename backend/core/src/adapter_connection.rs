//! Explicit adapter connection, separate from passive discovery.
//!
//! This synchronous service is intended for an owned background worker, not
//! a GUI callback. A configured adapter is not evidence of ECU communication.

mod legacy_dtcs;

use crate::adapter_discovery::{ConnectionTarget, SerialPortInventory};
use crate::custom_pid::{
    decode_custom_pid_response, CustomPidDefinition, CustomPidMode, CustomPidRead,
    CustomPidReadError, CustomPidReadRequest,
};
use crate::dtc_transaction::{decode_dtc_replies, DtcService, DtcTransactionError, EcuDtcReply};
use crate::freeze_frame::{FrameError, FrameRead, FrameRequest, FrameStep};
use crate::live_data::{
    decode_can_read, decode_legacy_read, expected_sources, ConfiguredLiveRead, EcuLiveReading,
    LivePid, LiveRead, LiveReadError, LiveScaleEvidence, LiveScaleEvidenceKind,
};
use crate::pid::scaling::{
    decode_map_maf_with_inventory, CapabilityScaledMeasurement, ConfiguredValue, ScaleEvidence,
    ScalingError,
};
use crate::pid_collection::CollectionError;
use crate::pid_support::{
    parse_probed_can_replies, parse_probed_legacy_replies, CanPidInventory, EcuPid00, EcuSource,
    Pid00Inventory, PidInventory, PidSupport,
};
use crate::protocol::{ObdProtocol, ProtocolSelection};
use crate::readiness::{
    decode_legacy_readiness_replies, decode_readiness_replies, EcuReadiness, ReadinessDecodeError,
    ReadinessRead, ReadinessReadStatus,
};
use crate::runtime_paths::RuntimePaths;
use crate::scalar::{Scalar, Unit};
use crate::vin_transaction::{decode_elm_vin_transaction, VinTransactionError};
use crate::{AdapterIdentity, Command, Error, OBD};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

#[derive(Debug, thiserror::Error)]
pub enum AdapterConnectionError {
    #[error("An adapter is already configured; disconnect before reconnecting")]
    AlreadyConfigured,
    #[error("Synthetic replay is not a physical serial port")]
    SyntheticTarget,
    #[error("Could not refresh serial port inventory: {0}")]
    Discovery(#[source] serialport::Error),
    #[error("Selected serial port is no longer available")]
    PortUnavailable,
    #[error("Adapter initialization failed: {0}")]
    Initialization(#[source] Error),
}

/// Failures are distinct from successful empty diagnostic replies.
#[derive(Debug, thiserror::Error)]
pub enum NativeReadError {
    #[error("No configured adapter")]
    Disconnected,
    #[error("Refresh the vehicle capability probe before this read")]
    ProbeRequired,
    #[error("This native read currently supports verified classic CAN only")]
    UnsupportedProtocol,
    #[error("Measurement requires verified per-ECU scaling configuration")]
    UnresolvedLiveScale,
    #[error("Capability inventory failed: {0}")]
    Inventory(#[source] CollectionError),
    #[error("Configured measurement failed validation: {0}")]
    Scaling(#[from] ScalingError),
    #[error("Diagnostic transport failed: {0}")]
    Transport(#[source] Error),
    #[error("Adapter explicitly reported no DTC data")]
    NoDtcData,
    #[error("DTC response failed validation: {0}")]
    Dtc(#[from] DtcTransactionError),
    #[error("DTC response failed validation: {source}")]
    DtcResponse {
        #[source]
        source: Box<NativeReadError>,
        evidence: DtcFailureEvidence,
    },
    #[error("DTC response failed validation: {0}")]
    LegacyDtc(#[from] DtcTransactionError<EcuSource>),
    #[error(transparent)]
    Frame(#[from] FrameError),
    #[error("Live measurement failed validation: {0}")]
    Live(#[from] LiveReadError),
    #[error("Readiness response failed validation: {0}")]
    Readiness(#[from] ReadinessDecodeError),
    #[error("Readiness response failed validation: {0}")]
    LegacyReadiness(#[from] ReadinessDecodeError<EcuSource>),
    #[error("VIN response failed validation: {0}")]
    Vin(#[from] VinTransactionError),
    #[error("custom PID response failed validation: {0}")]
    CustomPid(#[from] CustomPidReadError),
    #[error("Unexpected responding ECU: {0:?}")]
    UnexpectedSource(EcuSource),
}

const MAX_DTC_FAILURE_EVIDENCE_BYTES: usize = 4096;

/// Bounded raw adapter bytes for a rejected DTC response.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DtcFailureEvidence {
    pub raw_response: Vec<u8>,
    pub truncated: bool,
}

impl DtcFailureEvidence {
    pub(crate) fn from_response(raw: &str) -> Self {
        let bytes = raw.as_bytes();
        let retained_len = bytes.len().min(MAX_DTC_FAILURE_EVIDENCE_BYTES);
        Self {
            raw_response: bytes[..retained_len].to_vec(),
            truncated: retained_len < bytes.len(),
        }
    }
}

/// A snapshot of observed DTC responses, not a complete vehicle health report.
#[derive(Clone, Debug)]
pub struct DtcRead {
    pub service: DtcService,
    pub replies: Vec<EcuDtcReply<EcuSource>>,
    /// Previously probed ECUs that did not respond to this DTC request.
    pub missing_sources: Vec<EcuSource>,
}

impl DtcRead {
    pub fn from_can(
        service: DtcService,
        replies: Vec<EcuDtcReply>,
        missing_sources: Vec<EcuSource>,
    ) -> Self {
        Self {
            service,
            replies: replies
                .into_iter()
                .map(|reply| EcuDtcReply {
                    ecu: EcuSource::from(reply.ecu),
                    payload: reply.payload,
                    codes: reply.codes,
                })
                .collect(),
            missing_sources,
        }
    }
}

pub use crate::vin_transaction::VinRead;

/// Exclusive owner of the existing diagnostic engine. The raw engine is
/// deliberately not exposed to callers of this read-only service API.
pub struct NativeAdapter {
    obd: OBD,
    read_capabilities: Option<ReadCapabilities>,
    inventory_capabilities: Option<ReadCapabilities>,
}

#[derive(Clone)]
struct ReadCapabilities {
    generation: u64,
    protocol: ObdProtocol,
    ecus: Vec<EcuPid00>,
}

impl ReadCapabilities {
    fn from_inventory(inventory: &Pid00Inventory, generation: u64) -> Self {
        Self {
            generation,
            protocol: inventory.protocol(),
            ecus: inventory.ecus().to_vec(),
        }
    }

    fn expected_can_sources(&self) -> Result<Vec<EcuSource>, NativeReadError> {
        if self.protocol.can_parameters().is_none() {
            return Err(NativeReadError::UnsupportedProtocol);
        }
        if self.ecus.is_empty() {
            return Err(NativeReadError::ProbeRequired);
        }
        Ok(self.ecus.iter().map(EcuPid00::source).collect())
    }
}

impl Default for NativeAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl NativeAdapter {
    pub fn new() -> Self {
        Self {
            obd: OBD::new(),
            read_capabilities: None,
            inventory_capabilities: None,
        }
    }

    pub fn new_with_runtime_paths(runtime_paths: RuntimePaths) -> Self {
        Self {
            obd: OBD::new_with_runtime_paths(runtime_paths),
            read_capabilities: None,
            inventory_capabilities: None,
        }
    }

    pub(crate) fn with_shutdown(shutdown: Arc<AtomicBool>) -> Self {
        Self {
            obd: OBD::with_shutdown(shutdown),
            read_capabilities: None,
            inventory_capabilities: None,
        }
    }

    pub(crate) fn with_shutdown_and_runtime_paths(
        shutdown: Arc<AtomicBool>,
        runtime_paths: RuntimePaths,
    ) -> Self {
        Self {
            obd: OBD::with_shutdown_and_runtime_paths(shutdown, runtime_paths),
            read_capabilities: None,
            inventory_capabilities: None,
        }
    }

    /// Explicitly initialize the selected adapter using the existing core.
    ///
    /// This may block during OS enumeration, serial opening and initialization.
    /// No ECU communication is asserted; a subsequent probe must establish it.
    /// Port names are not stable hardware identities, and a hotplug race remains
    /// possible between enumeration and opening. Do not auto-reconnect.
    pub fn connect(&mut self, target: &ConnectionTarget) -> Result<(), AdapterConnectionError> {
        if !self.is_adapter_configured() {
            self.read_capabilities = None;
            self.inventory_capabilities = None;
        }
        connect_selected(
            self.obd.is_connected(),
            target,
            SerialPortInventory::discover,
            |port, baud, protocol| self.obd.connect(port, baud, protocol),
        )
    }

    /// Called only by the single-owner worker around one explicit operation.
    pub(crate) fn capture_read<T>(
        &mut self,
        run: impl FnOnce(&mut Self) -> T,
    ) -> (T, Option<crate::replay::RecordedRead>) {
        self.capture_read_with_transaction(None, run)
    }

    pub(crate) fn capture_read_for_transaction<T>(
        &mut self,
        transaction_id: u64,
        run: impl FnOnce(&mut Self) -> T,
    ) -> (T, Option<crate::replay::RecordedRead>) {
        self.capture_read_with_transaction(Some(transaction_id), run)
    }

    fn capture_read_with_transaction<T>(
        &mut self,
        transaction_id: Option<u64>,
        run: impl FnOnce(&mut Self) -> T,
    ) -> (T, Option<crate::replay::RecordedRead>) {
        let generation = self.obd.session_generation();
        if self.is_adapter_configured() && !self.obd.replay_requests && !self.obd.is_recording() {
            self.obd.native_capture = Some(Box::new(match transaction_id {
                Some(id) => crate::replay::ReadCapture::for_transaction(id),
                None => crate::replay::ReadCapture::default(),
            }));
        }
        let result = run(self);
        let recording = self
            .obd
            .native_capture
            .take()
            .filter(|_| self.obd.session_generation() == generation)
            .and_then(|capture| capture.finish());
        (result, recording)
    }

    /// Local adapter handle state only; not a liveness or vehicle check.
    pub fn is_adapter_configured(&self) -> bool {
        self.obd.is_connected()
    }

    /// One local identification read. Never use a banner as a vehicle capability.
    pub fn read_adapter_identity(&mut self) -> Result<AdapterIdentity, NativeReadError> {
        self.read_capabilities = None;
        if !self.is_adapter_configured() {
            return Err(NativeReadError::Disconnected);
        }
        self.obd
            .send_command(&mut Command::new_at(b"ATI"))
            .map_err(NativeReadError::Transport)?;
        let raw = self
            .obd
            .read_until(b'>')
            .map_err(NativeReadError::Transport)?;
        AdapterIdentity::from_ati_reply(&raw).map_err(NativeReadError::Transport)
    }

    /// Explicit read-only probe. Its source inventory is scoped to this adapter
    /// and cleared on disconnect or a new probe; it does not promise liveness.
    pub fn probe_capabilities(&mut self) -> Result<&Pid00Inventory, NativeReadError> {
        if !self.is_adapter_configured() {
            self.read_capabilities = None;
            self.inventory_capabilities = None;
            return Err(NativeReadError::Disconnected);
        }
        self.read_capabilities = None;
        self.inventory_capabilities = None;
        let generation = self.obd.session_generation();
        let inventory = self
            .obd
            .refresh_current_pid00()
            .map_err(NativeReadError::Transport)?;
        self.read_capabilities = Some(ReadCapabilities::from_inventory(inventory, generation));
        Ok(inventory)
    }

    /// Explicit, bounded discovery. A successful current-session result keeps
    /// its initial probe for validating custom Mode 01 reads only.
    /// Retire the last one-shot probe even if the new collection fails.
    pub fn collect_pid_inventory(&mut self) -> Result<PidInventory, CollectionError> {
        self.read_capabilities = None;
        self.inventory_capabilities = None;
        if !self.is_adapter_configured() {
            return Err(CollectionError::Initial(Error::NoConnection));
        }
        let inventory = self.obd.collect_pid_inventory()?;
        self.inventory_capabilities = Some(ReadCapabilities::from_inventory(
            inventory.initial_probe(),
            self.obd.session_generation(),
        ));
        Ok(inventory)
    }

    fn current_capabilities(&self) -> Result<&ReadCapabilities, NativeReadError> {
        if !self.is_adapter_configured() {
            return Err(NativeReadError::Disconnected);
        }
        // A transport failure can retire the connection without going through
        // NativeAdapter::disconnect. Its probe must not survive a reconnect.
        self.read_capabilities
            .as_ref()
            .filter(|probe| probe.generation == self.obd.session_generation())
            .ok_or(NativeReadError::ProbeRequired)
    }

    fn current_inventory_capabilities(&self) -> Result<&ReadCapabilities, NativeReadError> {
        if !self.is_adapter_configured() {
            return Err(NativeReadError::Disconnected);
        }
        self.inventory_capabilities
            .as_ref()
            .filter(|inventory| inventory.generation == self.obd.session_generation())
            .ok_or(NativeReadError::ProbeRequired)
    }

    /// Read one DTC status using this adapter session's last explicit probe.
    /// No retries or automatic probe; a failed response is not an empty result.
    /// Result covers observed responding ECUs only, not every ECU in the vehicle.
    /// The caller must enforce session identity, timing and publication rules.
    pub fn read_can_dtcs(&mut self, service: DtcService) -> Result<DtcRead, NativeReadError> {
        let expected = self.current_capabilities()?.expected_can_sources()?;
        read_dtcs(&expected, service, |command| {
            self.obd.send_command(&mut Command::new_svc(command))?;
            self.obd
                .get_at_response()?
                .raw_response
                .ok_or(Error::InvalidResponse)
        })
    }

    /// One approved Mode 01 request against the most recent explicit probe.
    /// KWP slow and fast replies have the same addressing, so re-check the
    /// adapter report before attributing a legacy response to that protocol.
    pub(crate) fn read_live(
        &mut self,
        pid: LivePid,
        before_deadline: impl Fn() -> bool,
    ) -> Result<LiveRead, NativeReadError> {
        let capabilities = self.current_capabilities()?;
        let protocol = capabilities.protocol;
        if protocol.can_parameters().is_some() {
            check_budget(&before_deadline).map_err(NativeReadError::Transport)?;
            return self.read_can_live(pid);
        }
        let expected = expected_sources(&capabilities.ecus, pid);
        validate_live_request(&expected, pid)?;
        let generation = capabilities.generation;
        let automatic = self.obd.get_protocol_number() == 0;
        self.read_capabilities = None;
        check_budget(&before_deadline).map_err(NativeReadError::Transport)?;
        self.obd
            .send_command(&mut Command::new_pid(pid.command()))
            .map_err(NativeReadError::Transport)?;
        let raw = self
            .obd
            .read_until(b'>')
            .map_err(NativeReadError::Transport)?;
        let result = decode_legacy_read(protocol, &raw, pid, &expected);
        if !matches!(
            result,
            Ok(_)
                | Err(LiveReadError::NegativeResponse { .. }
                    | LiveReadError::MultipleResponses { .. })
        ) {
            return result.map_err(NativeReadError::Live);
        }
        check_budget(&before_deadline).map_err(NativeReadError::Transport)?;
        self.confirm_protocol(protocol, generation, automatic)?;
        result.map_err(NativeReadError::Live)
    }

    fn confirm_protocol(
        &mut self,
        protocol: ObdProtocol,
        generation: u64,
        automatic: bool,
    ) -> Result<(), NativeReadError> {
        let reported = self
            .obd
            .get_reported_protocol()
            .map_err(NativeReadError::Transport)?;
        if reported.protocol != Some(protocol)
            || reported.automatic != automatic
            || self.obd.session_generation() != generation
        {
            return Err(NativeReadError::Transport(Error::InvalidResponse));
        }
        Ok(())
    }

    /// One user-selected frame, never part of a capability probe or retry.
    /// Only the adapter's protocol query may follow a terminal ECU response.
    pub(crate) fn read_frame(
        &mut self,
        requested: Option<LivePid>,
        before_deadline: impl Fn() -> bool,
    ) -> Result<FrameRead, NativeReadError> {
        let capabilities = self.current_capabilities()?;
        let protocol = capabilities.protocol;
        let generation = capabilities.generation;
        let automatic = self.obd.get_protocol_number() == 0;
        let mut request = FrameRequest::new(protocol, &capabilities.ecus, requested)?;
        self.read_capabilities = None;
        let budget = || check_budget(&before_deadline).map_err(NativeReadError::Transport);

        let read = loop {
            budget()?;
            if self.obd.session_generation() != generation {
                return Err(NativeReadError::ProbeRequired);
            }
            self.obd
                .send_command(&mut Command::new_frame(&request))
                .map_err(NativeReadError::Transport)?;
            let raw = self
                .obd
                .read_until(b'>')
                .map_err(NativeReadError::Transport)?;
            match request.advance(&raw)? {
                FrameStep::Next(next) => request = next,
                FrameStep::Complete(read) => break read,
            }
        };
        budget()?;
        self.confirm_protocol(protocol, generation, automatic)?;
        budget()?;
        Ok(read)
    }

    /// Read one supported standard measurement, preserving ECU provenance.
    /// Uses the last explicit session probe; it does not auto-probe or retry.
    pub fn read_can_live(&mut self, pid: LivePid) -> Result<LiveRead, NativeReadError> {
        let capabilities = self.current_capabilities()?;
        if capabilities.protocol.can_parameters().is_none() {
            return Err(NativeReadError::UnsupportedProtocol);
        }
        let expected = expected_sources(&capabilities.ecus, pid);
        read_live(&expected, pid, |command| {
            self.obd.send_command(&mut Command::new_pid(command))?;
            self.obd
                .get_at_response()?
                .raw_response
                .ok_or(Error::InvalidResponse)
        })
    }

    /// Explicit one-shot MAP/MAF read. Capability, configuration and
    /// measurement replies are collected in this operation and never cached.
    pub fn read_can_configured_live(
        &mut self,
        pid: LivePid,
        before_deadline: impl Fn() -> bool,
    ) -> Result<ConfiguredLiveRead, NativeReadError> {
        let protocol = self.current_capabilities()?.protocol;
        if protocol.can_parameters().is_none() {
            return Err(NativeReadError::UnsupportedProtocol);
        }
        if !pid.requires_verified_ecu_scale() {
            return Err(NativeReadError::Scaling(ScalingError::UnsupportedPid(
                pid.number(),
            )));
        }

        let generation = self.obd.session_generation();
        self.read_capabilities = None;
        self.inventory_capabilities = None;
        check_budget(&before_deadline).map_err(NativeReadError::Transport)?;
        let inventory = self
            .obd
            .collect_pid_inventory()
            .map_err(NativeReadError::Inventory)?;
        check_budget(&before_deadline).map_err(NativeReadError::Transport)?;
        if self.obd.session_generation() != generation || inventory.protocol() != protocol {
            return Err(NativeReadError::ProbeRequired);
        }
        let inventory = CanPidInventory::from_complete_inventory(inventory).map_err(|error| {
            if error == crate::pid_support::PidRangeError::UnsupportedProtocol {
                NativeReadError::UnsupportedProtocol
            } else {
                NativeReadError::ProbeRequired
            }
        })?;
        let configuration_pid = match pid.number() {
            0x0B => 0x4F,
            0x10 => 0x50,
            number => {
                return Err(NativeReadError::Scaling(ScalingError::UnsupportedPid(
                    number,
                )))
            }
        };
        let expected = inventory.reported_can_sources(pid.number());
        if expected.is_empty() {
            return Err(NativeReadError::Scaling(
                ScalingError::NoSupportedMeasurement(pid.number()),
            ));
        }
        let mut configuration_required = false;
        for source in expected {
            match inventory.support(source.into(), configuration_pid) {
                PidSupport::ReportedSupported => configuration_required = true,
                PidSupport::ReportedUnsupported => {}
                PidSupport::Unknown => {
                    return Err(NativeReadError::Scaling(
                        ScalingError::UnknownConfigurationSupport(source),
                    ));
                }
            }
        }

        let configuration_raw = if configuration_required {
            let command: &[u8; 4] = if configuration_pid == 0x4F {
                b"014F"
            } else {
                b"0150"
            };
            Some(self.read_can_pid_raw(command, &before_deadline)?)
        } else {
            None
        };
        let measurement_raw = self.read_can_pid_raw(pid.command(), &before_deadline)?;
        if self.obd.session_generation() != generation {
            return Err(NativeReadError::ProbeRequired);
        }
        let measurements = decode_map_maf_with_inventory(
            &inventory,
            pid.number(),
            &measurement_raw,
            configuration_raw.as_deref(),
        )?;
        configured_live_read(pid, measurements).map_err(NativeReadError::Scaling)
    }

    fn read_can_pid_raw(
        &mut self,
        command: &[u8; 4],
        before_deadline: &impl Fn() -> bool,
    ) -> Result<String, NativeReadError> {
        check_budget(before_deadline).map_err(NativeReadError::Transport)?;
        self.obd
            .send_command(&mut Command::new_pid(command))
            .map_err(NativeReadError::Transport)?;
        let response = self
            .obd
            .get_at_response()
            .map_err(NativeReadError::Transport)?;
        let raw = response
            .raw_response
            .ok_or(NativeReadError::Transport(Error::InvalidResponse))?;
        let raw = crate::response::strip_searching_status_lines(&raw);
        if crate::response::is_explicit_no_data(&raw) {
            return Err(NativeReadError::Live(LiveReadError::NoData));
        }
        Ok(raw.into_owned())
    }

    /// Read Mode 01 PID 01 once, limited to ECUs that advertised PID 01.
    /// The result preserves unsupported and missing ECUs separately.
    pub fn read_can_readiness(&mut self) -> Result<ReadinessRead, NativeReadError> {
        let capabilities = self.current_capabilities()?;
        if capabilities.protocol.can_parameters().is_none() {
            return Err(NativeReadError::UnsupportedProtocol);
        }
        self.read_readiness()
    }

    pub(crate) fn read_readiness(&mut self) -> Result<ReadinessRead, NativeReadError> {
        self.read_readiness_while(|| true)
    }

    pub(crate) fn read_readiness_while(
        &mut self,
        before_deadline: impl Fn() -> bool,
    ) -> Result<ReadinessRead, NativeReadError> {
        let capabilities = self.current_capabilities()?;
        if capabilities.ecus.is_empty() {
            return Err(NativeReadError::ProbeRequired);
        }

        let mut supported_sources = Vec::new();
        let mut unsupported_sources = Vec::new();
        for ecu in &capabilities.ecus {
            match ecu.support(0x01) {
                crate::pid_support::PidSupport::ReportedSupported => {
                    supported_sources.push(ecu.source());
                }
                crate::pid_support::PidSupport::ReportedUnsupported => {
                    unsupported_sources.push(ecu.source());
                }
                crate::pid_support::PidSupport::Unknown => {
                    return Err(NativeReadError::ProbeRequired);
                }
            }
        }

        let protocol = capabilities.protocol;
        if protocol.can_parameters().is_none() {
            let generation = capabilities.generation;
            let automatic = self.obd.get_protocol_number() == 0;
            let result = request_readiness(
                &supported_sources,
                &unsupported_sources,
                |command| {
                    self.read_capabilities = None;
                    check_budget(&before_deadline)?;
                    self.obd.send_command(&mut Command::new_pid(command))?;
                    self.obd.read_until(b'>')
                },
                |raw, expected| {
                    let replies = parse_probed_legacy_replies(
                        protocol,
                        raw,
                        expected,
                        |_| NativeReadError::Transport(Error::InvalidResponse),
                        NativeReadError::UnexpectedSource,
                    )?;
                    Ok(decode_legacy_readiness_replies(replies)?)
                },
            );
            if matches!(
                result,
                Ok(ReadinessRead {
                    status: ReadinessReadStatus::Observed,
                    ..
                }) | Err(NativeReadError::LegacyReadiness(
                    ReadinessDecodeError::NegativeResponse { .. }
                        | ReadinessDecodeError::MultipleResponses { .. }
                ))
            ) {
                check_budget(&before_deadline).map_err(NativeReadError::Transport)?;
                self.confirm_protocol(protocol, generation, automatic)?;
            }
            return result;
        }

        read_readiness(&supported_sources, &unsupported_sources, |command| {
            check_budget(&before_deadline)?;
            self.obd.send_command(&mut Command::new_pid(command))?;
            self.obd
                .get_at_response()?
                .raw_response
                .ok_or(Error::InvalidResponse)
        })
    }

    /// One explicit action. Each legacy step requires the complete result
    /// of the previous one and a matching protocol report in this session.
    pub(crate) fn read_vin(
        &mut self,
        before_deadline: impl Fn() -> bool,
    ) -> Result<VinRead, NativeReadError> {
        use crate::vin_transaction::{LegacyVinRequest, LegacyVinStep};

        let capabilities = self.current_capabilities()?;
        let protocol = capabilities.protocol;
        if protocol.can_parameters().is_some() {
            check_budget(&before_deadline).map_err(NativeReadError::Transport)?;
            return self.read_can_vin();
        }
        let generation = capabilities.generation;
        let automatic = self.obd.get_protocol_number() == 0;
        let expected: Vec<_> = capabilities.ecus.iter().map(|ecu| ecu.source()).collect();
        if expected.is_empty() {
            return Err(NativeReadError::ProbeRequired);
        }
        self.read_capabilities = None;
        let mut request = LegacyVinRequest::new(expected);
        // Only Support -> Count -> Value. No continuation on a refusal.
        loop {
            check_budget(&before_deadline).map_err(NativeReadError::Transport)?;
            self.obd
                .send_command(&mut Command::new_pid(request.command()))
                .map_err(NativeReadError::Transport)?;
            let raw = self
                .obd
                .read_until(b'>')
                .map_err(NativeReadError::Transport)?;
            if crate::response::is_explicit_no_data(&crate::response::strip_searching_status_lines(
                &raw,
            )) {
                return Ok(request.no_data());
            }
            let frames = crate::protocol::parse_legacy_messages(protocol, &raw)
                .map_err(|_| NativeReadError::Transport(Error::InvalidResponse))?;
            let result = request.advance(frames);
            if matches!(result, Ok(_) | Err(VinTransactionError::Refusals { .. })) {
                check_budget(&before_deadline).map_err(NativeReadError::Transport)?;
                self.confirm_protocol(protocol, generation, automatic)?;
            }
            match result? {
                LegacyVinStep::Next(next) => request = next,
                LegacyVinStep::Complete(read) => return Ok(read),
            }
        }
    }

    /// Read Mode 09 PID 02 once and preserve each validated ECU reply.
    /// Uses this adapter session's last explicit PID 00 probe; VIN values stay
    /// in memory only.
    pub fn read_can_vin(&mut self) -> Result<VinRead, NativeReadError> {
        let expected = self.current_capabilities()?.expected_can_sources()?;
        read_vin(&expected, |command| {
            self.obd.send_command(&mut Command::new_pid(command))?;
            let response = self.obd.get_at_response()?;
            response.raw_response.ok_or(Error::InvalidResponse)
        })
    }

    /// Read one explicitly selected user-defined Mode 22 DID over classic CAN.
    /// Mode 01 requires a typed request carrying support from the current
    /// completed inventory. This method never retries.
    pub fn read_can_custom_pid(
        &mut self,
        definition: &CustomPidDefinition,
    ) -> Result<CustomPidRead, NativeReadError> {
        if definition.mode() == CustomPidMode::Mode01 {
            return Err(CustomPidReadError::SupportNotVerified.into());
        }
        let expected = self.current_capabilities()?.expected_can_sources()?;
        read_custom_pid(&expected, definition, || {
            self.obd
                .send_command(&mut Command::new_mode22(definition.identifier()))?;
            self.obd
                .get_at_response()?
                .raw_response
                .ok_or(Error::InvalidResponse)
        })
    }

    pub(crate) fn read_can_custom_pid_request(
        &mut self,
        request: &CustomPidReadRequest,
    ) -> Result<CustomPidRead, NativeReadError> {
        let current_sources = match request.definition().mode() {
            CustomPidMode::Mode01 => self
                .current_inventory_capabilities()?
                .expected_can_sources()?,
            CustomPidMode::Mode22 => self.current_capabilities()?.expected_can_sources()?,
        };
        let expected = request.expected_sources();
        if expected.is_empty() {
            return Err(CustomPidReadError::NoExpectedSources.into());
        }
        if let Some(source) = expected
            .iter()
            .copied()
            .find(|source| !current_sources.contains(source))
        {
            return Err(CustomPidReadError::UnexpectedSource(source).into());
        }
        let definition = request.definition();
        read_custom_pid(expected, definition, || {
            let mut command = match definition.mode() {
                CustomPidMode::Mode01 => {
                    let pid = definition.mode01_pid().ok_or(Error::InvalidResponse)?;
                    Command::new_mode01(pid)
                }
                CustomPidMode::Mode22 => Command::new_mode22(definition.identifier()),
            };
            self.obd.send_command(&mut command)?;
            self.obd
                .get_at_response()?
                .raw_response
                .ok_or(Error::InvalidResponse)
        })
    }

    pub fn disconnect(&mut self) {
        self.read_capabilities = None;
        self.inventory_capabilities = None;
        self.obd.disconnect();
    }
}

fn configured_live_read(
    pid: LivePid,
    measurements: Vec<CapabilityScaledMeasurement>,
) -> Result<ConfiguredLiveRead, ScalingError> {
    let mut readings = Vec::with_capacity(measurements.len());
    let mut evidence = Vec::with_capacity(measurements.len());
    for measurement in measurements {
        let ecu = measurement.ecu;
        let (value, unit) = match (pid.number(), measurement.value) {
            (0x0B, ConfiguredValue::MapKpa(value)) => (value, Unit::KiloPascal),
            (0x10, ConfiguredValue::MafGramsPerSecond(value)) => (value, Unit::GramsPerSecond),
            _ => return Err(ScalingError::InvalidMeasurement(ecu)),
        };
        let narrowed = value as f32;
        if !value.is_finite() || !narrowed.is_finite() || (value != 0.0 && narrowed == 0.0) {
            return Err(ScalingError::InvalidMeasurement(ecu));
        }
        let source = ecu.into();
        let mut payload = Vec::with_capacity(measurement.raw.len() + 2);
        payload.extend_from_slice(&[0x41, pid.number()]);
        payload.extend_from_slice(&measurement.raw);
        readings.push(EcuLiveReading {
            source,
            value: Scalar::new(narrowed, unit, None),
            payload,
        });
        let evidence_kind = match measurement.evidence {
            ScaleEvidence::ReportedUnsupported => LiveScaleEvidenceKind::ReportedUnsupported,
            ScaleEvidence::ExplicitConfiguration(raw) => {
                LiveScaleEvidenceKind::ExplicitConfiguration(raw)
            }
        };
        evidence.push(LiveScaleEvidence {
            source,
            configuration_pid: measurement.configuration_pid,
            evidence: evidence_kind,
        });
    }
    Ok(ConfiguredLiveRead::new(
        LiveRead {
            pid,
            readings,
            missing_sources: Vec::new(),
        },
        evidence,
    ))
}

// Admission at the worker boundary cannot cover time spent waiting for
// earlier replies in a multi-command read.
fn check_budget(before_deadline: &impl Fn() -> bool) -> Result<(), Error> {
    before_deadline()
        .then_some(())
        .ok_or(Error::ReplyDeadlineExceeded)
}

fn validate_live_request(expected: &[EcuSource], pid: LivePid) -> Result<(), NativeReadError> {
    if expected.is_empty() {
        return Err(LiveReadError::NotReportedSupported.into());
    }
    if pid.requires_verified_ecu_scale() {
        return Err(NativeReadError::UnresolvedLiveScale);
    }
    Ok(())
}

fn read_live(
    expected: &[EcuSource],
    pid: LivePid,
    request: impl FnOnce(&[u8; 4]) -> Result<String, Error>,
) -> Result<LiveRead, NativeReadError> {
    validate_live_request(expected, pid)?;
    let raw = request(pid.command()).map_err(NativeReadError::Transport)?;
    Ok(decode_can_read(&raw, pid, expected)?)
}

fn read_custom_pid(
    expected: &[EcuSource],
    definition: &CustomPidDefinition,
    request: impl FnOnce() -> Result<String, Error>,
) -> Result<CustomPidRead, NativeReadError> {
    if expected.is_empty() {
        return Err(CustomPidReadError::NoExpectedSources.into());
    }
    let raw = request().map_err(NativeReadError::Transport)?;
    Ok(decode_custom_pid_response(&raw, definition, expected)?)
}

fn read_readiness(
    expected: &[EcuSource],
    unsupported_sources: &[EcuSource],
    request: impl FnOnce(&[u8; 4]) -> Result<String, Error>,
) -> Result<ReadinessRead, NativeReadError> {
    request_readiness(expected, unsupported_sources, request, |raw, expected| {
        let replies = parse_probed_can_replies(
            raw,
            expected,
            |error| NativeReadError::Readiness(ReadinessDecodeError::Transport(error)),
            NativeReadError::UnexpectedSource,
        )?;
        Ok(decode_readiness_replies(replies)?)
    })
}

fn request_readiness(
    expected: &[EcuSource],
    unsupported_sources: &[EcuSource],
    request: impl FnOnce(&[u8; 4]) -> Result<String, Error>,
    decode: impl FnOnce(&str, &[EcuSource]) -> Result<Vec<EcuReadiness>, NativeReadError>,
) -> Result<ReadinessRead, NativeReadError> {
    if expected.is_empty() {
        return Ok(ReadinessRead {
            status: ReadinessReadStatus::Unsupported,
            replies: Vec::new(),
            missing_sources: Vec::new(),
            unsupported_sources: unsupported_sources.to_vec(),
        });
    }

    let raw = request(b"0101").map_err(NativeReadError::Transport)?;
    if crate::response::is_explicit_no_data(&raw) {
        return Ok(ReadinessRead {
            status: ReadinessReadStatus::NoData,
            replies: Vec::new(),
            missing_sources: expected.to_vec(),
            unsupported_sources: unsupported_sources.to_vec(),
        });
    }

    let replies = decode(&raw, expected)?;
    let missing_sources = expected
        .iter()
        .copied()
        .filter(|source| !replies.iter().any(|reply| reply.source == *source))
        .collect();
    Ok(ReadinessRead {
        status: ReadinessReadStatus::Observed,
        replies,
        missing_sources,
        unsupported_sources: unsupported_sources.to_vec(),
    })
}

fn read_vin(
    expected: &[EcuSource],
    request: impl FnOnce(&[u8; 4]) -> Result<String, Error>,
) -> Result<VinRead, NativeReadError> {
    if expected.is_empty() {
        return Err(NativeReadError::ProbeRequired);
    }
    let raw = match request(b"0902") {
        Ok(raw) => raw,
        Err(Error::NoData) => return Ok(VinRead::no_data(expected)),
        Err(error) => return Err(NativeReadError::Transport(error)),
    };
    let raw = crate::response::strip_searching_status_lines(&raw);
    if crate::response::is_explicit_no_data(&raw) {
        return Ok(VinRead::no_data(expected));
    }
    Ok(decode_elm_vin_transaction(&raw, expected)?)
}

fn read_dtcs(
    expected: &[EcuSource],
    service: DtcService,
    request: impl FnOnce(&[u8; 2]) -> Result<String, Error>,
) -> Result<DtcRead, NativeReadError> {
    if expected.is_empty() {
        return Err(NativeReadError::ProbeRequired);
    }
    let raw = request(service.request()).map_err(NativeReadError::Transport)?;
    if crate::response::is_explicit_no_data(&raw) {
        return Err(NativeReadError::NoDtcData);
    }
    let evidence = DtcFailureEvidence::from_response(&raw);
    let can_replies = parse_probed_can_replies(
        &raw,
        expected,
        |error| NativeReadError::Dtc(DtcTransactionError::Transport(error)),
        NativeReadError::UnexpectedSource,
    )
    .map_err(|error| NativeReadError::DtcResponse {
        source: Box::new(error),
        evidence: evidence.clone(),
    })?;
    let replies =
        decode_dtc_replies(can_replies, service).map_err(|error| NativeReadError::DtcResponse {
            source: Box::new(NativeReadError::Dtc(error)),
            evidence,
        })?;
    let missing_sources = expected
        .iter()
        .copied()
        .filter(|source| {
            !replies
                .iter()
                .any(|reply| EcuSource::from(reply.ecu) == *source)
        })
        .collect();
    Ok(DtcRead::from_can(service, replies, missing_sources))
}

fn protocol_number(selection: ProtocolSelection) -> u8 {
    match selection {
        ProtocolSelection::Automatic => 0,
        ProtocolSelection::Manual(protocol) => protocol as u8,
    }
}

fn connect_selected(
    already_configured: bool,
    target: &ConnectionTarget,
    discover: impl FnOnce() -> serialport::Result<SerialPortInventory>,
    initialize: impl FnOnce(&str, u32, u8) -> Result<(), Error>,
) -> Result<(), AdapterConnectionError> {
    if already_configured {
        return Err(AdapterConnectionError::AlreadyConfigured);
    }
    // The legacy engine interprets this exact name as synthetic replay.
    if target.port() == "DEMO MODE" {
        return Err(AdapterConnectionError::SyntheticTarget);
    }
    let inventory = discover().map_err(AdapterConnectionError::Discovery)?;
    if !inventory.names().iter().any(|name| name == target.port()) {
        return Err(AdapterConnectionError::PortUnavailable);
    }
    initialize(
        target.port(),
        target.baud_rate(),
        protocol_number(target.protocol()),
    )
    .map_err(AdapterConnectionError::Initialization)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapter_discovery::discover_with;
    use crate::isotp::CanId;
    use crate::vin_transaction::VinReadStatus;
    use std::num::NonZeroU32;

    mod can29;
    mod capture;
    mod configured_live;
    mod freeze_frame;
    mod legacy;
    mod legacy_dtcs;
    mod legacy_vin;

    fn inventory(names: &[&str]) -> SerialPortInventory {
        discover_with(|| {
            Ok(names
                .iter()
                .map(|name| serialport::SerialPortInfo {
                    port_name: (*name).into(),
                    port_type: serialport::SerialPortType::Unknown,
                })
                .collect())
        })
        .expect("inventory")
    }

    fn target(name: &str, protocol: u8) -> ConnectionTarget {
        inventory(&[name])
            .select(
                name,
                NonZeroU32::new(38_400).expect("nonzero"),
                ProtocolSelection::try_from(protocol).expect("protocol"),
            )
            .expect("target")
    }

    fn oil_temperature_pid() -> CustomPidDefinition {
        CustomPidDefinition::new(
            "Oil temperature",
            "F40D",
            1,
            "A - 40",
            "°C",
            "Workshop manual p. 12",
        )
        .expect("valid custom PID")
    }

    #[test]
    fn disconnected_adapter_cannot_probe_or_read_dtcs() {
        let mut adapter = NativeAdapter::new();
        let custom_pid = oil_temperature_pid();
        assert!(matches!(
            adapter.probe_capabilities(),
            Err(NativeReadError::Disconnected)
        ));
        assert!(matches!(
            adapter.read_can_dtcs(DtcService::Confirmed),
            Err(NativeReadError::Disconnected)
        ));
        assert!(matches!(
            adapter.read_can_live(LivePid::EngineSpeed),
            Err(NativeReadError::Disconnected)
        ));
        assert!(matches!(
            adapter.read_can_readiness(),
            Err(NativeReadError::Disconnected)
        ));
        assert!(matches!(
            adapter.read_can_vin(),
            Err(NativeReadError::Disconnected)
        ));
        assert!(matches!(
            adapter.read_can_custom_pid(&custom_pid),
            Err(NativeReadError::Disconnected)
        ));
    }

    #[test]
    fn native_inventory_follows_each_source_without_arming_or_repeating_a_read() {
        use crate::pid_support::PidSupport;
        let mut adapter = NativeAdapter::new();
        assert!(matches!(
            adapter.collect_pid_inventory(),
            Err(CollectionError::Initial(Error::NoConnection))
        ));
        let writes = adapter.obd.attach_scripted_port(&[
            b"7E8 06 41 00 80 10 00 00\r>",
            b"A6\r>",
            b"7E8 06 41 00 80 10 00 01\r7E9 06 41 00 80 00 00 00\r>",
            b"A6\r>",
            b"7E8 06 41 20 80 00 00 01\r>",
            b"7E8 06 41 40 40 00 00 00\r>",
            b"A6\r>",
            b"7E8 04 41 0C 1A F8\r>",
        ]);
        adapter.probe_capabilities().unwrap();
        assert!(adapter.current_capabilities().is_ok());
        let inventory = adapter.collect_pid_inventory().unwrap();
        assert_eq!(inventory.protocol(), ObdProtocol::Can11At500);
        assert!(inventory.next_base().is_none());
        let a = EcuSource::Can11(0x7E8);
        let b = EcuSource::Can11(0x7E9);
        assert_eq!(inventory.support(a, 0x21), PidSupport::ReportedSupported);
        assert_eq!(inventory.support(a, 0x41), PidSupport::ReportedUnsupported);
        assert_eq!(inventory.support(a, 0x42), PidSupport::ReportedSupported);
        assert_eq!(inventory.support(b, 0x21), PidSupport::Unknown);
        assert_eq!(inventory.support(b, 0x42), PidSupport::Unknown);
        assert_eq!(inventory.support(a, 0x61), PidSupport::Unknown);
        assert!(matches!(
            adapter.read_can_live(LivePid::EngineSpeed),
            Err(NativeReadError::ProbeRequired)
        ));
        let definition = CustomPidDefinition::new_for_mode(
            CustomPidMode::Mode01,
            "Engine speed",
            "0C",
            2,
            "(A * 256 + B) / 4",
            "RPM",
            "synthetic inventory fixture",
        )
        .unwrap();
        let request = CustomPidReadRequest::new(definition.clone(), vec![a]);
        let read = adapter.read_can_custom_pid_request(&request).unwrap();
        assert!(matches!(
            &read.replies[0].status,
            crate::custom_pid::CustomPidEcuStatus::Value(value) if value.value == 1726.0
        ));
        assert!(matches!(
            adapter.read_can_custom_pid(&definition),
            Err(NativeReadError::CustomPid(
                CustomPidReadError::SupportNotVerified
            ))
        ));
        assert!(adapter.obd.current_pid00().is_none());
        assert_eq!(
            writes(),
            b"ATZ\rATE0\rATL0\rATH1\rATSP0\r0100\rAT DPN\r0100\rAT DPN\r0120\r0140\rAT DPN\r010C\r"
        );
    }

    #[test]
    fn native_inventory_discards_missing_sources_and_protocol_changes() {
        use crate::pid_support::PidRangeError;
        let mut adapter = NativeAdapter::new();
        let writes = adapter.obd.attach_scripted_port(&[
            b"7E8 06 41 00 80 00 00 01\r7E9 06 41 00 80 00 00 01\r>",
            b"A6\r>",
            b"7E8 06 41 20 80 00 00 01\r>",
        ]);
        assert!(matches!(
            adapter.collect_pid_inventory(),
            Err(CollectionError::InvalidRange {
                base: 0x20,
                error: PidRangeError::MissingSource
            })
        ));
        assert_eq!(
            writes(),
            b"ATZ\rATE0\rATL0\rATH1\rATSP0\r0100\rAT DPN\r0120\r"
        );
        let mut adapter = NativeAdapter::new();
        let writes = adapter.obd.attach_scripted_port(&[
            b"7E8 06 41 00 80 00 00 01\r>",
            b"A6\r>",
            b"7E8 06 41 20 80 00 00 00\r>",
            b"A7\r>",
        ]);
        assert!(matches!(
            adapter.collect_pid_inventory(),
            Err(CollectionError::ProtocolChanged)
        ));
        assert_eq!(
            writes(),
            b"ATZ\rATE0\rATL0\rATH1\rATSP0\r0100\rAT DPN\r0120\rAT DPN\r"
        );
    }

    #[test]
    fn adapter_identity_sends_only_ati_and_retires_the_vehicle_probe() {
        let mut adapter = NativeAdapter::new();
        assert!(matches!(
            adapter.read_adapter_identity(),
            Err(NativeReadError::Disconnected)
        ));
        let written = adapter.obd.attach_scripted_port(&[
            b"7E8 06 41 00 80 10 00 00\r>",
            b"A6\r>",
            b"ATI\rELM327 v1.5\r>",
        ]);
        adapter.probe_capabilities().unwrap();
        assert_eq!(
            adapter.read_adapter_identity().unwrap().as_str(),
            "ELM327 v1.5"
        );
        assert!(matches!(
            adapter.read_can_dtcs(DtcService::Confirmed),
            Err(NativeReadError::ProbeRequired)
        ));
        assert_eq!(
            written(),
            b"ATZ\rATE0\rATL0\rATH1\rATSP0\r0100\rAT DPN\rATI\r"
        );
    }

    #[test]
    fn adapter_identity_faults_do_not_publish_a_banner_or_retry() {
        for response in [
            b"ATZ\rELM327 v1.5\r>".as_slice(),
            b"\0ELM327 v1.5\r>",
            b"ELM327 v1.5\rLV RESET\r>",
            b"ELM327 v1.5\rBUFFER FULL\r>",
            b"ATI\rNO DATA\r>",
        ] {
            let mut adapter = NativeAdapter::new();
            let written = adapter.obd.attach_scripted_port(&[response]);
            let result = adapter.read_adapter_identity();
            match response {
                b"ELM327 v1.5\rLV RESET\r>" => {
                    assert!(matches!(
                        result,
                        Err(NativeReadError::Transport(Error::AdapterReset("LV RESET")))
                    ));
                    assert!(!adapter.is_adapter_configured());
                }
                b"ELM327 v1.5\rBUFFER FULL\r>" => assert!(matches!(
                    result,
                    Err(NativeReadError::Transport(Error::AdapterBufferFull))
                )),
                b"ATI\rNO DATA\r>" => assert!(matches!(
                    result,
                    Err(NativeReadError::Transport(Error::NoData))
                )),
                _ => assert!(matches!(
                    result,
                    Err(NativeReadError::Transport(Error::InvalidResponse))
                )),
            }
            assert_eq!(written(), b"ATZ\rATE0\rATL0\rATH1\rATSP0\rATI\r");
        }
    }

    #[test]
    fn native_reads_require_a_fresh_probe_after_transport_reset() {
        let mut adapter = NativeAdapter::new();
        let original = adapter.obd.attach_scripted_port(&[
            b"7E8 06 41 00 80 10 00 00\r>",
            b"A6\r>",
            b"7E8 04 41 0C 0F A0\r>",
            b"LV RESET\r>",
        ]);
        adapter.probe_capabilities().unwrap();
        let speed = adapter.read_can_live(LivePid::EngineSpeed).unwrap();
        assert_eq!(speed.readings[0].source, EcuSource::Can11(0x7E8));
        assert_eq!(speed.readings[0].value.value, 1000.0);
        assert!(matches!(
            adapter.read_can_dtcs(DtcService::Confirmed),
            Err(NativeReadError::Transport(Error::AdapterReset("LV RESET")))
        ));
        assert_eq!(
            original(),
            b"ATZ\rATE0\rATL0\rATH1\rATSP0\r0100\rAT DPN\r010C\r03\r"
        );
        assert!(!adapter.is_adapter_configured());
        assert!(matches!(
            adapter.read_can_vin(),
            Err(NativeReadError::Disconnected)
        ));

        // The transport retired itself, without NativeAdapter::disconnect.
        let replacement = adapter.obd.attach_scripted_port(&[
            b"7E9 06 41 00 80 10 00 00\r>",
            b"A6\r>",
            b"7E9 04 41 0C 00 00\r>",
            b"7E9 02 43 00\r>",
        ]);
        let custom = oil_temperature_pid();
        let blocked = [
            matches!(
                adapter.read_can_live(LivePid::EngineSpeed),
                Err(NativeReadError::ProbeRequired)
            ),
            matches!(
                adapter.read_can_dtcs(DtcService::Confirmed),
                Err(NativeReadError::ProbeRequired)
            ),
            matches!(
                adapter.read_can_readiness(),
                Err(NativeReadError::ProbeRequired)
            ),
            matches!(adapter.read_can_vin(), Err(NativeReadError::ProbeRequired)),
            matches!(
                adapter.read_can_custom_pid(&custom),
                Err(NativeReadError::ProbeRequired)
            ),
        ];
        assert_eq!(
            blocked,
            [true; 5],
            "unexpected requests: {:?}",
            String::from_utf8_lossy(&replacement())
        );
        assert_eq!(replacement(), b"ATZ\rATE0\rATL0\rATH1\rATSP0\r");

        adapter.probe_capabilities().unwrap();
        let idle = adapter.read_can_live(LivePid::EngineSpeed).unwrap();
        assert_eq!(idle.readings[0].source, EcuSource::Can11(0x7E9));
        assert_eq!(idle.readings[0].value.value, 0.0);
        let dtcs = adapter.read_can_dtcs(DtcService::Confirmed).unwrap();
        assert_eq!(dtcs.replies[0].ecu, EcuSource::Can11(0x7E9));
        assert!(dtcs.replies[0].codes.is_empty());
        assert!(dtcs.missing_sources.is_empty());
        assert_eq!(
            replacement(),
            b"ATZ\rATE0\rATL0\rATH1\rATSP0\r0100\rAT DPN\r010C\r03\r"
        );
    }

    #[test]
    fn failed_native_reprobe_drops_previous_sources_without_disconnecting() {
        let mut adapter = NativeAdapter::new();
        let writes = adapter.obd.attach_scripted_port(&[
            b"7E8 06 41 00 80 10 00 00\r>",
            b"A6\r>",
            b"NO DATA\r>",
            b"7E8 06 41 00 80 10 00 00\r>",
            b"A6\r>",
            b"7E9 06 41 00 80 10 00 00\r>",
            b"NO DATA\r>",
            b"7E9 06 41 00 80 10 00 00\r>",
            b"A6\r>",
            b"7E9 04 41 0C 0F A0\r>",
        ]);
        // Start each failure (missing bitmap, missing protocol) with a valid probe.
        for _ in 0..2 {
            adapter.probe_capabilities().unwrap();
            assert!(matches!(
                adapter.probe_capabilities(),
                Err(NativeReadError::Transport(Error::NoData))
            ));
            assert!(adapter.is_adapter_configured());
            assert!(matches!(
                adapter.read_can_live(LivePid::EngineSpeed),
                Err(NativeReadError::ProbeRequired)
            ));
        }
        adapter.probe_capabilities().unwrap();
        let live = adapter.read_can_live(LivePid::EngineSpeed).unwrap();
        assert_eq!(live.readings.len(), 1);
        assert_eq!(live.readings[0].source, EcuSource::Can11(0x7E9));
        assert_eq!(live.readings[0].value.value, 1000.0);
        assert!(live.missing_sources.is_empty());
        assert_eq!(
            writes(),
            b"ATZ\rATE0\rATL0\rATH1\rATSP0\r0100\rAT DPN\r0100\r0100\rAT DPN\r0100\rAT DPN\r0100\rAT DPN\r010C\r"
        );
    }

    #[test]
    fn native_probe_expires_across_100_resets_with_the_same_ecu_address() {
        let mut adapter = NativeAdapter::new();
        for cycle in 0..100 {
            let writes = adapter.obd.attach_scripted_port(&[
                b"7E8 06 41 00 80 10 00 00\r>",
                b"A6\r>",
                b"7E8 04 41 0C 00 00\r>",
                b"ERR94\r>",
            ]);
            assert!(
                matches!(
                    adapter.read_can_live(LivePid::EngineSpeed),
                    Err(NativeReadError::ProbeRequired)
                ),
                "cycle {cycle}"
            );
            adapter.probe_capabilities().unwrap();
            let live = adapter.read_can_live(LivePid::EngineSpeed).unwrap();
            assert_eq!(live.readings[0].source, EcuSource::Can11(0x7E8));
            assert_eq!(live.readings[0].value.value, 0.0);
            assert!(matches!(
                adapter.read_can_vin(),
                Err(NativeReadError::Transport(Error::AdapterReset("ERR94")))
            ));
            assert!(!adapter.is_adapter_configured());
            assert_eq!(
                writes(),
                b"ATZ\rATE0\rATL0\rATH1\rATSP0\r0100\rAT DPN\r010C\r0902\r"
            );
        }
    }

    #[test]
    fn missing_checkpoint_never_dispatches() {
        assert!(matches!(
            read_dtcs(&[], DtcService::Confirmed, |_| panic!("must not dispatch")),
            Err(NativeReadError::ProbeRequired)
        ));
    }

    #[test]
    fn unsupported_live_pid_never_dispatches() {
        assert!(matches!(
            read_live(&[], LivePid::EngineSpeed, |_| panic!("must not dispatch")),
            Err(NativeReadError::Live(LiveReadError::NotReportedSupported))
        ));
    }

    #[test]
    fn live_reads_with_unverified_ecu_scale_never_dispatch() {
        for pid in [LivePid::ManifoldAbsolutePressure, LivePid::MassAirFlow] {
            for source in [EcuSource::Can11(0x7E8), EcuSource::Can29(0x18DAF110)] {
                assert!(matches!(
                    read_live(&[source], pid, |_| panic!("must not dispatch")),
                    Err(NativeReadError::UnresolvedLiveScale)
                ));
            }
        }
    }

    #[test]
    fn live_reads_dispatch_only_the_requested_standard_pid() {
        let expected = [EcuSource::Can11(0x7E8)];
        for (pid, command, raw) in [
            (LivePid::EngineLoad, b"0104", "7E8 03 41 04 FF"),
            (LivePid::CoolantTemperature, b"0105", "7E8 03 41 05 40"),
            (LivePid::EngineSpeed, b"010C", "7E8 04 41 0C 00 00"),
            (LivePid::VehicleSpeed, b"010D", "7E8 03 41 0D 00"),
            (LivePid::IntakeAirTemperature, b"010F", "7E8 03 41 0F 40"),
            (LivePid::ThrottlePosition, b"0111", "7E8 03 41 11 80"),
        ] {
            let result = read_live(&expected, pid, |actual| {
                assert_eq!(actual, command);
                Ok(raw.into())
            })
            .expect("live read");
            assert_eq!(result.pid, pid);
            assert_eq!(result.readings[0].source, expected[0]);
            assert!(result.missing_sources.is_empty());
        }
    }

    #[test]
    fn custom_pid_dispatches_only_one_typed_did_and_preserves_reply_status() {
        let definition = oil_temperature_pid();
        let expected = [EcuSource::Can11(0x7E8), EcuSource::Can11(0x7E9)];
        let mut calls = 0;
        let read = read_custom_pid(&expected, &definition, || {
            calls += 1;
            assert_eq!(definition.identifier(), 0xF40D);
            Ok("7E8 04 62 F4 0D 28\r7E9 03 7F 22 31\r".into())
        })
        .expect("one explicit Mode 22 read");

        assert_eq!(calls, 1);
        assert_eq!(read.replies.len(), 2);
        assert_eq!(read.missing_sources, []);
    }

    #[test]
    fn custom_pid_without_probe_sources_never_dispatches() {
        let definition =
            CustomPidDefinition::new("Oil temperature", "F40D", 1, "A", "°C", "manual")
                .expect("valid custom PID");
        assert!(matches!(
            read_custom_pid(&[], &definition, || panic!("must not dispatch")),
            Err(NativeReadError::CustomPid(
                CustomPidReadError::NoExpectedSources
            ))
        ));
    }

    #[test]
    fn mode01_custom_pid_requires_the_session_inventory_request_path() {
        let definition = CustomPidDefinition::new_for_mode(
            CustomPidMode::Mode01,
            "Engine speed",
            "0C",
            2,
            "(A * 256 + B) / 4",
            "RPM",
            "SAE J1979",
        )
        .expect("valid custom Mode 01 PID");
        assert!(matches!(
            NativeAdapter::new().read_can_custom_pid(&definition),
            Err(NativeReadError::CustomPid(
                CustomPidReadError::SupportNotVerified
            ))
        ));
    }

    #[test]
    fn live_transport_failure_is_distinct_from_no_data() {
        let expected = [EcuSource::Can11(0x7E8)];
        assert!(matches!(
            read_live(&expected, LivePid::EngineSpeed, |_| {
                Err(Error::ReplyIdleTimeout)
            }),
            Err(NativeReadError::Transport(Error::ReplyIdleTimeout))
        ));
        assert!(matches!(
            read_live(&expected, LivePid::EngineSpeed, |_| Ok("NO DATA".into())),
            Err(NativeReadError::Live(LiveReadError::NoData))
        ));
    }

    #[test]
    fn native_reads_classify_only_explicit_no_data_as_no_data() {
        let expected = [EcuSource::Can11(0x7E8)];
        for raw in ["NO DATA", "NODATA", "no data", "NoDaTa", " \rNo Data\t\n"] {
            assert!(matches!(
                read_live(&expected, LivePid::EngineSpeed, |_| Ok(raw.into())),
                Err(NativeReadError::Live(LiveReadError::NoData))
            ));
            assert!(matches!(
                read_dtcs(&expected, DtcService::Confirmed, |_| Ok(raw.into())),
                Err(NativeReadError::NoDtcData)
            ));
            let readiness = read_readiness(&expected, &[], |_| Ok(raw.into())).unwrap();
            assert_eq!(readiness.status, ReadinessReadStatus::NoData);
            assert_eq!(readiness.missing_sources, expected);
        }
    }

    #[test]
    fn native_reads_reject_malformed_and_mixed_adapter_statuses() {
        let expected = [EcuSource::Can11(0x7E8)];
        for raw in [
            "",
            "NO DATA ERROR",
            "NO  DATA",
            "BUS BUSY",
            "CAN ERROR",
            "BUFFER FULL",
        ] {
            assert!(matches!(
                read_live(&expected, LivePid::EngineSpeed, |_| Ok(raw.into())),
                Err(NativeReadError::Live(LiveReadError::Framing(_)))
            ));
            assert!(matches!(
                read_dtcs(&expected, DtcService::Confirmed, |_| Ok(raw.into())),
                Err(NativeReadError::DtcResponse { .. })
            ));
            assert!(matches!(
                read_readiness(&expected, &[], |_| Ok(raw.into())),
                Err(NativeReadError::Readiness(_))
            ));
        }

        for status in ["NO DATA", "BUFFER FULL", "CAN ERROR"] {
            let live = format!("7E8 04 41 0C 00 00\r{status}");
            let dtc = format!("7E8 02 43 00\r{status}");
            let readiness = format!("7E8 06 41 01 00 00 00 00\r{status}");
            assert!(matches!(
                read_live(&expected, LivePid::EngineSpeed, |_| Ok(live)),
                Err(NativeReadError::Live(LiveReadError::Framing(_)))
            ));
            assert!(matches!(
                read_dtcs(&expected, DtcService::Confirmed, |_| Ok(dtc)),
                Err(NativeReadError::DtcResponse { .. })
            ));
            assert!(matches!(
                read_readiness(&expected, &[], |_| Ok(readiness)),
                Err(NativeReadError::Readiness(_))
            ));
        }
    }

    #[test]
    fn readiness_dispatches_only_pid_01_and_preserves_partial_ecu_results() {
        let expected = [EcuSource::Can11(0x7E8), EcuSource::Can11(0x7E9)];
        let unsupported = [EcuSource::Can11(0x7EA)];
        let read = read_readiness(&expected, &unsupported, |command| {
            assert_eq!(command, b"0101");
            Ok("7E8 06 41 01 82 01 01 00".into())
        })
        .expect("valid readiness response");
        assert_eq!(read.status, ReadinessReadStatus::Observed);
        assert_eq!(read.replies.len(), 1);
        assert!(read.replies[0].mil_on);
        assert_eq!(read.replies[0].reported_dtc_count, 2);
        assert_eq!(read.missing_sources, [expected[1]]);
        assert_eq!(read.unsupported_sources, unsupported);
    }

    #[test]
    fn readiness_no_data_and_unsupported_are_not_empty_successes() {
        let expected = [EcuSource::Can11(0x7E8)];
        let no_data = read_readiness(&expected, &[], |_| Ok("NO DATA".into()))
            .expect("explicit adapter no-data response");
        assert_eq!(no_data.status, ReadinessReadStatus::NoData);
        assert!(no_data.replies.is_empty());
        assert_eq!(no_data.missing_sources, expected);

        let unsupported = [EcuSource::Can11(0x7E9)];
        let not_requested = read_readiness(&[], &unsupported, |_| {
            panic!("unsupported PID 01 must not be sent")
        })
        .expect("unsupported observation");
        assert_eq!(not_requested.status, ReadinessReadStatus::Unsupported);
        assert!(not_requested.replies.is_empty());
        assert!(not_requested.missing_sources.is_empty());
        assert_eq!(not_requested.unsupported_sources, unsupported);
    }

    #[test]
    fn vin_read_sends_only_mode_09_pid_02_and_preserves_every_ecu() {
        let expected = [
            EcuSource::Can11(0x7E8),
            EcuSource::Can11(0x7E9),
            EcuSource::Can11(0x7EA),
        ];
        let first = vin_reply("7E8", b'A');
        let second = vin_reply("7E9", b'B');
        let raw = [
            "SEARCHING...",
            first[0].as_str(),
            second[0].as_str(),
            first[1].as_str(),
            second[1].as_str(),
            first[2].as_str(),
            second[2].as_str(),
        ]
        .join("\r");
        let result = read_vin(&expected, |command| {
            assert_eq!(command, b"0902");
            Ok(raw)
        })
        .expect("validated synthetic VIN replies");

        assert_eq!(result.status(), VinReadStatus::Observed);
        assert_eq!(result.replies().len(), 2);
        assert_eq!(result.replies()[0].source(), expected[0]);
        assert_eq!(result.replies()[0].vin().as_str().as_bytes(), &[b'A'; 17]);
        assert_eq!(result.replies()[1].source(), expected[1]);
        assert_eq!(result.replies()[1].vin().as_str().as_bytes(), &[b'B'; 17]);
        assert_eq!(result.missing_sources(), [expected[2]]);
    }

    #[test]
    fn vin_no_data_and_transport_failure_remain_distinct() {
        let expected = [EcuSource::Can11(0x7E8)];
        for raw in [
            "SEARCHING...\rNO DATA",
            "SEARCHING...\rNODATA",
            "SEARCHING...\rno data",
            "SEARCHING...\rNoDaTa",
        ] {
            let no_data = read_vin(&expected, |command| {
                assert_eq!(command, b"0902");
                Ok(raw.into())
            })
            .expect("explicit adapter no-data response");
            assert_eq!(no_data.status(), VinReadStatus::NoData);
            assert!(no_data.replies().is_empty());
            assert_eq!(no_data.missing_sources(), expected);
        }

        for malformed in ["NO DATA ERROR", "BUS BUSY"] {
            assert!(matches!(
                read_vin(&expected, |_| Ok(malformed.into())),
                Err(NativeReadError::Vin(_))
            ));
        }

        assert!(matches!(
            read_vin(&expected, |_| Err(Error::ReplyIdleTimeout)),
            Err(NativeReadError::Transport(Error::ReplyIdleTimeout))
        ));
        let core_no_data =
            read_vin(&expected, |_| Err(Error::NoData)).expect("core's explicit NO DATA result");
        assert_eq!(core_no_data.status(), VinReadStatus::NoData);
    }

    #[test]
    fn vin_read_without_a_probe_never_dispatches() {
        assert!(matches!(
            read_vin(&[], |_| panic!("VIN query must require a probe")),
            Err(NativeReadError::ProbeRequired)
        ));
    }

    #[test]
    fn extended_can_live_read_keeps_source_and_missing_peer() {
        let source = EcuSource::Can29(0x18DAF110);
        let peer = EcuSource::Can29(0x18DAF111);
        let result = read_live(&[source, peer], LivePid::VehicleSpeed, |_| {
            Ok("18DAF110 03 41 0D 00".into())
        })
        .expect("observed reading");
        assert_eq!(result.readings[0].source, source);
        assert_eq!(result.readings[0].value.value, 0.0);
        assert_eq!(result.missing_sources, [peer]);
    }

    #[test]
    fn capability_checkpoint_preserves_ecu_sources() {
        use crate::protocol::{confirm_automatic_probe, parse_reported_protocol};
        let report = parse_reported_protocol("A6").expect("protocol");
        let raw = "7E8 06 41 00 80 00 00 00\r7E9 06 41 00 00 00 00 00";
        let inventory =
            Pid00Inventory::from_probe(confirm_automatic_probe(report, raw).expect("probe"));
        let capabilities = ReadCapabilities::from_inventory(&inventory, 1);
        assert_eq!(
            capabilities.expected_can_sources().expect("sources"),
            [EcuSource::Can11(0x7E8), EcuSource::Can11(0x7E9)]
        );
    }

    #[test]
    fn legacy_checkpoint_is_not_accepted_by_can_reader() {
        use crate::protocol::{LegacyProbe, ObdProtocol, ProtocolEvidence};
        let inventory = Pid00Inventory::from_probe(ProtocolEvidence::Legacy(
            ObdProtocol::Iso9141,
            vec![LegacyProbe {
                source: 0x10,
                bitmap: [0; 4],
            }],
        ));
        let capabilities = ReadCapabilities::from_inventory(&inventory, 1);
        assert!(matches!(
            capabilities.expected_can_sources(),
            Err(NativeReadError::UnsupportedProtocol)
        ));
    }

    fn vin_reply(identifier: &str, value: u8) -> [String; 3] {
        let mut payload = vec![0x49, 0x02, 0x01];
        payload.extend([value; 17]);
        let bytes = |values: &[u8]| {
            values
                .iter()
                .map(|byte| format!("{byte:02X}"))
                .collect::<Vec<_>>()
                .join(" ")
        };
        [
            format!("{identifier} 10 14 {}", bytes(&payload[..6])),
            format!("{identifier} 21 {}", bytes(&payload[6..13])),
            format!("{identifier} 22 {}", bytes(&payload[13..])),
        ]
    }

    #[test]
    fn dtc_negative_reply_requires_a_probed_source() {
        let read = |source| {
            read_dtcs(&[source], DtcService::Confirmed, |command| {
                assert_eq!(command, b"03");
                Ok("7E9 03 7F 03 78".into())
            })
        };
        assert!(matches!(
            read(EcuSource::Can11(0x7E8)),
            Err(NativeReadError::DtcResponse {
                source,
                evidence: DtcFailureEvidence {
                    raw_response,
                    truncated: false,
                },
            }) if matches!(*source, NativeReadError::UnexpectedSource(EcuSource::Can11(0x7E9)))
                && raw_response == b"7E9 03 7F 03 78"
        ));
        assert!(matches!(
            read(EcuSource::Can11(0x7E9)),
            Err(NativeReadError::DtcResponse {
                source,
                evidence: DtcFailureEvidence {
                    raw_response,
                    truncated: false,
                },
            }) if matches!(*source, NativeReadError::Dtc(
                    super::DtcTransactionError::NegativeResponse {
                        service: 0x03,
                        code: 0x78,
                        ..
                    }
                )) && raw_response == b"7E9 03 7F 03 78"
        ));
    }

    #[test]
    fn dtc_failure_evidence_is_bounded_and_reports_truncation() {
        let response = "A".repeat(MAX_DTC_FAILURE_EVIDENCE_BYTES + 1);
        let evidence = DtcFailureEvidence::from_response(&response);
        assert_eq!(evidence.raw_response.len(), MAX_DTC_FAILURE_EVIDENCE_BYTES);
        assert!(evidence.truncated);
    }

    #[test]
    fn each_dtc_status_uses_only_its_read_command() {
        let expected = [EcuSource::Can11(0x7E8)];
        for (service, command, raw) in [
            (DtcService::Confirmed, b"03", "7E8 02 43 00"),
            (DtcService::Pending, b"07", "7E8 02 47 00"),
            (DtcService::Permanent, b"0A", "7E8 02 4A 00"),
        ] {
            let replies = read_dtcs(&expected, service, |actual| {
                assert_eq!(actual, command);
                Ok(raw.into())
            })
            .expect("read");
            assert_eq!(replies.service, service);
            assert_eq!(replies.replies.len(), 1);
            assert!(replies.replies[0].codes.is_empty());
            assert!(replies.missing_sources.is_empty());
        }
    }

    #[test]
    fn missing_or_unexpected_response_is_not_an_empty_success() {
        let expected = [EcuSource::Can11(0x7E8)];
        assert!(matches!(
            read_dtcs(&expected, DtcService::Confirmed, |_| Ok(String::new())),
            Err(NativeReadError::DtcResponse { .. })
        ));
        assert!(matches!(
            read_dtcs(&expected, DtcService::Confirmed, |_| {
                Ok("7E9 02 43 00".into())
            }),
            Err(NativeReadError::DtcResponse { source, .. })
                if matches!(*source, NativeReadError::UnexpectedSource(EcuSource::Can11(0x7E9)))
        ));
        assert!(matches!(
            read_dtcs(&expected, DtcService::Confirmed, |_| {
                Err(Error::ReplyIdleTimeout)
            }),
            Err(NativeReadError::Transport(Error::ReplyIdleTimeout))
        ));
    }

    #[test]
    fn explicit_no_data_and_partial_zero_count_remain_distinct() {
        let expected = [EcuSource::Can11(0x7E8), EcuSource::Can11(0x7E9)];
        assert!(matches!(
            read_dtcs(&expected, DtcService::Confirmed, |_| Ok("NO DATA".into())),
            Err(NativeReadError::NoDtcData)
        ));
        let result = read_dtcs(&expected, DtcService::Confirmed, |_| {
            Ok("7E8 02 43 00".into())
        })
        .expect("observed zero count");
        assert!(result.replies[0].codes.is_empty());
        assert_eq!(result.missing_sources, [EcuSource::Can11(0x7E9)]);
    }

    #[test]
    fn observed_subset_does_not_manufacture_missing_ecu_results() {
        let expected = [EcuSource::Can11(0x7E8), EcuSource::Can11(0x7E9)];
        let replies = read_dtcs(&expected, DtcService::Confirmed, |_| {
            Ok("7E8 04 43 01 14 3C".into())
        })
        .expect("observed subset");
        assert_eq!(replies.replies.len(), 1);
        assert_eq!(replies.replies[0].ecu, EcuSource::Can11(0x7E8));
        assert_eq!(replies.replies[0].codes[0].code, "P143C");
        assert_eq!(replies.missing_sources, [EcuSource::Can11(0x7E9)]);
    }

    #[test]
    fn new_adapter_is_disconnected_and_disconnect_is_idempotent() {
        let mut adapter = NativeAdapter::new();
        assert!(!adapter.is_adapter_configured());
        adapter.disconnect();
        adapter.disconnect();
        assert!(!adapter.is_adapter_configured());
    }

    #[test]
    fn busy_adapter_is_not_reconfigured() {
        let result = connect_selected(
            true,
            &target("COM3", 0),
            || panic!("must not enumerate"),
            |_, _, _| panic!("must not initialize"),
        );
        assert!(matches!(
            result,
            Err(AdapterConnectionError::AlreadyConfigured)
        ));
    }

    #[test]
    fn synthetic_target_cannot_enter_physical_connection_path() {
        let result = connect_selected(
            false,
            &target("DEMO MODE", 0),
            || panic!("must not enumerate"),
            |_, _, _| panic!("must not initialize"),
        );
        assert!(matches!(
            result,
            Err(AdapterConnectionError::SyntheticTarget)
        ));
    }

    #[test]
    fn missing_port_and_enumeration_failure_never_initialize() {
        let target = target("COM3", 0);
        let missing = connect_selected(
            false,
            &target,
            || Ok(inventory(&["COM4"])),
            |_, _, _| panic!("must not initialize"),
        );
        assert!(matches!(
            missing,
            Err(AdapterConnectionError::PortUnavailable)
        ));
        let failed = connect_selected(
            false,
            &target,
            || {
                Err(serialport::Error::new(
                    serialport::ErrorKind::Unknown,
                    "failed",
                ))
            },
            |_, _, _| panic!("must not initialize"),
        );
        assert!(matches!(failed, Err(AdapterConnectionError::Discovery(_))));
    }

    #[test]
    fn exact_selection_is_forwarded_once_for_all_standard_protocols() {
        for number in 0..=9 {
            let target = target("COM3", number);
            let result = connect_selected(
                false,
                &target,
                || Ok(inventory(&["COM3", "COM4"])),
                |port, baud, protocol| {
                    assert_eq!((port, baud, protocol), ("COM3", 38_400, number));
                    Ok(())
                },
            );
            assert!(result.is_ok());
        }
    }

    #[test]
    fn initialization_error_is_not_reported_as_success() {
        let result = connect_selected(
            false,
            &target("COM3", 6),
            || Ok(inventory(&["COM3"])),
            |_, _, _| Err(Error::ConnectionFailed),
        );
        assert!(matches!(
            result,
            Err(AdapterConnectionError::Initialization(
                Error::ConnectionFailed
            ))
        ));
    }
}
