use super::{PidAddressError, PidAddressing};
use serde::{Deserialize, Serialize};
use sqlite::State;
use std::fmt;
use std::path::Path;

use crate::{
    dtc_transaction::{decode_elm_dtc_transaction, DtcReadError, DtcService, EcuDtcReply},
    isotp::{parse_elm_classic_can_reply, parse_elm_obd_can_reply, CanId},
    readiness::{
        decode_readiness_replies, MonitorAvailability, MonitorCompleteness, ReadinessDecodeError,
    },
    response::PidPayloadError,
    scalar::{Scalar, Unit},
    Command, Error, Response, CODE_DESC_DB_PATH, OBD,
};

#[derive(Debug, PartialEq, Eq)]
pub enum OBDStandard {
    Standard(&'static str),
}

impl OBDStandard {
    pub fn from_u8(num: u8) -> Self {
        match num {
            1u8 => Self::Standard("OBD-II as defined by CARB"),
            2u8 => Self::Standard("OBD as defined by the EPA"),
            3u8 => Self::Standard("OBD and OBD-II"),
            4u8 => Self::Standard("OBD-I"),
            5u8 => Self::Standard("Not OBD compliant"),
            6u8 => Self::Standard("EOBD"),
            7u8 => Self::Standard("EOBD and OBD-II"),
            8u8 => Self::Standard("EOBD and OBD"),
            9u8 => Self::Standard("EOBD, OBD and OBD-II"),
            10u8 => Self::Standard("JOBD"),
            11u8 => Self::Standard("JOBD and OBD-II"),
            12u8 => Self::Standard("JOBD and EOBD"),
            13u8 => Self::Standard("JOBD, EOBD and OBD-II"),
            // 14-16: Reserved
            17u8 => Self::Standard("Engine Manufacturer Diagnostics"),
            18u8 => Self::Standard("Engine Manufacturer Diagnostics Enhanced"),
            19u8 => Self::Standard("Heavy Duty On-Board Diagnostics (Child/Partial)"),
            20u8 => Self::Standard("Heavy Duty On-Board Diagnostics"),
            21u8 => Self::Standard("World Wide Harmonized OBD"),
            // 22: Reserved
            23u8 => Self::Standard("Heavy Duty Euro OBD Stage I without NOx control"),
            24u8 => Self::Standard("Heavy Duty Euro OBD Stage I with NOx control"),
            25u8 => Self::Standard("Heavy Duty Euro OBD Stage II without NOx control"),
            26u8 => Self::Standard("Heavy Duty Euro OBD Stage II with NOx control"),
            // 27: Reserved
            28u8 => Self::Standard("Brazil OBD Phase 1"),
            29u8 => Self::Standard("Brazil OBD Phase 2"),
            30u8 => Self::Standard("Korean OBD"),
            31u8 => Self::Standard("India OBD I"),
            32u8 => Self::Standard("India OBD II"),
            33u8 => Self::Standard("Heavy Duty Euro OBD Stage VI"),
            // 34-250: Reserved
            // 251-255: Unavailable
            _ => Self::Standard("No data"),
        }
    }
}

impl fmt::Display for OBDStandard {
    #[inline(always)]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            OBDStandard::Standard(value) => write!(f, "{}", value),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum AuxiliaryInputStatus {
    InUse,
    NotInUse,
}

impl AuxiliaryInputStatus {
    pub fn as_str(&self) -> &str {
        match self {
            AuxiliaryInputStatus::InUse => "Active",
            AuxiliaryInputStatus::NotInUse => "Inactive",
        }
    }
}

impl fmt::Display for AuxiliaryInputStatus {
    #[inline(always)]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub enum TroubleCodeCategory {
    Powertrain,
    Chassis,
    Body,
    Network,
    #[default]
    Unknown,
}

impl TroubleCodeCategory {
    pub fn system_letter(&self) -> char {
        match self {
            TroubleCodeCategory::Powertrain => 'P',
            TroubleCodeCategory::Chassis => 'C',
            TroubleCodeCategory::Body => 'B',
            TroubleCodeCategory::Network => 'U',
            TroubleCodeCategory::Unknown => '?',
        }
    }

    pub fn as_str(&self) -> &str {
        match self {
            TroubleCodeCategory::Powertrain => "Powertrain",
            TroubleCodeCategory::Chassis => "Chassis",
            TroubleCodeCategory::Body => "Body",
            TroubleCodeCategory::Network => "Network",
            TroubleCodeCategory::Unknown => "Unknown",
        }
    }
}

impl fmt::Display for TroubleCodeCategory {
    #[inline(always)]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

/// Status is determined by the positive response service, never by the code bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DtcStatus {
    Confirmed,
    Pending,
    Permanent,
}

/// One code decoded from a validated diagnostic message.
/// ECU identity and transport framing belong to the caller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedDtc {
    pub code: String,
    pub status: DtcStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DtcPayloadError {
    #[error("CAN DTC response is missing its service or code count")]
    MissingHeader,
    #[error("Unsupported DTC response service: {0:#04x}")]
    UnsupportedService(u8),
    #[error("CAN DTC response length does not match its declared count")]
    InvalidLength,
    #[error("CAN DTC response contains a zero code inside the declared count")]
    InvalidZeroCode,
    #[error("Invalid non-CAN DTC group, padding or sequence")]
    InvalidLegacyGroup,
    #[error("Confirmed code count does not match the PID 01 observation")]
    CountMismatch,
}

/// Decode exactly one reassembled SAE CAN Mode 03, 07 or 0A positive payload.
///
/// The caller must remove ISO-TP framing and padding using its declared message
/// length and retain the source ECU. This is not a parser for raw ELM strings,
/// concatenated ECU replies, legacy non-CAN messages or UDS records.
pub fn decode_can_dtc_payload(payload: &[u8]) -> Result<Vec<DecodedDtc>, DtcPayloadError> {
    let [service, count, data @ ..] = payload else {
        return Err(DtcPayloadError::MissingHeader);
    };
    let status = match service {
        0x43 => DtcStatus::Confirmed,
        0x47 => DtcStatus::Pending,
        0x4A => DtcStatus::Permanent,
        other => return Err(DtcPayloadError::UnsupportedService(*other)),
    };
    if data.len() != usize::from(*count) * 2 {
        return Err(DtcPayloadError::InvalidLength);
    }

    let mut codes = Vec::with_capacity(usize::from(*count));
    for pair in data.as_chunks::<2>().0 {
        codes.push(decode_dtc_pair(*pair, status)?);
    }
    Ok(codes)
}

pub(crate) fn decode_dtc_pair(
    [left, right]: [u8; 2],
    status: DtcStatus,
) -> Result<DecodedDtc, DtcPayloadError> {
    if left == 0 && right == 0 {
        return Err(DtcPayloadError::InvalidZeroCode);
    }
    let category = match left >> 6 {
        0 => 'P',
        1 => 'C',
        2 => 'B',
        _ => 'U',
    };
    let code = format!(
        "{category}{:X}{:X}{right:02X}",
        (left >> 4) & 0x03,
        left & 0x0F
    );
    Ok(DecodedDtc { code, status })
}

fn category_from_code(code: &str) -> Option<TroubleCodeCategory> {
    match code.as_bytes().first() {
        Some(b'P') => Some(TroubleCodeCategory::Powertrain),
        Some(b'C') => Some(TroubleCodeCategory::Chassis),
        Some(b'B') => Some(TroubleCodeCategory::Body),
        Some(b'U') => Some(TroubleCodeCategory::Network),
        _ => None,
    }
}

#[derive(Debug, Default, Clone)]
pub struct TroubleCode {
    pub category: TroubleCodeCategory,
    pub dtc: String,
    pub description: String,

