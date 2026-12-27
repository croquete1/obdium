use serialport::SerialPort;
use sqlite::State;
use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::str::{self, FromStr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::sleep;
use std::time::{Duration, Instant};
use thiserror::Error;

use crate::cmd::Command;
use crate::isotp::CanId;
use crate::pid_support::{EcuSource, Pid00Inventory};
use crate::protocol::{
    confirm_automatic_probe, confirm_legacy_probe, correlate_can_probes, has_supported_probe_reply,
    parse_can_probes, parse_reported_protocol, validate_selection_ack, CanProbe, LegacyProbe,
    ObdProtocol, ProtocolEvidence, ProtocolSelection, ReportedProtocol, CAN_11_RESPONSE_IDS,
    CAN_29_RESPONSE_IDS,
};
use crate::replay::ReplaySnapshotState;
use crate::response::Response;
use crate::runtime_paths::RuntimePaths;
use crate::scalar::{Scalar, Unit, UnitPreferences};
use crate::vin::VIN;
use crate::vin_transaction::{decode_vin_payload, parse_vin_replies, VinTransactionError};
use crate::MODE22_PIDS_DB_PATH;

#[derive(Debug)]
pub enum BankNumber {
    Bank1,
    Bank2,
}

#[derive(Debug, PartialEq, Eq)]
pub enum SensorNumber {
    Sensor1,
    Sensor2,
    Sensor3,
    Sensor4,
    Sensor5,
    Sensor6,
    Sensor7,
    Sensor8,
}

/// Sanitized transport fault categories shared by live sessions and recordings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdapterFailureKind {
    Reset,
    BufferFull,
    BusBusy,
    BusError,
    CanError,
    DataError,
    RxError,
    FeedbackError,
    Stopped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ReplayError {
    #[error("Could not read the replay recording ({0:?})")]
    RecordingIo(io::ErrorKind),
    #[error("Replay recording exceeds its size limit")]
    RecordingTooLarge,
    #[error("Replay recording is invalid")]
    InvalidRecording,
    #[error("Replay recording contains an invalid entry")]
    InvalidSchema,
    #[error("No recorded entry has this request payload")]
    RequestNotRecorded,
    #[error("Recorded entries for this payload use a different command type")]
    CommandTypeMismatch,
    #[error("This request's recorded response sequence is exhausted")]
    EndOfRequestStream,
    #[error("Recorded PID response is invalid")]
    InvalidResponse,
    #[error("Recorded adapter fault ({0:?})")]
    AdapterFailure(AdapterFailureKind),
    #[error("The adapter could not establish a protocol in this recording")]
    ProtocolUnavailable,
    #[error("Replay cannot start while another session, recording, or replay is active")]
    SessionBusy,
    #[error("Ordered replay is not active")]
    ReplayNotActive,
}

#[derive(Debug, Clone, Error)]
pub enum Error {
    #[error("Cannot send an empty or whitespace-only adapter command")]
    EmptyCommand,
    #[error("This operation is disabled by the read-only diagnostic policy")]
    CommandDisabled,
    #[error("Read the pending adapter reply or disconnect before sending another command")]
    ReplyPending,
    #[error("No adapter command is awaiting a reply")]
    NoPendingCommand,
    #[error("Failed to establish connection with adapter")]
    ConnectionFailed,
    #[error("Attempted to perform a read/write action via serial connection, but no serial connection to adapter is active")]
    NoConnection,
    #[error("Adapter could not establish a compatible vehicle protocol")]
    VehicleProtocolUnavailable,
    #[error("Adapter reset reported ({0}); explicit reconnection required")]
    AdapterReset(&'static str),
    #[error("Adapter buffer overflow; diagnostic response is incomplete")]
    AdapterBufferFull,
    #[error("Adapter reported a busy vehicle bus")]
    AdapterBusBusy,
    #[error("Adapter reported a vehicle bus error")]
    AdapterBusError,
    #[error("Adapter reported a CAN communication error")]
    AdapterCanError,
    #[error("Adapter reported invalid vehicle data")]
    AdapterDataError,
    #[error("Adapter reported a CAN receive error")]
    AdapterRxError,
    #[error("Adapter reported an electrical feedback error")]
    AdapterFeedbackError,
    #[error("Adapter reported an interrupted operation")]
    AdapterStopped,

    #[error("VIN reading requires a supported CAN protocol")]
    UnsupportedVinProtocol,
    #[error("ECU {ecu:?} returned a negative Mode 09 response: {code:#04x}")]
    VinNegativeResponse { ecu: EcuSource, code: u8 },

    #[error("Failed to initialize connection via adapter sending command: {0}")]
    InitFailedSendingCommand(String),
    #[error("Could not initialize connection via adapter - Failed reading response")]
    InitFailedReadingResponse,
    #[error("No response containing 'OK' received from adapter while initializing connection")]
    InitFailedNoOKReceived,

    #[error("Adapter reset did not return a recognized identification")]
    InvalidResetIdentification,

    #[error("Invalid OBD protocol given while trying to connect. Expected number between 0-9, got: {0} ")]
    InvalidProtocol(u8),
    #[error("Received invalid or mangled response to command via serial connection")]
    InvalidResponse,
    #[error(
        "Received response explicitly containing 'NODATA' thus no meaningful data was received"
    )]
    NoData,
    #[error("No positive response received after sending OBD request to clear DTCs. Expected positive response '44' but got '{0}'")]
    DTCClearFailed(String),

    #[error(
        "Error occured during I/O operation via serial communication. Error details (if any): {0}"
    )]
    AdapterReadWriteError(String),
    #[error("Adapter serial port setup timed out")]
    SerialSetupTimeout,
    #[error("Adapter command write timed out. Delivery is uncertain")]
    CommandWriteTimeout,
    #[error("Adapter reply exceeded the idle read timeout")]
    ReplyIdleTimeout,
    #[error("Adapter transaction exceeded the total deadline")]
    ReplyDeadlineExceeded,
    #[error("Diagnostic session cancelled")]
    Cancelled,
    #[error(transparent)]
    Replay(#[from] ReplayError),
}

impl Error {
    pub(crate) fn adapter_failure_kind(&self) -> Option<AdapterFailureKind> {
        Some(match self {
            Self::AdapterReset(_) => AdapterFailureKind::Reset,
            Self::AdapterBufferFull => AdapterFailureKind::BufferFull,
            Self::AdapterBusBusy => AdapterFailureKind::BusBusy,
            Self::AdapterBusError => AdapterFailureKind::BusError,
            Self::AdapterCanError => AdapterFailureKind::CanError,
            Self::AdapterDataError => AdapterFailureKind::DataError,
            Self::AdapterRxError => AdapterFailureKind::RxError,
            Self::AdapterFeedbackError => AdapterFailureKind::FeedbackError,
            Self::AdapterStopped => AdapterFailureKind::Stopped,
            _ => return None,
        })
    }
}

// Limit a single adapter reply to avoid unbounded allocation if its prompt is lost.
// Large/continuous diagnostic streams require a separate framing design.
pub(crate) const MAX_ADAPTER_REPLY_BYTES: usize = 64 * 1024;
const ADAPTER_IDLE_TIMEOUT: Duration = Duration::from_secs(1);
const ADAPTER_REPLY_DEADLINE: Duration = Duration::from_secs(5);

// Some alerts can follow a complete or truncated hexadecimal data line.
fn has_hex_prefixed_status(line: &str, marker: &[u8]) -> bool {
    let line = line.trim_ascii().as_bytes();
    let Some(prefix_len) = line.len().checked_sub(marker.len()) else {
        return false;
    };
    let (prefix, status) = line.split_at(prefix_len);
    status.eq_ignore_ascii_case(marker)
        && prefix
            .iter()
            .all(|byte| byte.is_ascii_hexdigit() || byte.is_ascii_whitespace())
}

fn is_buffer_full_line(line: &str) -> bool {
    has_hex_prefixed_status(line, b"BUFFER FULL")
}

fn adapter_communication_error(line: &str) -> Option<Error> {
    let line = line.trim_ascii();
    for (marker, error) in [
        ("BUS BUSY", Error::AdapterBusBusy),
        ("BUS ERROR", Error::AdapterBusError),
        ("CAN ERROR", Error::AdapterCanError),
        ("DATA ERROR", Error::AdapterDataError),
        ("FB ERROR", Error::AdapterFeedbackError),
        ("STOPPED", Error::AdapterStopped),
    ] {
        if line.eq_ignore_ascii_case(marker) {
            return Some(error);
        }
    }
    if has_hex_prefixed_status(line, b"<DATA ERROR") {
        return Some(Error::AdapterDataError);
    }
    if has_hex_prefixed_status(line, b"<RX ERROR") {
        return Some(Error::AdapterRxError);
    }
    None
}

/// A reset invalidates the session even if another line reports lost bytes.
/// A complete frame before a fault never makes the transaction valid.
pub(crate) fn adapter_reply_error(response: &str) -> Option<Error> {
    let mut lines = response.split(['\r', '\n']);
    for line in lines.clone() {
        let line = line.trim_ascii();
        for marker in ["ERR94", "LV RESET"] {
            if line.eq_ignore_ascii_case(marker) {
                return Some(Error::AdapterReset(marker));
            }
        }
    }
    if lines.clone().any(is_buffer_full_line) {
        return Some(Error::AdapterBufferFull);
    }
    if let Some(error) = lines.clone().find_map(adapter_communication_error) {
        return Some(error);
    }
    const UNAVAILABLE: &str = "UNABLE TO CONNECT";
    if lines.any(|line| line.trim_ascii().eq_ignore_ascii_case(UNAVAILABLE)) {
        return Some(Error::VehicleProtocolUnavailable);
    }
    // An embedded failure marker is ambiguous. It must not turn into a valid AT reply.
    response
        .as_bytes()
        .windows(UNAVAILABLE.len())
        .any(|part| part.eq_ignore_ascii_case(UNAVAILABLE.as_bytes()))
        .then_some(Error::InvalidResponse)
}

fn diagnostic_reply_data(raw: &str) -> Result<std::borrow::Cow<'_, str>, Error> {
    let reply = crate::response::strip_searching_status_lines(raw);
    if crate::response::is_explicit_no_data(&reply) {
        return Err(Error::NoData);
    }
    if reply.trim_ascii().is_empty()
        || !reply
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() || byte.is_ascii_whitespace())
    {
        return Err(Error::InvalidResponse);
    }
    Ok(reply)
}

/// Validate the complete reset reply, not a substring or a formatted fragment.
/// Some compatible adapters emit leading NUL bytes and a command echo.
/// A recognized banner is not proof of genuine firmware or vehicle readiness.
fn reset_identification(raw: &str) -> Option<&str> {
    let body = raw.trim_start_matches(['\0', '\r', '\n']);
    recognized_banner(identification_line(body, "ATZ")?)
}

/// One validated report from the adapter. It does not establish ECU communication.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdapterIdentity(String);

impl AdapterIdentity {
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Parse one ATI reply, after the serial prompt has been consumed.
    pub fn from_ati_reply(raw: &str) -> Result<Self, Error> {
        // Bound both the envelope and the label, even for syntactically valid versions.
        const MAX_ATI_BYTES: usize = 128;
        if raw.len() > MAX_ATI_BYTES
            || !raw
                .bytes()
                .all(|b| matches!(b, b' '..=b'~' | b'\r' | b'\n'))
        {
            return Err(Error::InvalidResponse);
        }
        let line = identification_line(raw, "ATI").ok_or(Error::InvalidResponse)?;
        if crate::response::is_explicit_no_data(line) {
            return Err(Error::NoData);
        }
        let banner = recognized_banner(line).ok_or(Error::InvalidResponse)?;
        Ok(Self(banner.to_owned()))
    }
}

fn identification_line<'a>(raw: &'a str, echo: &str) -> Option<&'a str> {
    let mut lines = raw
        .split(['\r', '\n'])
        .map(str::trim)
        .filter(|line| !line.is_empty());
    let first = lines.next()?;
    let banner = if first.eq_ignore_ascii_case(echo) {
        lines.next()?
    } else {
        first
    };
    lines.next().is_none().then_some(banner)
}

fn recognized_banner(banner: &str) -> Option<&str> {
    fn version_valid(version: &str) -> bool {
        let version = version.strip_prefix('v').unwrap_or(version);
        let numeric = version.trim_end_matches(|c: char| c.is_ascii_alphabetic());
        let suffix = &version[numeric.len()..];
        suffix.len() <= 1
            && numeric.contains('.')
            && numeric
                .split('.')
                .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
    }

    if let Some(version) = banner.strip_prefix("ELM327 ") {
        return version_valid(version).then_some(banner);
    }
    if let Some(version) = banner
        .strip_prefix("ELM327/ELM-USB ")
        .and_then(|text| text.strip_suffix(" (c) SECONS Ltd."))
    {
        return version_valid(version).then_some(banner);
    }
    let mut fields = banner.split_ascii_whitespace();
    let model = fields.next()?.strip_prefix("STN")?;
    if model.len() != 4 || !model.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    match (fields.next(), fields.next()) {
        (None, None) => Some(banner),
        (Some(version), None) if version_valid(version) => Some(banner),
        _ => None,
    }
}

fn check_cancelled(stop: Option<&AtomicBool>) -> Result<(), Error> {
    if stop.is_some_and(|flag| flag.load(Ordering::Acquire)) {
        Err(Error::Cancelled)
    } else {
        Ok(())
    }
}

fn is_disconnect(kind: std::io::ErrorKind) -> bool {
    use std::io::ErrorKind;
    matches!(
        kind,
        ErrorKind::NotConnected | ErrorKind::ConnectionAborted | ErrorKind::ConnectionReset
    )
}

fn map_serial_error(error: serialport::Error) -> Error {
    match error.kind() {
        serialport::ErrorKind::NoDevice => Error::NoConnection,
        serialport::ErrorKind::Io(std::io::ErrorKind::TimedOut) => Error::SerialSetupTimeout,
        serialport::ErrorKind::Io(kind) if is_disconnect(kind) => Error::NoConnection,
        _ => Error::AdapterReadWriteError(error.to_string()),
    }
}

fn map_io_error(error: std::io::Error, timeout: Error) -> Error {
    match error.kind() {
        std::io::ErrorKind::TimedOut => timeout,
        kind if is_disconnect(kind) => Error::NoConnection,
        _ => Error::AdapterReadWriteError(error.to_string()),
    }
}

fn map_read_error(error: std::io::Error) -> Error {
    map_io_error(error, Error::ReplyIdleTimeout)
}

fn prepare_serial_command(
    stream: &mut dyn SerialPort,
    stop: Option<&AtomicBool>,
    mut elapsed: impl FnMut() -> Duration,
) -> Result<(), Error> {
    let mut check_budget = || {
        check_cancelled(stop)?;
        if elapsed() >= ADAPTER_REPLY_DEADLINE {
            return Err(Error::ReplyDeadlineExceeded);
        }
        Ok(())
    };

    // A driver error may arrive after cancellation or expiry, just like success.
    check_budget()?;
    let timeout = stream.set_timeout(ADAPTER_IDLE_TIMEOUT);
    check_budget()?;
    timeout.map_err(map_serial_error)?;
    let cleared = stream.clear(serialport::ClearBuffer::All);
    check_budget()?;
    cleared.map_err(map_serial_error)
}

fn adjust_serial_timeout(
    port: &mut dyn SerialPort,
    current: &mut Duration,
    remaining: Duration,
    stop: Option<&AtomicBool>,
) -> Result<(), Error> {
    check_cancelled(stop)?;
    // Avoid reconfiguring the port for each byte while the idle budget is unchanged.
    if *current != remaining {
        let result = port.set_timeout(remaining);
        check_cancelled(stop)?;
        result.map_err(map_serial_error)?;
        *current = remaining;
    }
    Ok(())
}

fn write_command_with_deadline(
    mut bytes: &[u8],
    mut elapsed: impl FnMut() -> Duration,
    mut write: impl FnMut(&[u8], Duration) -> Result<usize, Error>,
) -> Result<(), Error> {
    while !bytes.is_empty() {
        let remaining = ADAPTER_REPLY_DEADLINE.saturating_sub(elapsed());
        if remaining.is_zero() {
            return Err(Error::ReplyDeadlineExceeded);
        }
        let result = write(bytes, remaining.min(ADAPTER_IDLE_TIMEOUT));
        if elapsed() >= ADAPTER_REPLY_DEADLINE {
            return Err(Error::ReplyDeadlineExceeded);
        }
        let written = result?;
        if written == 0 || written > bytes.len() {
            return Err(Error::AdapterReadWriteError(
                "Invalid serial write progress".into(),
            ));
        }
        bytes = &bytes[written..];
    }
    Ok(())
}

pub(crate) fn is_elm_text_byte(byte: u8) -> bool {
    byte.is_ascii_graphic() || matches!(byte, b' ' | b'\t' | b'\r' | b'\n')
}

/// Validate recorded or live text before interpreting line boundaries or echoes.
pub(crate) fn elm_envelope(raw: &str) -> Option<&str> {
    if !raw.bytes().all(is_elm_text_byte) {
        return None;
    }
    let text = raw.trim_ascii();
    let text = text.strip_suffix('>').unwrap_or(text).trim_ascii_end();
    (!text.contains('>')).then_some(text)
}

fn protocol_label(raw: &str) -> Result<&str, Error> {
    if raw.len() > MAX_ADAPTER_REPLY_BYTES {
        return Err(Error::InvalidResponse);
    }
    let text = elm_envelope(raw).ok_or(Error::InvalidResponse)?;
    if let Some(error) = adapter_reply_error(text) {
        return Err(error);
    }
    let mut lines = text
        .split(['\r', '\n'])
        .map(str::trim_ascii)
        .filter(|line| !line.is_empty());
    let first = lines.next().ok_or(Error::InvalidResponse)?;
    let is_echo =
        |line: &str| line.eq_ignore_ascii_case("AT DP") || line.eq_ignore_ascii_case("ATDP");
    let name = if is_echo(first) {
        lines.next().ok_or(Error::InvalidResponse)?
    } else {
        first
    };
    if lines.next().is_some()
        || is_echo(name)
        || ["?", "OK", "ERROR", "SEARCHING..."]
            .iter()
            .any(|status| name.eq_ignore_ascii_case(status))
    {
        return Err(Error::InvalidResponse);
    }
    if crate::response::is_explicit_no_data(name) {
        return Err(Error::NoData);
    }
    Ok(name)
}

/// Read a complete prompt-terminated reply without clearing or discarding input.
/// A partial reply is never accepted on EOF, timeout or I/O failure.
fn read_prompt_with_deadline(
    until: u8,
    mut elapsed: impl FnMut() -> Duration,
    mut read: impl FnMut(&mut [u8], Duration) -> Result<usize, Error>,
) -> Result<String, Error> {
    let mut response = String::new();
    let mut has_nul = false;
    let mut buffer = [0u8; 1];

    loop {
        let remaining = ADAPTER_REPLY_DEADLINE.saturating_sub(elapsed());
        if remaining.is_zero() {
            return Err(Error::ReplyDeadlineExceeded);
        }
        let result = read(&mut buffer, remaining.min(ADAPTER_IDLE_TIMEOUT));
        if elapsed() >= ADAPTER_REPLY_DEADLINE {
            return Err(Error::ReplyDeadlineExceeded);
        }
        match result {
            Ok(1) => {
                let byte = buffer[0];
                if byte == until {
                    // Only a recognized reset banner may carry a leading NUL prefix.
                    if has_nul && reset_identification(&response).is_none() {
                        return Err(Error::InvalidResponse);
                    }
                    return Ok(response);
                }
                if response.len() >= MAX_ADAPTER_REPLY_BYTES {
                    return Err(Error::InvalidResponse);
                }
                if byte == 0 {
                    has_nul = true;
                } else if !is_elm_text_byte(byte) {
                    return Err(Error::InvalidResponse);
                }
                response.push(char::from(byte));
            }
            Ok(_) => return Err(Error::InvalidResponse),
            Err(error) => return Err(error),
        }
    }
}

// The deadline starts before adapter setup, not at the first read. Driver
// calls may block beyond their configured timeout; reject late completion,
// but do not claim this synchronous API can preempt a blocked driver.
fn read_serial_prompt(
    port: &mut dyn SerialPort,
    until: u8,
    start: Instant,
    stop: Option<&AtomicBool>,
) -> Result<String, Error> {
    check_cancelled(stop)?;
    let mut timeout = port.timeout();
    read_prompt_with_deadline(
        until,
        || start.elapsed(),
        |buffer, remaining| {
            adjust_serial_timeout(port, &mut timeout, remaining, stop)?;
            if start.elapsed() >= ADAPTER_REPLY_DEADLINE {
                return Err(Error::ReplyDeadlineExceeded);
            }
            check_cancelled(stop)?;
            let result = port.read(buffer).map_err(map_read_error);
            check_cancelled(stop)?;
            result
        },
    )
}

#[cfg(test)]
fn read_prompt<R: Read + ?Sized>(reader: &mut R, until: u8) -> Result<String, Error> {
    read_prompt_with_deadline(
        until,
        || Duration::ZERO,
        |buffer, _| reader.read(buffer).map_err(map_read_error),
    )
}

pub enum Service {
    Mode01,
    Mode22,
}

// Fake serial port used for simulating.
// Specifically demo mode.
struct DummySerialPort;

impl SerialPort for DummySerialPort {
    fn name(&self) -> Option<String> {
        Some("DEMO MODE".to_string())
    }
    fn baud_rate(&self) -> serialport::Result<u32> {
        Ok(0)
    }
    fn data_bits(&self) -> serialport::Result<serialport::DataBits> {
        Ok(serialport::DataBits::Eight)
    }
    fn flow_control(&self) -> serialport::Result<serialport::FlowControl> {
        Ok(serialport::FlowControl::None)
    }
    fn parity(&self) -> serialport::Result<serialport::Parity> {
        Ok(serialport::Parity::None)
    }
    fn stop_bits(&self) -> serialport::Result<serialport::StopBits> {
        Ok(serialport::StopBits::One)
    }
    fn timeout(&self) -> Duration {
        Duration::from_secs(0)
    }
    fn set_timeout(&mut self, _timeout: Duration) -> serialport::Result<()> {
        Ok(())
    }
    fn write_request_to_send(&mut self, _level: bool) -> serialport::Result<()> {
        Ok(())
    }
    fn write_data_terminal_ready(&mut self, _level: bool) -> serialport::Result<()> {
        Ok(())
    }
    fn read_clear_to_send(&mut self) -> serialport::Result<bool> {
        Ok(true)
    }
    fn read_data_set_ready(&mut self) -> serialport::Result<bool> {
        Ok(true)
    }
    fn read_ring_indicator(&mut self) -> serialport::Result<bool> {
        Ok(false)
    }
    fn read_carrier_detect(&mut self) -> serialport::Result<bool> {
        Ok(false)
    }
    fn bytes_to_read(&self) -> serialport::Result<u32> {
        Ok(0)
    }
    fn bytes_to_write(&self) -> serialport::Result<u32> {
        Ok(0)
    }
    fn clear(&self, _buffer: serialport::ClearBuffer) -> serialport::Result<()> {
        Ok(())
    }
    fn try_clone(&self) -> serialport::Result<Box<dyn SerialPort>> {
        Ok(Box::new(DummySerialPort))
    }
    fn set_baud_rate(&mut self, _baud_rate: u32) -> serialport::Result<()> {
        Ok(())
    }
    fn set_data_bits(&mut self, _data_bits: serialport::DataBits) -> serialport::Result<()> {
        Ok(())
    }
    fn set_flow_control(
        &mut self,
        _flow_control: serialport::FlowControl,
    ) -> serialport::Result<()> {
        Ok(())
    }
    fn set_parity(&mut self, _parity: serialport::Parity) -> serialport::Result<()> {
        Ok(())
    }
    fn set_stop_bits(&mut self, _stop_bits: serialport::StopBits) -> serialport::Result<()> {
        Ok(())
    }
    fn set_break(&self) -> serialport::Result<()> {
        Ok(())
    }
    fn clear_break(&self) -> serialport::Result<()> {
        Ok(())
    }
}

impl Read for DummySerialPort {
    fn read(&mut self, _buf: &mut [u8]) -> std::io::Result<usize> {
        Ok(0)
    }
}

impl Write for DummySerialPort {
    fn write(&mut self, _buf: &[u8]) -> std::io::Result<usize> {
        Ok(0)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

struct PendingTransaction {
    started_at: Instant,
    expects_reset: bool,
}

#[derive(Default)]
pub struct OBD {
    connection: Option<Box<dyn SerialPort>>,
    shutdown: Option<Arc<AtomicBool>>,
    pending_transaction: Option<PendingTransaction>,
    pub(crate) native_capture: Option<Box<crate::replay::ReadCapture>>,
    current_pid00: Option<Pid00Inventory>,
    elm_version: Option<String>,
    protocol: u8,
    pub(crate) runtime_paths: Option<RuntimePaths>,
    /// Advanced on every connect and disconnect so derived values can verify
    /// that their inputs belong to one connection session.
    session_generation: u64,

    pub(crate) requests_path: String,
    default_requests_path: PathBuf,
    pub(crate) record_requests: bool,
    /// Length and identity of the JSON Lines recording after the last append
    /// by this writer (BUG-018); `None` until the file has been validated.
    pub(crate) recording_state: Option<crate::replay::RecordingState>,
    /// Exclusive OS lock on `<recording>.lock`, held for the whole recording
    /// session so only one writer appends to or rewrites a destination.
    pub(crate) recording_lock: Option<crate::replay::RecordingLock>,
    pub(crate) replay_requests: bool,
    pub(crate) replay_mode: ReplayMode,
    pub(crate) replay_snapshot: ReplaySnapshotState,

    pub(crate) unit_preferences: UnitPreferences,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ReplayMode {
    #[default]
    RandomDemo,
    OrderedByRequest,
}

#[cfg(test)]
fn unique_temp_dir(label: &str) -> std::path::PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_TEMP_DIR: AtomicU64 = AtomicU64::new(0);
    let sequence = NEXT_TEMP_DIR.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("obdium-{label}-{}-{sequence}", std::process::id()))
}

#[cfg(test)]
mod runtime_path_tests {
    use super::*;
    use crate::RuntimePaths;