    /// True only for codes read with service 0A.
    pub permanant: bool,

    /// Service that reported the code; `None` for a freeze-frame identity.
    pub status: Option<DtcStatus>,

    /// Responding ECU header (e.g. `7E8`), when the read preserved it.
    pub ecu: Option<String>,
}

impl TroubleCode {
    pub fn new(category: TroubleCodeCategory, dtc: String, permanant: bool) -> Self {
        Self::new_with_optional_database_path(category, dtc, permanant, None)
    }

    pub fn new_with_database_path(
        category: TroubleCodeCategory,
        dtc: String,
        permanant: bool,
        database_path: &Path,
    ) -> Self {
        Self::new_with_optional_database_path(category, dtc, permanant, Some(database_path))
    }

    fn new_with_optional_database_path(
        category: TroubleCodeCategory,
        dtc: String,
        permanant: bool,
        database_path: Option<&Path>,
    ) -> Self {
        let mut code = Self {
            category,
            dtc,
            description: String::default(),
            permanant,
            status: None,
            ecu: None,
        };

        if let Some(database_path) = database_path {
            code.set_description_with_database_path(database_path);
        } else {
            code.set_description();
        }
        code
    }

    /// One decoded code with its service status, ECU header and local description.
    pub fn from_decoded(ecu: CanId, decoded: &DecodedDtc) -> Self {
        Self::from_decoded_with_optional_database_path(ecu, decoded, None)
    }

    fn from_decoded_with_optional_database_path(
        ecu: CanId,
        decoded: &DecodedDtc,
        database_path: Option<&Path>,
    ) -> Self {
        let category = category_from_code(&decoded.code).unwrap_or_default();
        let mut code = Self::new_with_optional_database_path(
            category,
            decoded.code.clone(),
            decoded.status == DtcStatus::Permanent,
            database_path,
        );
        code.status = Some(decoded.status);
        code.ecu = Some(match ecu {
            CanId::Standard(id) => format!("{id:03X}"),
            CanId::Extended(id) => format!("{id:08X}"),
        });
        code
    }

    pub fn set_description(&mut self) {
        self.set_description_from_path(Path::new(CODE_DESC_DB_PATH));
    }

    pub fn set_description_with_database_path(&mut self, database_path: &Path) {
        self.set_description_from_path(database_path);
    }

    fn set_description_from_path(&mut self, database_path: &Path) {
        self.description = "none".to_string(); // default

        // connect to trouble code data base
        let con = match sqlite::Connection::open_with_flags(
            database_path,
            sqlite::OpenFlags::new().with_read_only(),
        ) {
            Ok(con) => con,
            Err(err) => {
                println!("when connecting to codes database: {err}");
                return;
            }
        };

        // query description for 'dtc'
        let query = "SELECT desc FROM codes WHERE id = ?";
        let mut statement = match con.prepare(query) {
            Ok(statement) => statement,
            Err(err) => {
                println!("when sanitizing statement {query}: {err}");
                return;
            }
        };

        match statement.bind((1, self.dtc.as_str())) {
            Ok(_) => {}
            Err(err) => {
                println!("when binding dtc '{}' to query {query}: {err}", self.dtc);
                return;
            }
        };

        if let Ok(State::Row) = statement.next() {
            self.description = statement.read::<String, _>("desc").unwrap_or_default();
        }
    }
}

impl fmt::Display for TroubleCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "Showing details for trouble code {}:", self.dtc)?;
        writeln!(f, "Trouble code: {}", self.dtc)?;
        writeln!(f, "System letter: {}", self.category.system_letter())?;
        writeln!(f, "Location: {}", self.category)?;
        writeln!(f, "Description: {}", self.description)?;
        write!(f, "Overview: {} is an issue related to {}. This code is from the {} component of the vehicle.", self.dtc, self.description, self.category)
    }
}

#[derive(Debug, Default, Clone, Copy, Serialize, Deserialize)]
pub struct Test {
    pub name: &'static str,
    pub available: bool,
    pub complete: bool,
}

impl fmt::Display for Test {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "Test name: {}", self.name).unwrap();
        writeln!(
            f,
            "Available: {}",
            if self.available { "Yes" } else { "No" }
        )
        .unwrap();
        write!(f, "Complete: {}", if self.complete { "Yes" } else { "No" })
    }
}

impl Test {
    pub fn new(name: &'static str, available: bool, complete: bool) -> Self {
        Self {
            name,
            available,
            complete,
        }
    }

    fn no_data() -> Self {
        Self {
            name: "Unknown",
            ..Default::default()
        }
    }
}

// Decode one complete classic CAN reply; never select an arbitrary ECU.
fn decode_readiness_reply(
    raw: &str,
    addressing: &PidAddressing,
) -> Result<[Test; 11], ReadinessStatusError> {
    let raw = crate::response::strip_searching_status_lines(raw);
    if crate::response::is_explicit_no_data(&raw) {
        return Err(Error::NoData.into());
    }
    let frames = parse_elm_obd_can_reply(&raw, addressing.width == Some(29))
        .map_err(ReadinessDecodeError::Transport)?;
    // An NRC must not hide an unexpected responder elsewhere in the batch.
    addressing.validate(&frames)?;
    let replies = decode_readiness_replies(frames)?;
    if addressing
        .sources
        .as_ref()
        .is_some_and(|expected| replies.len() < expected.len())
    {
        return Err(ReadinessStatusError::IncompleteResponders);
    }
    let reply = match replies.as_slice() {
        [reply] => reply,
        [] => return Err(Error::NoData.into()),
        _ => return Err(ReadinessStatusError::AmbiguousResponders),
    };
    Ok(reply.monitors.map(|monitor| {
        let available = monitor.availability == MonitorAvailability::Supported;
        let complete = monitor.completeness == MonitorCompleteness::Complete;
        Test::new(monitor.name, available, available && complete)
    }))
}