    #[test]
    fn default_request_recording_uses_explicit_app_data_root() {
        let root = unique_temp_dir("runtime-paths");
        let resource_root = root.join("resources");
        let app_data_root = root.join("user-data");
        let paths = RuntimePaths::new(&resource_root, &app_data_root).unwrap();
        paths.ensure_app_data_dir().unwrap();
        let expected = paths.requests_log();
        let bundled = paths.bundled_requests();

        let mut obd = OBD::new_with_runtime_paths(paths);
        assert_eq!(obd.requests_path, bundled.to_string_lossy());
        assert_eq!(obd.default_requests_path(), expected.as_path());
        obd.record_requests_to_default(true);

        assert!(expected.is_file());
        std::fs::remove_dir_all(root).unwrap();
    }
}

impl OBD {
    pub(crate) fn session_generation(&self) -> u64 {
        self.session_generation
    }

    pub fn new() -> Self {
        Self {
            requests_path: "./data/requests.json".to_string(),
            default_requests_path: PathBuf::from("./data/requests.json"),
            ..Default::default()
        }
    }

    /// Create an engine bound to explicit bundled-resource and user-data roots.
    pub fn new_with_runtime_paths(runtime_paths: RuntimePaths) -> Self {
        let requests_path = runtime_paths
            .bundled_requests()
            .to_string_lossy()
            .into_owned();
        let default_requests_path = runtime_paths.requests_log();
        Self {
            runtime_paths: Some(runtime_paths),
            requests_path,
            default_requests_path,
            ..Default::default()
        }
    }

    pub fn default_requests_path(&self) -> &Path {
        &self.default_requests_path
    }

    pub(crate) fn with_shutdown(shutdown: Arc<AtomicBool>) -> Self {
        Self {
            shutdown: Some(shutdown),
            ..Self::new()
        }
    }

    pub(crate) fn with_shutdown_and_runtime_paths(
        shutdown: Arc<AtomicBool>,
        runtime_paths: RuntimePaths,
    ) -> Self {
        let mut obd = Self::new_with_runtime_paths(runtime_paths);
        obd.shutdown = Some(shutdown);
        obd
    }

    fn ensure_active(&mut self) -> Result<(), Error> {
        if let Err(error) = check_cancelled(self.shutdown.as_deref()) {
            self.disconnect();
            return Err(error);
        }
        Ok(())
    }

    pub fn connect(&mut self, port: &str, baud_rate: u32, protocol: u8) -> Result<(), Error> {
        self.ensure_active()?;
        if self.connection.is_some() {
            return Ok(());
        }

        self.current_pid00 = None;
        self.protocol = 0;
        self.elm_version = None;
        self.session_generation = self.session_generation.wrapping_add(1);

        if port == "DEMO MODE" {
            // No connection required
            self.stop_recording();
            self.replay_requests = true;
            self.replay_mode = ReplayMode::RandomDemo;
            self.replay_snapshot = ReplaySnapshotState::Unloaded;
            self.connection = Some(Box::new(DummySerialPort));

            return Ok(());
        }

        self.replay_requests = false;
        self.stop_recording();
        self.replay_mode = ReplayMode::RandomDemo;
        self.replay_snapshot = ReplaySnapshotState::Unloaded;

        let selection =
            ProtocolSelection::try_from(protocol).map_err(|_| Error::InvalidProtocol(protocol))?;

        self.ensure_active()?;
        self.connection = serialport::new(port, baud_rate)
            .timeout(Duration::from_secs(1))
            .open()
            .ok();
        self.ensure_active()?;

        if !self.is_connected() {
            return Err(Error::ConnectionFailed);
        }

        self.initialize_protocol(selection, protocol)
    }

    fn initialize_protocol(
        &mut self,
        selection: ProtocolSelection,
        protocol: u8,
    ) -> Result<(), Error> {
        if let Err(error) = self.init().and_then(|()| self.select_protocol(selection)) {
            self.disconnect();
            return Err(error);
        }

        self.ensure_active()?;
        // This is the selected configuration, not the negotiated ECU protocol.
        self.protocol = protocol;
        Ok(())
    }

    fn select_protocol(&mut self, selection: ProtocolSelection) -> Result<(), Error> {
        self.send_command(&mut Command::new_at(selection.command()))?;
        let response = self.get_at_response()?;
        validate_selection_ack(response.raw_response.as_deref().unwrap_or_default())
            .map_err(|_| Error::InitFailedNoOKReceived)
    }

    pub fn disconnect(&mut self) {
        self.session_generation = self.session_generation.wrapping_add(1);
        self.current_pid00 = None;
        self.pending_transaction = None;
        self.native_capture = None;
        self.stop_recording();
        self.replay_snapshot = ReplaySnapshotState::Unloaded;
        self.connection = None;
        self.protocol = 0;
        self.elm_version = None;
    }

    pub fn is_connected(&self) -> bool {
        self.connection.is_some()
    }

    pub fn serial_port_name(&self) -> Option<String> {
        match &self.connection {
            Some(connection) => connection.name(),
            None => None,
        }
    }

    pub fn serial_port_baud_rate(&self) -> Option<u32> {
        match &self.connection {
            Some(connection) => connection.baud_rate().ok(),
            None => None,
        }
    }

    pub fn get_open_serial_ports() -> Vec<(String, u32)> {
        let ports = match serialport::available_ports() {
            Ok(p) => p,
            Err(err) => {
                println!("error getting available serial ports: {err}");
                return Vec::new();
            }
        };

        const BAUD_RATES: [u32; 6] = [38400, 9600, 115200, 57600, 230400, 4800];
        let handles: Vec<_> = ports
            .into_iter()
            .map(|port| {
                std::thread::spawn(move || {
                    let port_name = port.port_name;
                    for baud_rate in BAUD_RATES.iter() {
                        let Ok(mut con) = serialport::new(&port_name, *baud_rate)
                            .timeout(Duration::from_millis(500))
                            .open()
                        else {
                            continue;
                        };

                        let _ = con.clear(serialport::ClearBuffer::All);

                        if con.write_all(b"ATZ\r").is_err() {
                            continue;
                        }

                        std::thread::sleep(Duration::from_millis(500));
                        let _ = con.clear(serialport::ClearBuffer::All);

                        if con.write_all(b"ATI\r").is_err() {
                            continue;
                        }

                        let mut buffer: [u8; 256] = [0u8; 256];
                        let mut total_read = 0;
                        loop {
                            match con.read(&mut buffer[total_read..]) {
                                Ok(n) if n > 0 => total_read += n,
                                Ok(_) => break,
                                Err(e)
                                    if e.kind() == std::io::ErrorKind::TimedOut
                                        || e.kind() == std::io::ErrorKind::WouldBlock =>
                                {
                                    break
                                }
                                Err(_) => break,
                            }
                        }

                        let response = String::from_utf8_lossy(&buffer[..total_read]);
                        let cleaned = response.trim_matches(|c: char| !c.is_ascii_graphic());

                        println!(
                            "- response: `{}` for port: {}",
                            cleaned.escape_debug(),
                            port_name
                        );

                        if cleaned.ends_with('>') || cleaned.contains("ELM") {
                            return Some((port_name, *baud_rate));
                        }
                    }
                    None
                })
            })
            .collect();

        let open_serial_ports: Vec<(String, u32)> = handles
            .into_iter()
            .filter_map(|h| h.join().ok().flatten())
            .collect();

        println!("Ports: {:?}", open_serial_ports);
        open_serial_ports
    }

    /// Read any outstanding reply or disconnect before resetting the adapter.
    pub fn init(&mut self) -> Result<(), Error> {
        self.ensure_active()?;
        if self.pending_transaction.is_some() {
            return Err(Error::ReplyPending);
        }
        self.current_pid00 = None;
        self.elm_version = None;
        self.protocol = 0;

        match self.initialize_adapter() {
            Ok(()) => Ok(()),
            Err(error) => {
                self.disconnect();
                Err(error)
            }
        }
    }

    fn initialize_adapter(&mut self) -> Result<(), Error> {
        // Initialization commands to send before
        // full communication can be established.
        // Without these, requests will always time out,
        // and the ECU wont understand what we're asking for.
        // Furthermore, causes unexpected behaviour when parsing the response.
        let commands = vec![
            Command::new_at(b"ATZ"),  // Reset all
            Command::new_at(b"ATE0"), // Echo off
            Command::new_at(b"ATL0"), // Linefeeds off
            Command::new_at(b"ATH1"), // Headers on
        ];

        for mut command in commands {
            // Cannot proceed with the initialization.
            // Refer to above. Furthermore, if we don't send a command
            // and read the buffer and then get junk values,
            // the program will be messed up.
            // Ensure the intiialization is 100% valid.

            let response = if self.replay_requests {
                self.get_recorded_response(&command)?
            } else {
                self.send_command(&mut command)
                    .map_err(|error| match error {
                        Error::AdapterReadWriteError(_) => {
                            Error::InitFailedSendingCommand(command.as_string())
                        }
                        other => other,
                    })?;
                self.get_at_response()?
            };

            if self.record_requests {
                self.save_request(&command, &response);
            }

            let raw = response.raw_response.as_deref().unwrap_or_default();
            if command.get_at() == b"ATZ" {
                let identity =
                    reset_identification(raw).ok_or(Error::InvalidResetIdentification)?;
                self.elm_version = Some(identity.to_owned());
            } else if validate_selection_ack(raw).is_err() {
                return Err(Error::InitFailedNoOKReceived);
            }
        }

        Ok(())
    }

    pub fn read_from_user_input(&mut self) {
        let stdin = std::io::stdin();
        let mut stdout = std::io::stdout();
        if let Err(error) = self.read_console_input(&mut stdin.lock(), &mut stdout) {
            eprintln!("Console I/O failed: {error}");
        }
    }

    fn read_console_input(
        &mut self,
        input: &mut impl std::io::BufRead,
        output: &mut impl Write,
    ) -> std::io::Result<()> {
        use std::io::BufRead;
        // The longest permitted read is six bytes, followed by optional CRLF.
        const MAX_LINE_BYTES: u64 = 8;
        loop {
            let mut line = String::new();
            output.write_all(b"\n> ")?;
            output.flush()?;
            let count = input.take(MAX_LINE_BYTES + 1).read_line(&mut line)?;
            if count == 0 {
                break;
            }
            if count as u64 > MAX_LINE_BYTES {
                // Never process the remainder of an oversized line as a new request.
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "Command too long",
                ));
            }

            let message = line
                .strip_suffix("\r\n")
                .or_else(|| line.strip_suffix('\n'))
                .unwrap_or(&line);
            if message == "exit" {
                break;
            }
            if message.bytes().all(|byte| byte.is_ascii_whitespace()) {
                continue;
            }

            if self.send_command(&mut Command::new_arb(message)).is_err() {
                writeln!(output, "< command unavailable")?;
                continue;
            }

            if let Ok(response) = self.read_until(b'>') {
                if response.is_empty() {
                    continue;
                }

                let printable_raw = response.escape_default();
                writeln!(output, "< '{printable_raw}'")?;
            } else {
                writeln!(output, "< error receiving response")?;
            }
        }
        Ok(())
    }

    pub fn send_command(&mut self, req: &mut Command) -> Result<(), Error> {
        self.ensure_active()?;
        if req.as_slice().iter().all(u8::is_ascii_whitespace) {
            return Err(Error::EmptyCommand);
        }
        if !req.allowed_for_dispatch() {
            return Err(Error::CommandDisabled);
        }
        // The next clear would discard an unread reply and reset its deadline.
        if self.pending_transaction.is_some() {
            return Err(Error::ReplyPending);
        }
        // Any subsequent command may change adapter addressing, vehicle state,
        // or transaction provenance. Do not reuse a prior capability snapshot.
        self.current_pid00 = None;

        // Replay has no physical transaction.
        if self.replay_requests {
            return Ok(());
        }

        let stop = self.shutdown.as_deref();
        let stream = match &mut self.connection {
            Some(stream) => stream,
            None => return Err(Error::NoConnection),
        };

        let start = Instant::now();
        let setup = prepare_serial_command(stream.as_mut(), stop, || start.elapsed());
        if let Err(error) = setup {
            if matches!(
                &error,
                Error::NoConnection
                    | Error::SerialSetupTimeout
                    | Error::ReplyDeadlineExceeded
                    | Error::Cancelled
            ) {
                self.disconnect();
            }
            return Err(error);
        }

        let mut cmd = req.as_bytes();
        cmd.push(b'\r');
        let mut timeout = stream.timeout();
        let result = write_command_with_deadline(
            &cmd,
            || start.elapsed(),
            |bytes, remaining| {
                adjust_serial_timeout(stream.as_mut(), &mut timeout, remaining, stop)?;
                if start.elapsed() >= ADAPTER_REPLY_DEADLINE {
                    return Err(Error::ReplyDeadlineExceeded);
                }
                check_cancelled(stop)?;
                let result = stream
                    .write(bytes)
                    .map_err(|error| map_io_error(error, Error::CommandWriteTimeout));
                check_cancelled(stop)?;
                result
            },
        );
        if let Err(error) = result {
            self.disconnect();
            return Err(error);
        }

        self.ensure_active()?;
        if let Some(capture) = self.native_capture.as_mut() {
            capture.sent(req);
        }
        self.pending_transaction = Some(PendingTransaction {
            started_at: start,
            expects_reset: req.as_slice() == b"ATZ",
        });
        Ok(())
    }

    pub fn get_at_response(&mut self) -> Result<Response, Error> {
        let response = self.read_until(b'>')?;

        let meta_data = Response {
            raw_response: Some(response.clone()),
            formatted_response: Some(response.replace("\r", "")),

            ..Default::default()
        };

        Ok(meta_data)
    }

    pub fn get_pid_response(&mut self) -> Result<Response, Error> {
        let response = self.read_until(b'>')?;
        self.parse_pid_response(&response)
    }

    pub(crate) fn parse_pid_response(&self, raw_response: &str) -> Result<Response, Error> {
        let mut response = diagnostic_reply_data(raw_response)?.replace('\r', "\n");

        let payload_size = OBD::extract_payload_size(&response);
        let ecu_names = OBD::extract_ecu_names(&response);
        let escaped = response.clone();

        response.retain(|ch| !ch.is_ascii_whitespace());
        response = response.replacen(format!("{:02X}", payload_size).as_str(), "", 1);

        OBD::strip_ecu_names(&mut response, ecu_names.as_slice());

        if response.len() < 2 {
            return Err(Error::InvalidResponse);
        }

        let parsed = Self::format_response(&response);
        let no_whitespace = parsed.replace(" ", "");
        let as_bytes = no_whitespace.as_bytes();
        if as_bytes.len() < 2 {
            return Err(Error::InvalidResponse);
        }

        let mut meta_data = Response::no_data();
        meta_data.responding_ecus = ecu_names;
        meta_data.formatted_response = Some(parsed.clone());
        meta_data.raw_response = Some(escaped);
        meta_data.payload_size = payload_size as usize;
        meta_data.service = [as_bytes[0], as_bytes[1]];
        meta_data.payload = Some(meta_data.payload_from_response());

        Ok(meta_data)
    }

    /// Legacy projection of reported Mode 01 data positions.
    /// Use collect_pid_inventory for typed errors and per-source unknown states.
    /// Other service layouts and synthetic demo capabilities are not verified.
    pub fn get_service_supported_pids(&mut self, service: &str) -> HashMap<String, Vec<String>> {
        use crate::pid_support::{EcuSource, PidSupport};

        if service != "01" || self.replay_requests {
            return HashMap::new();
        }
        let Ok(inventory) = self.collect_pid_inventory() else {
            return HashMap::new();
        };
        inventory
            .sources()
            .map(|source| {
                let identifier = match source {
                    EcuSource::Can11(id) => format!("{id:03X}"),
                    EcuSource::Can29(id) => format!("{id:08X}"),
                    EcuSource::Legacy(id) => format!("{id:02X}"),
                };
                let pids = (1..=u8::MAX)
                    .filter(|pid| {
                        !pid.is_multiple_of(0x20)
                            && inventory.support(source, *pid) == PidSupport::ReportedSupported
                    })
                    .map(|pid| format!("{pid:02X}"))
                    .collect();
                (identifier, pids)
            })
            .collect()
    }

    pub fn extract_ecu_names(response: &str) -> Vec<String> {
        response
            .lines()
            .filter_map(|line| {
                let split: Vec<&str> = line.split_whitespace().collect();
                if split.len() < 3 {
                    return None;
                }

                let ecu_name = split[0].to_string();
                if ecu_name.len() != 3 {
                    // can ids are 3 character hex strings
                    return None;
                }

                Some(ecu_name)
            })
            .collect()
    }

    pub fn extract_payload_size(response: &str) -> u32 {
        response
            .split_whitespace()
            .nth(1)
            .and_then(|s| u32::from_str_radix(s, 16).ok())
            .unwrap_or(0)
    }

    pub(crate) fn strip_ecu_names(response: &mut String, ecu_names: &[String]) {
        for ecu_name in ecu_names.iter() {
            *response = response.replace(ecu_name, "")
        }
    }

    pub(crate) fn read_until(&mut self, until: u8) -> Result<String, Error> {
        self.ensure_active()?;
        if self.replay_requests {
            return Err(if self.pending_transaction.is_some() {
                Error::ReplyPending
            } else {
                Error::NoPendingCommand
            });
        }

        let port = self.connection.as_mut().ok_or(Error::NoConnection)?;
        // A prompt consumes one command. Never give unsolicited bytes a fresh deadline.
        let pending = self
            .pending_transaction
            .take()
            .ok_or(Error::NoPendingCommand)?;
        let start = pending.started_at;

        // The buffer is cleared before sending a command, never after it.
        // A fast adapter may already have returned the entire reply.
        let response =
            match read_serial_prompt(port.as_mut(), until, start, self.shutdown.as_deref()) {
                Ok(response) => response,
                Err(error) => {
                    // Without a validated prompt boundary, the next reply cannot be
                    // attributed safely. Require an explicit reconnect; never retry.
                    self.disconnect();
                    return Err(error);
                }
            };

        self.ensure_active()?;
        // A valid NUL-prefixed banner still belongs only to the reset that requested it.
        if response.contains('\0') && !pending.expects_reset {
            self.disconnect();
            return Err(Error::InvalidResponse);
        }
        // A consumed prompt permits an explicit follow-up only if the
        // adapter retained its configuration. Never retry a failed command.
        if let Some(error) = adapter_reply_error(&response) {
            if matches!(error, Error::AdapterReset(_)) {
                self.disconnect();
            }
            return Err(error);
        }
        if let Some(capture) = self.native_capture.as_mut() {
            capture.received(&response);
        }
        Ok(response)
    }

    /// Compatibility wrapper. Use get_vin_checked to distinguish diagnostic failures.
    pub fn get_vin(&mut self) -> Option<VIN> {
        self.get_vin_checked().ok()
    }

    /// Legacy single-VIN projection. Require one complete, addressed reply.
    /// Use the native per-ECU reader when several responders are expected.
    pub fn get_vin_checked(&mut self) -> Result<VIN, Error> {
        self.ensure_active()?;
        let selection = ProtocolSelection::try_from(self.protocol)
            .map_err(|_| Error::InvalidProtocol(self.protocol))?;
        let inventory = self.current_pid00();
        let protocol = match selection {
            ProtocolSelection::Manual(protocol) => Some(protocol),
            ProtocolSelection::Automatic => inventory.map(Pid00Inventory::protocol),
        };
        let expected_width = match protocol {
            Some(protocol) => {
                let (bits, _) = protocol
                    .can_parameters()
                    .ok_or(Error::UnsupportedVinProtocol)?;
                Some(bits)
            }
            None => None,
        };
        // Sending invalidates the probe. Retain its sources only for this request.
        let expected_sources = inventory.map(|probe| {
            probe
                .ecus()
                .iter()
                .map(|ecu| ecu.source())
                .collect::<Vec<_>>()
        });

        self.send_command(&mut Command::new_pid(b"0902"))?;
        let raw = self.read_until(b'>')?;
        let data = diagnostic_reply_data(&raw)?;
        let replies = parse_vin_replies(&data, expected_width == Some(29))
            .map_err(|_| Error::InvalidResponse)?;
        let [reply] = replies.as_slice() else {
            return Err(Error::InvalidResponse);
        };
        let actual_width = match reply.ecu {
            CanId::Standard(id) if CAN_11_RESPONSE_IDS.contains(&u32::from(id)) => 11,
            CanId::Extended(id) if CAN_29_RESPONSE_IDS.contains(&id) => 29,
            _ => return Err(Error::InvalidResponse),
        };
        let source = EcuSource::from(reply.ecu);
        if expected_width.is_some_and(|bits| bits != actual_width)
            || expected_sources.is_some_and(|sources| !sources.contains(&source))
        {
            return Err(Error::InvalidResponse);
        }
        let vin = decode_vin_payload(source, &reply.payload).map_err(|error| match error {
            VinTransactionError::NegativeResponse { ecu, code } => {
                Error::VinNegativeResponse { ecu, code }
            }
            _ => Error::InvalidResponse,
        })?;

        let vin = vin.into_string();
        let result = if let Some(paths) = &self.runtime_paths {
            VIN::new_with_database_path(vin, paths.vpic_database())
        } else {
            VIN::new(vin)
        };
        result.map_err(|_| Error::InvalidResponse)
    }

    pub(crate) fn format_response(response: &str) -> String {
        let chunks = response
            .as_bytes()
            .chunks(2)
            .map(|pair| std::str::from_utf8(pair).unwrap_or(""))
            .collect::<Vec<&str>>();

        chunks.join(" ")
    }

    /// Send exactly the requested command. Mode 02 freeze-frame data needs an
    /// explicit frame number and ECU, so live Mode 01 requests are never redirected.
    /// Inspect [Response::query_error] before consuming or projecting a result.
    pub fn query(&mut self, mut request: Command) -> Response {
        if let Err(error) = self.send_command(&mut request) {
            return Response::with_query_error(error);
        }

        let result = if self.replay_requests {
            self.get_recorded_response(&request).map_err(Error::from)
        } else {
            self.get_pid_response()
        };
        let response = match result {
            Ok(response) => response,
            Err(Error::NoData) => Response::no_data(),
            Err(error) => return Response::with_query_error(error),
        };

        if self.record_requests {
            self.save_request(&request, &response);
        }

        response
    }

    pub fn set_unit_preferences(&mut self, preferences: UnitPreferences) {
        self.unit_preferences = preferences;
    }

    /// Adapter-provided display label only. Use a probe to verify ECU communication.
    pub fn get_protocol_name(&mut self) -> Result<String, Error> {
        let mut request = Command::new_at(b"AT DP");
        self.send_command(&mut request)?;

        let response = if self.replay_requests {
            self.get_recorded_response(&request)?
        } else {
            self.get_at_response()?
        };

        let name = protocol_label(
            response
                .raw_response
                .as_deref()
                .ok_or(Error::InvalidResponse)?,
        );
        if self.record_requests && matches!(name, Ok(_) | Err(Error::NoData)) {
            self.save_request(&request, &response);
        }

        name.map(str::to_owned)
    }

    /// Read the adapter's protocol configuration; this does not verify ECU communication.
    /// Demo recordings do not contain authoritative live adapter state.
    pub fn get_reported_protocol(&mut self) -> Result<ReportedProtocol, Error> {
        if self.replay_requests {
            return Err(Error::InvalidResponse);
        }
        let mut request = Command::new_at(b"AT DPN");
        self.send_command(&mut request)?;
        let raw = self.read_until(b'>')?;
        if crate::response::is_explicit_no_data(&raw) {
            return Err(Error::NoData);
        }
        parse_reported_protocol(&raw).map_err(|_| Error::InvalidResponse)
    }

    pub(crate) fn request_pid_bitmap(&mut self, command: &[u8; 4]) -> Result<String, Error> {
        self.send_command(&mut Command::new_pid(command))?;
        let raw = self.read_until(b'>')?;
        // Only a standalone status after optional search progress means absence.
        // Leave mixed replies intact for the protocol-specific frame validators.
        let mut lines = raw
            .split(['\r', '\n'])
            .map(str::trim_ascii)
            .filter(|line| !line.is_empty())
            .skip_while(|line| line.eq_ignore_ascii_case("SEARCHING..."));
        if lines
            .next()
            .is_some_and(crate::response::is_explicit_no_data)
            && lines.next().is_none()
        {
            return Err(Error::NoData);
        }
        Ok(raw)
    }

    /// Read-only CAN probe, using the standard supported-PID request.
    /// A successful result correlates ECU response framing with the adapter report.
    /// The nominal bus speed is reported by the adapter, not measured independently.
    /// Legacy protocol layouts are not supported by this verification path.
    pub fn probe_can_protocol(&mut self) -> Result<ObdProtocol, Error> {
        self.probe_can_protocol_evidence()
            .map(|(protocol, _)| protocol)
    }

    /// Preserve every validated source identifier and its individual PID bitmap.
    /// The compatibility method above intentionally returns only the protocol.
    pub fn probe_can_protocol_evidence(&mut self) -> Result<(ObdProtocol, Vec<CanProbe>), Error> {
        if self.replay_requests {
            return Err(Error::InvalidResponse);
        }
        let selection = ProtocolSelection::try_from(self.protocol)
            .map_err(|_| Error::InvalidProtocol(self.protocol))?;
        if matches!(selection, ProtocolSelection::Manual(protocol) if protocol.can_parameters().is_none())
        {
            return Err(Error::InvalidResponse);
        }
        let raw = self.request_pid_bitmap(b"0100")?;
        let probes = parse_can_probes(&raw).map_err(|_| Error::InvalidResponse)?;
        let report = self.get_reported_protocol()?;
        let protocol =
            correlate_can_probes(selection, report, &probes).map_err(|_| Error::InvalidResponse)?;
        Ok((protocol, probes))
    }

    /// Explicit read-only legacy probe. Only manually selected legacy protocols
    /// are accepted here; automatic detection is not yet orchestrated.
    /// Timing and initialization method are adapter-reported, not measured.
    pub fn probe_legacy_protocol(&mut self) -> Result<(ObdProtocol, Vec<LegacyProbe>), Error> {
        if self.replay_requests {
            return Err(Error::InvalidResponse);
        }
        let selection = ProtocolSelection::try_from(self.protocol)
            .map_err(|_| Error::InvalidProtocol(self.protocol))?;
        let ProtocolSelection::Manual(protocol) = selection else {
            return Err(Error::InvalidResponse);
        };
        if protocol.can_parameters().is_some() {
            return Err(Error::InvalidResponse);
        }

        let raw = self.request_pid_bitmap(b"0100")?;
        // Validate all ECU frames before requesting adapter configuration.
        let expected = ReportedProtocol {
            automatic: false,
            protocol: Some(protocol),
        };
        confirm_legacy_probe(selection, expected, &raw).map_err(|_| Error::InvalidResponse)?;
        let report = self.get_reported_protocol()?;
        confirm_legacy_probe(selection, report, &raw).map_err(|_| Error::InvalidResponse)
    }

    /// Explicit automatic read-only probe. No fallback commands or retries.
    /// A returned protocol is correlated evidence, not measured bus timing.
    pub fn probe_automatic_protocol(&mut self) -> Result<ProtocolEvidence, Error> {
        if self.replay_requests || self.protocol != 0 {
            return Err(Error::InvalidResponse);
        }
        let raw = self.request_pid_bitmap(b"0100")?;
        if !has_supported_probe_reply(&raw) {
            return Err(Error::InvalidResponse);
        }
        let report = self.get_reported_protocol()?;
        confirm_automatic_probe(report, &raw).map_err(|_| Error::InvalidResponse)
    }

    /// Explicit read-only capability inventory from the already validated
    /// protocol probes. No higher-range queries, retries, or cached results.
    pub fn probe_pid00_inventory(&mut self) -> Result<Pid00Inventory, Error> {
        self.current_pid00 = None;
        let selection = ProtocolSelection::try_from(self.protocol)
            .map_err(|_| Error::InvalidProtocol(self.protocol))?;
        let evidence = match selection {
            ProtocolSelection::Automatic => self.probe_automatic_protocol()?,
            ProtocolSelection::Manual(protocol) if protocol.can_parameters().is_some() => {
                let (protocol, probes) = self.probe_can_protocol_evidence()?;
                ProtocolEvidence::Can(protocol, probes)
            }
            ProtocolSelection::Manual(_) => {
                let (protocol, probes) = self.probe_legacy_protocol()?;
                ProtocolEvidence::Legacy(protocol, probes)
            }
        };
        Ok(Pid00Inventory::from_probe(evidence))
    }

    /// Obtain initial capabilities and retain them only on this OBD instance.
    /// No extra commands. A failed refresh never preserves older evidence.
    pub fn refresh_current_pid00(&mut self) -> Result<&Pid00Inventory, Error> {
        self.current_pid00 = None;
        let inventory = self.probe_pid00_inventory()?;
        Ok(self.current_pid00.insert(inventory))
    }

    /// Borrow the last explicitly refreshed inventory while the connection
    /// remains live and no subsequent command has been attempted.
    /// This conservative checkpoint is not a durable session cache.
    pub fn current_pid00(&self) -> Option<&Pid00Inventory> {
        if self.is_connected() && !self.replay_requests {
            self.current_pid00.as_ref()
        } else {
            None
        }
    }

    /// Requested configuration, not an independently verified ECU protocol.
    pub fn get_protocol_number(&self) -> u8 {
        if self.is_connected() {
            self.protocol
        } else {
            0
        }
    }

    /// Test and run Mode 22 pids from
    /// /data/model-pids.sqlite
    pub fn test_mode_22_pids(&mut self, vin: &VIN) {
        // This does not work when replaying requests
        if self.replay_requests {
            return;
        }

        // Get a Mode 22 pids for the model from the vin
        // Run them all, see if the output is valid.
        // Calculate equation and display
        // Sleep for a short period of time.
        // Repeat
        let model = match vin.get_engine_manufacturer() {
            Ok(em) => em,
            Err(_) => return,
        };

        // connect to mode 22 database
        let database_path = self
            .runtime_paths
            .as_ref()
            .map(RuntimePaths::mode22_database)
            .unwrap_or_else(|| MODE22_PIDS_DB_PATH.into());
        let con = match sqlite::Connection::open_with_flags(
            database_path,
            sqlite::OpenFlags::new().with_read_only(),
        ) {
            Ok(con) => con,
            Err(err) => {
                println!("when connecting to mode22 database: {err}");
                return;
            }
        };

        let query = "SELECT * FROM vehicle_pids WHERE model = ?";
        let mut statement = match con.prepare(query) {
            Ok(statement) => statement,
            Err(err) => {
                println!("when sanitizing statement {query}: {err}");
                return;
            }
        };

        match statement.bind((1, model.as_str())) {
            Ok(_) => {}
            Err(err) => {
                println!("when binding model '{}' to query {query}: {err}", model);
                return;
            }
        };

        while let Ok(State::Row) = statement.next() {
            let pid = statement
                .read::<String, _>("pid")
                .expect("reading column pid");
            let equation = statement
                .read::<String, _>("equation")
                .expect("reading column equation");
            let unit = statement
                .read::<String, _>("unit")
                .expect("reading column unit");
            let description = statement
                .read::<String, _>("description")
                .expect("reading description");

            match self.query_mode22_equation(&pid, &equation, &unit) {
                Ok(value) if value.unit != Unit::NoData => {
                    println!(
                        "successfully calculated pid {pid}. equation: {equation}. unit {unit}"
                    );
                    println!("description: {description}");
                    println!("calculated: {value}");
                }
                Ok(_) => {}
                Err(err) => {
                    println!(
                        "error trying to calculate pid {pid}. equation: {equation}. unit {unit}"
                    );
                    println!("description: {description}");
                    println!("error: {err}");
                }
            }

            sleep(Duration::from_millis(500));
        }
    }

    // Database formula rows may only request one read-only Mode 22 DID.
    // Canonicalize compact or space-separated hex without accepting control characters.
    fn query_mode22_equation(
        &mut self,
        pid: &str,
        equation: &str,
        unit: &str,
    ) -> Result<Scalar, Box<dyn std::error::Error>> {
        if pid.len() > 8 {
            return Err(Error::InvalidResponse.into());
        }
        let compact: String = pid.chars().filter(|&ch| ch != ' ').collect();
        if compact.len() != 6
            || !compact.starts_with("22")
            || !compact.bytes().all(|byte| byte.is_ascii_hexdigit())
        {
            return Err(Error::InvalidResponse.into());
        }
        let did_high = u8::from_str_radix(&compact[2..4], 16)?;
        let did_low = u8::from_str_radix(&compact[4..6], 16)?;
        let command = Command::new_arb(&format!("22{did_high:02X}{did_low:02X}"));
        let response = self.query(command);
        self.calculate_dynamic_equation_with_header(
            equation,
            unit,
            &response,
            Some([0x62, did_high, did_low]),
        )
    }

    pub fn calculate_dynamic_equation(
        &mut self,
        equation: &str,
        unit: &str,
        response: &Response,
    ) -> Result<Scalar, Box<dyn std::error::Error>> {
        self.calculate_dynamic_equation_with_header(equation, unit, response, None)
    }

    fn calculate_dynamic_equation_with_header(
        &mut self,
        equation: &str,
        unit: &str,
        response: &Response,
        expected_header: Option<[u8; 3]>,
    ) -> Result<Scalar, Box<dyn std::error::Error>> {
        use evalexpr::*;

        if let Some(error) = response.query_error() {
            return Err(error.clone().into());
        }
        if *response.get_payload_size() == 0 {
            return Ok(Scalar::no_data());
        }

        let equation = equation.to_uppercase();

        let Some(payload) = response.get_payload() else {
            return Ok(Scalar::no_data());
        };
        let parse_byte = |token: &str| -> Result<u8, Error> {
            if token.len() != 2 || !token.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                return Err(Error::InvalidResponse);
            }
            u8::from_str_radix(token, 16).map_err(|_| Error::InvalidResponse)
        };
        let mut tokens = payload.split_ascii_whitespace().peekable();
        let service = parse_byte(tokens.next().ok_or(Error::InvalidResponse)?)?;
        if let Some(expected) = expected_header {
            // The legacy extractor cannot establish a unique reassembled reply
            // when multiple ECU lines were reported.
            if service != expected[0] || response.responding_ecus.len() > 1 {
                return Err(Error::InvalidResponse.into());
            }
            for byte in &expected[1..] {
                if parse_byte(tokens.next().ok_or(Error::InvalidResponse)?)? != *byte {
                    return Err(Error::InvalidResponse.into());
                }
            }
        } else {
            let identifier_bytes = match service {
                0x41 => 1,
                0x62 => 2,
                _ => return Err(Error::InvalidResponse.into()),
            };
            for _ in 0..identifier_bytes {
                parse_byte(tokens.next().ok_or(Error::InvalidResponse)?)?;
            }
        }
        if tokens.peek().is_none() {
            return Err(Error::InvalidResponse.into());
        }

        // Bind only actual bytes, once. Missing variables must not become zero.
        let mut context: HashMapContext<DefaultNumericTypes> = HashMapContext::new();
        for (index, token) in tokens.enumerate() {
            let byte = parse_byte(token)?;
            if let Some(variable) = ["A", "B", "C", "D", "E"].get(index) {
                context.set_value((*variable).into(), Value::from_float(f64::from(byte)))?;
            }
        }

        let value = eval_float_with_context(&equation, &context)? as f32;
        let scalar = Scalar::new(
            value,
            Unit::from_str(unit).unwrap_or(Unit::Unknown),
            Some(self.unit_preferences),
        );
        if !scalar.value.is_finite() {
            return Err(Error::InvalidResponse.into());
        }
        Ok(scalar)
    }
}

#[cfg(test)]
mod dynamic_equation_tests {
    use super::*;

    fn fixture(payload: &str) -> Response {
        Response {
            payload: Some(payload.into()),
            payload_size: payload.split_ascii_whitespace().count(),
            ..Default::default()
        }
    }

    #[test]
    fn dynamic_equation_preserves_valid_scaling_and_real_zero() {
        let mut obd = OBD::new();
        for (payload, equation, expected) in [
            ("62 F4 0D 00", "a * 1.0", 0.0),
            ("62 F4 0D 01 02", "(256.0 * A + B) / 2.0", 129.0),
            ("41 0C 1A F8", "(256.0 * A + B) / 4.0", 1726.0),
            ("62 F4 0D 01 02 03 04 05 06", "A + B + C + D + E", 15.0),
        ] {
            let result = obd
                .calculate_dynamic_equation(equation, "RPM", &fixture(payload))
                .unwrap();
            assert_eq!(result.unit, Unit::RPM);
            assert_eq!(result.value, expected);
        }
        let missing = obd
            .calculate_dynamic_equation("A * 1.0", "RPM", &Response::no_data())
            .unwrap();
        assert_eq!(missing.unit, Unit::NoData);
    }

    #[test]
    fn dynamic_equation_rejects_missing_bytes_and_malformed_payloads() {
        let mut obd = OBD::new();
        for (payload, equation) in [
            ("62 F4 0D 01", "B * 1.0"),
            ("62 F4 0D GG", "A * 1.0"),
            ("62 F4 0D +1", "A * 1.0"),
            ("62 F4 0D é", "A * 1.0"),
            ("62 F4", "A * 1.0"),
            ("62 F4 0D", "1.0"),
            ("62 GG 0D 01", "A * 1.0"),
            ("42 0C 01", "A * 1.0"),
            ("62 F4 0D 01 02 03 04 05 GG", "A * 1.0"),
        ] {
            assert!(
                obd.calculate_dynamic_equation(equation, "RPM", &fixture(payload))
                    .is_err(),
                "payload: {payload}; equation: {equation}"
            );
        }
    }

    #[test]
    fn mode22_formula_rejects_ambiguous_named_ecu_lines() {
        let mut obd = OBD::new();
        let mut response = fixture("62 F4 0D 01");
        response.responding_ecus = vec!["7E8".into(), "7E9".into()];
        assert!(obd
            .calculate_dynamic_equation_with_header(
                "A * 1.0",
                "RPM",
                &response,
                Some([0x62, 0xF4, 0x0D]),
            )
            .is_err());
    }

    #[test]
    fn dynamic_equation_rejects_nonfinite_results() {
        let mut obd = OBD::new();
        let response = fixture("62 F4 0D 01");
        for equation in [
            "A / 0.0",
            "A * 100000000000000000000.0 * 100000000000000000000.0",
        ] {
            assert!(obd
                .calculate_dynamic_equation(equation, "RPM", &response)
                .is_err());
        }
    }
}

#[cfg(test)]
mod serial_prompt_tests {
    use super::*;
    use std::io::{self, Cursor};