#[derive(Debug, thiserror::Error)]
pub enum ReadinessStatusError {
    #[error(transparent)]
    Address(#[from] PidAddressError),
    #[error(transparent)]
    Transport(#[from] Error),
    #[error(transparent)]
    Decode(#[from] ReadinessDecodeError),
    #[error("Not all ECUs reporting support for PID 01 replied")]
    IncompleteResponders,
    #[error("More than one ECU replied; the legacy readiness view cannot combine them")]
    AmbiguousResponders,
}

/// A freeze-frame identity is not a confirmed/pending/permanent DTC list.
#[derive(Debug, PartialEq, Eq)]
pub struct FreezeFrameIdentity {
    pub ecu: crate::isotp::CanId,
    /// None denotes the historical Mode 01 PID 02 profile.
    pub frame: Option<u8>,
    pub code: Option<String>,
    pub payload: Vec<u8>,
}

#[derive(Debug, thiserror::Error)]
pub enum FreezeFrameError {
    #[error(transparent)]
    Transport(#[from] crate::isotp::IsoTpError),
    #[error("Freeze-frame reply does not match the requested service, PID or frame")]
    UnexpectedPayload,
}

/// Historical values in canonical units, never published as current readings.
#[derive(Debug)]
pub struct RecordedMeasurement {
    pub payload: Vec<u8>,
    pub ecu: crate::isotp::CanId,
    pub value: crate::scalar::Scalar,
}

/// Allow only the fixed scales verified for both live and recorded readings.
pub fn recorded_measurement_pid(number: u8) -> Option<crate::live_data::LivePid> {
    use crate::live_data::LivePid;
    [
        LivePid::EngineSpeed,
        LivePid::VehicleSpeed,
        LivePid::CoolantTemperature,
        LivePid::IntakeAirTemperature,
        LivePid::EngineLoad,
        LivePid::ThrottlePosition,
    ]
    .into_iter()
    .find(|pid| pid.number() == number)
}

/// A negative response echoes the service only. Its PID and frame are
/// request context, never inferred from another source or another entry.
pub enum RecordedFrameReply {
    Identity(FreezeFrameIdentity),
    Measurement {
        pid: crate::live_data::LivePid,
        sample: RecordedMeasurement,
    },
    Negative {
        ecu: crate::isotp::CanId,
        payload: [u8; 3],
    },
}

/// Decode one complete recorded Mode 02 transaction. None requests PID 02.
/// Existing positive-only callers retain their all-or-nothing contract.
pub fn decode_recorded_frame_replies(
    raw: &str,
    pid: Option<crate::live_data::LivePid>,
    frame: u8,
) -> Result<Vec<RecordedFrameReply>, FreezeFrameError> {
    if pid.is_some_and(|p| recorded_measurement_pid(p.number()) != Some(p)) {
        return Err(FreezeFrameError::UnexpectedPayload);
    }
    let frames = parse_elm_classic_can_reply(raw)?;
    if !crate::protocol::recorded_can_sources_valid(&frames) {
        return Err(FreezeFrameError::UnexpectedPayload);
    }
    frames
        .into_iter()
        .map(|reply| {
            if let [0x7F, 0x02, code] = reply.payload.as_slice() {
                return Ok(RecordedFrameReply::Negative {
                    ecu: reply.ecu,
                    payload: [0x7F, 0x02, *code],
                });
            }
            match pid {
                Some(pid) => Ok(RecordedFrameReply::Measurement {
                    pid,
                    sample: decode_measurement_reply(reply, pid, frame)?,
                }),
                None => decode_identity_reply(reply, Some(frame)).map(RecordedFrameReply::Identity),
            }
        })
        .collect()
}

/// Only standard PIDs with fixed scaling shared by services 01 and 02.
/// A transaction is rejected as a whole if any reply is malformed.
pub fn decode_recorded_measurements(
    raw: &str,
    pid: crate::live_data::LivePid,
    frame: u8,
) -> Result<Vec<RecordedMeasurement>, FreezeFrameError> {
    if recorded_measurement_pid(pid.number()) != Some(pid) {
        return Err(FreezeFrameError::UnexpectedPayload);
    }
    parse_elm_classic_can_reply(raw)?
        .into_iter()
        .map(|reply| decode_measurement_reply(reply, pid, frame))
        .collect()
}

pub(crate) fn decode_measurement_reply(
    reply: crate::isotp::CanReply,
    pid: crate::live_data::LivePid,
    frame: u8,
) -> Result<RecordedMeasurement, FreezeFrameError> {
    let [0x42, actual_pid, actual_frame, data @ ..] = reply.payload.as_slice() else {
        return Err(FreezeFrameError::UnexpectedPayload);
    };
    if *actual_pid != pid.number() || *actual_frame != frame {
        return Err(FreezeFrameError::UnexpectedPayload);
    }
    let value = pid
        .decode_data(data, None)
        .ok_or(FreezeFrameError::UnexpectedPayload)?;
    Ok(RecordedMeasurement {
        payload: reply.payload,
        ecu: reply.ecu,
        value,
    })
}

/// Decode collected classic CAN replies only; caller establishes profile,
/// session and request identity. No adapter commands or live fallback.
pub fn decode_freeze_frame_identity(
    raw: &str,
    frame: Option<u8>,
) -> Result<Vec<FreezeFrameIdentity>, FreezeFrameError> {
    parse_elm_classic_can_reply(raw)?
        .into_iter()
        .map(|reply| decode_identity_reply(reply, frame))
        .collect()
}

pub(crate) fn decode_identity_reply(
    reply: crate::isotp::CanReply,
    frame: Option<u8>,
) -> Result<FreezeFrameIdentity, FreezeFrameError> {
    let (left, right) = match (frame, reply.payload.as_slice()) {
        (None, [0x41, 0x02, a, b]) => (*a, *b),
        (Some(expected), [0x42, 0x02, actual, a, b]) if expected == *actual => (*a, *b),
        _ => return Err(FreezeFrameError::UnexpectedPayload),
    };
    let code = if left == 0 && right == 0 {
        None
    } else {
        let category = match left >> 6 {
            0 => 'P',
            1 => 'C',
            2 => 'B',
            _ => 'U',
        };
        Some(format!(
            "{category}{:X}{:X}{right:02X}",
            (left >> 4) & 0x03,
            left & 0x0F
        ))
    };
    Ok(FreezeFrameIdentity {
        ecu: reply.ecu,
        frame,
        code,
        payload: reply.payload,
    })
}

impl OBD {
    /// Historical PID 02 compatibility path; never dispatch Mode 02 implicitly.
    pub fn get_freeze_frame_dtc(&mut self) -> Vec<TroubleCode> {
        // The legacy return type cannot preserve multi-ECU provenance.
        // Keep this unindexed path limited to a single observed CAN reply.
        if self.replay_requests || self.send_command(&mut Command::new_pid(b"0102")).is_err() {
            return Vec::new();
        }
        let Ok(response) = self.get_at_response() else {
            return Vec::new();
        };
        let Some(raw) = response.raw_response() else {
            return Vec::new();
        };
        let Ok(replies) = decode_freeze_frame_identity(&raw, None) else {
            return Vec::new();
        };
        let [reply] = replies.as_slice() else {
            return Vec::new();
        };
        let Some(code) = &reply.code else {
            return Vec::new();
        };
        let Some(category) = category_from_code(code) else {
            return Vec::new();
        };
        // Descriptions come from the resolved runtime resource root (#112).
        let database_path = self
            .runtime_paths
            .as_ref()
            .map(|paths| paths.code_descriptions_database());
        vec![TroubleCode::new_with_optional_database_path(
            category,
            code.clone(),
            false,
            database_path.as_deref(),
        )]
    }

    /// Read service 03, 07 or 0A and decode each responding CAN ECU separately.
    ///
    /// Requires the headered classic CAN replies configured by `init` (ATH1).
    /// Legacy non-CAN protocols, `SEARCHING...` and other adapter text are
    /// rejected rather than guessed. A successful read covers only the ECUs
    /// that answered; it is not proof that every module has no codes.
    pub fn read_trouble_codes(
        &mut self,
        service: DtcService,
    ) -> Result<Vec<EcuDtcReply>, DtcReadError> {
        if self.replay_requests {
            return Err(DtcReadError::ReplayUnavailable);
        }
        self.send_command(&mut Command::new_svc(service.request()))?;
        let raw = self
            .get_at_response()?
            .raw_response
            .ok_or(Error::InvalidResponse)?;
        if matches!(raw.trim_ascii(), "NO DATA" | "NODATA") {
            return Err(DtcReadError::NoData);
        }
        Ok(decode_elm_dtc_transaction(&raw, service)?)
    }

    /// Legacy list projection of `read_trouble_codes`. A failed read is logged
    /// and returned as an empty list; callers that must distinguish failure
    /// from absence should use `read_trouble_codes`.
    fn legacy_trouble_codes(&mut self, service: DtcService) -> Vec<TroubleCode> {
        let database_path = self
            .runtime_paths
            .as_ref()
            .map(|paths| paths.code_descriptions_database());
        match self.read_trouble_codes(service) {
            Ok(replies) => replies
                .iter()
                .flat_map(|reply| {
                    reply.codes.iter().map(|code| {
                        TroubleCode::from_decoded_with_optional_database_path(
                            reply.ecu,
                            code,
                            database_path.as_deref(),
                        )
                    })
                })
                .collect(),
            Err(err) => {
                println!("when reading {service:?} DTCs: {err}");
                Vec::new()
            }
        }
    }

    pub fn get_permanant_trouble_codes(&mut self) -> Vec<TroubleCode> {
        self.legacy_trouble_codes(DtcService::Permanent)
    }

    pub fn get_pending_trouble_codes(&mut self) -> Vec<TroubleCode> {
        self.legacy_trouble_codes(DtcService::Pending)
    }

    /// Kept for API compatibility. No clearing operation is authorized.
    pub fn clear_trouble_codes(&mut self) -> Result<(), Error> {
        Err(Error::CommandDisabled)
    }

    /// Read all monitors from one live Mode 01 PID 01 reply (or one replay record).
    /// Preserve transport and malformed-reply failures for callers that can show
    /// them; the compatibility wrapper below still projects failures to unknown.
    pub fn get_readiness_status_checked(&mut self) -> Result<[Test; 11], ReadinessStatusError> {
        let addressing = PidAddressing::capture(self, 0x01)?;
        let mut request = Command::new_pid(b"0101");
        self.send_command(&mut request)?;

        if self.replay_requests {
            let raw = self
                .recorded_readiness_body(&request)
                .map_err(Error::from)?;
            return decode_readiness_reply(&raw, &addressing);
        }

        let response = match self.get_at_response() {
            Ok(response) => response,
            Err(error @ Error::NoData) => {
                if self.record_requests {
                    self.save_request(&request, &Response::no_data());
                }
                return Err(error.into());
            }
            Err(error) => return Err(error.into()),
        };

        if self.record_requests {
            self.save_request(&request, &response);
        }

        let raw = response
            .raw_response
            .as_deref()
            .ok_or(Error::InvalidResponse)?;
        decode_readiness_reply(raw, &addressing)
    }

    /// Compatibility projection for callers that only support monitor values.
    /// New UI paths should use `get_readiness_status_checked` to retain failures.
    pub fn get_readiness_status(&mut self) -> [Test; 11] {
        match self.get_readiness_status_checked() {
            Ok(tests) => tests,
            Err(_) => [Test::no_data(); 11],
        }
    }

    pub fn get_common_tests_status(&mut self) -> [Test; 3] {
        let tests = self.get_readiness_status();
        [tests[0], tests[1], tests[2]]
    }

    pub fn get_advanced_tests_status(&mut self) -> [Test; 8] {
        let tests = self.get_readiness_status();
        std::array::from_fn(|index| tests[index + 3])
    }

    pub fn get_test_results(&mut self) {
        // TODO. Test and get a mode 06 response
        if let Err(err) = self.send_command(&mut Command::new_svc(b"06")) {
            println!("when sending test results. mode 06: {err}");
            return;
        }

        match self.read_until(b'>') {
            Ok(raw_response) => {
                println!("< {}", raw_response.escape_default());
            }
            Err(err) => {
                println!("when getting test results. mode 06: {err}");
            }
        }
    }

    /// MIL state from PID 01 01 byte A bit 7 (SAE J1979).
    /// An absent or malformed response is an error, never "MIL off".
    pub fn has_check_engine_light(&mut self) -> Result<bool, PidPayloadError> {
        let response = self.query(Command::new_pid(b"0101"));
        mil_from_monitor_status(&response)
    }

    pub fn warm_ups_since_codes_cleared(&mut self) -> Scalar {
        self.query(Command::new_pid(b"0130"))
            .map_checked_pid_data::<1>(&[0x41, 0x30], |[count]| {
                Scalar::new(f32::from(count), Unit::Count, None)
            })
    }

    fn diagnostic_counter(&mut self, pid: u8, command: &[u8; 4], unit: Unit) -> Scalar {
        let Some(bytes) = self.read_addressed_pid_data(pid, command) else {
            return Scalar::no_data();
        };
        Scalar::new(
            f32::from(u16::from_be_bytes(bytes)),
            unit,
            Some(self.unit_preferences),
        )
    }

    pub fn distance_traveled_since_codes_cleared(&mut self) -> Scalar {
        self.diagnostic_counter(0x31, b"0131", Unit::Kilometers)
    }

    /// Emission-related DTC count from PID 01 01 byte A bits 0-6 (SAE J1979).
    /// An absent or malformed response is an error, never "zero codes".
    pub fn get_num_trouble_codes(&mut self) -> Result<u8, PidPayloadError> {
        let response = self.query(Command::new_pid(b"0101"));
        dtc_count_from_monitor_status(&response)
    }

    pub fn get_trouble_codes(&mut self) -> Vec<TroubleCode> {
        // PID 01 is not a complete or reliable DTC inventory.
        // An explicitly requested read must not be skipped on that count.
        self.legacy_trouble_codes(DtcService::Confirmed)
    }

    /// PID 01 1C, one byte. An absent or malformed reply is an error, never
    /// a decoded standard (BUG-006: a missing byte used to read as zero).
    pub fn obd_standards(&mut self) -> Result<OBDStandard, PidPayloadError> {
        let [a] = self
            .query(Command::new_pid(b"011C"))
            .checked_pid_data::<1>(&[0x41, 0x1C])?;
        Ok(OBDStandard::from_u8(a))
    }

    /// PID 01 1E bit 0 (power take-off). An absent or malformed reply is an
    /// error, never "not in use" (BUG-006).
    pub fn aux_input_status(&mut self) -> Result<AuxiliaryInputStatus, PidPayloadError> {
        let [a] = self
            .query(Command::new_pid(b"011E"))
            .checked_pid_data::<1>(&[0x41, 0x1E])?;
        Ok(if a & 1 != 0 {
            AuxiliaryInputStatus::InUse
        } else {
            AuxiliaryInputStatus::NotInUse
        })
    }

    pub fn distance_traveled_with_mil(&mut self) -> Scalar {
        self.diagnostic_counter(0x21, b"0121", Unit::Kilometers)
    }

    pub fn time_run_with_mil(&mut self) -> Scalar {
        self.diagnostic_counter(0x4D, b"014D", Unit::Minutes)
    }

    pub fn control_module_voltage(&mut self) -> Scalar {
        let Some(bytes) = self.read_addressed_pid_data(0x42, b"0142") else {
            return Scalar::no_data();
        };
        let millivolts = u16::from_be_bytes(bytes);
        Scalar::new(
            f32::from(millivolts) / 1000.0,
            Unit::Volts,
            Some(self.unit_preferences),
        )
    }

    pub fn time_since_codes_cleared(&mut self) -> Scalar {
        self.diagnostic_counter(0x4E, b"014E", Unit::Minutes)
    }
}

#[cfg(test)]
mod can_dtc_payload_tests {
    use super::*;

    #[test]
    fn decodes_reported_p143c_without_consuming_count_as_code() {
        let codes = decode_can_dtc_payload(&[0x43, 1, 0x14, 0x3C]).unwrap();
        assert_eq!(
            codes,
            vec![DecodedDtc {
                code: "P143C".into(),
                status: DtcStatus::Confirmed,
            }]
        );
    }

    #[test]
    fn preserves_service_like_bytes_inside_codes_and_zero_low_byte() {
        let codes = decode_can_dtc_payload(&[0x43, 3, 0x43, 0x4A, 0x14, 0x00, 0x47, 0x43]).unwrap();
        let names: Vec<_> = codes.iter().map(|code| code.code.as_str()).collect();
        assert_eq!(names, ["C034A", "P1400", "C0743"]);
        assert!(codes.iter().all(|code| code.status == DtcStatus::Confirmed));
    }

    #[test]
    fn distinguishes_all_three_services_for_the_same_code() {
        for (service, status) in [
            (0x43, DtcStatus::Confirmed),
            (0x47, DtcStatus::Pending),
            (0x4A, DtcStatus::Permanent),
        ] {
            let codes = decode_can_dtc_payload(&[service, 1, 0x14, 0x3C]).unwrap();
            assert_eq!(codes[0].code, "P143C");
            assert_eq!(codes[0].status, status);
        }
    }

    #[test]
    fn decodes_all_four_system_categories() {
        let codes =
            decode_can_dtc_payload(&[0x43, 4, 0x30, 0x01, 0x70, 0x01, 0xB0, 0x01, 0xF0, 0x01])
                .unwrap();
        let names: Vec<_> = codes.iter().map(|code| code.code.as_str()).collect();
        assert_eq!(names, ["P3001", "C3001", "B3001", "U3001"]);
    }

    #[test]
    fn accepts_explicit_zero_count() {
        assert_eq!(decode_can_dtc_payload(&[0x43, 0]), Ok(Vec::new()));
    }

    #[test]
    fn rejects_missing_or_unsupported_header() {
        assert_eq!(
            decode_can_dtc_payload(&[]),
            Err(DtcPayloadError::MissingHeader)
        );
        assert_eq!(
            decode_can_dtc_payload(&[0x43]),
            Err(DtcPayloadError::MissingHeader)
        );
        assert_eq!(
            decode_can_dtc_payload(&[0x7F, 0x03, 0x11]),
            Err(DtcPayloadError::UnsupportedService(0x7F))
        );
    }

    #[test]
    fn rejects_truncation_padding_and_concatenated_messages() {
        for payload in [
            &[0x43, 2, 0x14, 0x3C][..],
            &[0x43, 1, 0x14][..],
            &[0x43, 1, 0x14, 0x3C, 0, 0][..],
            &[0x43, 0, 0x4A, 0][..],
        ] {
            assert_eq!(
                decode_can_dtc_payload(payload),
                Err(DtcPayloadError::InvalidLength)
            );
        }
    }

    #[test]
    fn rejects_zero_code_inside_declared_count_without_partial_success() {
        assert_eq!(
            decode_can_dtc_payload(&[0x43, 2, 0x14, 0x3C, 0, 0]),
            Err(DtcPayloadError::InvalidZeroCode)
        );
    }
}

#[cfg(test)]
mod readiness_reply_tests {
    use super::*;

    #[test]
    fn common_monitors_use_byte_b_not_mil_or_dtc_count() {
        for a in ["00", "FF"] {
            let raw = format!("7E8 06 41 01 {a} 25 00 00");
            let tests = decode_readiness_reply(&raw, &PidAddressing::default()).unwrap();
            assert_eq!(tests[0].name, "Components");
            assert!(tests[0].available && tests[0].complete);
            assert_eq!(tests[1].name, "Fuel System");
            assert!(!tests[1].available && !tests[1].complete);
            assert_eq!(tests[2].name, "Misfire");
            assert!(tests[2].available && tests[2].complete);
        }
        let tests =
            decode_readiness_reply("7E8 06 41 01 00 77 00 00", &PidAddressing::default()).unwrap();
        assert!(tests[..3]
            .iter()
            .all(|test| test.available && !test.complete));
    }

    #[test]
    fn ignition_layout_and_reserved_bits_come_from_same_reply() {
        let spark =
            decode_readiness_reply("7E8 06 41 01 00 00 01 01", &PidAddressing::default()).unwrap();
        assert_eq!(spark[10].name, "Catalyst");
        assert!(spark[10].available && !spark[10].complete);
        let diesel = decode_readiness_reply(
            "18DAF110 06 41 01 00 08 15 00 00",
            &PidAddressing::default(),
        )
        .unwrap();
        assert_eq!(diesel[10].name, "NMHC Catalyst");
        assert!(diesel[10].available && diesel[10].complete);
        for index in [6, 8] {
            assert_eq!(diesel[index].name, "Reserved");
            assert!(!diesel[index].available && !diesel[index].complete);
        }
    }

    #[test]
    fn unavailable_monitors_cannot_be_reported_complete() {
        let tests =
            decode_readiness_reply("7E8 06 41 01 FF 00 00 00", &PidAddressing::default()).unwrap();
        assert!(tests.iter().all(|test| !test.available && !test.complete));
    }

    #[test]
    fn malformed_or_ambiguous_replies_are_rejected() {
        for raw in [
            "",
            "NO DATA",
            "7E8 06 41 01 00 07 00",
            "7E8 06 41 01 00 GG 00 00",
            "7E8 06 42 01 00 07 00 00",
            "7E8 06 41 02 00 07 00 00",
            "7E8 07 41 01 00 07 00 00 00",
            "7E8 03 7F 01 11",
            "7E8 06 41 01 00 07 00 00\r7E9 06 41 01 00 07 00 00",
            "7E8 06 41 01 00 07 00 00\r7E8 06 41 01 00 07 00 00",
            "48 6B 10 41 01 00 07 00 00",
        ] {
            assert!(
                decode_readiness_reply(raw, &PidAddressing::default()).is_err(),
                "{raw:?}"
            );
        }
    }
}

#[cfg(test)]
mod freeze_frame_identity_tests {
    use super::*;
    use crate::isotp::CanId;

    #[test]
    fn indexed_and_historical_identities_are_distinct() {
        let old = decode_freeze_frame_identity("7E8 04 41 02 03 00", None).unwrap();
        assert_eq!(old[0].code.as_deref(), Some("P0300"));
        assert_eq!(old[0].frame, None);
        let replies =
            decode_freeze_frame_identity("7E8 05 42 02 00 43 4A\r7E9 05 42 02 00 00 00", Some(0))
                .unwrap();
        assert_eq!(replies[0].ecu, CanId::Standard(0x7E8));
        assert_eq!(replies[0].code.as_deref(), Some("C034A"));
        assert_eq!(replies[0].frame, Some(0));
        assert_eq!(replies[1].ecu, CanId::Standard(0x7E9));
        assert_eq!(replies[1].code, None);
    }

    #[test]
    fn mixed_frame_replies_retain_request_ecu_bytes_and_legacy_contract() {
        use crate::live_data::LivePid;
        let raw = "7E8 05 42 0C 0A 00 00\r7E9 03 7F 02 78";
        let rows = decode_recorded_frame_replies(raw, Some(LivePid::EngineSpeed), 10).unwrap();
        let [RecordedFrameReply::Measurement { pid, sample }, RecordedFrameReply::Negative { ecu, payload }] =
            rows.as_slice()
        else {
            panic!("expected one measurement and one pending response")
        };
        assert_eq!(*pid, LivePid::EngineSpeed);
        assert_eq!(sample.ecu, CanId::Standard(0x7E8));
        assert_eq!(sample.payload, [0x42, 0x0C, 0x0A, 0, 0]);
        assert_eq!(sample.value.value, 0.0);
        assert_eq!(*ecu, CanId::Standard(0x7E9));
        assert_eq!(*payload, [0x7F, 2, 0x78]);
        assert!(decode_recorded_measurements(raw, *pid, 10).is_err());
        let raw = "18DAF110 03 7F 02 22\r18DAF111 05 42 02 0B 03 00";
        let rows = decode_recorded_frame_replies(raw, None, 11).unwrap();
        let [RecordedFrameReply::Negative { ecu, payload }, RecordedFrameReply::Identity(identity)] =
            rows.as_slice()
        else {
            panic!("expected one negative response and one identity")
        };
        assert_eq!(*ecu, CanId::Extended(0x18DA_F110));
        assert_eq!(*payload, [0x7F, 2, 0x22]);
        assert_eq!(identity.ecu, CanId::Extended(0x18DA_F111));
        assert_eq!(identity.frame, Some(11));
        assert_eq!(identity.code.as_deref(), Some("P0300"));
        assert_eq!(identity.payload, [0x42, 2, 11, 3, 0]);
        assert!(decode_freeze_frame_identity(raw, Some(11)).is_err());
    }

    #[test]
    fn ambiguous_recorded_frame_transactions_discard_every_source() {
        use crate::live_data::LivePid;
        for invalid in [
            "7E9 03 7F 01 22",
            "7E9 02 7F 02",
            "7E9 04 7F 02 78 22",
            "7E9 03 7F 02",
            "7E9 03 7F 02 GG",
            "7E8 03 7F 02 78",
            "7E0 03 7F 02 22",
            "18DAF110 03 7F 02 22",
            "7E9 05 42 02 0A 00 00",
            "7E9 05 42 0C 0B 00 00",
            "7E9 04 42 0C 0A 00",
            "7E9 05 41 0C 0A 00 00",
        ] {
            let raw = format!("7E8 05 42 0C 0A 00 00\r{invalid}");
            assert!(
                decode_recorded_frame_replies(&raw, Some(LivePid::EngineSpeed), 10).is_err(),
                "{invalid}"
            );
        }
        for raw in [
            "18DA10F1 03 7F 02 78",
            "18 DA F1 10 03 7F 02 78",
            "18DAF111 03 7F 02 78\r7E8 05 42 02 00 03 00",
            "7E8 03 7F 02 78\r7E8 05 42 02 00 03 00",
        ] {
            assert!(
                decode_recorded_frame_replies(raw, None, 0).is_err(),
                "{raw}"
            );
        }
        assert!(decode_recorded_frame_replies(
            "7E9 03 7F 02 78",
            Some(LivePid::ManifoldAbsolutePressure),
            10
        )
        .is_err());
    }

    #[test]
    fn recorded_percentages_require_exact_pid_frame_and_single_byte() {
        use crate::live_data::LivePid;
        for (pid, number) in [
            (LivePid::EngineLoad, "04"),
            (LivePid::ThrottlePosition, "11"),
        ] {
            let raw = format!("7E8 04 42 {number} 03 33\r7E9 04 42 {number} 03 FF");
            let replies = decode_recorded_measurements(&raw, pid, 3).unwrap();
            assert_eq!(replies.len(), 2);
            assert_eq!(replies[0].value.value, 20.0);
            assert_eq!(replies[1].value.value, 100.0);
            assert!(decode_recorded_measurements(&raw, pid, 2).is_err());
            for invalid in [
                format!("7E8 03 42 {number} 03"),
                format!("7E8 05 42 {number} 03 FF 00"),
                format!("7E8 04 41 {number} 03 FF"),
            ] {
                assert!(decode_recorded_measurements(&invalid, pid, 3).is_err());
            }
        }
    }

    #[test]
    fn recorded_measurements_reject_wrong_headers_lengths_and_unverified_scales() {
        use crate::live_data::LivePid;
        for raw in [
            "7E8 05 41 0C 00 1A F9",
            "7E8 05 42 0D 00 1A F9",
            "7E8 05 42 0C 01 1A F9",
            "7E8 04 42 0C 00 1A",
            "7E8 06 42 0C 00 1A F9 00",
            "7E8 05 42 0C 00 1A F9\r7E9 03 7F 02 11",
            "NO DATA",
        ] {
            assert!(decode_recorded_measurements(raw, LivePid::EngineSpeed, 0).is_err());
        }
        assert!(decode_recorded_measurements(
            "7E8 04 42 0B 00 64",
            LivePid::ManifoldAbsolutePressure,
            0
        )
        .is_err());
    }

    #[test]
    fn freeze_frame_identity_rejects_mismatched_and_incomplete_replies() {
        for raw in [
            "7E8 05 42 02 01 03 00",
            "7E8 04 41 02 03 00",
            "7E8 05 42 03 00 03 00",
            "7E8 04 42 02 00 03",
            "7E8 06 42 02 00 03 00 00",
            "7E8 03 7F 02 11",
            "NO DATA",
        ] {
            assert!(decode_freeze_frame_identity(raw, Some(0)).is_err(), "{raw}");
        }
    }
}

/// Byte A of a validated PID 01 01 response (exactly four data bytes).
fn monitor_status_byte_a(response: &Response) -> Result<u8, PidPayloadError> {
    let [a, ..] = response.checked_pid_data::<4>(&[0x41, 0x01])?;
    Ok(a)
}

fn mil_from_monitor_status(response: &Response) -> Result<bool, PidPayloadError> {
    monitor_status_byte_a(response).map(|a| a & 0x80 != 0)
}

fn dtc_count_from_monitor_status(response: &Response) -> Result<u8, PidPayloadError> {
    monitor_status_byte_a(response).map(|a| a & 0x7F)
}

#[cfg(test)]
mod monitor_status_tests {
    use super::*;

    fn fixture(payload: &str) -> Response {
        Response {
            payload: Some(payload.into()),
            ..Default::default()
        }
    }

    #[test]
    fn mil_on_with_codes_decodes_exact_bits() {
        let response = fixture("41 01 83 07 E5 00");
        assert_eq!(mil_from_monitor_status(&response), Ok(true));
        assert_eq!(dtc_count_from_monitor_status(&response), Ok(3));
    }

    #[test]
    fn genuine_zero_is_mil_off_and_no_codes() {
        let response = fixture("41 01 00 07 E5 00");
        assert_eq!(mil_from_monitor_status(&response), Ok(false));
        assert_eq!(dtc_count_from_monitor_status(&response), Ok(0));
    }

    #[test]
    fn absent_or_malformed_response_is_not_reported_as_off_or_zero() {
        for payload in [
            "NO DATA",
            "",
            "41 01 8Z 07 E5 00",
            "41 01 83",
            "41 0C 83 07 E5 00",
        ] {
            let response = fixture(payload);
            assert!(mil_from_monitor_status(&response).is_err(), "{payload:?}");
            assert!(
                dtc_count_from_monitor_status(&response).is_err(),
                "{payload:?}"
            );
        }
        assert_eq!(
            mil_from_monitor_status(&Response::no_data()),
            Err(PidPayloadError::Missing)
        );
    }
}

#[cfg(test)]
mod diagnostic_measurement_tests {
    use super::{Scalar, Unit, OBD};

    type Reader = fn(&mut OBD) -> Scalar;
    const COUNTERS: [(&str, Unit, Reader); 4] = [
        ("21", Unit::Kilometers, OBD::distance_traveled_with_mil),
        (
            "31",
            Unit::Kilometers,
            OBD::distance_traveled_since_codes_cleared,
        ),
        ("4D", Unit::Minutes, OBD::time_run_with_mil),
        ("4E", Unit::Minutes, OBD::time_since_codes_cleared),
    ];

    fn read(pid: &str, reader: Reader, frame: &str) -> Scalar {
        let mut obd = OBD::new();
        let reply = format!("{frame}\r>");
        let written = obd.attach_scripted_port(&[reply.as_bytes()]);
        let result = reader(&mut obd);
        assert_eq!(
            written(),
            format!("ATZ\rATE0\rATL0\rATH1\rATSP0\r01{pid}\r").as_bytes()
        );
        result
    }

    #[test]
    fn module_voltage_preserves_zero_millivolts_and_full_scale() {
        for (frame, volts) in [
            ("7E8 04 41 42 00 00", 0.0),
            ("7E8 04 41 42 00 01", 0.001),
            ("7E8 04 41 42 30 39 AA AA AA", 12.345),
            ("18DAF110 04 41 42 FF FF", 65.535),
        ] {
            let result = read("42", OBD::control_module_voltage, frame);
            assert_eq!((result.unit, result.value), (Unit::Volts, volts), "{frame}");
        }
    }

    #[test]
    fn module_voltage_requires_two_matching_bytes() {
        for frame in [
            "7E8 03 41 42 30",
            "7E8 05 41 42 30 39 00",
            "7E8 04 41 42 30 GG",
            "7E8 04 41 43 30 39",
            "7E8 04 42 42 30 39",
            "7E8 03 7F 01 12",
            "NO DATA",
        ] {
            assert_eq!(
                read("42", OBD::control_module_voltage, frame).unit,
                Unit::NoData,
                "{frame}"
            );
        }
    }

    #[test]
    fn module_voltage_requires_one_diagnostic_responder() {
        for frame in [
            "123 04 41 42 30 39",
            "7E8 04 41 42 30 39\r7E9 04 41 42 30 40",
            "7E8 04 41 42 30 39\r7E9 03 7F 01 78",
        ] {
            assert_eq!(
                read("42", OBD::control_module_voltage, frame).unit,
                Unit::NoData,
                "{frame}"
            );
        }
    }

    #[test]
    fn diagnostic_counters_preserve_zero_byte_order_and_limits() {
        for (pid, unit, reader) in COUNTERS {
            for (source, data, expected) in [
                ("7E8", "00 00", 0.0),
                ("7E8", "01 02", 258.0),
                ("18DAF110", "FF FF", 65535.0),
            ] {
                let frame = format!("{source} 04 41 {pid} {data}");
                let result = read(pid, reader, &frame);
                assert_eq!((result.unit, result.value), (unit, expected), "{frame}");
            }
        }
    }

    #[test]
    fn diagnostic_counters_require_two_matching_bytes() {
        for (pid, _, reader) in COUNTERS {
            for frame in [
                format!("7E8 03 41 {pid} 01"),
                format!("7E8 05 41 {pid} 01 02 03"),
                format!("7E8 04 41 {pid} 01 GG"),
                format!("7E8 04 42 {pid} 00 01"),
                "7E8 04 41 0C 00 01".into(),
                "7E8 03 7F 01 12".into(),
                "NO DATA".into(),
            ] {
                assert_eq!(read(pid, reader, &frame).unit, Unit::NoData, "{frame}");
            }
        }
    }

    #[test]
    fn diagnostic_counters_require_one_diagnostic_responder() {
        for (pid, _, reader) in COUNTERS {
            for frame in [
                format!("123 04 41 {pid} 00 00"),
                format!("7E8 04 41 {pid} 00 01\r7E9 04 41 {pid} 00 02"),
            ] {
                assert_eq!(read(pid, reader, &frame).unit, Unit::NoData, "{frame}");
            }
        }
    }
}