    use crate::air::SecondaryAirStatus;
    use crate::diagnostics::{AuxiliaryInputStatus, DtcStatus, OBDStandard};
    use crate::dtc_transaction::DtcService;
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};

    #[derive(Default)]
    struct FixtureState {
        events: Vec<&'static str>,
        pending: VecDeque<u8>,
        written: Vec<u8>,
        reads: usize,
        timeout: Duration,
        fail_timeout: bool,
        fail_clear: bool,
        device_removed: bool,
        fail_write: bool,
        clear_error: Option<io::ErrorKind>,
        write_error: Option<io::ErrorKind>,
        read_error: Option<io::ErrorKind>,
        eof_when_empty: bool,
        scripted_replies: VecDeque<Vec<u8>>,
        cancel_on_read: Option<Arc<AtomicBool>>,
        cancel_on_clear: Option<Arc<AtomicBool>>,
        cancel_on_timeout_failure: Option<Arc<AtomicBool>>,
        cancel_on_write: Option<Arc<AtomicBool>>,
    }

    #[derive(Clone)]
    struct FixturePort {
        state: Arc<Mutex<FixtureState>>,
    }

    impl SerialPort for FixturePort {
        fn name(&self) -> Option<String> {
            Some("fixture".to_string())
        }
        fn baud_rate(&self) -> serialport::Result<u32> {
            Ok(0)
        }
        fn data_bits(&self) -> serialport::Result<serialport::DataBits> {
            Ok(serialport::DataBits::Eight)
        }
        fn flow_control(&self) -> serialport::Result<serialport::FlowControl> {
            Ok(serialport::FlowControl::None)
        }
        fn parity(&self) -> serialport::Result<serialport::Parity> {
            Ok(serialport::Parity::None)
        }
        fn stop_bits(&self) -> serialport::Result<serialport::StopBits> {
            Ok(serialport::StopBits::One)
        }
        fn timeout(&self) -> Duration {
            self.state.lock().unwrap().timeout
        }
        fn set_timeout(&mut self, timeout: Duration) -> serialport::Result<()> {
            let mut state = self.state.lock().unwrap();
            state.events.push("timeout");
            if state.fail_timeout {
                if let Some(flag) = &state.cancel_on_timeout_failure {
                    flag.store(true, Ordering::Release);
                }
                let kind = if state.device_removed {
                    serialport::ErrorKind::NoDevice
                } else {
                    serialport::ErrorKind::Unknown
                };
                return Err(serialport::Error::new(kind, "fixture setup failure"));
            }
            state.timeout = timeout;
            Ok(())
        }
        fn write_request_to_send(&mut self, _level: bool) -> serialport::Result<()> {
            Ok(())
        }
        fn write_data_terminal_ready(&mut self, _level: bool) -> serialport::Result<()> {
            Ok(())
        }
        fn read_clear_to_send(&mut self) -> serialport::Result<bool> {
            Ok(true)
        }
        fn read_data_set_ready(&mut self) -> serialport::Result<bool> {
            Ok(true)
        }
        fn read_ring_indicator(&mut self) -> serialport::Result<bool> {
            Ok(false)
        }
        fn read_carrier_detect(&mut self) -> serialport::Result<bool> {
            Ok(false)
        }
        fn bytes_to_read(&self) -> serialport::Result<u32> {
            Ok(0)
        }
        fn bytes_to_write(&self) -> serialport::Result<u32> {
            Ok(0)
        }
        fn clear(&self, _buffer: serialport::ClearBuffer) -> serialport::Result<()> {
            let mut state = self.state.lock().unwrap();
            state.events.push("clear");
            if let Some(flag) = &state.cancel_on_clear {
                flag.store(true, Ordering::Release);
            }
            if let Some(kind) = state.clear_error {
                return Err(serialport::Error::new(
                    serialport::ErrorKind::Io(kind),
                    "fixture",
                ));
            }
            if state.fail_clear {
                let kind = if state.device_removed {
                    serialport::ErrorKind::NoDevice
                } else {
                    serialport::ErrorKind::Unknown
                };
                return Err(serialport::Error::new(kind, "fixture clear failure"));
            }
            if state.cancel_on_timeout_failure.is_some() {
                // Force the next write to reconfigure a changed driver timeout.
                state.timeout = Duration::ZERO;
                state.fail_timeout = true;
            }
            state.pending.clear();
            Ok(())
        }
        fn try_clone(&self) -> serialport::Result<Box<dyn SerialPort>> {
            Ok(Box::new(self.clone()))
        }
        fn set_baud_rate(&mut self, _baud_rate: u32) -> serialport::Result<()> {
            Ok(())
        }
        fn set_data_bits(&mut self, _data_bits: serialport::DataBits) -> serialport::Result<()> {
            Ok(())
        }
        fn set_flow_control(
            &mut self,
            _flow_control: serialport::FlowControl,
        ) -> serialport::Result<()> {
            Ok(())
        }
        fn set_parity(&mut self, _parity: serialport::Parity) -> serialport::Result<()> {
            Ok(())
        }
        fn set_stop_bits(&mut self, _stop_bits: serialport::StopBits) -> serialport::Result<()> {
            Ok(())
        }
        fn set_break(&self) -> serialport::Result<()> {
            Ok(())
        }
        fn clear_break(&self) -> serialport::Result<()> {
            Ok(())
        }
    }

    impl Read for FixturePort {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            let mut state = self.state.lock().unwrap();
            state.reads += 1;
            if let Some(kind) = state.read_error {
                return Err(kind.into());
            }
            if let Some(flag) = &state.cancel_on_read {
                flag.store(true, Ordering::Release);
            }
            if buffer.is_empty() {
                return Ok(0);
            }
            if let Some(byte) = state.pending.pop_front() {
                buffer[0] = byte;
                Ok(1)
            } else if state.eof_when_empty {
                Ok(0)
            } else {
                Err(io::Error::new(io::ErrorKind::TimedOut, "fixture timeout"))
            }
        }
    }

    impl Write for FixturePort {
        fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
            let mut state = self.state.lock().unwrap();
            state.events.push("write");
            if let Some(kind) = state.write_error {
                return Err(kind.into());
            }
            if state.fail_write {
                return Err(io::Error::new(io::ErrorKind::BrokenPipe, "fixture write"));
            }
            state.written.extend_from_slice(buffer);
            if let Some(flag) = &state.cancel_on_write {
                flag.store(true, Ordering::Release);
            }
            // Simulate an adapter whose reply is already queued when write returns.
            let reply = state
                .scripted_replies
                .pop_front()
                .unwrap_or_else(|| b"ELM327 v1.5\r>".to_vec());
            state.pending.extend(reply);
            Ok(buffer.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn attach_fixture_port(obd: &mut OBD, state: FixtureState) -> Arc<Mutex<FixtureState>> {
        assert!(!obd.is_connected());
        let state = Arc::new(Mutex::new(state));
        obd.connection = Some(Box::new(FixturePort {
            state: Arc::clone(&state),
        }));
        state
    }

    fn fixture_obd(state: FixtureState) -> (OBD, Arc<Mutex<FixtureState>>) {
        let mut obd = OBD::new();
        let state = attach_fixture_port(&mut obd, state);
        (obd, state)
    }

    fn initialization_replies(selection_reply: &[u8]) -> VecDeque<Vec<u8>> {
        VecDeque::from([
            b"ELM327 v1.5\r>".to_vec(),
            b"OK\r>".to_vec(),
            b"OK\r>".to_vec(),
            b"OK\r>".to_vec(),
            selection_reply.to_vec(),
        ])
    }

    impl OBD {
        /// Initialize a fresh simulated adapter on the existing engine.
        pub(crate) fn attach_scripted_port(&mut self, replies: &[&[u8]]) -> impl Fn() -> Vec<u8> {
            self.attach_scripted_protocol(0, replies)
        }

        pub(crate) fn attach_scripted_protocol(
            &mut self,
            protocol: u8,
            replies: &[&[u8]],
        ) -> impl Fn() -> Vec<u8> {
            let mut scripted_replies = initialization_replies(b"OK\r>");
            scripted_replies.extend(replies.iter().map(|reply| reply.to_vec()));
            let state = attach_fixture_port(
                self,
                FixtureState {
                    scripted_replies,
                    ..Default::default()
                },
            );
            self.initialize_protocol(ProtocolSelection::try_from(protocol).unwrap(), protocol)
                .unwrap();
            move || state.lock().unwrap().written.clone()
        }
    }

    #[test]
    fn cancellation_before_dispatch_prevents_any_serial_io() {
        let (mut obd, state) = fixture_obd(FixtureState::default());
        obd.shutdown = Some(Arc::new(AtomicBool::new(true)));
        assert!(matches!(
            obd.send_command(&mut Command::new_pid(b"0100")),
            Err(Error::Cancelled)
        ));
        assert!(!obd.is_connected());
        assert!(state.lock().unwrap().events.is_empty());
    }

    #[test]
    fn cancellation_during_initialization_write_stops_followup_commands() {
        let stop = Arc::new(AtomicBool::new(false));
        let (mut obd, state) = fixture_obd(FixtureState {
            cancel_on_write: Some(Arc::clone(&stop)),
            ..Default::default()
        });
        obd.shutdown = Some(stop);
        assert!(matches!(
            obd.initialize_protocol(ProtocolSelection::try_from(6).unwrap(), 6),
            Err(Error::Cancelled)
        ));
        assert!(!obd.is_connected());
        let state = state.lock().unwrap();
        assert_eq!(state.written, b"ATZ\r");
        assert_eq!(state.reads, 0);
    }

    #[test]
    fn cancellation_during_timeout_adjustment_blocks_write() {
        let stop = Arc::new(AtomicBool::new(false));
        let (mut obd, state) = fixture_obd(FixtureState {
            cancel_on_timeout_failure: Some(Arc::clone(&stop)),
            ..Default::default()
        });
        obd.shutdown = Some(stop);
        assert!(matches!(obd.get_reported_protocol(), Err(Error::Cancelled)));
        assert!(!obd.is_connected());
        let state = state.lock().unwrap();
        assert_eq!(state.events, ["timeout", "clear", "timeout"]);
        assert!(state.written.is_empty());
        assert_eq!(state.reads, 0);
    }

    #[test]
    fn cancellation_during_timeout_adjustment_blocks_read() {
        let stop = Arc::new(AtomicBool::new(false));
        let (mut obd, state) = fixture_obd(FixtureState::default());
        obd.shutdown = Some(Arc::clone(&stop));
        obd.send_command(&mut Command::new_at(b"ATI")).unwrap();
        {
            let mut state = state.lock().unwrap();
            state.timeout = Duration::ZERO;
            state.fail_timeout = true;
            state.cancel_on_timeout_failure = Some(stop);
        }
        assert!(matches!(obd.get_at_response(), Err(Error::Cancelled)));
        assert!(!obd.is_connected());
        let state = state.lock().unwrap();
        assert_eq!(state.events, ["timeout", "clear", "write", "timeout"]);
        assert_eq!(state.reads, 0);
    }

    #[test]
    fn cancellation_during_read_discards_even_a_complete_prompt() {
        let stop = Arc::new(AtomicBool::new(false));
        let (mut obd, state) = fixture_obd(FixtureState {
            cancel_on_read: Some(Arc::clone(&stop)),
            scripted_replies: VecDeque::from([b">".to_vec()]),
            ..Default::default()
        });
        obd.shutdown = Some(stop);
        obd.send_command(&mut Command::new_pid(b"0100")).unwrap();
        assert!(matches!(obd.get_at_response(), Err(Error::Cancelled)));
        assert!(!obd.is_connected());
        assert_eq!(state.lock().unwrap().reads, 1);
    }

    #[test]
    fn every_protocol_selection_consumes_its_own_acknowledgement() {
        for id in 0..=9 {
            let (mut obd, state) = fixture_obd(FixtureState {
                scripted_replies: initialization_replies(b"OK\r>"),
                ..Default::default()
            });
            let selection = ProtocolSelection::try_from(id).unwrap();
            obd.initialize_protocol(selection, id).unwrap();
            assert_eq!(obd.get_protocol_number(), id);
            assert!(obd.is_connected());
            let state = state.lock().unwrap();
            let mut expected = b"ATZ\rATE0\rATL0\rATH1\r".to_vec();
            expected.extend_from_slice(selection.command());
            expected.push(b'\r');
            assert_eq!(state.written, expected);
            assert!(state.pending.is_empty());
        }
    }

    #[test]
    fn ati_identification_has_a_strict_envelope_and_does_not_inherit_the_reset_exception() {
        for (raw, expected) in [
            ("ELM327 v1.5\r", "ELM327 v1.5"),
            ("\rati\r\nELM327 v1.3a\r\n", "ELM327 v1.3a"),
            ("ATI\rSTN1100 v1.2.3\r", "STN1100 v1.2.3"),
            (
                "ELM327/ELM-USB v1.0 (c) SECONS Ltd.\r",
                "ELM327/ELM-USB v1.0 (c) SECONS Ltd.",
            ),
        ] {
            assert_eq!(
                AdapterIdentity::from_ati_reply(raw).unwrap().as_str(),
                expected
            );
        }
        for raw in [
            "",
            "ATI",
            "OK",
            "?",
            "ATI\rATI\rSTN1100",
            "ATZ\rELM327 v1.5",
            "\0ELM327 v1.5",
            "ELM327 v1.5\0",
            "ELM327 v1.5\rOK",
            "STN1100\t1.0",
            "STN1100\rLV RESET",
            "ELM327 v1.5\rNO DATA",
            "STN1100\rSTN1101",
            "ELM327 v1.5>",
            "ELM327 v1.5\u{200E}",
            "STN1100\r7E8 03 7F 01 22",
        ] {
            assert!(matches!(
                AdapterIdentity::from_ati_reply(raw),
                Err(Error::InvalidResponse)
            ));
        }
        let limit = format!("ELM327 1.{}", "1".repeat(119));
        assert_eq!(limit.len(), 128);
        assert!(AdapterIdentity::from_ati_reply(&limit).is_ok());
        assert!(matches!(
            AdapterIdentity::from_ati_reply(&(limit + "1")),
            Err(Error::InvalidResponse)
        ));
        assert!(matches!(
            AdapterIdentity::from_ati_reply("ATI\rNO DATA"),
            Err(Error::NoData)
        ));
        assert_eq!(reset_identification("ATI\rELM327 v1.5"), None);
    }

    #[test]
    fn reset_identification_accepts_documented_compatible_banners() {
        for (raw, expected) in [
            ("ELM327 v1.5\r", "ELM327 v1.5"),
            ("\rATZ\r\nELM327 v1.3a\r\n", "ELM327 v1.3a"),
            ("\0\0\0\0\r\rELM327 v1.4b\r", "ELM327 v1.4b"),
            (
                "ELM327/ELM-USB v1.0 (c) SECONS Ltd.\r",
                "ELM327/ELM-USB v1.0 (c) SECONS Ltd.",
            ),
            ("STN2120\r", "STN2120"),
            ("STN1100 v1.2.3\r", "STN1100 v1.2.3"),
        ] {
            assert_eq!(reset_identification(raw), Some(expected));
        }
    }

    #[test]
    fn reset_identification_rejects_empty_errors_and_mixed_replies() {
        for raw in [
            "",
            "\r\n",
            "?",
            "ERROR",
            "NO DATA",
            "LV RESET",
            "OK",
            "ATZ",
            "ELM327 v",
            "ELM327 v1..5",
            "ELM327 v1.5 ERROR",
            "ERROR ELM327 v1.5",
            "ELM327 v1.5\rERROR",
            "ELM327 v1.5\rELM327 v1.5",
            "ATZ\rATZ\rELM327 v1.5",
            "STN2120 ERROR",
        ] {
            assert_eq!(reset_identification(raw), None, "{raw:?}");
        }
    }

    #[test]
    fn invalid_reset_stops_initialization_before_echo_or_protocol_selection() {
        for reply in [
            b">".as_slice(),
            b"?\r>",
            b"LV RESET\r>",
            b"ELM327 v1.5\rERROR\r>",
        ] {
            let (mut obd, state) = fixture_obd(FixtureState {
                scripted_replies: VecDeque::from([reply.to_vec(), b"OK\r>".to_vec()]),
                ..Default::default()
            });
            let result = obd.initialize_protocol(ProtocolSelection::try_from(6).unwrap(), 6);
            if reply == b"LV RESET\r>" {
                assert!(matches!(result, Err(Error::AdapterReset("LV RESET"))));
            } else {
                assert!(matches!(result, Err(Error::InvalidResetIdentification)));
            }
            assert!(!obd.is_connected());
            assert!(obd.elm_version.is_none());
            assert_eq!(state.lock().unwrap().written, b"ATZ\r");
        }
    }

    #[test]
    fn init_transaction_preserves_unread_reply_and_metadata() {
        let (mut obd, state) = dtc_fixture(b"ELM327 v1.5\r>");
        obd.protocol = 6;
        obd.elm_version = Some("ELM327 v1.5".into());
        obd.send_command(&mut Command::new_at(b"ATI")).unwrap();
        let start = obd.pending_transaction.as_ref().unwrap().started_at;
        assert!(matches!(obd.init(), Err(Error::ReplyPending)));
        assert_eq!(obd.pending_transaction.as_ref().unwrap().started_at, start);
        assert_eq!(obd.protocol, 6);
        assert_eq!(obd.elm_version.as_deref(), Some("ELM327 v1.5"));
        assert_eq!(state.lock().unwrap().written, b"ATI\r");
        assert_eq!(
            obd.get_at_response().unwrap().raw_response().as_deref(),
            Some("ELM327 v1.5\r")
        );
    }

    #[test]
    fn init_transaction_preserves_driver_failure_without_retry() {
        for kind in [
            io::ErrorKind::TimedOut,
            io::ErrorKind::NotConnected,
            io::ErrorKind::BrokenPipe,
        ] {
            let (mut obd, state) = fixture_obd(FixtureState {
                write_error: Some(kind),
                ..Default::default()
            });
            let error = obd.init().unwrap_err();
            match kind {
                io::ErrorKind::TimedOut => assert!(matches!(error, Error::CommandWriteTimeout)),
                io::ErrorKind::NotConnected => assert!(matches!(error, Error::NoConnection)),
                _ => assert!(
                    matches!(error, Error::InitFailedSendingCommand(ref cmd) if cmd == "ATZ")
                ),
            }
            assert!(!obd.is_connected());
            assert_eq!(state.lock().unwrap().events, ["timeout", "clear", "write"]);
        }
    }

    #[test]
    fn direct_reinitialization_failure_discards_old_session_metadata() {
        let mut replies = initialization_replies(b"OK\r>");
        replies.push_back(b"ELM327 v2.3\r>".to_vec());
        replies.push_back(b"?\r>".to_vec());
        let (mut obd, state) = fixture_obd(FixtureState {
            scripted_replies: replies,
            ..Default::default()
        });
        obd.initialize_protocol(ProtocolSelection::try_from(7).unwrap(), 7)
            .unwrap();
        assert!(matches!(obd.init(), Err(Error::InitFailedNoOKReceived)));
        assert!(!obd.is_connected());
        assert_eq!(obd.protocol, 0);
        assert!(obd.elm_version.is_none());
        assert!(state.lock().unwrap().written.ends_with(b"ATZ\rATE0\r"));
    }

    #[test]
    fn rejected_protocol_configuration_disconnects() {
        for reply in [b"?\r>".as_slice(), b"NOT OK\r>", b"OK\rERROR\r>"] {
            let (mut obd, _) = fixture_obd(FixtureState {
                scripted_replies: initialization_replies(reply),
                ..Default::default()
            });
            assert!(matches!(
                obd.initialize_protocol(ProtocolSelection::try_from(6).unwrap(), 6),
                Err(Error::InitFailedNoOKReceived)
            ));
            assert!(!obd.is_connected());
            assert_eq!(obd.get_protocol_number(), 0);
        }
    }

    #[test]
    fn failed_initialization_does_not_send_protocol_selection() {
        let (mut obd, state) = fixture_obd(FixtureState {
            scripted_replies: VecDeque::from([b"ELM327 v1.5\r>".to_vec(), b"?\r>".to_vec()]),
            ..Default::default()
        });
        assert!(obd
            .initialize_protocol(ProtocolSelection::try_from(6).unwrap(), 6)
            .is_err());
        assert!(!obd.is_connected());
        assert_eq!(state.lock().unwrap().written, b"ATZ\rATE0\r");
    }

    #[test]
    fn misleading_initialization_acknowledgements_stop_before_selection() {
        for reply in [b"NOT OK\r>".as_slice(), b"OK\rERROR\r>"] {
            let (mut obd, state) = fixture_obd(FixtureState {
                scripted_replies: VecDeque::from([b"ELM327 v1.5\r>".to_vec(), reply.to_vec()]),
                ..Default::default()
            });
            assert!(matches!(
                obd.initialize_protocol(ProtocolSelection::try_from(6).unwrap(), 6),
                Err(Error::InitFailedNoOKReceived)
            ));
            assert!(!obd.is_connected());
            assert_eq!(state.lock().unwrap().written, b"ATZ\rATE0\r");
        }
    }

    #[test]
    fn disconnect_clears_previous_protocol_configuration() {
        let (mut obd, _) = fixture_obd(FixtureState {
            scripted_replies: initialization_replies(b"OK\r>"),
            ..Default::default()
        });
        obd.initialize_protocol(ProtocolSelection::try_from(7).unwrap(), 7)
            .unwrap();
        obd.disconnect();
        assert_eq!(obd.get_protocol_number(), 0);
        assert!(obd.elm_version.is_none());
    }

    #[test]
    fn transport_failures_clear_session_metadata() {
        for failure in ["setup", "write", "read"] {
            let (mut obd, state) = fixture_obd(FixtureState {
                scripted_replies: initialization_replies(b"OK\r>"),
                ..Default::default()
            });
            obd.initialize_protocol(ProtocolSelection::try_from(7).unwrap(), 7)
                .unwrap();
            assert_eq!(obd.protocol, 7);
            assert!(obd.elm_version.is_some());

            match failure {
                "setup" => {
                    {
                        let mut state = state.lock().unwrap();
                        state.fail_clear = true;
                        state.device_removed = true;
                    }
                    assert!(matches!(
                        obd.send_command(&mut Command::new_at(b"ATI")),
                        Err(Error::NoConnection)
                    ));
                }
                "write" => {
                    state.lock().unwrap().fail_write = true;
                    assert!(matches!(
                        obd.send_command(&mut Command::new_at(b"ATI")),
                        Err(Error::AdapterReadWriteError(_))
                    ));
                }
                "read" => {
                    obd.send_command(&mut Command::new_at(b"ATI")).unwrap();
                    state.lock().unwrap().pending = VecDeque::from(*b"ELM");
                    assert!(matches!(
                        obd.get_at_response(),
                        Err(Error::ReplyIdleTimeout)
                    ));
                }
                _ => unreachable!(),
            }

            assert!(!obd.is_connected(), "{failure}");
            assert_eq!(obd.protocol, 0, "{failure}");
            assert!(obd.elm_version.is_none(), "{failure}");
        }
    }

    #[test]
    fn reported_protocol_distinguishes_absence_from_unselected_and_malformed() {
        let (mut obd, state) = dtc_fixture(b"A0\r>");
        let report = obd.get_reported_protocol().unwrap();
        assert!(report.automatic);
        assert!(report.protocol.is_none());
        assert_eq!(state.lock().unwrap().written, b"AT DPN\r");

        for raw in [
            ">",
            "NO DATA\rA6\r>",
            "A6\rNO DATA\r>",
            "NO DATA\rNO DATA\r>",
        ] {
            let (mut obd, state) = dtc_fixture(raw.as_bytes());
            assert!(
                matches!(obd.get_reported_protocol(), Err(Error::InvalidResponse)),
                "{raw:?}"
            );
            assert_eq!(state.lock().unwrap().written, b"AT DPN\r");
        }
        let (mut obd, state) = dtc_fixture(b"\t nodata \r>");
        assert!(matches!(obd.get_reported_protocol(), Err(Error::NoData)));
        assert!(obd.is_connected());
        assert_eq!(state.lock().unwrap().written, b"AT DPN\r");
    }

    #[test]
    fn reported_protocol_absence_stops_initial_and_final_inventory_confirmation() {
        use crate::pid_collection::CollectionError;
        let initial = b"7E8 06 41 00 00 00 00 01\r>";
        let (mut obd, state) = fixture_obd(FixtureState {
            scripted_replies: VecDeque::from([initial.to_vec(), b"NO DATA\r>".to_vec()]),
            ..Default::default()
        });
        assert!(matches!(
            obd.collect_pid_inventory(),
            Err(CollectionError::Initial(Error::NoData))
        ));
        assert_eq!(state.lock().unwrap().written, b"0100\rAT DPN\r");

        let (mut obd, state) = fixture_obd(FixtureState {
            scripted_replies: VecDeque::from([
                initial.to_vec(),
                b"A6\r>".to_vec(),
                b"7E8 06 41 20 80 00 00 00\r>".to_vec(),
                b"NO DATA\r>".to_vec(),
            ]),
            ..Default::default()
        });
        assert!(matches!(
            obd.collect_pid_inventory(),
            Err(CollectionError::Protocol(Error::NoData))
        ));
        assert!(obd.current_pid00().is_none());
        assert_eq!(
            state.lock().unwrap().written,
            b"0100\rAT DPN\r0120\rAT DPN\r"
        );
    }

    #[test]
    fn reported_protocol_is_read_without_changing_requested_selection() {
        let (mut obd, state) = fixture_obd(FixtureState {
            scripted_replies: VecDeque::from([b"A7\r>".to_vec()]),
            ..Default::default()
        });
        let report = obd.get_reported_protocol().unwrap();
        assert!(report.automatic);
        assert_eq!(report.protocol.map(|protocol| protocol as u8), Some(7));
        assert_eq!(obd.get_protocol_number(), 0);
        assert_eq!(state.lock().unwrap().written, b"AT DPN\r");
    }

    #[test]
    fn can_probe_requires_positive_ecu_response_before_reading_adapter_report() {
        let (mut obd, state) = fixture_obd(FixtureState {
            scripted_replies: VecDeque::from([
                b"SEARCHING...\r18DAF110 06 41 00 00 00 00 00\r>".to_vec(),
                b"A9\r>".to_vec(),
            ]),
            ..Default::default()
        });
        assert_eq!(obd.probe_can_protocol().unwrap(), ObdProtocol::Can29At250);
        assert_eq!(state.lock().unwrap().written, b"0100\rAT DPN\r");
        assert_eq!(obd.get_protocol_number(), 0);
    }

    #[test]
    fn unsuccessful_can_probe_does_not_query_adapter_report() {
        let (mut obd, state) = fixture_obd(FixtureState {
            scripted_replies: VecDeque::from([b"NO DATA\r>".to_vec()]),
            ..Default::default()
        });
        assert!(matches!(obd.probe_can_protocol(), Err(Error::NoData)));
        assert_eq!(state.lock().unwrap().written, b"0100\r");
    }

    #[test]
    fn pid00_absence_stops_all_probe_paths_before_protocol_report() {
        for protocol in [0, 3, 6] {
            for reply in ["NO DATA\r>", "SEARCHING...\r\nnodata\r>"] {
                let (mut obd, state) = dtc_fixture(reply.as_bytes());
                obd.protocol = protocol;
                assert!(
                    matches!(
                        obd.collect_pid_inventory(),
                        Err(crate::pid_collection::CollectionError::Initial(
                            Error::NoData
                        ))
                    ),
                    "{protocol} {reply:?}"
                );
                assert!(obd.is_connected());
                assert!(obd.current_pid00().is_none());
                assert_eq!(state.lock().unwrap().written, b"0100\r");
            }
        }
    }

    #[test]
    fn pid00_mixed_or_repeated_absence_is_malformed() {
        for protocol in [0, 3, 6] {
            for reply in [
                "NO DATA\rSEARCHING...\r>",
                "NO DATA\rNO DATA\r>",
                "7E8 06 41 00 00 00 00 00\rNO DATA\r>",
                "NO DATA\r?\r>",
            ] {
                let (mut obd, state) = dtc_fixture(reply.as_bytes());
                obd.protocol = protocol;
                assert!(
                    matches!(obd.probe_pid00_inventory(), Err(Error::InvalidResponse)),
                    "{protocol} {reply:?}"
                );
                assert_eq!(state.lock().unwrap().written, b"0100\r");
            }
        }
    }

    fn monitor_status_obd(reply: &[u8]) -> (OBD, Arc<Mutex<FixtureState>>) {
        fixture_obd(FixtureState {
            scripted_replies: VecDeque::from([reply.to_vec()]),
            ..Default::default()
        })
    }

    #[test]
    fn public_mil_and_dtc_count_decode_a_headered_monitor_status() {
        let reply = b"7E8 06 41 01 83 07 E5 00\r>";
        let (mut obd, state) = monitor_status_obd(reply);
        assert_eq!(obd.has_check_engine_light(), Ok(true));
        assert_eq!(state.lock().unwrap().written, b"0101\r");
        let (mut obd, _) = monitor_status_obd(reply);
        assert_eq!(obd.get_num_trouble_codes(), Ok(3));
    }

    #[test]
    fn public_genuine_zero_is_mil_off_and_no_codes() {
        let reply = b"7E8 06 41 01 00 07 E5 00\r>";
        let (mut obd, _) = monitor_status_obd(reply);
        assert_eq!(obd.has_check_engine_light(), Ok(false));
        let (mut obd, _) = monitor_status_obd(reply);
        assert_eq!(obd.get_num_trouble_codes(), Ok(0));
    }

    #[test]
    fn public_absent_monitor_status_is_an_error_not_off_or_zero() {
        for reply in [&b"NO DATA\r>"[..], b"7E8 03 41 01 83\r>", b"?\r>"] {
            let (mut obd, _) = monitor_status_obd(reply);
            assert!(obd.has_check_engine_light().is_err(), "{reply:?}");
            let (mut obd, _) = monitor_status_obd(reply);
            assert!(obd.get_num_trouble_codes().is_err(), "{reply:?}");
        }
    }

    fn single_reply_obd(reply: &[u8]) -> (OBD, Arc<Mutex<FixtureState>>) {
        fixture_obd(FixtureState {
            scripted_replies: VecDeque::from([reply.to_vec()]),
            ..Default::default()
        })
    }

    #[test]
    fn categorical_pids_decode_their_validated_byte() {
        let (mut obd, state) = single_reply_obd(b"7E8 03 41 1E 01\r>");
        assert_eq!(obd.aux_input_status(), Ok(AuxiliaryInputStatus::InUse));
        assert_eq!(state.lock().unwrap().written, b"011E\r");
        // A genuine zero byte is a real "not in use", distinct from no data.
        let (mut obd, _) = single_reply_obd(b"7E8 03 41 1E 00\r>");
        assert_eq!(obd.aux_input_status(), Ok(AuxiliaryInputStatus::NotInUse));

        let (mut obd, state) = single_reply_obd(b"7E8 03 41 1C 06\r>");
        assert_eq!(obd.obd_standards(), Ok(OBDStandard::Standard("EOBD")));
        assert_eq!(state.lock().unwrap().written, b"011C\r");

        let (mut obd, state) = single_reply_obd(b"7E8 03 41 12 04\r>");
        assert_eq!(
            obd.secondary_air_status(),
            Ok(SecondaryAirStatus::Status(
                "From the outside atmosphere or off"
            ))
        );
        assert_eq!(state.lock().unwrap().written, b"0112\r");
    }

    #[test]
    fn categorical_pids_report_absent_or_malformed_bytes_as_errors() {
        // BUG-006: a missing byte used to become NaN and then 0 through `as u8`,
        // which decoded as "not in use" or a default status.
        for reply in [
            &b"NO DATA\r>"[..],
            b"7E8 02 41 1E\r>",
            b"7E8 03 41 1E ZZ\r>",
            b"7E8 03 41 0D 01\r>",
            b"?\r>",
        ] {
            let (mut obd, _) = single_reply_obd(reply);
            assert!(obd.aux_input_status().is_err(), "{reply:?}");
        }
        for reply in [&b"NO DATA\r>"[..], b"7E8 02 41 1C\r>"] {
            let (mut obd, _) = single_reply_obd(reply);
            assert!(obd.obd_standards().is_err(), "{reply:?}");
        }
        for reply in [&b"NO DATA\r>"[..], b"7E8 02 41 12\r>"] {
            let (mut obd, _) = single_reply_obd(reply);
            assert!(obd.secondary_air_status().is_err(), "{reply:?}");
        }
    }

    #[test]
    fn explicit_dtc_read_is_sent_even_when_monitor_status_counts_zero() {
        let (mut obd, state) = fixture_obd(FixtureState {
            scripted_replies: VecDeque::from([
                b"7E8 06 41 01 00 07 E5 00\r>".to_vec(),
                b"7E8 04 43 01 01 33\r>".to_vec(),
            ]),
            ..Default::default()
        });
        assert_eq!(obd.get_num_trouble_codes(), Ok(0));
        // A zero count from PID 01 01 must not suppress the explicit Mode 03
        // read. Decoding of the Mode 03 payload is out of scope here.
        let _ = obd.get_trouble_codes();
        assert_eq!(state.lock().unwrap().written, b"0101\r03\r");
    }

    #[test]
    fn public_boost_pairs_map_and_baro_from_one_ecu_in_one_session() {
        let (mut obd, state) = fixture_obd(FixtureState {
            scripted_replies: VecDeque::from([
                b"7E8 03 41 0B 96\r>".to_vec(),
                b"7E8 03 41 33 64\r>".to_vec(),
            ]),
            ..Default::default()
        });
        let boost = obd.boost_guage_pressure();
        assert_eq!(state.lock().unwrap().written, b"010B\r0133\r");
        assert_eq!(boost.unit, Unit::PSI);
        // 150 kPa - 100 kPa = 50 kPa = 7.25 psi
        assert!((boost.value - 7.2519).abs() < 0.01, "{}", boost.value);
    }

    #[test]
    fn public_boost_from_different_ecus_is_no_data() {
        let (mut obd, _) = fixture_obd(FixtureState {
            scripted_replies: VecDeque::from([
                b"7E8 03 41 0B 96\r>".to_vec(),
                b"7EA 03 41 33 64\r>".to_vec(),
            ]),
            ..Default::default()
        });
        assert_eq!(obd.boost_guage_pressure().unit, Unit::NoData);
    }

    #[test]
    fn disconnect_and_reconnect_advance_the_session_generation() {
        let (mut obd, _) = fixture_obd(FixtureState::default());
        let before = obd.session_generation();
        obd.disconnect();
        assert_ne!(obd.session_generation(), before);
        let after_disconnect = obd.session_generation();
        obd.connect("DEMO MODE", 0, 0).unwrap();
        assert_ne!(obd.session_generation(), after_disconnect);
    }

    #[test]
    fn replay_never_pairs_independently_chosen_map_and_baro() {
        let (mut obd, state) = fixture_obd(FixtureState::default());
        obd.replay_requests = true;
        obd.requests_path = concat!(env!("CARGO_MANIFEST_DIR"), "/../data/requests.json").into();
        assert_eq!(obd.boost_guage_pressure().unit, Unit::NoData);
        assert!(state.lock().unwrap().written.is_empty());
    }

    #[test]
    fn recorded_dataset_map_and_baro_responses_are_classified_per_ecu() {
        // Relative to this source file, so it resolves both when the core is
        // built as its own crate and as part of the backend crate.
        let entries: Vec<serde_json::Value> =
            serde_json::from_slice(include_bytes!("../../data/requests.json")).unwrap();
        let responses = |pid: &str| -> Vec<String> {
            entries
                .iter()
                .filter(|entry| entry["request"] == pid)
                .filter_map(|entry| entry["response"].as_str().map(str::to_owned))
                .collect()
        };
        let (maps, baros) = (responses("010B"), responses("0133"));
        assert_eq!((maps.len(), baros.len()), (16, 22));
        let baro = &baros[0];
        let (single, multi): (Vec<_>, Vec<_>) = maps
            .iter()
            .map(|map| crate::pid::exhaust::correlated_map_baro_kpa(map, baro))
            .partition(Result::is_ok);
        assert_eq!((single.len(), multi.len()), (15, 1));
        assert_eq!(
            multi[0],
            Err(crate::pid::exhaust::BoostCorrelationError::NotSingleEcu(2))
        );
        assert!(baros
            .iter()
            .all(|baro| crate::pid::exhaust::correlated_map_baro_kpa(&maps[0], baro).is_ok()));
    }

    #[test]
    fn manual_legacy_selection_does_not_start_can_probe() {
        let (mut obd, state) = fixture_obd(FixtureState::default());
        obd.protocol = 3;
        assert!(matches!(
            obd.probe_can_protocol(),
            Err(Error::InvalidResponse)
        ));
        assert!(state.lock().unwrap().written.is_empty());
    }

    #[test]
    fn can_probe_rejects_manual_protocol_mismatch() {
        let (mut obd, state) = fixture_obd(FixtureState {
            scripted_replies: VecDeque::from([
                b"7E8 06 41 00 FF FF FF FF\r>".to_vec(),
                b"8\r>".to_vec(),
            ]),
            ..Default::default()
        });
        obd.protocol = 6;
        assert!(matches!(
            obd.probe_can_protocol(),
            Err(Error::InvalidResponse)
        ));
        assert_eq!(state.lock().unwrap().written, b"0100\rAT DPN\r");
        assert_eq!(obd.get_protocol_number(), 6);
    }

    #[test]
    fn manual_can_probe_retains_each_ecu_bitmap_in_all_four_protocols() {
        for id in 6..=9 {
            let (reply, first, second) = if id == 6 || id == 8 {
                (
                    "7E8 06 41 00 00 00 00 00\r7E9 06 41 00 FF 01 02 03",
                    0x7E8,
                    0x7E9,
                )
            } else {
                (
                    "18DAF110 06 41 00 00 00 00 00\r18 DA F1 11 06 41 00 FF 01 02 03",
                    0x18DAF110,
                    0x18DAF111,
                )
            };
            let (mut obd, state) = fixture_obd(FixtureState {
                scripted_replies: VecDeque::from([
                    format!("{reply}\r>").into_bytes(),
                    format!("{id}\r>").into_bytes(),
                ]),
                ..Default::default()
            });
            obd.protocol = id;
            let (protocol, probes) = obd.probe_can_protocol_evidence().unwrap();
            let expected = ObdProtocol::try_from(id).unwrap();
            let width = expected.can_parameters().unwrap().0;
            assert_eq!(protocol, expected);
            assert_eq!(
                probes,
                vec![
                    CanProbe {
                        identifier: first,
                        identifier_width: width,
                        bitmap: [0; 4],
                    },
                    CanProbe {
                        identifier: second,
                        identifier_width: width,
                        bitmap: [255, 1, 2, 3],
                    },
                ]
            );
            assert_eq!(state.lock().unwrap().written, b"0100\rAT DPN\r");
            assert_eq!(obd.get_protocol_number(), id);
        }
    }

    #[test]
    fn manual_can_probe_rejects_duplicate_sources_before_adapter_report() {
        let (mut obd, state) = fixture_obd(FixtureState {
            scripted_replies: VecDeque::from([
                b"7E8 06 41 00 FF FF FF FF\r7E8 06 41 00 00 00 00 00\r>".to_vec(),
            ]),
            ..Default::default()
        });
        obd.protocol = 6;
        assert!(matches!(
            obd.probe_can_protocol_evidence(),
            Err(Error::InvalidResponse)
        ));
        assert_eq!(state.lock().unwrap().written, b"0100\r");
    }

    #[test]
    fn manual_legacy_probe_checks_all_five_protocols_through_serial_fixture() {
        for (id, reply) in [
            (1, "41 6B 10 41 00 00 00 00 00 9C"),
            (2, "48 6B 10 41 00 00 00 00 00 F6"),
            (3, "48 6B 10 41 00 00 00 00 00 04"),
            (4, "86 F1 11 41 00 FF FF FF FF C5"),
            (5, "86 F1 11 41 00 FF FF FF FF C5"),
        ] {
            let (mut obd, state) = fixture_obd(FixtureState {
                scripted_replies: VecDeque::from([
                    format!("{reply}\r>").into_bytes(),
                    format!("{id}\r>").into_bytes(),
                ]),
                ..Default::default()
            });
            obd.protocol = id;
            let (protocol, probes) = obd.probe_legacy_protocol().unwrap();
            assert_eq!(protocol, ObdProtocol::try_from(id).unwrap());
            assert_eq!(probes.len(), 1);
            assert_eq!(state.lock().unwrap().written, b"0100\rAT DPN\r");
            assert_eq!(obd.get_protocol_number(), id);
        }
    }

    #[test]
    fn invalid_legacy_frames_do_not_trigger_adapter_report() {
        for reply in [
            b"\r>".as_slice(),
            b"48 6B 10 41 00 00 00 00 00 05\r>",
            b"48 6B 10 41 00 00 00 00 00 04\rNO DATA\r>",
        ] {
            let (mut obd, state) = fixture_obd(FixtureState {
                scripted_replies: VecDeque::from([reply.to_vec()]),
                ..Default::default()
            });
            obd.protocol = 3;
            assert!(matches!(
                obd.probe_legacy_protocol(),
                Err(Error::InvalidResponse)
            ));
            assert_eq!(state.lock().unwrap().written, b"0100\r");
        }
    }

    #[test]
    fn legacy_probe_rejects_report_mismatch_and_preserves_requested_selection() {
        for report in [b"2\r>".as_slice(), b"A3\r>", b"6\r>"] {
            let (mut obd, state) = fixture_obd(FixtureState {
                scripted_replies: VecDeque::from([
                    b"48 6B 10 41 00 00 00 00 00 04\r>".to_vec(),
                    report.to_vec(),
                ]),
                ..Default::default()
            });
            obd.protocol = 3;
            assert!(matches!(
                obd.probe_legacy_protocol(),
                Err(Error::InvalidResponse)
            ));
            assert_eq!(state.lock().unwrap().written, b"0100\rAT DPN\r");
            assert_eq!(obd.get_protocol_number(), 3);
        }
    }

    #[test]
    fn legacy_probe_does_not_dispatch_in_automatic_can_or_replay_mode() {
        for id in [0, 6, 7, 8, 9] {
            let (mut obd, state) = fixture_obd(FixtureState::default());
            obd.protocol = id;
            assert!(matches!(
                obd.probe_legacy_protocol(),
                Err(Error::InvalidResponse)
            ));
            assert!(state.lock().unwrap().written.is_empty());
        }
        let (mut obd, state) = fixture_obd(FixtureState::default());
        obd.protocol = 3;
        obd.replay_requests = true;
        assert!(matches!(
            obd.probe_legacy_protocol(),
            Err(Error::InvalidResponse)
        ));
        assert!(state.lock().unwrap().written.is_empty());
    }

    #[test]
    fn automatic_probe_correlates_all_nine_protocols_in_serial_fixture() {
        for (id, reply) in [
            (1, "41 6B 10 41 00 00 00 00 00 9C"),
            (2, "48 6B 10 41 00 00 00 00 00 F6"),
            (3, "48 6B 10 41 00 00 00 00 00 04"),
            (4, "86 F1 11 41 00 FF FF FF FF C5"),
            (5, "86 F1 11 41 00 FF FF FF FF C5"),
            (6, "7E8 06 41 00 FF FF FF FF"),
            (7, "18DAF110 06 41 00 FF FF FF FF"),
            (8, "7E8 06 41 00 FF FF FF FF"),
            (9, "18 DA F1 10 06 41 00 FF FF FF FF"),
        ] {
            let (mut obd, state) = fixture_obd(FixtureState {
                scripted_replies: VecDeque::from([
                    format!("{reply}\r>").into_bytes(),
                    format!("A{id}\r>").into_bytes(),
                ]),
                ..Default::default()
            });
            let expected = ObdProtocol::try_from(id).unwrap();
            match obd.probe_automatic_protocol().unwrap() {
                ProtocolEvidence::Can(protocol, probes) => {
                    assert_eq!(protocol, expected);
                    assert!(id >= 6);
                    assert_eq!(probes.len(), 1);
                    assert_eq!(probes[0].bitmap, [255; 4]);
                    assert_eq!(
                        probes[0].identifier_width,
                        expected.can_parameters().unwrap().0
                    );
                }
                ProtocolEvidence::Legacy(protocol, probes) => {
                    assert_eq!(protocol, expected);
                    assert!(id <= 5);
                    assert_eq!(probes.len(), 1);
                }
            }
            assert_eq!(state.lock().unwrap().written, b"0100\rAT DPN\r");
            assert_eq!(obd.get_protocol_number(), 0);
        }
    }

    #[test]
    fn automatic_probe_rejects_invalid_or_mixed_reply_before_adapter_report() {
        for reply in [
            b"\r>".as_slice(),
            b"48 6B 10 41 00 00 00 00 00 05\r>",
            b"7E8 06 41 00 FF FF FF FF\r48 6B 10 41 00 00 00 00 00 04\r>",
            b"7E8 06 41 00 FF FF FF FF\r7E8 06 41 00 00 00 00 00\r>",
        ] {
            let (mut obd, state) = fixture_obd(FixtureState {
                scripted_replies: VecDeque::from([reply.to_vec()]),
                ..Default::default()
            });
            assert!(matches!(
                obd.probe_automatic_protocol(),
                Err(Error::InvalidResponse)
            ));
            assert_eq!(state.lock().unwrap().written, b"0100\r");
        }
    }

    #[test]
    fn automatic_probe_rejects_inconsistent_or_manual_report() {
        for report in [b"A0\r>".as_slice(), b"A2\r>", b"A6\r>", b"3\r>"] {
            let (mut obd, state) = fixture_obd(FixtureState {
                scripted_replies: VecDeque::from([
                    b"48 6B 10 41 00 00 00 00 00 04\r>".to_vec(),
                    report.to_vec(),
                ]),
                ..Default::default()
            });
            assert!(matches!(
                obd.probe_automatic_protocol(),
                Err(Error::InvalidResponse)
            ));
            assert_eq!(state.lock().unwrap().written, b"0100\rAT DPN\r");
        }
    }

    #[test]
    fn automatic_probe_does_not_dispatch_in_manual_or_replay_mode() {
        let (mut obd, state) = fixture_obd(FixtureState::default());
        obd.protocol = 3;
        assert!(obd.probe_automatic_protocol().is_err());
        obd.protocol = 0;
        obd.replay_requests = true;
        assert!(obd.probe_automatic_protocol().is_err());
        assert!(state.lock().unwrap().written.is_empty());
    }

    #[test]
    fn pid00_inventory_uses_existing_probe_for_auto_can_and_legacy() {
        use crate::pid_support::{EcuSource, PidSupport};
        for (selection, report, frame, source) in [
            (0, "A6", "7E8 06 41 00 80 00 00 01", EcuSource::Can11(0x7E8)),
            (8, "8", "7E8 06 41 00 80 00 00 01", EcuSource::Can11(0x7E8)),
            (
                3,
                "3",
                "48 6B 10 41 00 80 00 00 01 85",
                EcuSource::Legacy(0x10),
            ),
        ] {
            let (mut obd, state) = fixture_obd(FixtureState {
                scripted_replies: VecDeque::from([
                    format!("{frame}\r>").into_bytes(),
                    format!("{report}\r>").into_bytes(),
                ]),
                ..Default::default()
            });
            obd.protocol = selection;
            let inventory = obd.probe_pid00_inventory().unwrap();
            assert_eq!(inventory.ecus().len(), 1);
            let ecu = &inventory.ecus()[0];
            assert_eq!(ecu.source(), source);
            assert_eq!(ecu.support(1), PidSupport::ReportedSupported);
            assert_eq!(ecu.support(2), PidSupport::ReportedUnsupported);
            assert_eq!(ecu.support(0x21), PidSupport::Unknown);
            assert!(ecu.reports_next_bitmap());
            assert_eq!(state.lock().unwrap().written, b"0100\rAT DPN\r");
        }
    }

    #[test]
    fn pid00_inventory_does_not_return_evidence_for_replay_or_invalid_reply() {
        let (mut obd, state) = fixture_obd(FixtureState {
            scripted_replies: VecDeque::from([b"NO DATA\r>".to_vec()]),
            ..Default::default()
        });
        obd.replay_requests = true;
        assert!(obd.probe_pid00_inventory().is_err());
        assert!(state.lock().unwrap().written.is_empty());
        obd.replay_requests = false;
        assert!(obd.probe_pid00_inventory().is_err());
        assert_eq!(state.lock().unwrap().written, b"0100\r");
    }

    #[test]
    fn collection_uses_real_serial_boundary_for_can_and_legacy() {
        use crate::pid_support::{EcuSource, PidSupport};

        for (initial, report, continuation, source) in [
            (
                "7E8 06 41 00 00 00 00 01\r>",
                "A6\r>",
                "7E8 06 41 20 80 00 00 00\r>",
                EcuSource::Can11(0x7E8),
            ),
            (
                "48 6B 10 41 00 00 00 00 01 05\r>",
                "A3\r>",
                "48 6B 10 41 20 80 00 00 00 A4\r>",
                EcuSource::Legacy(0x10),
            ),
        ] {
            let (mut obd, state) = fixture_obd(FixtureState {
                scripted_replies: VecDeque::from([
                    initial.as_bytes().to_vec(),
                    report.as_bytes().to_vec(),
                    continuation.as_bytes().to_vec(),
                    report.as_bytes().to_vec(),
                ]),
                ..Default::default()
            });
            let inventory = obd.collect_pid_inventory().unwrap();
            assert_eq!(
                inventory.support(source, 0x21),
                PidSupport::ReportedSupported
            );
            assert_eq!(inventory.next_base(), None);
            assert_eq!(
                state.lock().unwrap().written,
                b"0100\rAT DPN\r0120\rAT DPN\r"
            );
        }
    }

    #[test]
    fn collection_rejects_changed_final_adapter_protocol() {
        use crate::pid_collection::CollectionError;

        let (mut obd, state) = fixture_obd(FixtureState {
            scripted_replies: VecDeque::from([
                b"7E8 06 41 00 00 00 00 01\r>".to_vec(),
                b"A6\r>".to_vec(),
                b"7E8 06 41 20 80 00 00 00\r>".to_vec(),
                b"A8\r>".to_vec(),
            ]),
            ..Default::default()
        });
        assert!(matches!(
            obd.collect_pid_inventory(),
            Err(CollectionError::ProtocolChanged)
        ));
        assert_eq!(
            state.lock().unwrap().written,
            b"0100\rAT DPN\r0120\rAT DPN\r"
        );
    }

    #[test]
    fn collection_preserves_absence_at_the_requested_range() {
        use crate::pid_collection::CollectionError;

        for (initial, report, absence) in [
            ("7E8 06 41 00 00 00 00 01\r>", "A6\r>", "NO DATA\r>"),
            (
                "48 6B 10 41 00 00 00 00 01 05\r>",
                "A3\r>",
                "SEARCHING...\r\nnodata\r>",
            ),
        ] {
            let (mut obd, state) = fixture_obd(FixtureState {
                scripted_replies: [initial, report, absence]
                    .map(|s| s.as_bytes().to_vec())
                    .into(),
                ..Default::default()
            });
            assert!(matches!(
                obd.collect_pid_inventory(),
                Err(CollectionError::Transport {
                    base: 0x20,
                    error: Error::NoData,
                })
            ));
            assert_eq!(state.lock().unwrap().written, b"0100\rAT DPN\r0120\r");
            assert!(obd.current_pid00().is_none());
            assert!(obd.is_connected());
        }
    }

    #[test]
    fn collection_distinguishes_absence_from_mixed_data_after_a_valid_range() {
        use crate::pid_collection::CollectionError;
        use crate::pid_support::PidRangeError;

        for (reply, absent) in [
            ("NO DATA\r>", true),
            ("7E8 06 41 40 00 00 00 00\rNO DATA\r>", false),
            ("NO DATA\rNO DATA\r>", false),
        ] {
            let (mut obd, state) = fixture_obd(FixtureState {
                scripted_replies: VecDeque::from([
                    b"7E8 06 41 00 00 00 00 01\r>".to_vec(),
                    b"A6\r>".to_vec(),
                    b"7E8 06 41 20 00 00 00 01\r>".to_vec(),
                    reply.as_bytes().to_vec(),
                ]),
                ..Default::default()
            });
            let error = obd.collect_pid_inventory().unwrap_err();
            if absent {
                assert!(matches!(
                    error,
                    CollectionError::Transport {
                        base: 0x40,
                        error: Error::NoData
                    }
                ));
            } else {
                assert!(matches!(
                    error,
                    CollectionError::InvalidRange {
                        base: 0x40,
                        error: PidRangeError::InvalidReply
                    }
                ));
            }
            assert_eq!(state.lock().unwrap().written, b"0100\rAT DPN\r0120\r0140\r");
        }
    }

    #[test]
    fn collection_stops_after_invalid_serial_continuation() {
        use crate::pid_collection::CollectionError;
        use crate::pid_support::PidRangeError;

        let (mut obd, state) = fixture_obd(FixtureState {
            scripted_replies: VecDeque::from([
                b"7E8 06 41 00 00 00 00 01\r>".to_vec(),
                b"A6\r>".to_vec(),
                b"7E9 06 41 20 80 00 00 01\r>".to_vec(),
            ]),
            ..Default::default()
        });
        assert!(matches!(
            obd.collect_pid_inventory(),
            Err(CollectionError::InvalidRange {
                base: 0x20,
                error: PidRangeError::UnexpectedSource,
            })
        ));
        assert_eq!(state.lock().unwrap().written, b"0100\rAT DPN\r0120\r");
    }

    #[test]
    fn legacy_capability_projection_uses_validated_sources_and_continuation() {
        let (mut obd, state) = fixture_obd(FixtureState {
            scripted_replies: VecDeque::from([
                b"7E8 06 41 00 41 00 80 01\r7E9 06 41 00 80 00 00 00\r>".to_vec(),
                b"A6\r>".to_vec(),
                b"7E8 06 41 20 80 00 00 00\r>".to_vec(),
                b"A6\r>".to_vec(),
            ]),
            ..Default::default()
        });
        let result = obd.get_service_supported_pids("01");
        assert_eq!(result["7E8"], ["02", "08", "11", "21"]);
        assert_eq!(result["7E9"], ["01"]);
        assert_eq!(
            state.lock().unwrap().written,
            b"0100\rAT DPN\r0120\rAT DPN\r"
        );
    }

    #[test]
    fn unverified_service_discovery_does_not_dispatch() {
        let (mut obd, state) = fixture_obd(FixtureState::default());
        for service in ["05", "06", "09", "22"] {
            assert!(obd.get_service_supported_pids(service).is_empty());
        }
        assert!(state.lock().unwrap().written.is_empty());
    }

    #[test]
    fn explicit_confirmed_dtc_read_does_not_query_count_first() {
        let (mut obd, state) = fixture_obd(FixtureState {
            scripted_replies: VecDeque::from([b"NO DATA\r>".to_vec()]),
            ..Default::default()
        });
        let _ = obd.get_trouble_codes();
        assert_eq!(state.lock().unwrap().written, b"03\r");
    }

    #[test]
    fn live_mode01_query_is_sent_unchanged_never_as_mode02() {
        // BUG-016: Mode 02 needs an explicit frame number; never infer it.
        let (mut obd, state) = dtc_fixture(b"7E8 04 41 0C 1A F8\r>");
        let _ = obd.query(Command::new_pid(b"010C"));
        assert_eq!(state.lock().unwrap().written, b"010C\r");
    }

    fn dtc_fixture(reply: &[u8]) -> (OBD, Arc<Mutex<FixtureState>>) {
        fixture_obd(FixtureState {
            scripted_replies: VecDeque::from([reply.to_vec()]),
            ..Default::default()
        })
    }

    #[test]
    fn disabled_clear_never_touches_the_transport_or_consumes_a_reply() {
        let (mut obd, state) = dtc_fixture(b"44\r>");
        let result = obd.clear_trouble_codes();
        let state = state.lock().unwrap();
        assert!(state.events.is_empty());
        assert!(state.written.is_empty());
        assert_eq!(state.reads, 0);
        assert_eq!(state.scripted_replies.len(), 1);
        assert!(matches!(result, Err(Error::CommandDisabled)));
    }

    #[test]
    fn rejected_requests_preserve_the_read_session_and_do_not_dispatch() {
        for replay in [false, true] {
            let (mut obd, state) = dtc_fixture(b"7E8 02 43 00\r>");
            obd.replay_requests = replay;
            for mut request in [
                Command::new_svc(b"04"),
                Command::new_pid(b"0400"),
                Command::new_at(b"04"),
                Command::new_arb("04"),
                Command::new_arb("ATZ"),
                Command::new_arb("010C\r04"),
                Command::new_arb("010C "),
                Command::new_arb("010G"),
                Command::new_arb("22F1"),
                Command::new_arb("22F1900"),
                Command::new_arb("0\u{0}4"),
            ] {
                assert!(matches!(
                    obd.send_command(&mut request),
                    Err(Error::CommandDisabled)
                ));
            }
            assert!(matches!(
                obd.query(Command::new_arb("04")).query_error(),
                Some(Error::CommandDisabled)
            ));
            assert!(obd.is_connected());
            {
                let state = state.lock().unwrap();
                assert!(state.events.is_empty());
                assert!(state.written.is_empty());
                assert_eq!(state.reads, 0);
            }
            obd.replay_requests = false;
            assert_eq!(
                obd.read_trouble_codes(DtcService::Confirmed).unwrap().len(),
                1
            );
            assert_eq!(state.lock().unwrap().written, b"03\r");
        }
    }

    #[test]
    fn legacy_confirmed_dtcs_keep_service_like_bytes_inside_codes() {
        // P143C and P0143 both contain the 0x43 response byte (BUG-002).
        let (mut obd, state) = dtc_fixture(b"7E8 06 43 02 14 3C 01 43\r>");
        let codes = obd.get_trouble_codes();
        assert_eq!(state.lock().unwrap().written, b"03\r");
        let names: Vec<_> = codes.iter().map(|code| code.dtc.as_str()).collect();
        assert_eq!(names, ["P143C", "P0143"]);
        assert!(codes.iter().all(|code| {
            code.status == Some(DtcStatus::Confirmed)
                && !code.permanant
                && code.ecu.as_deref() == Some("7E8")
        }));
    }

    #[test]
    fn dtc_read_reassembles_interleaved_multi_frame_replies_per_ecu() {
        // Four codes from 7E8 span two frames; 7E9 answers in between.
        let (mut obd, _) =
            dtc_fixture(b"7E8 10 0A 43 04 14 3C 03 00\r7E9 04 43 01 C1 00\r7E8 21 43 4A 01 01\r>");
        let replies = obd.read_trouble_codes(DtcService::Confirmed).unwrap();
        let summary: Vec<_> = replies
            .iter()
            .map(|reply| {
                let codes: Vec<_> = reply.codes.iter().map(|c| c.code.as_str()).collect();
                (reply.ecu, codes)
            })
            .collect();
        assert_eq!(
            summary,
            [
                (
                    crate::isotp::CanId::Standard(0x7E8),
                    vec!["P143C", "P0300", "C034A", "P0101"]
                ),
                (crate::isotp::CanId::Standard(0x7E9), vec!["U0100"]),
            ]
        );
    }

    #[test]
    fn pending_and_permanent_reads_use_their_own_services_and_statuses() {
        let (mut obd, state) = dtc_fixture(b"7E8 04 47 01 14 3C\r>");
        let pending = obd.get_pending_trouble_codes();
        assert_eq!(state.lock().unwrap().written, b"07\r");
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].dtc, "P143C");
        assert_eq!(pending[0].status, Some(DtcStatus::Pending));
        assert!(!pending[0].permanant);

        let (mut obd, state) = dtc_fixture(b"7E8 04 4A 01 14 3C\r>");
        let permanent = obd.get_permanant_trouble_codes();
        assert_eq!(state.lock().unwrap().written, b"0A\r");
        assert_eq!(permanent[0].status, Some(DtcStatus::Permanent));
        assert!(permanent[0].permanant);
    }

    #[test]
    fn explicit_zero_count_is_a_successful_reply_not_a_failure() {
        let (mut obd, _) = dtc_fixture(b"7E8 02 43 00\r>");
        let replies = obd.read_trouble_codes(DtcService::Confirmed).unwrap();
        assert_eq!(replies.len(), 1);
        assert!(replies[0].codes.is_empty());
    }

    #[test]
    fn absent_wrong_or_malformed_dtc_replies_are_typed_failures() {
        use crate::dtc_transaction::{DtcReadError, DtcTransactionError};
        let (mut obd, _) = dtc_fixture(b"NO DATA\r>");
        assert!(matches!(
            obd.read_trouble_codes(DtcService::Confirmed),
            Err(DtcReadError::NoData)
        ));
        // A pending reply is never reported as confirmed.
        let (mut obd, _) = dtc_fixture(b"7E8 04 47 01 14 3C\r>");
        assert!(matches!(
            obd.read_trouble_codes(DtcService::Confirmed),
            Err(DtcReadError::Decode(
                DtcTransactionError::UnexpectedService { .. }
            ))
        ));
        // One negative or truncated ECU reply rejects the whole batch.
        for reply in [
            &b"7E8 02 43 00\r7E9 03 7F 03 11\r>"[..],
            b"7E8 10 08 43 03 14 3C 03 00\r>",
            b"7E8 04 43 02 14 3C\r>",
            b"SEARCHING...\r7E8 02 43 00\r>",
            b"43 01 14 3C\r>",
        ] {
            let (mut obd, _) = dtc_fixture(reply);
            assert!(
                matches!(
                    obd.read_trouble_codes(DtcService::Confirmed),
                    Err(DtcReadError::Decode(_))
                ),
                "{reply:?}"
            );
            let (mut obd, _) = dtc_fixture(reply);
            assert!(obd.get_trouble_codes().is_empty(), "{reply:?}");
        }
    }

    #[test]
    fn dtc_reads_do_not_dispatch_during_replay() {
        let (mut obd, state) = fixture_obd(FixtureState::default());
        obd.replay_requests = true;
        assert!(matches!(
            obd.read_trouble_codes(DtcService::Pending),
            Err(crate::dtc_transaction::DtcReadError::ReplayUnavailable)
        ));
        assert!(obd.get_trouble_codes().is_empty());
        assert!(state.lock().unwrap().written.is_empty());
    }

    fn pid00_checkpoint_fixture() -> (OBD, Arc<Mutex<FixtureState>>) {
        fixture_obd(FixtureState {
            scripted_replies: VecDeque::from([
                b"7E8 06 41 00 80 00 00 00\r>".to_vec(),
                b"A6\r>".to_vec(),
            ]),
            ..Default::default()
        })
    }

    #[test]
    fn pid00_checkpoint_is_owned_by_one_connection() {
        use crate::pid_support::PidSupport;

        let (mut obd, state) = pid00_checkpoint_fixture();
        let (other, _) = pid00_checkpoint_fixture();
        assert!(obd.current_pid00().is_none());
        let inventory = obd.refresh_current_pid00().unwrap();
        assert_eq!(
            inventory.ecus()[0].support(1),
            PidSupport::ReportedSupported
        );
        assert!(obd.current_pid00().is_some());
        assert!(other.current_pid00().is_none());
        assert_eq!(state.lock().unwrap().written, b"0100\rAT DPN\r");
        obd.disconnect();
        assert!(obd.current_pid00().is_none());
        obd.connect("DEMO MODE", 0, 0).unwrap();
        assert!(obd.current_pid00().is_none());
    }

    #[test]
    fn pid00_checkpoint_is_invalidated_before_the_next_command() {
        let (mut obd, state) = pid00_checkpoint_fixture();
        obd.refresh_current_pid00().unwrap();
        state
            .lock()
            .unwrap()
            .scripted_replies
            .push_back(b"OK\r>".to_vec());
        obd.send_command(&mut Command::new_at(b"ATI")).unwrap();
        assert!(obd.current_pid00().is_none());
        assert_eq!(state.lock().unwrap().written, b"0100\rAT DPN\rATI\r");
    }

    #[test]
    fn failed_pid00_refresh_does_not_preserve_previous_capabilities() {
        let (mut obd, state) = pid00_checkpoint_fixture();
        obd.refresh_current_pid00().unwrap();
        state
            .lock()
            .unwrap()
            .scripted_replies
            .push_back(b"NO DATA\r>".to_vec());
        assert!(matches!(obd.refresh_current_pid00(), Err(Error::NoData)));
        assert!(obd.current_pid00().is_none());
        assert_eq!(state.lock().unwrap().written, b"0100\rAT DPN\r0100\r");
    }

    #[test]
    fn empty_commands_do_not_touch_transport_or_replay() {
        let (mut obd, state) = fixture_obd(FixtureState {
            pending: VecDeque::from(*b"X"),
            ..Default::default()
        });
        for replay in [false, true] {
            obd.replay_requests = replay;
            for mut command in [
                Command::default(),
                Command::new_arb(""),
                Command::new_arb(" \t\r\n"),
            ] {
                assert!(matches!(
                    obd.send_command(&mut command),
                    Err(Error::EmptyCommand)
                ));
            }
        }
        obd.replay_requests = false;
        assert!(obd.is_connected());
        {
            let state = state.lock().unwrap();
            assert!(state.events.is_empty());
            assert!(state.written.is_empty());
            assert_eq!(state.reads, 0);
            assert_eq!(state.pending, VecDeque::from(*b"X"));
        }
        obd.send_command(&mut Command::new_at(b"ATI")).unwrap();
        assert!(obd.get_at_response().is_ok());
        assert_eq!(state.lock().unwrap().written, b"ATI\r");
    }

    #[test]
    fn console_rejects_embedded_control_bytes_and_bounds_a_line_before_dispatch() {
        let (mut obd, state) = fixture_obd(FixtureState::default());
        let mut output = Vec::new();
        obd.read_console_input(&mut Cursor::new(b"AT\rI\n"), &mut output)
            .unwrap();
        assert!(state.lock().unwrap().events.is_empty());
        assert!(!output.windows(4).any(|window| window == b"AT\rI"));
        let mut input = Cursor::new([b'X'; 4096]);
        let error = obd.read_console_input(&mut input, &mut output).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        assert!(input.position() < 4096);
        assert!(state.lock().unwrap().events.is_empty());
    }

    #[test]
    fn console_blank_lines_and_eof_do_not_touch_transport() {
        let (mut obd, state) = fixture_obd(FixtureState::default());
        let mut output = Vec::new();
        obd.read_console_input(&mut Cursor::new(b"\n \t\r\n"), &mut output)
            .unwrap();
        assert!(obd.is_connected());
        let state = state.lock().unwrap();
        assert!(state.events.is_empty());
        assert!(state.written.is_empty());
        assert_eq!(state.reads, 0);
    }

    #[test]
    fn console_reads_only_the_valid_command_between_blank_lines() {
        let (mut obd, state) = fixture_obd(FixtureState::default());
        let mut output = Vec::new();
        obd.read_console_input(&mut Cursor::new(b"\nATI\r\n\n"), &mut output)
            .unwrap();
        assert!(obd.is_connected());
        let state = state.lock().unwrap();
        assert_eq!(state.written, b"ATI\r");
        assert_eq!(state.events, ["timeout", "clear", "write"]);
        assert_eq!(state.reads, b"ELM327 v1.5\r>".len());
    }

    #[test]
    fn console_input_error_terminates_without_adapter_io() {
        struct BrokenInput;
        impl Read for BrokenInput {
            fn read(&mut self, _buffer: &mut [u8]) -> io::Result<usize> {
                Err(io::Error::new(io::ErrorKind::BrokenPipe, "fixture stdin"))
            }
        }
        let (mut obd, state) = fixture_obd(FixtureState::default());
        let mut input = io::BufReader::new(BrokenInput);
        let mut output = Vec::new();
        let error = obd.read_console_input(&mut input, &mut output).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::BrokenPipe);
        assert!(obd.is_connected());
        let state = state.lock().unwrap();
        assert!(state.events.is_empty());
        assert!(state.written.is_empty());
        assert_eq!(state.reads, 0);
    }

    #[test]
    fn pending_reply_blocks_a_second_command_without_resetting_the_deadline() {
        let (mut obd, state) = dtc_fixture(b"ELM327 v1.5\r>");
        obd.send_command(&mut Command::new_at(b"ATI")).unwrap();
        let start = obd.pending_transaction.as_ref().unwrap().started_at;
        assert!(matches!(
            obd.get_reported_protocol(),
            Err(Error::ReplyPending)
        ));
        assert_eq!(obd.pending_transaction.as_ref().unwrap().started_at, start);
        assert_eq!(
            obd.get_at_response().unwrap().raw_response().as_deref(),
            Some("ELM327 v1.5\r")
        );
        assert_eq!(state.lock().unwrap().events, ["timeout", "clear", "write"]);
        obd.send_command(&mut Command::new_at(b"ATI")).unwrap();
        assert_eq!(state.lock().unwrap().written, b"ATI\rATI\r");
    }

    #[test]
    fn pending_reply_is_not_consumed_by_rejected_mode06() {
        let (mut obd, state) = dtc_fixture(b"ELM327 v1.5\r>");
        obd.send_command(&mut Command::new_at(b"ATI")).unwrap();
        obd.get_test_results();
        assert_eq!(state.lock().unwrap().reads, 0);
        assert_eq!(state.lock().unwrap().written, b"ATI\r");
        assert_eq!(
            obd.get_at_response().unwrap().raw_response().as_deref(),
            Some("ELM327 v1.5\r")
        );
    }

    #[test]
    fn pending_reply_survives_replay_without_physical_io() {
        let (mut obd, state) = dtc_fixture(b"ELM327 v1.5\r>");
        obd.send_command(&mut Command::new_at(b"ATI")).unwrap();
        obd.replay_requests(true);
        assert!(matches!(obd.get_at_response(), Err(Error::ReplyPending)));
        assert_eq!(state.lock().unwrap().reads, 0);
        obd.replay_requests(false);
        assert!(matches!(
            obd.get_reported_protocol(),
            Err(Error::ReplyPending)
        ));
        assert_eq!(
            obd.get_at_response().unwrap().raw_response().as_deref(),
            Some("ELM327 v1.5\r")
        );
    }

    #[test]
    fn unsolicited_pid_reply_cannot_be_read_before_dispatch() {
        let stale = b"7E8 04 41 0C 00 00\r>";
        let (mut obd, state) = fixture_obd(FixtureState {
            pending: VecDeque::from(*stale),
            scripted_replies: VecDeque::from([b"ELM327 v1.5\r>".to_vec()]),
            ..Default::default()
        });
        assert!(matches!(
            obd.get_pid_response(),
            Err(Error::NoPendingCommand)
        ));
        assert_eq!(state.lock().unwrap().reads, 0);
        obd.send_command(&mut Command::new_at(b"ATI")).unwrap();
        assert_eq!(
            obd.get_at_response().unwrap().raw_response().as_deref(),
            Some("ELM327 v1.5\r")
        );
        assert_eq!(state.lock().unwrap().written, b"ATI\r");
    }

    #[test]
    fn unsolicited_second_prompt_cannot_start_a_new_transaction() {
        let (mut obd, state) = dtc_fixture(b"ELM327 v1.5\r>OK\r>");
        obd.send_command(&mut Command::new_at(b"ATI")).unwrap();
        assert_eq!(
            obd.get_at_response().unwrap().raw_response().as_deref(),
            Some("ELM327 v1.5\r")
        );
        let reads = state.lock().unwrap().reads;
        assert!(matches!(
            obd.get_at_response(),
            Err(Error::NoPendingCommand)
        ));
        let state = state.lock().unwrap();
        assert_eq!(state.reads, reads);
        assert_eq!(state.pending, VecDeque::from(*b"OK\r>"));
    }

    #[test]
    fn unsolicited_replay_read_never_returns_empty_success() {
        let (mut obd, state) = fixture_obd(FixtureState::default());
        obd.replay_requests(true);
        assert!(matches!(
            obd.get_at_response(),
            Err(Error::NoPendingCommand)
        ));
        assert_eq!(state.lock().unwrap().reads, 0);
        obd.replay_requests(false);
        obd.disconnect();
        assert!(matches!(obd.get_at_response(), Err(Error::NoConnection)));
    }

    #[test]
    fn transaction_keeps_reply_queued_during_write() {
        let (mut obd, state) = fixture_obd(FixtureState {
            pending: VecDeque::from(*b"X"),
            ..Default::default()
        });

        obd.send_command(&mut Command::new_at(b"ATI"))
            .expect("send succeeds");
        let reply = obd.get_at_response().expect("receive succeeds");

        assert_eq!(reply.raw_response().as_deref(), Some("ELM327 v1.5\r"));
        let state = state.lock().unwrap();
        assert_eq!(state.written, b"ATI\r");
        assert_eq!(state.events, ["timeout", "clear", "write"]);
        assert!(state.pending.is_empty());
    }

    #[test]
    fn serial_setup_late_errors_cannot_mask_the_deadline() {
        for (fail_timeout, late_call) in [(true, 1), (false, 2)] {
            let state = Arc::new(Mutex::new(FixtureState {
                fail_timeout,
                fail_clear: true,
                ..Default::default()
            }));
            let mut port = FixturePort {
                state: Arc::clone(&state),
            };
            let result = prepare_serial_command(&mut port, None, || {
                let calls = state.lock().unwrap().events.len();
                if calls == late_call {
                    ADAPTER_REPLY_DEADLINE
                } else {
                    Duration::ZERO
                }
            });
            assert!(matches!(result, Err(Error::ReplyDeadlineExceeded)));
        }
    }

    #[test]
    fn serial_setup_cancellation_overrides_clear_failure() {
        let stop = Arc::new(AtomicBool::new(false));
        let (mut obd, state) = fixture_obd(FixtureState {
            cancel_on_clear: Some(Arc::clone(&stop)),
            fail_clear: true,
            ..Default::default()
        });
        obd.shutdown = Some(stop);
        assert!(matches!(obd.get_reported_protocol(), Err(Error::Cancelled)));
        assert!(!obd.is_connected());
        assert_eq!(state.lock().unwrap().events, ["timeout", "clear"]);
    }

    #[test]
    fn serial_setup_driver_timeout_retires_session_without_writing() {
        let (mut obd, state) = fixture_obd(FixtureState {
            clear_error: Some(io::ErrorKind::TimedOut),
            ..Default::default()
        });
        assert!(matches!(
            obd.get_reported_protocol(),
            Err(Error::SerialSetupTimeout)
        ));
        assert!(!obd.is_connected());
        assert!(matches!(
            obd.get_reported_protocol(),
            Err(Error::NoConnection)
        ));
        assert_eq!(state.lock().unwrap().events, ["timeout", "clear"]);
    }

    #[test]
    fn timeout_setup_failure_prevents_write() {
        let (mut obd, state) = fixture_obd(FixtureState {
            fail_timeout: true,
            ..Default::default()
        });

        assert!(matches!(
            obd.send_command(&mut Command::new_at(b"ATI")),
            Err(Error::AdapterReadWriteError(_))
        ));
        let state = state.lock().unwrap();
        assert_eq!(state.events, ["timeout"]);
        assert!(state.written.is_empty());
        assert!(obd.is_connected());
    }

    #[test]
    fn clear_failure_prevents_write() {
        let (mut obd, state) = fixture_obd(FixtureState {
            fail_clear: true,
            ..Default::default()
        });

        assert!(matches!(
            obd.send_command(&mut Command::new_at(b"ATI")),
            Err(Error::AdapterReadWriteError(_))
        ));
        let state = state.lock().unwrap();
        assert_eq!(state.events, ["timeout", "clear"]);
        assert!(state.written.is_empty());
        assert!(obd.is_connected());
    }

    #[test]
    fn device_removed_during_setup_invalidates_connection() {
        for fail_timeout in [true, false] {
            let (mut obd, state) = fixture_obd(FixtureState {
                fail_timeout,
                fail_clear: !fail_timeout,
                device_removed: true,
                ..Default::default()
            });

            assert!(matches!(
                obd.send_command(&mut Command::new_at(b"ATI")),
                Err(Error::NoConnection)
            ));
            assert!(!obd.is_connected());
            assert!(matches!(
                obd.send_command(&mut Command::new_at(b"ATI")),
                Err(Error::NoConnection)
            ));
            let state = state.lock().unwrap();
            let expected: &[&str] = if fail_timeout {
                &["timeout"]
            } else {
                &["timeout", "clear"]
            };
            assert_eq!(state.events.as_slice(), expected);
            assert!(state.written.is_empty());
        }
    }

    #[test]
    fn serial_disconnect_during_setup_retires_session_before_write() {
        let (mut obd, state) = pid00_checkpoint_fixture();
        obd.refresh_current_pid00().unwrap();
        state.lock().unwrap().clear_error = Some(io::ErrorKind::NotConnected);
        assert!(matches!(
            obd.get_reported_protocol(),
            Err(Error::NoConnection)
        ));
        assert!(!obd.is_connected());
        assert!(obd.current_pid00().is_none());
        assert!(matches!(
            obd.get_reported_protocol(),
            Err(Error::NoConnection)
        ));
        assert_eq!(state.lock().unwrap().written, b"0100\rAT DPN\r");
    }

    #[test]
    fn serial_disconnect_during_write_blocks_read_and_retry() {
        let (mut obd, state) = fixture_obd(FixtureState {
            write_error: Some(io::ErrorKind::ConnectionAborted),
            ..Default::default()
        });
        assert!(matches!(
            obd.get_reported_protocol(),
            Err(Error::NoConnection)
        ));
        assert!(!obd.is_connected());
        assert!(matches!(
            obd.get_reported_protocol(),
            Err(Error::NoConnection)
        ));
        let state = state.lock().unwrap();
        assert_eq!(state.events, ["timeout", "clear", "write"]);
        assert_eq!(state.reads, 0);
    }

    #[test]
    fn serial_disconnect_during_read_reaches_pid_caller_without_payload() {
        let (mut obd, state) = fixture_obd(FixtureState {
            read_error: Some(io::ErrorKind::ConnectionReset),
            ..Default::default()
        });
        let response = obd.query(Command::new_pid(b"010C"));
        assert!(matches!(response.query_error(), Some(Error::NoConnection)));
        assert!(response.get_payload().is_none());
        assert!(!obd.is_connected());
        assert!(matches!(
            obd.get_reported_protocol(),
            Err(Error::NoConnection)
        ));
        assert_eq!(state.lock().unwrap().written, b"010C\r");
    }

    #[test]
    fn command_write_timeout_reaches_pid_caller_without_retry_or_read() {
        let (mut obd, state) = fixture_obd(FixtureState {
            write_error: Some(io::ErrorKind::TimedOut),
            ..Default::default()
        });
        let response = obd.query(Command::new_pid(b"010C"));
        assert!(matches!(
            response.query_error(),
            Some(Error::CommandWriteTimeout)
        ));
        assert!(response.get_payload().is_none());
        assert!(!obd.is_connected());
        assert!(matches!(
            obd.get_reported_protocol(),
            Err(Error::NoConnection)
        ));
        let state = state.lock().unwrap();
        assert_eq!(state.events, ["timeout", "clear", "write"]);
        assert_eq!(state.reads, 0);
    }

    #[test]
    fn checked_readiness_distinguishes_no_data_and_malformed_reply_then_recovers() {
        let valid = b"7E8 06 41 01 00 07 A1 00\r>";
        let (mut obd, state) = fixture_obd(FixtureState {
            scripted_replies: VecDeque::from([
                b"NO DATA\r>".to_vec(),
                b"7E8 06 41 01 00 GG A1 00\r>".to_vec(),
                valid.to_vec(),
            ]),
            ..Default::default()
        });

        assert!(matches!(
            obd.get_readiness_status_checked(),
            Err(crate::diagnostics::ReadinessStatusError::Transport(
                Error::NoData
            ))
        ));
        assert!(obd.is_connected());
        assert!(matches!(
            obd.get_readiness_status_checked(),
            Err(crate::diagnostics::ReadinessStatusError::Decode(_))
        ));
        assert!(obd.is_connected());

        let tests = obd.get_readiness_status_checked().unwrap();
        assert_eq!(tests[0].name, "Components");
        assert!(tests[0].available && tests[0].complete);
        assert_eq!(state.lock().unwrap().written, b"0101\r0101\r0101\r");
    }

    #[test]
    fn checked_readiness_rejects_non_obd_sources_and_wrong_can_width() {
        for (protocol, raw) in [
            (0, "123 06 41 01 00 07 A1 00"),
            (0, "18DA1011 06 41 01 00 07 A1 00"),
            (6, "18DAF110 06 41 01 00 07 A1 00"),
            (7, "7E8 06 41 01 00 07 A1 00"),
        ] {
            let (mut obd, state) = fixture_obd(FixtureState {
                scripted_replies: VecDeque::from([format!("{raw}\r>").into_bytes()]),
                ..Default::default()
            });
            obd.protocol = protocol;
            assert!(
                matches!(
                    obd.get_readiness_status_checked(),
                    Err(crate::diagnostics::ReadinessStatusError::Address(
                        crate::PidAddressError::UnexpectedEcu(_)
                    ))
                ),
                "{raw}"
            );
            assert_eq!(state.lock().unwrap().written, b"0101\r");
        }
    }

    #[test]
    fn checked_readiness_uses_the_probe_before_send_retires_it() {
        let (mut obd, state) = pid00_checkpoint_fixture();
        obd.refresh_current_pid00().unwrap();
        state
            .lock()
            .unwrap()
            .scripted_replies
            .push_back(b"7E9 06 41 01 00 07 A1 00\r>".to_vec());
        assert!(matches!(
            obd.get_readiness_status_checked(),
            Err(crate::diagnostics::ReadinessStatusError::Address(
                crate::PidAddressError::UnexpectedEcu(crate::pid_support::EcuSource::Can11(0x7E9))
            ))
        ));
        assert!(obd.current_pid00().is_none());
        assert_eq!(state.lock().unwrap().written, b"0100\rAT DPN\r0101\r");
    }

    #[test]
    fn checked_readiness_does_not_dispatch_if_the_probe_reports_no_support() {
        let (mut obd, state) = fixture_obd(FixtureState {
            scripted_replies: VecDeque::from([
                b"7E8 06 41 00 00 00 00 00\r>".to_vec(),
                b"A6\r>".to_vec(),
                b"7E8 06 41 01 00 07 A1 00\r>".to_vec(),
            ]),
            ..Default::default()
        });
        obd.refresh_current_pid00().unwrap();
        let result = obd.get_readiness_status_checked();
        assert_eq!(state.lock().unwrap().written, b"0100\rAT DPN\r");
        assert!(matches!(
            result,
            Err(crate::diagnostics::ReadinessStatusError::Address(
                crate::PidAddressError::UnsupportedPid(1)
            ))
        ));
    }

    #[test]
    fn checked_readiness_requires_all_and_only_the_probed_pid01_sources() {
        use crate::diagnostics::ReadinessStatusError;
        use crate::pid_support::EcuSource;
        use crate::PidAddressError;

        for (second_bitmap, responder) in [("00", "7E8"), ("00", "7E9"), ("80", "7E8")] {
            let probe =
                format!("7E8 06 41 00 80 00 00 00\r7E9 06 41 00 {second_bitmap} 00 00 00\r>");
            let (mut obd, state) = fixture_obd(FixtureState {
                scripted_replies: VecDeque::from([
                    probe.into_bytes(),
                    b"A6\r>".to_vec(),
                    format!("{responder} 06 41 01 00 07 A1 00\r>").into_bytes(),
                ]),
                ..Default::default()
            });
            obd.refresh_current_pid00().unwrap();
            let result = obd.get_readiness_status_checked();
            if second_bitmap == "80" {
                assert!(matches!(
                    result,
                    Err(ReadinessStatusError::IncompleteResponders)
                ));
            } else if responder == "7E9" {
                assert!(matches!(
                    result,
                    Err(ReadinessStatusError::Address(
                        PidAddressError::UnexpectedEcu(EcuSource::Can11(0x7E9))
                    ))
                ));
            } else {
                assert!(matches!(result, Ok(tests) if tests[0].available && tests[0].complete));
            }
            assert_eq!(state.lock().unwrap().written, b"0100\rAT DPN\r0101\r");
        }
    }

    #[test]
    fn checked_readiness_accepts_split_extended_headers_only_for_can29() {
        for protocol in [0, 6, 7, 8, 9] {
            let (mut obd, state) = fixture_obd(FixtureState {
                scripted_replies: VecDeque::from([b"18 DA F1 10 06 41 01 00 07 A1 00\r>".to_vec()]),
                ..Default::default()
            });
            obd.protocol = protocol;
            let result = obd.get_readiness_status_checked();
            if matches!(protocol, 7 | 9) {
                let tests = result.unwrap();
                assert!(tests[0].available && tests[0].complete);
            } else {
                assert!(result.is_err());
            }
            assert_eq!(state.lock().unwrap().written, b"0101\r");
        }
    }

    #[test]
    fn checked_readiness_preserves_negative_and_multiple_ecu_replies() {
        use crate::diagnostics::ReadinessStatusError;
        use crate::readiness::ReadinessDecodeError;

        let (mut obd, _) = fixture_obd(FixtureState {
            scripted_replies: VecDeque::from([
                b"7E8 03 7F 01 12\r>".to_vec(),
                b"7E8 06 41 01 00 07 A1 00\r7E9 03 7F 01 12\r>".to_vec(),
                b"7E8 06 41 01 00 07 A1 00\r7E9 06 41 01 00 07 A1 00\r>".to_vec(),
            ]),
            ..Default::default()
        });

        assert!(matches!(
            obd.get_readiness_status_checked(),
            Err(ReadinessStatusError::Decode(
                ReadinessDecodeError::NegativeResponse { code: 0x12, .. }
            ))
        ));
        assert!(matches!(
            obd.get_readiness_status_checked(),
            Err(ReadinessStatusError::Decode(ReadinessDecodeError::MultipleResponses {
                refusals,
                positives,
            })) if refusals.len() == 1 && positives.len() == 1
        ));
        assert!(matches!(
            obd.get_readiness_status_checked(),
            Err(ReadinessStatusError::AmbiguousResponders)
        ));
        assert!(obd.is_connected());
    }

    #[test]
    fn checked_readiness_distinguishes_vehicle_protocol_failure_without_disconnect() {
        use crate::diagnostics::ReadinessStatusError;

        let (mut obd, state) = fixture_obd(FixtureState {
            scripted_replies: VecDeque::from([
                b"SEARCHING...\rUNABLE TO CONNECT\r>".to_vec(),
                b"ELM327 v1.5\r>".to_vec(),
            ]),
            ..Default::default()
        });

        assert!(matches!(
            obd.get_readiness_status_checked(),
            Err(ReadinessStatusError::Transport(
                Error::VehicleProtocolUnavailable
            ))
        ));
        assert!(obd.is_connected());
        assert_eq!(state.lock().unwrap().written, b"0101\r");

        obd.send_command(&mut Command::new_at(b"ATI")).unwrap();
        assert_eq!(
            obd.get_at_response().unwrap().formatted_response.as_deref(),
            Some("ELM327 v1.5")
        );
        assert!(obd.is_connected());
        assert_eq!(state.lock().unwrap().written, b"0101\rATI\r");
    }

    #[test]
    fn checked_readiness_preserves_timeout_without_retry() {
        let (mut obd, state) = fixture_obd(FixtureState {
            read_error: Some(io::ErrorKind::TimedOut),
            ..Default::default()
        });

        assert!(matches!(
            obd.get_readiness_status_checked(),
            Err(crate::diagnostics::ReadinessStatusError::Transport(
                Error::ReplyIdleTimeout
            ))
        ));
        assert!(!obd.is_connected());
        let state = state.lock().unwrap();
        assert_eq!(state.written, b"0101\r");
        assert_eq!(state.reads, 1);
    }

    #[test]
    fn checked_addressed_pid_reads_preserve_zero_no_data_and_multiple_ecus() {
        let (mut obd, state) = fixture_obd(FixtureState {
            scripted_replies: VecDeque::from([
                b"7E8 03 41 0C 00\r>".to_vec(),
                b"NO DATA\r>".to_vec(),
                b"7E8 03 41 0C 00\r7E9 03 41 0C 01\r>".to_vec(),
            ]),
            ..Default::default()
        });

        assert!(matches!(
            obd.read_addressed_pid_data_checked::<1>(0x0C, b"010C"),
            Ok([0])
        ));
        assert!(obd.is_connected());
        assert!(matches!(
            obd.read_addressed_pid_data_checked::<1>(0x0C, b"010C"),
            Err(crate::pid::AddressedPidReadError::NoData)
        ));
        assert!(obd.is_connected());
        assert!(matches!(
            obd.read_addressed_pid_data_checked::<1>(0x0C, b"010C"),
            Err(crate::pid::AddressedPidReadError::MultipleResponders)
        ));

        let state = state.lock().unwrap();
        assert_eq!(state.written, b"010C\r010C\r010C\r");
        assert!(state.reads > 3);
    }

    #[test]
    fn checked_addressed_pid_distinguishes_mode01_refusal_and_malformed_replies() {
        use crate::pid::AddressedPidReadError;
        use crate::pid_support::EcuSource;

        let (mut obd, state) = fixture_obd(FixtureState {
            scripted_replies: VecDeque::from([
                b"7E8 03 7F 01 22\r>".to_vec(),
                b"7E8 03 7F 09 22\r>".to_vec(),
                b"7E8 04 7F 01 22 00\r>".to_vec(),
                b"7E8 04 41 0C 00 00\r>".to_vec(),
            ]),
            ..Default::default()
        });
        let mut read = || obd.read_addressed_pid_data_checked::<2>(0x0C, b"010C");
        assert!(matches!(
            read(),
            Err(AddressedPidReadError::NegativeResponse {
                ecu: EcuSource::Can11(0x7E8),
                code: 0x22
            })
        ));
        for _ in 0..2 {
            assert!(matches!(read(), Err(AddressedPidReadError::InvalidPayload)));
        }
        assert!(matches!(read(), Ok([0, 0])));
        assert_eq!(state.lock().unwrap().written, b"010C\r010C\r010C\r010C\r");
    }

    #[test]
    fn checked_readiness_rejects_non_can_configuration_before_dispatch() {
        for protocol in 1..=5 {
            let (mut obd, state) = fixture_obd(FixtureState::default());
            obd.protocol = protocol;
            assert!(matches!(obd.get_readiness_status_checked(),
                Err(crate::diagnostics::ReadinessStatusError::Address(
                    crate::PidAddressError::UnsupportedProtocol(actual)
                )) if actual == protocol
            ));
            assert!(state.lock().unwrap().written.is_empty());
        }
    }

    #[test]
    fn checked_addressed_pid_keeps_higher_pages_unknown_after_a_pid00_probe() {
        let (mut obd, state) = pid00_checkpoint_fixture();
        obd.refresh_current_pid00().unwrap();
        state
            .lock()
            .unwrap()
            .scripted_replies
            .push_back(b"7E8 04 41 42 30 39\r>".to_vec());
        assert!(matches!(
            obd.read_addressed_pid_data_checked::<2>(0x10, b"0110"),
            Err(crate::pid::AddressedPidReadError::Address(
                crate::PidAddressError::UnsupportedPid(0x10)
            ))
        ));
        assert!(obd.current_pid00().is_some());
        assert!(matches!(
            obd.read_addressed_pid_data_checked::<2>(0x42, b"0142"),
            Ok([0x30, 0x39])
        ));
        assert_eq!(state.lock().unwrap().written, b"0100\rAT DPN\r0142\r");
    }

    #[test]
    fn checked_addressed_pid_read_preserves_timeout_without_retry() {
        let (mut obd, state) = fixture_obd(FixtureState {
            read_error: Some(io::ErrorKind::TimedOut),
            ..Default::default()
        });

        assert!(matches!(
            obd.read_addressed_pid_data_checked::<1>(0x0C, b"010C"),
            Err(crate::pid::AddressedPidReadError::Transport(
                Error::ReplyIdleTimeout
            ))
        ));
        assert!(!obd.is_connected());
        let state = state.lock().unwrap();
        assert_eq!(state.written, b"010C\r");
        assert_eq!(state.reads, 1);
    }

    #[test]
    fn readiness_compatibility_projection_remains_unknown_after_no_data() {
        let (mut obd, _) = fixture_obd(FixtureState {
            scripted_replies: VecDeque::from([b"NO DATA\r>".to_vec()]),
            ..Default::default()
        });

        let tests = obd.get_readiness_status();
        assert!(tests
            .iter()
            .all(|test| test.name == "Unknown" && !test.available && !test.complete));
    }

    #[test]
    fn failed_write_is_not_success_and_disconnects() {
        let (mut obd, state) = fixture_obd(FixtureState {
            fail_write: true,
            ..Default::default()
        });

        assert!(matches!(
            obd.send_command(&mut Command::new_at(b"ATI")),
            Err(Error::AdapterReadWriteError(_))
        ));
        assert!(!obd.is_connected());
        assert!(matches!(
            obd.send_command(&mut Command::new_at(b"ATI")),
            Err(Error::NoConnection)
        ));
        let state = state.lock().unwrap();
        assert_eq!(state.events, ["timeout", "clear", "write"]);
        assert!(state.written.is_empty());
    }

    #[test]
    fn partial_writes_share_the_original_deadline() {
        use std::cell::Cell;
        let elapsed = Cell::new(ADAPTER_REPLY_DEADLINE - Duration::from_millis(1200));
        let calls = Cell::new(0);
        let result = write_command_with_deadline(
            b"ATI\r",
            || elapsed.get(),
            |bytes, timeout| {
                calls.set(calls.get() + 1);
                match calls.get() {
                    1 => {
                        assert_eq!(bytes, b"ATI\r");
                        assert_eq!(timeout, ADAPTER_IDLE_TIMEOUT);
                        elapsed.set(elapsed.get() + Duration::from_millis(1000));
                        Ok(2)
                    }
                    2 => {
                        assert_eq!(bytes, b"I\r");
                        assert_eq!(timeout, Duration::from_millis(200));
                        elapsed.set(ADAPTER_REPLY_DEADLINE);
                        Ok(bytes.len())
                    }
                    _ => panic!("unexpected extra write"),
                }
            },
        );
        assert!(matches!(result, Err(Error::ReplyDeadlineExceeded)));
        assert_eq!(calls.get(), 2);
    }

    #[test]
    fn zero_write_progress_is_an_error_and_is_not_retried() {
        let mut writes = 0;
        let result = write_command_with_deadline(
            b"ATI\r",
            || Duration::ZERO,
            |_, _| {
                writes += 1;
                Ok(0)
            },
        );
        assert!(matches!(result, Err(Error::AdapterReadWriteError(_))));
        assert_eq!(writes, 1);
    }

    #[test]
    fn read_after_transaction_expiration_never_touches_queued_reply() {
        let (mut obd, state) = fixture_obd(FixtureState::default());
        obd.send_command(&mut Command::new_at(b"ATI")).unwrap();
        assert!(obd.pending_transaction.is_some());
        obd.pending_transaction.as_mut().unwrap().started_at =
            Instant::now().checked_sub(ADAPTER_REPLY_DEADLINE).unwrap();
        let reads_before = state.lock().unwrap().reads;
        assert!(matches!(
            obd.get_at_response(),
            Err(Error::ReplyDeadlineExceeded)
        ));
        assert!(!obd.is_connected());
        assert!(obd.pending_transaction.is_none());
        assert_eq!(state.lock().unwrap().reads, reads_before);
        assert_eq!(state.lock().unwrap().written, b"ATI\r");
    }

    #[test]
    fn partial_reply_timeout_invalidates_connection_and_blocks_next_write() {
        let (mut obd, state) = fixture_obd(FixtureState::default());
        obd.send_command(&mut Command::new_at(b"ATI")).unwrap();
        state.lock().unwrap().pending = VecDeque::from(*b"ELM");
        assert!(matches!(
            obd.get_at_response(),
            Err(Error::ReplyIdleTimeout)
        ));
        assert!(!obd.is_connected());

        // Simulate the late remainder arriving after the failed transaction.
        state.lock().unwrap().pending.extend(b"327\r>");
        assert!(matches!(
            obd.send_command(&mut Command::new_at(b"ATI")),
            Err(Error::NoConnection)
        ));
        let state = state.lock().unwrap();
        assert_eq!(state.written, b"ATI\r");
        assert_eq!(state.events, ["timeout", "clear", "write"]);
    }

    #[test]
    fn premature_eof_invalidates_connection() {
        let (mut obd, state) = fixture_obd(FixtureState {
            eof_when_empty: true,
            ..Default::default()
        });
        obd.send_command(&mut Command::new_at(b"ATI")).unwrap();
        state.lock().unwrap().pending = VecDeque::from(*b"ELM");
        assert!(matches!(obd.get_at_response(), Err(Error::InvalidResponse)));
        assert!(!obd.is_connected());
    }

    #[test]
    fn nul_banner_requires_a_pending_reset() {
        let banner = b"\0ELM327 v1.5\r>";
        let (mut obd, state) = dtc_fixture(banner);
        obd.send_command(&mut Command::new_at(b"ATZ")).unwrap();
        assert_eq!(
            obd.get_at_response().unwrap().raw_response().as_deref(),
            Some("\0ELM327 v1.5\r")
        );
        assert!(obd.is_connected());
        assert_eq!(state.lock().unwrap().written, b"ATZ\r");

        let (mut obd, state) = dtc_fixture(banner);
        obd.send_command(&mut Command::new_at(b"ATI")).unwrap();
        assert!(matches!(obd.get_at_response(), Err(Error::InvalidResponse)));
        assert!(!obd.is_connected());
        assert_eq!(state.lock().unwrap().written, b"ATI\r");
    }

    #[test]
    fn nul_banner_retires_pid_connection() {
        let (mut obd, state) = dtc_fixture(b"\0ATZ\rELM327 v1.5\r>");
        let response = obd.query(Command::new_pid(b"010C"));
        assert!(matches!(
            response.query_error(),
            Some(Error::InvalidResponse)
        ));
        assert!(response.get_payload().is_none());
        assert!(!obd.is_connected());
        assert_eq!(state.lock().unwrap().written, b"010C\r");
    }

    #[test]
    fn serial_control_bytes_cannot_become_no_data_or_a_measurement() {
        for reply in [
            "\x0cNO DATA\r>",
            "SEARCHING...\x0c\rNO DATA\r>",
            "7E8 04 41 0C 00\x0c00\r>",
            "7E8 04 41 0C 00 00\x7f\r>",
            "\0NO DATA\r>",
        ] {
            let (mut obd, state) = dtc_fixture(reply.as_bytes());
            let response = obd.query(Command::new_pid(b"010C"));
            assert!(
                matches!(response.query_error(), Some(Error::InvalidResponse)),
                "{reply:?}"
            );
            assert!(response.raw_response().is_none());
            assert!(response.get_payload().is_none());
            assert!(!obd.is_connected());
            assert_eq!(state.lock().unwrap().written, b"010C\r");
        }
    }

    #[test]
    fn serial_control_bytes_do_not_escape_into_at_text() {
        for reply in ["ELM\x1b327\r>", "ELM\0BAD\r>", "\x07OK\r>"] {
            let (mut obd, state) = dtc_fixture(reply.as_bytes());
            obd.send_command(&mut Command::new_at(b"ATI")).unwrap();
            assert!(matches!(obd.get_at_response(), Err(Error::InvalidResponse)));
            assert!(!obd.is_connected());
            assert_eq!(state.lock().unwrap().written, b"ATI\r");
        }
    }

    #[test]
    fn serial_control_policy_preserves_reset_prefix_and_text_separators() {
        for reply in [
            "\0\0\r\rELM327 v1.4b\r",
            "\r\0\nATZ\rELM327 v1.5\r",
            "\tOK \r\n",
        ] {
            let mut reader = Cursor::new(format!("{reply}>").into_bytes());
            assert_eq!(read_prompt(&mut reader, b'>').unwrap(), reply);
        }
    }

    #[test]
    fn malformed_byte_before_prompt_invalidates_connection() {
        let (mut obd, state) = fixture_obd(FixtureState::default());
        obd.send_command(&mut Command::new_at(b"ATI")).unwrap();
        state.lock().unwrap().pending = VecDeque::from([b'E', 0xff, b'>']);
        assert!(matches!(obd.get_at_response(), Err(Error::InvalidResponse)));
        assert!(!obd.is_connected());
        assert_eq!(state.lock().unwrap().written, b"ATI\r");
    }

    #[test]
    fn vehicle_protocol_unavailable_is_not_a_serial_disconnect() {
        let (mut obd, state) = fixture_obd(FixtureState {
            scripted_replies: VecDeque::from([
                b"SEARCHING...\rUNABLE TO CONNECT\r>".to_vec(),
                b"ELM327 v1.5\r>".to_vec(),
            ]),
            ..Default::default()
        });
        obd.send_command(&mut Command::new_pid(b"0100")).unwrap();
        assert!(matches!(
            obd.get_pid_response(),
            Err(Error::VehicleProtocolUnavailable)
        ));
        assert!(obd.is_connected());
        {
            let state = state.lock().unwrap();
            assert_eq!(state.written, b"0100\r");
            assert!(state.pending.is_empty());
        }
        // Only an explicit, subsequent adapter request is performed.
        obd.send_command(&mut Command::new_at(b"ATI")).unwrap();
        assert_eq!(
            obd.get_at_response().unwrap().formatted_response.as_deref(),
            Some("ELM327 v1.5")
        );
        assert!(obd.is_connected());
        assert_eq!(state.lock().unwrap().written, b"0100\rATI\r");
    }

    #[test]
    fn explicit_reset_alert_invalidates_connection_even_with_prompt() {
        for (reply, reason) in [
            (b"ERR94\r>".as_slice(), "ERR94"),
            (b" \nlv reset\r>", "LV RESET"),
            (b"7E8 04 41 0C 00 00\rERR94\r>", "ERR94"),
            (b"LV RESET\rUNABLE TO CONNECT\r>", "LV RESET"),
        ] {
            let (mut obd, state) = fixture_obd(FixtureState::default());
            obd.protocol = 6;
            obd.elm_version = Some("ELM327 v1.4b".into());
            obd.send_command(&mut Command::new_pid(b"010C")).unwrap();
            state.lock().unwrap().pending = reply.iter().copied().collect();

            assert!(matches!(
                obd.get_at_response(),
                Err(Error::AdapterReset(actual)) if actual == reason
            ));
            assert!(!obd.is_connected());
            assert_eq!(obd.protocol, 0);
            assert!(obd.elm_version.is_none());
            assert!(obd.current_pid00.is_none());
            assert!(obd.pending_transaction.is_none());
            assert!(matches!(
                obd.send_command(&mut Command::new_at(b"ATI")),
                Err(Error::NoConnection)
            ));
            assert_eq!(state.lock().unwrap().written, b"010C\r");
        }
    }

    #[test]
    fn query_rejects_reset_even_after_valid_data_and_retires_the_probed_session() {
        for alert in ["ERR94", "LV RESET"] {
            let (mut obd, state) = pid00_checkpoint_fixture();
            obd.refresh_current_pid00().unwrap();
            assert!(obd.current_pid00().is_some());
            let generation = obd.session_generation();
            state
                .lock()
                .unwrap()
                .scripted_replies
                .push_back(format!("7E8 04 41 0C 00 00\r{alert}\r>").into_bytes());

            let result = obd.query(Command::new_pid(b"010C"));
            assert!(
                matches!(result.query_error(), Some(Error::AdapterReset(reason)) if *reason == alert)
            );
            assert!(result.replay_error().is_none());
            assert!(result.full_response().is_none());
            assert!(result.raw_response().is_none());
            assert!(result.get_payload().is_none());
            assert!(!obd.is_connected());
            assert!(obd.current_pid00().is_none());
            assert_ne!(generation, obd.session_generation());
            assert!(matches!(
                obd.query(Command::new_pid(b"010C")).query_error(),
                Some(Error::NoConnection)
            ));
            assert_eq!(state.lock().unwrap().written, b"0100\rAT DPN\r010C\r");
        }
    }

    #[test]
    fn query_separates_adapter_no_data_from_failed_commands_and_equations() {
        let (mut obd, state) = dtc_fixture(b"NO DATA\r>");
        let failure = obd.query(Command::new_pid(b"    "));
        assert!(matches!(failure.query_error(), Some(Error::EmptyCommand)));
        assert!(failure.raw_response().is_none());
        let error = obd
            .calculate_dynamic_equation("A", "rpm", &failure)
            .unwrap_err();
        assert!(matches!(
            error.downcast_ref::<Error>(),
            Some(Error::EmptyCommand)
        ));
        assert!(state.lock().unwrap().written.is_empty());

        let absence = obd.query(Command::new_pid(b"010C"));
        assert!(absence.query_error().is_none());
        assert_eq!(absence.raw_response().as_deref(), Some("NO DATA"));
        assert!(obd.is_connected());
        assert_eq!(state.lock().unwrap().written, b"010C\r");
    }

    #[test]
    fn reset_marker_substrings_are_not_explicit_reset_alerts() {
        let (mut obd, state) = fixture_obd(FixtureState::default());
        obd.send_command(&mut Command::new_at(b"ATI")).unwrap();
        state.lock().unwrap().pending = VecDeque::from(*b"NOT ERR94\rLV RESET TEST\r>");
        let response = obd.get_at_response().unwrap();
        assert_eq!(
            response.raw_response.as_deref(),
            Some("NOT ERR94\rLV RESET TEST\r")
        );
        assert!(obd.is_connected());
        assert_eq!(state.lock().unwrap().written, b"ATI\r");
    }

    #[test]
    fn recording_skips_incomplete_transactions_but_retains_zero_and_explicit_no_data() {
        let root = unique_temp_dir("overflow-recording");
        std::fs::create_dir(&root).unwrap();
        let path = root.join("requests.jsonl");
        let (mut obd, state) = fixture_obd(FixtureState {
            scripted_replies: VecDeque::from([
                b"7E8 04 41 0C 00 00\r>".to_vec(),
                b"7E8 04 41 0C 1A F8\rBUFFER FULL\r>".to_vec(),
                b"NO DATA\r>".to_vec(),
            ]),
            ..Default::default()
        });
        obd.record_requests(true, path.to_string_lossy().into_owned());
        assert!(obd.is_recording());
        let zero = obd.query(Command::new_pid(b"010C"));
        assert_eq!(zero.checked_pid_data::<2>(&[0x41, 0x0C]), Ok([0, 0]));
        let before = std::fs::read(&path).unwrap();
        let failed = obd.query(Command::new_pid(b"010C"));
        assert!(matches!(
            failed.query_error(),
            Some(Error::AdapterBufferFull)
        ));
        assert!(failed.raw_response().is_none());
        assert_eq!(std::fs::read(&path).unwrap(), before);
        assert!(obd.is_recording());
        assert!(obd.is_connected());
        let absence = obd.query(Command::new_pid(b"010C"));
        assert_eq!(absence.raw_response().as_deref(), Some("NO DATA"));
        obd.disconnect();
        let entries = crate::replay::parse_recording(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0]["response"], "7E8 04 41 0C 00 00\n");
        assert_eq!(entries[1]["response"], "NO DATA");
        assert_eq!(state.lock().unwrap().written, b"010C\r010C\r010C\r");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn buffer_overflow_rejects_entire_reply_without_implicit_retry() {
        for reply in [
            b"BUFFER FULL\r>".as_slice(),
            b" \nbuffer full \r>",
            b"7E8 04 41 0C 00 00\rBUFFER FULL\r>",
            b"18 DA F1 10 8 410C00 BUFFER FULL\r>",
            b"7E8 04 41 0CBUFFER FULL\r>",
            b"NO DATA\rBUFFER FULL\r>",
        ] {
            let (mut obd, state) = fixture_obd(FixtureState {
                scripted_replies: VecDeque::from([reply.to_vec(), b"ELM327 v1.4b\r>".to_vec()]),
                ..Default::default()
            });
            obd.send_command(&mut Command::new_pid(b"010C")).unwrap();
            assert!(matches!(
                obd.get_at_response(),
                Err(Error::AdapterBufferFull)
            ));
            assert!(obd.is_connected());
            assert!(obd.current_pid00.is_none());
            assert!(obd.pending_transaction.is_none());
            assert_eq!(state.lock().unwrap().written, b"010C\r");

            obd.send_command(&mut Command::new_at(b"ATI")).unwrap();
            assert_eq!(
                obd.get_at_response().unwrap().formatted_response.as_deref(),
                Some("ELM327 v1.4b")
            );
            assert_eq!(state.lock().unwrap().written, b"010C\rATI\r");
        }
    }

    #[test]
    fn buffer_overflow_does_not_override_reset_or_missing_prompt() {
        let (mut obd, state) = fixture_obd(FixtureState {
            scripted_replies: VecDeque::from([b"BUFFER FULL\rERR94\r>".to_vec()]),
            ..Default::default()
        });
        obd.send_command(&mut Command::new_pid(b"010C")).unwrap();
        assert!(matches!(
            obd.get_at_response(),
            Err(Error::AdapterReset("ERR94"))
        ));
        assert!(!obd.is_connected());
        assert_eq!(state.lock().unwrap().written, b"010C\r");

        let (mut obd, state) = fixture_obd(FixtureState {
            scripted_replies: VecDeque::from([b"BUFFER FULL\r".to_vec()]),
            ..Default::default()
        });
        obd.send_command(&mut Command::new_pid(b"010C")).unwrap();
        assert!(matches!(
            obd.get_at_response(),
            Err(Error::ReplyIdleTimeout)
        ));
        assert!(!obd.is_connected());
        assert_eq!(state.lock().unwrap().written, b"010C\r");
    }

    #[test]
    fn buffer_overflow_marker_requires_exact_status_suffix() {
        for line in [
            "",
            "BUFFER FULL TEST",
            "NOT BUFFER FULL",
            "AT BUFFER FULL",
            "7E8 04 41 0C 00 00",
            "BUFFER  FULL",
            "éBUFFER FULL",
        ] {
            assert!(!is_buffer_full_line(line), "{line:?}");
        }
    }

    #[test]
    fn adapter_communication_faults_are_distinct_and_never_publish_partial_data() {
        for (status, expected) in [
            ("BUS BUSY", Error::AdapterBusBusy),
            ("bus error", Error::AdapterBusError),
            ("CAN ERROR", Error::AdapterCanError),
            ("DATA ERROR", Error::AdapterDataError),
            ("7E8 04 41 0C 00 00 <DATA ERROR", Error::AdapterDataError),
            ("7E8 04 41 0C 00 00<RX ERROR", Error::AdapterRxError),
            ("FB ERROR", Error::AdapterFeedbackError),
            ("STOPPED", Error::AdapterStopped),
        ] {
            let reply = format!("7E9 04 41 0C 00 00\r{status}\r>");
            let (mut obd, state) = fixture_obd(FixtureState {
                scripted_replies: VecDeque::from([reply.into_bytes()]),
                ..Default::default()
            });
            obd.send_command(&mut Command::new_pid(b"010C")).unwrap();
            let Err(error) = obd.get_at_response() else {
                panic!("adapter fault must reject the transaction");
            };
            assert_eq!(
                std::mem::discriminant(&error),
                std::mem::discriminant(&expected)
            );
            assert!(obd.is_connected());
            assert!(obd.current_pid00.is_none());
            assert_eq!(state.lock().unwrap().written, b"010C\r");
        }
    }

    #[test]
    fn communication_fault_classifier_rejects_non_status_text() {
        for line in [
            "",
            "NOT BUS BUSY",
            "CAN ERROR TEST",
            "NOT <DATA ERROR",
            "AT <RX ERROR",
            "7E8 03 7F 01 22",
            "NO DATA",
        ] {
            assert!(adapter_communication_error(line).is_none(), "{line:?}");
        }
    }

    #[test]
    fn mode22_formula_correlates_requested_did_and_rejects_mismatch() {
        let (mut obd, state) = fixture_obd(FixtureState {
            scripted_replies: VecDeque::from([
                b"7E8 04 62 F4 0D 01\r>".to_vec(),
                b"7E8 04 62 F4 0E 02\r>".to_vec(),
            ]),
            ..Default::default()
        });
        let value = obd
            .query_mode22_equation("22 f4 0d", "A * 1.0", "RPM")
            .unwrap();
        assert_eq!(value.unit, Unit::RPM);
        assert_eq!(value.value, 1.0);
        assert!(obd
            .query_mode22_equation("22F40D", "A * 1.0", "RPM")
            .is_err());
        assert_eq!(state.lock().unwrap().written, b"22F40D\r22F40D\r");
    }

    #[test]
    fn invalid_mode22_formula_request_never_reaches_transport() {
        let (mut obd, state) = fixture_obd(FixtureState::default());
        for pid in ["04", "22F4", "22GG0D", "22F40D\r", "22F40D00", "2EF40D"] {
            assert!(obd.query_mode22_equation(pid, "A * 1.0", "RPM").is_err());
        }
        let state = state.lock().unwrap();
        assert!(state.events.is_empty());
        assert!(state.written.is_empty());
    }

    #[test]
    fn unverified_oil_sensor_channels_do_not_consume_coolant_replies() {
        let (mut obd, state) = fixture_obd(FixtureState {
            scripted_replies: VecDeque::from([
                b"7E8 05 41 67 03 78 82\r>".to_vec(),
                b"7E8 03 41 5C 8C\r>".to_vec(),
                b"NO DATA\r>".to_vec(),
            ]),
            ..Default::default()
        });
        let (oil_a, oil_b) = obd.engine_oil_temp_sensors();
        assert_eq!(oil_a.unit, Unit::NoData);
        assert_eq!(oil_b.unit, Unit::NoData);
        {
            let state = state.lock().unwrap();
            assert!(state.events.is_empty());
            assert!(state.written.is_empty());
            assert_eq!(state.scripted_replies.len(), 3);
        }

        let (coolant_a, coolant_b) = obd.coolant_temp_sensors();
        assert_eq!(coolant_a.unit, Unit::Celsius);
        assert_eq!(coolant_a.value, 80.0);
        assert_eq!(coolant_b.unit, Unit::Celsius);
        assert_eq!(coolant_b.value, 90.0);
        let oil = obd.engine_oil_temp(crate::Service::Mode01);
        assert_eq!(oil.unit, Unit::Celsius);
        assert_eq!(oil.value, 100.0);
        let missing = obd.engine_oil_temp(crate::Service::Mode01);
        assert_eq!(missing.unit, Unit::NoData);
        assert_eq!(state.lock().unwrap().written, b"0167\r015C\r015C\r");
    }

    #[test]
    fn compound_maf_preserves_supported_zero_and_independent_fields() {
        let (mut obd, state) = fixture_obd(FixtureState {
            scripted_replies: VecDeque::from([
                b"7E8 07 41 66 03 04 00 08 00\r>".to_vec(),
                b"7E8 07 41 66 01 00 00 FF FF\r>".to_vec(),
                b"7E8 07 41 66 02 FF FF 00 20\r>".to_vec(),
                b"7E8 04 41 66 03 04\r>".to_vec(),
                b"7E8 07 41 66 04 00 01 00 01\r>".to_vec(),
            ]),
            ..Default::default()
        });
        let (a, b) = obd.read_mass_air_flow_sensor();
        assert_eq!(a.unit, Unit::GramsPerSecond);
        assert_eq!(a.value, 32.0);
        assert_eq!(b.unit, Unit::GramsPerSecond);
        assert_eq!(b.value, 64.0);
        let (a, b) = obd.read_mass_air_flow_sensor();
        assert_eq!(a.unit, Unit::GramsPerSecond);
        assert_eq!(a.value, 0.0);
        assert_eq!(b.unit, Unit::NoData);
        let (a, b) = obd.read_mass_air_flow_sensor();
        assert_eq!(a.unit, Unit::NoData);
        assert_eq!(b.unit, Unit::GramsPerSecond);
        assert_eq!(b.value, 1.0);
        for _ in 0..2 {
            let (a, b) = obd.read_mass_air_flow_sensor();
            assert_eq!(a.unit, Unit::NoData);
            assert_eq!(b.unit, Unit::NoData);
        }
        assert_eq!(
            state.lock().unwrap().written,
            b"0166\r0166\r0166\r0166\r0166\r"
        );
    }

    #[test]
    fn unverified_oem_oil_methods_do_not_dispatch_or_consume_replies() {
        let (mut obd, state) = fixture_obd(FixtureState {
            scripted_replies: VecDeque::from([b"7E8 03 41 5C 8C\r>".to_vec()]),
            ..Default::default()
        });

        assert_eq!(
            obd.engine_oil_temp(crate::Service::Mode22).unit,
            Unit::NoData
        );
        assert_eq!(obd.engine_oil_pressure().unit, Unit::NoData);
        assert_eq!(obd.engine_oil_life().unit, Unit::NoData);
        {
            let state = state.lock().unwrap();
            assert!(state.events.is_empty());
            assert!(state.written.is_empty());
            assert_eq!(state.scripted_replies.len(), 1);
        }

        let oil = obd.engine_oil_temp(crate::Service::Mode01);
        assert_eq!(oil.unit, Unit::Celsius);
        assert_eq!(oil.value, 100.0);
        assert_eq!(state.lock().unwrap().written, b"015C\r");
    }

    #[test]
    fn standard_oil_temperature_requires_exact_positive_payload() {
        let (mut obd, state) = fixture_obd(FixtureState {
            scripted_replies: VecDeque::from([
                b"7E8 03 41 5C 28\r>".to_vec(),
                b"7E8 03 41 05 8C\r>".to_vec(),
                b"7E8 02 41 5C\r>".to_vec(),
                b"7E8 04 41 5C 8C 00\r>".to_vec(),
                b"NO DATA\r>".to_vec(),
            ]),
            ..Default::default()
        });

        let zero = obd.engine_oil_temp(crate::Service::Mode01);
        assert_eq!(zero.unit, Unit::Celsius);
        assert_eq!(zero.value, 0.0);
        for _ in 0..4 {
            assert_eq!(
                obd.engine_oil_temp(crate::Service::Mode01).unit,
                Unit::NoData
            );
        }
        assert_eq!(
            state.lock().unwrap().written,
            b"015C\r015C\r015C\r015C\r015C\r"
        );
    }

    #[test]
    fn warm_up_count_is_not_missing_data() {
        let (mut obd, state) = fixture_obd(FixtureState {
            scripted_replies: VecDeque::from([
                b"7E8 03 41 30 00\r>".to_vec(),
                b"7E8 03 41 30 FF\r>".to_vec(),
                b"7E8 02 41 30\r>".to_vec(),
                b"NO DATA\r>".to_vec(),
            ]),
            ..Default::default()
        });
        let zero = obd.warm_ups_since_codes_cleared();
        assert_eq!(zero.unit, Unit::Count);
        assert_eq!(zero.value, 0.0);
        let saturated = obd.warm_ups_since_codes_cleared();
        assert_eq!(saturated.unit, Unit::Count);
        assert_eq!(saturated.value, 255.0);
        assert_eq!(obd.warm_ups_since_codes_cleared().unit, Unit::NoData);
        assert_eq!(obd.warm_ups_since_codes_cleared().unit, Unit::NoData);
        assert_eq!(state.lock().unwrap().written, b"0130\r0130\r0130\r0130\r");
    }

    #[test]
    fn fuel_system_zero_and_missing_field_are_distinct() {
        use crate::pid::fuel::FuelSystemStatus;

        let (mut obd, state) = fixture_obd(FixtureState {
            scripted_replies: VecDeque::from([
                b"7E8 04 41 03 02 00\r>".to_vec(),
                b"7E8 03 41 03 02\r>".to_vec(),
                b"NO DATA\r>".to_vec(),
            ]),
            ..Default::default()
        });
        let (a, b) = obd.fuel_system_status();
        assert!(matches!(
            a,
            FuelSystemStatus::Status("Closed loop, using O2 sensor feedback for fuel mix")
        ));
        assert!(matches!(
            b,
            FuelSystemStatus::Status("No active fuel system status reported")
        ));
        for _ in 0..2 {
            let (a, b) = obd.fuel_system_status();
            assert!(matches!(
                a,
                FuelSystemStatus::Status("Fuel system status unavailable")
            ));
            assert!(matches!(
                b,
                FuelSystemStatus::Status("Fuel system status unavailable")
            ));
        }
        assert_eq!(state.lock().unwrap().written, b"0103\r0103\r0103\r");
    }

    #[test]
    fn fuel_rate_uses_two_independent_words_and_rejects_bad_payloads() {
        let (mut obd, state) = fixture_obd(FixtureState {
            scripted_replies: VecDeque::from([
                b"7E8 06 41 9D 01 F4 03 E8\r>".to_vec(),
                b"7E8 06 41 9D 00 00 00 32\r>".to_vec(),
                b"7E8 03 41 9D 01\r>".to_vec(),
                b"7E8 06 41 9C 01 F4 03 E8\r>".to_vec(),
            ]),
            ..Default::default()
        });
        let (engine, vehicle) = obd.engine_and_vehicle_fuel_rates();
        assert_eq!(engine.unit, Unit::GramsPerSecond);
        assert_eq!(engine.value, 10.0);
        assert_eq!(vehicle.unit, Unit::GramsPerSecond);
        assert_eq!(vehicle.value, 20.0);
        let zero = obd.engine_fuel_rate();
        assert_eq!(zero.unit, Unit::GramsPerSecond);
        assert_eq!(zero.value, 0.0);
        for _ in 0..2 {
            let (engine, vehicle) = obd.engine_and_vehicle_fuel_rates();
            assert_eq!(engine.unit, Unit::NoData);
            assert_eq!(vehicle.unit, Unit::NoData);
        }
        assert_eq!(state.lock().unwrap().written, b"019D\r019D\r019D\r019D\r");
    }

    #[test]
    fn runtime_is_since_start_and_does_not_substitute_accumulated_counter() {
        let (mut obd, state) = fixture_obd(FixtureState {
            scripted_replies: VecDeque::from([
                b"7E8 04 41 1F 00 3C\r>".to_vec(),
                b"NO DATA\r>".to_vec(),
            ]),
            ..Default::default()
        });
        let duration = obd.engine_runtime();
        assert_eq!(duration.unit, Unit::Seconds);
        assert_eq!(duration.value, 60.0);
        assert_eq!(obd.engine_runtime().unit, Unit::NoData);
        assert_eq!(state.lock().unwrap().written, b"011F\r011F\r");
    }

    #[test]
    fn odometer_raw_counter_preserves_adjacent_words_and_rejects_missing_data() {
        let (mut obd, state) = fixture_obd(FixtureState {
            scripted_replies: VecDeque::from([
                b"7E8 06 41 A6 01 00 00 00\r>".to_vec(),
                b"7E8 06 41 A6 01 00 00 01\r>".to_vec(),
                b"7E8 06 41 A6 00 00 00 00\r>".to_vec(),
                b"7E8 05 41 A6 01 00 00\r>".to_vec(),
            ]),
            ..Default::default()
        });
        assert_eq!(obd.odometer_raw_tenths_km(), Some(16_777_216));
        assert_eq!(obd.odometer_raw_tenths_km(), Some(16_777_217));
        let zero = obd.odometer();
        assert_eq!(zero.unit, Unit::Kilometers);
        assert_eq!(zero.value, 0.0);
        assert_eq!(obd.odometer().unit, Unit::NoData);
        assert_eq!(state.lock().unwrap().written, b"01A6\r01A6\r01A6\r01A6\r");
    }

    #[test]
    fn pid_query_requires_a_complete_no_data_status_and_never_uses_partial_bytes() {
        for reply in [
            "7E8 04 41 0C 00 00\rNO DATA",
            "NO DATA\r7E8 04 41 0C 00 00",
            "NO DATA ERROR",
            "NODATA?",
            "NO SEARCHING...DATA",
            "no data\rno data",
        ] {
            let (mut obd, state) = dtc_fixture(format!("{reply}\r>").as_bytes());
            let result = obd.query(Command::new_pid(b"010C"));
            assert!(
                matches!(result.query_error(), Some(Error::InvalidResponse)),
                "{reply:?}"
            );
            assert!(result.raw_response().is_none());
            assert!(result.get_payload().is_none());
            assert!(obd.is_connected());
            assert_eq!(state.lock().unwrap().written, b"010C\r");
        }
        for reply in [
            "nO dAta",
            "NODATA",
            "SEARCHING...\rNO DATA",
            " searchING...\rno data",
        ] {
            let (mut obd, _) = dtc_fixture(format!("{reply}\r>").as_bytes());
            let result = obd.query(Command::new_pid(b"010C"));
            assert!(result.query_error().is_none());
            assert_eq!(result.raw_response().as_deref(), Some("NO DATA"));
        }
    }

    #[test]
    fn protocol_unavailable_requires_an_exact_line_even_for_at_commands() {
        for (reply, complete) in [
            ("searching...\runable to connect", true),
            ("7E8 04 41 0C 00 00\rUNABLE TO CONNECT", true),
            ("NOT UNABLE TO CONNECT", false),
            ("not unable to connect", false),
            ("UNABLE TO CONNECT ERROR", false),
        ] {
            let (mut obd, state) = dtc_fixture(format!("{reply}\r>").as_bytes());
            obd.send_command(&mut Command::new_at(b"ATI")).unwrap();
            let result = obd.get_at_response();
            if complete {
                assert!(matches!(result, Err(Error::VehicleProtocolUnavailable)));
            } else {
                assert!(matches!(result, Err(Error::InvalidResponse)));
            }
            assert!(obd.is_connected());
            assert_eq!(state.lock().unwrap().written, b"ATI\r");
        }
    }

    #[test]
    fn vin_query_rejects_mixed_no_data_and_keeps_standalone_status() {
        for reply in ["NODATA", "searching...\rno data"] {
            let (mut obd, state) = dtc_fixture(format!("{reply}\r>").as_bytes());
            assert!(matches!(obd.get_vin_checked(), Err(Error::NoData)));
            assert_eq!(state.lock().unwrap().written, b"0902\r");
        }
        let (mut obd, _) = dtc_fixture(b"NO SEARCHING...DATA\r>");
        assert!(matches!(obd.get_vin_checked(), Err(Error::InvalidResponse)));
    }

    #[test]
    fn complete_no_data_reply_keeps_transport_synchronized() {
        let (mut obd, state) = fixture_obd(FixtureState::default());
        obd.send_command(&mut Command::new_pid(b"010C")).unwrap();
        state.lock().unwrap().pending = VecDeque::from(*b"NO DATA\r>");
        assert!(matches!(obd.get_pid_response(), Err(Error::NoData)));
        assert!(obd.is_connected());
        obd.send_command(&mut Command::new_at(b"ATI")).unwrap();
        assert!(obd.get_at_response().is_ok());
        assert_eq!(state.lock().unwrap().written, b"010C\rATI\r");
    }

    #[test]
    fn turbocharger_speed_respects_support_and_word_scaling() {
        let (mut obd, state) = fixture_obd(FixtureState {
            scripted_replies: VecDeque::from([
                b"7E8 07 41 74 03 27 10 4E 20\r>".to_vec(),
                b"7E8 07 41 74 01 00 00 FF FF\r>".to_vec(),
                b"7E8 07 41 74 02 FF FF 00 01\r>".to_vec(),
                b"7E8 07 41 74 03 FF FF FF FF\r>".to_vec(),
                b"7E8 07 41 74 04 00 01 00 01\r>".to_vec(),
                b"7E8 03 41 74 03\r>".to_vec(),
                b"NO DATA\r>".to_vec(),
            ]),
            ..Default::default()
        });
        let (a, b) = obd.turbocharger_rpm_sensors();
        assert_eq!(a.unit, Unit::RPM);
        assert_eq!(a.value, 100_000.0);
        assert_eq!(b.unit, Unit::RPM);
        assert_eq!(b.value, 200_000.0);

        let (a, b) = obd.turbocharger_rpm_sensors();
        assert_eq!(a.unit, Unit::RPM);
        assert_eq!(a.value, 0.0);
        assert_eq!(b.unit, Unit::NoData);

        assert_eq!(obd.turbocharger_rpm().unit, Unit::NoData);
        let (a, b) = obd.turbocharger_rpm_sensors();
        assert_eq!(a.value, 655_350.0);
        assert_eq!(b.value, 655_350.0);

        for _ in 0..3 {
            let (a, b) = obd.turbocharger_rpm_sensors();
            assert_eq!(a.unit, Unit::NoData);
            assert_eq!(b.unit, Unit::NoData);
        }
        assert_eq!(
            state.lock().unwrap().written,
            b"0174\r0174\r0174\r0174\r0174\r0174\r0174\r"
        );
    }

    #[test]
    fn checked_vin_preserves_transport_and_no_data_errors() {
        let (mut obd, state) = fixture_obd(FixtureState {
            scripted_replies: VecDeque::from([b"NO DATA\r>".to_vec()]),
            ..Default::default()
        });
        assert!(matches!(obd.get_vin_checked(), Err(Error::NoData)));
        assert!(obd.is_connected());
        state
            .lock()
            .unwrap()
            .scripted_replies
            .push_back(b"PARTIAL".to_vec());
        assert!(matches!(
            obd.get_vin_checked(),
            Err(Error::ReplyIdleTimeout)
        ));
        assert!(!obd.is_connected());
        assert!(matches!(obd.get_vin_checked(), Err(Error::NoConnection)));
        assert_eq!(state.lock().unwrap().written, b"0902\r0902\r");
    }

    #[test]
    fn checked_vin_rejects_non_hex_payload_without_panic() {
        let (mut obd, state) = fixture_obd(FixtureState {
            scripted_replies: VecDeque::from([b"7E8 10 14 49 02 01 GG 42 43\r7E8 21 44 45 46 47 48 4A 4B\r7E8 22 4C 4D 4E 50 52 53 54\r>".to_vec()]),
            ..Default::default()
        });
        assert!(matches!(obd.get_vin_checked(), Err(Error::InvalidResponse)));
        assert!(obd.is_connected());
        assert_eq!(state.lock().unwrap().written, b"0902\r");
    }

    #[test]
    fn checked_vin_rejects_forbidden_ascii_with_valid_hex() {
        let reply = b"7E8 10 14 49 02 01 49 42 43\r7E8 21 44 45 46 47 48 4A 4B\r7E8 22 4C 4D 4E 50 52 53 54\r>";
        let (mut obd, state) = fixture_obd(FixtureState {
            scripted_replies: VecDeque::from([reply.to_vec()]),
            ..Default::default()
        });
        assert!(matches!(obd.get_vin_checked(), Err(Error::InvalidResponse)));
        assert!(obd.is_connected());
        assert_eq!(state.lock().unwrap().written, b"0902\r");
    }

    const SYNTHETIC_VIN_REPLY: &str =
        "7E8 10 14 49 02 01 41 42 43\r7E8 21 44 45 46 47 48 4A 4B\r7E8 22 4C 4D 4E 50 52 53 54\r>";

    #[test]
    fn checked_vin_rejects_mixed_sources_and_invalid_frames() {
        for (case, raw) in [
            (
                "foreign continuation",
                SYNTHETIC_VIN_REPLY
                    .replace('\r', "\r\n")
                    .replace("7E8 21", "7E9 21"),
            ),
            (
                "wrong sequence",
                SYNTHETIC_VIN_REPLY.replace("7E8 21", "7E8 23"),
            ),
            (
                "repeated sequence",
                SYNTHETIC_VIN_REPLY.replace("7E8 22", "7E8 21"),
            ),
            (
                "short declaration",
                SYNTHETIC_VIN_REPLY.replace("10 14", "10 13"),
            ),
            (
                "long declaration",
                SYNTHETIC_VIN_REPLY.replace("10 14", "10 15"),
            ),
            (
                "other service",
                SYNTHETIC_VIN_REPLY.replace("49 02", "41 02"),
            ),
            ("other PID", SYNTHETIC_VIN_REPLY.replace("49 02", "49 04")),
            (
                "other record",
                SYNTHETIC_VIN_REPLY.replace("02 01", "02 02"),
            ),
            ("request address", SYNTHETIC_VIN_REPLY.replace("7E8", "7E0")),
            ("unaddressed", SYNTHETIC_VIN_REPLY.replace("7E8 ", "")),
            ("stray input", format!("00\r{SYNTHETIC_VIN_REPLY}")),
            ("truncated", SYNTHETIC_VIN_REPLY.replace(" 54\r>", "\r>")),
            (
                "two responders",
                format!(
                    "{}{}",
                    SYNTHETIC_VIN_REPLY.trim_end_matches('>'),
                    SYNTHETIC_VIN_REPLY.replace("7E8", "7E9")
                ),
            ),
        ] {
            let (mut obd, state) = single_reply_obd(raw.as_bytes());
            assert!(
                matches!(obd.get_vin_checked(), Err(Error::InvalidResponse)),
                "{case}"
            );
            assert!(obd.is_connected());
            assert_eq!(state.lock().unwrap().written, b"0902\r");
        }
    }

    #[test]
    fn checked_vin_correlates_can_width_with_selection() {
        for (protocol, header, valid) in [
            (0, "18DAF110", true),
            (0, "18 DA F1 10", false),
            (7, "18 DA F1 10", true),
            (9, "18 DA F1 10", true),
            (6, "18 DA F1 10", false),
            (6, "7E8", true),
            (7, "18DAF110", true),
            (8, "7EF", true),
            (9, "18DAF111", true),
            (6, "18DAF110", false),
            (9, "7E8", false),
            (7, "18DA10F1", false),
        ] {
            let raw = SYNTHETIC_VIN_REPLY.replace("7E8", header);
            let (mut obd, state) = single_reply_obd(raw.as_bytes());
            obd.protocol = protocol;
            let result = obd.get_vin_checked();
            if valid {
                assert_eq!(result.unwrap().get_vin(), "ABCDEFGHJKLMNPRST");
            } else {
                assert!(matches!(result, Err(Error::InvalidResponse)));
            }
            assert_eq!(state.lock().unwrap().written, b"0902\r");
        }
    }

    #[test]
    fn checked_vin_refuses_non_can_before_dispatch() {
        for protocol in 1..=5 {
            let (mut obd, state) = single_reply_obd(SYNTHETIC_VIN_REPLY.as_bytes());
            obd.protocol = protocol;
            assert!(matches!(
                obd.get_vin_checked(),
                Err(Error::UnsupportedVinProtocol)
            ));
            assert!(state.lock().unwrap().events.is_empty());
        }
    }

    #[test]
    fn checked_vin_correlates_negative_replies_without_retry() {
        for code in [0x22, 0x78] {
            let raw = format!("7E8 03 7F 09 {code:02X}\r>");
            let (mut obd, state) = single_reply_obd(raw.as_bytes());
            let result = obd.get_vin_checked();
            assert!(matches!(
                result,
                Err(Error::VinNegativeResponse {
                    ecu: EcuSource::Can11(0x7E8),
                    code: actual
                }) if actual == code
            ));
            assert_eq!(state.lock().unwrap().written, b"0902\r");
        }
        let (mut obd, _) = single_reply_obd(b"7E8 03 7F 01 22\r>");
        assert!(matches!(obd.get_vin_checked(), Err(Error::InvalidResponse)));
    }

    #[test]
    fn checked_vin_respects_the_current_probe_before_command_invalidation() {
        for (header, expected) in [("7E8", true), ("7E9", false)] {
            let (mut obd, state) = pid00_checkpoint_fixture();
            obd.refresh_current_pid00().unwrap();
            state
                .lock()
                .unwrap()
                .scripted_replies
                .push_back(SYNTHETIC_VIN_REPLY.replace("7E8", header).into_bytes());
            let result = obd.get_vin_checked();
            if expected {
                assert_eq!(result.unwrap().get_vin(), "ABCDEFGHJKLMNPRST");
            } else {
                assert!(matches!(result, Err(Error::InvalidResponse)));
            }
            assert!(obd.current_pid00().is_none());
            assert_eq!(state.lock().unwrap().written, b"0100\rAT DPN\r0902\r");
        }
    }

    #[test]
    fn checked_vin_isolates_one_hundred_simulated_connections() {
        let mut obd = OBD::new();
        for cycle in 0..100 {
            let (header, report, vin) = if cycle % 2 == 0 {
                ("7E8", "A6", "ABCDEFGHJKLMNPRST")
            } else if cycle % 8 < 4 {
                ("18 DA F1 10", "A9", "BBCDEFGHJKLMNPRST")
            } else {
                ("18DAF110", "A9", "BBCDEFGHJKLMNPRST")
            };
            let mut replies = initialization_replies(b"OK\r>");
            replies.push_back(format!("{header} 06 41 00 80 00 00 00\r>").into_bytes());
            replies.push_back(format!("{report}\r>").into_bytes());
            let mut response = SYNTHETIC_VIN_REPLY.replace("7E8", header);
            if cycle % 2 != 0 {
                response = response.replace("01 41", "01 42");
            }
            if cycle % 4 >= 2 {
                response = response.replace(" 21 ", " 23 ");
            }
            replies.push_back(response.into_bytes());
            let state = attach_fixture_port(
                &mut obd,
                FixtureState {
                    scripted_replies: replies,
                    ..Default::default()
                },
            );

            obd.initialize_protocol(ProtocolSelection::Automatic, 0)
                .unwrap();
            obd.refresh_current_pid00().unwrap();
            let result = obd.get_vin_checked();
            if cycle % 4 < 2 {
                assert_eq!(result.unwrap().get_vin(), vin);
            } else {
                assert!(matches!(result, Err(Error::InvalidResponse)));
            }
            assert_eq!(
                state.lock().unwrap().written,
                b"ATZ\rATE0\rATL0\rATH1\rATSP0\r0100\rAT DPN\r0902\r"
            );
            assert!(obd.pending_transaction.is_none());
            assert!(obd.current_pid00().is_none());
            let generation = obd.session_generation();
            obd.disconnect();
            assert_ne!(obd.session_generation(), generation);
            assert!(!obd.is_connected());
            assert!(obd.elm_version.is_none());
            assert_eq!(Arc::strong_count(&state), 1);
        }
    }

    #[test]
    fn checked_vin_keeps_prompt_boundaries_after_a_bad_sequence() {
        let (mut obd, state) = fixture_obd(FixtureState {
            scripted_replies: VecDeque::from([
                SYNTHETIC_VIN_REPLY.replace("7E8 21", "7E8 23").into_bytes(),
                format!("SEARCHING...\r{SYNTHETIC_VIN_REPLY}").into_bytes(),
            ]),
            ..Default::default()
        });
        assert!(obd.get_vin().is_none());
        assert_eq!(state.lock().unwrap().written, b"0902\r");
        assert_eq!(obd.get_vin().unwrap().get_vin(), "ABCDEFGHJKLMNPRST");
        assert_eq!(state.lock().unwrap().written, b"0902\r0902\r");
    }

    #[test]
    fn checked_vin_accepts_complete_synthetic_ascii_payload() {
        let (mut obd, state) = single_reply_obd(SYNTHETIC_VIN_REPLY.as_bytes());
        let vin = obd.get_vin_checked().unwrap();
        assert_eq!(vin.get_vin(), "ABCDEFGHJKLMNPRST");
        assert!(obd.is_connected());
        assert_eq!(state.lock().unwrap().written, b"0902\r");
    }

    #[test]
    fn protocol_name_rejects_empty_echo_status_and_multiple_lines() {
        for reply in [
            ">",
            "\r\t >",
            "AT DP\r>",
            "ATDP\r>",
            "?\r>",
            "OK\r>",
            "ERROR\r>",
            "AT DP\rAT DP\r>",
            "AUTO\rISO 9141-2\r>",
        ] {
            let (mut obd, state) = dtc_fixture(reply.as_bytes());
            assert!(
                matches!(obd.get_protocol_name(), Err(Error::InvalidResponse)),
                "{reply:?}"
            );
            assert!(obd.is_connected());
            assert_eq!(state.lock().unwrap().written, b"AT DP\r");
        }
    }

    #[test]
    fn protocol_name_distinguishes_absence_and_preserves_a_single_label() {
        let (mut obd, state) = fixture_obd(FixtureState {
            scripted_replies: VecDeque::from([
                b"NO DATA\r>".to_vec(),
                b"atdp\r\nAUTO, ISO 15765-4 CAN\r>".to_vec(),
            ]),
            ..Default::default()
        });
        assert!(matches!(obd.get_protocol_name(), Err(Error::NoData)));
        assert_eq!(state.lock().unwrap().written, b"AT DP\r");
        assert_eq!(obd.get_protocol_name().unwrap(), "AUTO, ISO 15765-4 CAN");
        assert_eq!(state.lock().unwrap().written, b"AT DP\rAT DP\r");
    }

    #[test]
    fn protocol_name_replay_validates_the_original_lines() {
        let root = unique_temp_dir("protocol-name");
        std::fs::create_dir(&root).unwrap();
        let path = root.join("requests.json");
        for (raw, expected) in [
            ("AT DP\rAUTO\r>", Some("AUTO")),
            ("ISO\rCAN\r>", None),
            ("AUTO>>", None),
        ] {
            let entries =
                serde_json::json!([{"request":"AT DP","request_type":"ATCommand","response":raw}]);
            std::fs::write(&path, entries.to_string()).unwrap();
            let mut obd = OBD::new();
            obd.requests_path = path.to_string_lossy().into_owned();
            obd.replay_requests(true);
            let result = obd.get_protocol_name();
            match expected {
                Some(name) => assert_eq!(result.unwrap(), name),
                None => assert!(matches!(result, Err(Error::InvalidResponse))),
            }
        }
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(root).unwrap();
    }

    #[test]
    fn protocol_name_preserves_read_timeout_and_invalid_frame() {
        for eof_when_empty in [false, true] {
            let (mut obd, state) = fixture_obd(FixtureState {
                scripted_replies: VecDeque::from([b"PARTIAL".to_vec()]),
                eof_when_empty,
                ..Default::default()
            });
            let error = obd.get_protocol_name().unwrap_err();
            if eof_when_empty {
                assert!(matches!(error, Error::InvalidResponse));
            } else {
                assert!(matches!(error, Error::ReplyIdleTimeout));
            }
            assert!(!obd.is_connected());
            assert_eq!(state.lock().unwrap().written, b"AT DP\r");
            assert!(matches!(obd.get_protocol_name(), Err(Error::NoConnection)));
        }
    }

    #[test]
    fn protocol_name_returns_complete_reply_without_disconnect() {
        let (mut obd, state) = fixture_obd(FixtureState {
            scripted_replies: VecDeque::from([b"ISO 15765-4 CAN\r>".to_vec()]),
            ..Default::default()
        });
        assert_eq!(obd.get_protocol_name().unwrap(), "ISO 15765-4 CAN");
        assert!(obd.is_connected());
        assert_eq!(state.lock().unwrap().written, b"AT DP\r");
    }

    #[test]
    fn non_timeout_io_error_retains_generic_error() {
        assert!(matches!(
            map_read_error(io::Error::new(io::ErrorKind::BrokenPipe, "fixture")),
            Error::AdapterReadWriteError(_)
        ));
    }

    #[test]
    fn immediate_reply_is_preserved_until_prompt() {
        let mut reader = Cursor::new(b"41 0C 1A F8\r>next");
        let result = read_prompt(&mut reader, b'>').expect("complete reply");
        assert_eq!(result, "41 0C 1A F8\r");
        assert_eq!(reader.position(), b"41 0C 1A F8\r>".len() as u64);
    }

    #[test]
    fn incomplete_reply_is_not_success() {
        let mut reader = Cursor::new(b"41 0C");
        assert!(matches!(
            read_prompt(&mut reader, b'>'),
            Err(Error::InvalidResponse)
        ));
    }

    #[test]
    fn io_error_after_partial_data_is_propagated() {
        struct BrokenReader {
            first: bool,
        }
        impl Read for BrokenReader {
            fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
                if self.first {
                    self.first = false;
                    buffer[0] = b'4';
                    Ok(1)
                } else {
                    Err(io::Error::new(io::ErrorKind::TimedOut, "fixture timeout"))
                }
            }
        }

        let mut reader = BrokenReader { first: true };
        assert!(matches!(
            read_prompt(&mut reader, b'>'),
            Err(Error::ReplyIdleTimeout)
        ));
    }

    #[test]
    fn reply_size_limit_is_enforced() {
        let mut bytes = vec![b'A'; MAX_ADAPTER_REPLY_BYTES];
        bytes.push(b'>');
        let mut reader = Cursor::new(bytes);
        let reply = read_prompt(&mut reader, b'>').expect("maximum complete reply");
        assert_eq!(reply.len(), MAX_ADAPTER_REPLY_BYTES);

        let mut reader = Cursor::new(vec![b'A'; MAX_ADAPTER_REPLY_BYTES + 1]);
        assert!(matches!(
            read_prompt(&mut reader, b'>'),
            Err(Error::InvalidResponse)
        ));
    }

    #[test]
    fn continuously_arriving_bytes_cannot_extend_total_deadline() {
        use std::cell::Cell;
        let elapsed = Cell::new(Duration::ZERO);
        let reads = Cell::new(0);
        let result = read_prompt_with_deadline(
            b'>',
            || elapsed.get(),
            |buffer, timeout| {
                assert!(timeout <= ADAPTER_IDLE_TIMEOUT);
                elapsed.set(elapsed.get() + Duration::from_millis(500));
                reads.set(reads.get() + 1);
                buffer[0] = b'A';
                Ok(1)
            },
        );
        assert!(matches!(result, Err(Error::ReplyDeadlineExceeded)));
        assert_eq!(reads.get(), 10);
    }

    #[test]
    fn final_read_budget_is_clamped_and_late_prompt_is_rejected() {
        use std::cell::Cell;
        let elapsed = Cell::new(ADAPTER_REPLY_DEADLINE - Duration::from_millis(200));
        let result = read_prompt_with_deadline(
            b'>',
            || elapsed.get(),
            |buffer, timeout| {
                assert_eq!(timeout, Duration::from_millis(200));
                elapsed.set(ADAPTER_REPLY_DEADLINE);
                buffer[0] = b'>';
                Ok(1)
            },
        );
        assert!(matches!(result, Err(Error::ReplyDeadlineExceeded)));
    }

    #[test]
    fn prompt_before_deadline_is_accepted() {
        use std::cell::Cell;
        let elapsed = Cell::new(ADAPTER_REPLY_DEADLINE - Duration::from_millis(200));
        let result = read_prompt_with_deadline(
            b'>',
            || elapsed.get(),
            |buffer, timeout| {
                assert_eq!(timeout, Duration::from_millis(200));
                elapsed.set(ADAPTER_REPLY_DEADLINE - Duration::from_millis(1));
                buffer[0] = b'>';
                Ok(1)
            },
        );
        assert_eq!(result.unwrap(), "");
    }

    #[test]
    fn expired_budget_never_starts_another_read() {
        let result = read_prompt_with_deadline(
            b'>',
            || ADAPTER_REPLY_DEADLINE,
            |_, _| panic!("read must not begin after deadline"),
        );
        assert!(matches!(result, Err(Error::ReplyDeadlineExceeded)));
    }

    #[test]
    fn non_ascii_reply_is_rejected() {
        let mut reader = Cursor::new([b'4', 0xff, b'>']);
        assert!(matches!(
            read_prompt(&mut reader, b'>'),
            Err(Error::InvalidResponse)
        ));
    }
}
