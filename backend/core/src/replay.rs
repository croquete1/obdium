use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::{
    cmd::{Command, CommandType},
    live_data::{LivePid, LIVE_PIDS},
    obd::{
        adapter_reply_error, is_elm_text_byte, ReplayError, ReplayMode, MAX_ADAPTER_REPLY_BYTES,
        OBD,
    },
    response::{is_explicit_no_data, Response},
};
use rand::seq::IndexedRandom;
#[cfg(test)]
use serde_json::json;
use serde_json::Value;

mod can;
mod capture;
pub use can::{RecordedCanOutcome, RecordedNrc, RecordedReadinessRead};
pub(crate) use capture::ReadCapture;
pub use capture::RecordedRead;
mod dtc;
pub use dtc::{RecordedDtcOutcome, RecordedDtcRead};
mod vin;
pub use vin::{RecordedVinRead, RecordedVinReply, RecordedVinStatus};
mod live;
pub use live::{RecordedLiveOutcome, RecordedLiveRead, RecordedLiveReply, RecordedLiveValue};

const MAX_REPLAY_BYTES: u64 = 16 * 1024 * 1024;
pub(crate) const MAX_REQUEST_RECORDING_ENTRIES: usize = 100_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReplaySummary {
    pub incomplete_final_entry: bool,
    pub entry_count: usize,
    pub non_empty_response_count: usize,
    pub empty_response_count: usize,
}

/// Maximum size accepted by the recording reader and rollback exporter.
pub const MAX_RECORDING_BYTES: u64 = MAX_REPLAY_BYTES;
const MAX_LEGACY_BACKUPS: u32 = 100;

#[derive(Clone, Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReplayEntry {
    pub request: String,
    request_type: Option<CommandType>,
    pub response: String,
}

/// Adapter envelope only. The payload must still match the requested PID and frame.
pub enum RecordedFrameBody<'a> {
    Empty,
    NoData,
    Payload(std::borrow::Cow<'a, str>),
}

impl ReplayEntry {
    /// Strip only a matching first-line echo and a single terminal prompt.
    /// Callers enforce the adapter byte limit before scanning the envelope.
    pub(crate) fn elm_body(&self) -> Option<&str> {
        let text = crate::obd::elm_envelope(&self.response)?;
        let (first, rest) = text.split_once(['\r', '\n']).unwrap_or((text, ""));
        let body = if first.trim_ascii_end().eq_ignore_ascii_case(&self.request) {
            rest.trim_ascii()
        } else {
            text
        };
        Some(body)
    }

    fn measurement_body(&self) -> Result<&str, ReplayError> {
        let body = self.elm_body().ok_or(ReplayError::InvalidResponse)?;
        // An empty recording is distinct from an echo or prompt without a reply.
        if body.is_empty() && !self.response.is_empty() {
            return Err(ReplayError::InvalidResponse);
        }
        Ok(body)
    }

    pub fn recorded_frame_body(&self) -> Result<RecordedFrameBody<'_>, ReplayError> {
        if !self.is_arbitrary()
            || self.request.len() != 6
            || !self.request.starts_with("02")
            || !self.request.bytes().all(|byte| byte.is_ascii_hexdigit())
        {
            return Err(ReplayError::CommandTypeMismatch);
        }
        if self.response.len() > MAX_ADAPTER_REPLY_BYTES {
            return Err(ReplayError::InvalidResponse);
        }
        if self.response.is_empty() {
            return Ok(RecordedFrameBody::Empty);
        }
        check_recorded_adapter(&self.response)?;
        let body = crate::response::strip_searching_status_lines(self.measurement_body()?);
        if is_explicit_no_data(&body) {
            Ok(RecordedFrameBody::NoData)
        } else if body.trim_ascii().is_empty() || body.split(['\r', '\n']).any(is_explicit_no_data)
        {
            // An adapter status mixed with data or an unexpected echo is not a frame.
            Err(ReplayError::InvalidResponse)
        } else {
            Ok(RecordedFrameBody::Payload(body))
        }
    }

    pub fn is_arbitrary(&self) -> bool {
        self.request_type == Some(CommandType::Arbitrary)
    }
}

#[derive(Debug, Default)]
pub(crate) struct ReplaySnapshot {
    incomplete_final_entry: bool,
    entries: std::sync::Arc<[ReplayEntry]>,
    indices_by_request: HashMap<String, Vec<usize>>,
    next_by_request: HashMap<(String, CommandType), usize>,
}

#[derive(Debug, Default)]
pub(crate) enum ReplaySnapshotState {
    #[default]
    Unloaded,
    Loaded(ReplaySnapshot),
    Failed(ReplayError),
}

/// Identifies the file a recording path resolved to, so that a replacement
/// (rename, delete and recreate, external rewrite) is detected even when the
/// new file has the same length. Unix compares device, inode and modification
/// time; elsewhere the modification time is compared.
#[derive(Debug, Clone, PartialEq, Eq)]
struct FileIdentity {
    #[cfg(unix)]
    device_inode: (u64, u64),
    modified: Option<std::time::SystemTime>,
}

impl FileIdentity {
    fn of(metadata: &fs::Metadata) -> Self {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        Self {
            #[cfg(unix)]
            device_inode: (metadata.dev(), metadata.ino()),
            modified: metadata.modified().ok(),
        }
    }
}

/// Bytes kept from the end of the recording to confirm, on every platform,
/// that the file still ends with what this writer last wrote.
const TAIL_BYTES: u64 = 256;

/// What this writer last observed of the recording it appends to: length,
/// file identity and the final bytes. All three must match before appending,
/// so a replacement of equal length is detected even where the platform
/// offers no file identity beyond the modification time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordingState {
    len: u64,
    identity: FileIdentity,
    tail: Vec<u8>,
}

impl RecordingState {
    fn of(file: &mut fs::File) -> Result<Self, String> {
        let metadata = file
            .metadata()
            .map_err(|error| format!("cannot inspect recording: {error}"))?;
        let len = metadata.len();
        let start = len.saturating_sub(TAIL_BYTES);
        let mut tail = Vec::new();
        file.seek(SeekFrom::Start(start))
            .and_then(|_| file.take(len - start).read_to_end(&mut tail))
            .map_err(|error| format!("cannot read recording: {error}"))?;
        Ok(Self {
            len,
            identity: FileIdentity::of(&metadata),
            tail,
        })
    }
}

/// Opens the recording for appending; reads are allowed so that its final
/// bytes can be checked. Writes always go to the end of the file.
fn open_for_append(path: &str) -> Result<fs::File, String> {
    fs::OpenOptions::new()
        .create(true)
        .read(true)
        .append(true)
        .open(path)
        .map_err(|error| format!("cannot open recording: {error}"))
}

/// The destination of appended entries: a file in production, a fault
/// injector in tests.
trait RecordingSink: Write {
    fn truncate_to(&mut self, len: u64) -> std::io::Result<()>;
}

impl RecordingSink for fs::File {
    fn truncate_to(&mut self, len: u64) -> std::io::Result<()> {
        self.set_len(len)
    }
}

/// Appends one complete line. If the write fails part-way, the sink is
/// truncated back to `valid_len` so earlier entries stay valid, and the
/// error says whether that succeeded.
fn append_line(sink: &mut impl RecordingSink, line: &[u8], valid_len: u64) -> Result<(), String> {
    if let Err(error) = sink.write_all(line).and_then(|()| sink.flush()) {
        let outcome = match sink.truncate_to(valid_len) {
            Ok(()) => "partial entry removed".to_string(),
            Err(trim) => format!("partial entry could not be removed: {trim}"),
        };
        return Err(format!("cannot write recording: {error}; {outcome}"));
    }
    Ok(())
}

/// Copies a recording byte for byte before it is rewritten, to
/// `<path>.<kind>.json` (or a numbered name), never overwriting a different
/// existing backup. `legacy-array` keeps old recordings readable by older
/// versions; `torn` keeps the original of a recording whose final line was
/// cut off by an interrupted write.
fn back_up_recording(path: &str, kind: &str, contents: &[u8]) -> Result<(), String> {
    let expected_len = contents.len() as u64;
    if expected_len > MAX_RECORDING_BYTES {
        return Err(format!(
            "recording backup exceeds {MAX_RECORDING_BYTES} bytes"
        ));
    }
    for index in 0..MAX_LEGACY_BACKUPS {
        let backup = match index {
            0 => format!("{path}.{kind}.json"),
            n => format!("{path}.{kind}.{n}.json"),
        };
        match fs::File::open(&backup) {
            Ok(file) => {
                let metadata = file
                    .metadata()
                    .map_err(|error| format!("cannot inspect recording backup: {error}"))?;
                if metadata.len() != expected_len {
                    continue;
                }

                // A pre-existing backup is untrusted input. Read no more than
                // the expected recording length plus one byte, even if it is
                // replaced or grows after the metadata check.
                if backup_matches(file, contents)? {
                    return Ok(());
                }
            }
            Err(error) if error.kind() == ErrorKind::NotFound => {
                // Reserve the backup path without replacing an entry created
                // concurrently by another process.
                let mut file = match fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&backup)
                {
                    Ok(file) => file,
                    Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
                    Err(error) => {
                        return Err(format!("cannot create recording backup: {error}"));
                    }
                };
                file.write_all(contents)
                    .and_then(|()| file.sync_all())
                    .map_err(|error| format!("cannot write recording backup: {error}"))?;
                return Ok(());
            }
            Err(error) => return Err(format!("cannot inspect recording backup: {error}")),
        }
    }
    Err(format!("too many {kind} recording backups"))
}

fn backup_matches(reader: impl Read, contents: &[u8]) -> Result<bool, String> {
    let mut existing = Vec::with_capacity(contents.len());
    reader
        .take(contents.len() as u64 + 1)
        .read_to_end(&mut existing)
        .map_err(|error| format!("cannot read recording backup: {error}"))?;
    Ok(existing == contents)
}

/// A parsed recording. `valid_len` is the length of the content that parsed;
/// it is shorter than the input only when the final line was torn.
struct ParsedRecording {
    entries: Vec<Value>,
    valid_len: usize,
}

/// A parsed recording and whether an incomplete final JSON Lines entry was
/// skipped. Consumers that display a summary can surface partial recovery
/// without duplicating the framing rules used by replay.
#[derive(Debug, Clone, PartialEq)]
pub struct RecordingReadResult {
    entries: Vec<Value>,
    incomplete_final_entry: bool,
}

impl RecordingReadResult {
    /// Valid entries from the legacy array or JSON Lines recording.
    pub fn entries(&self) -> &[Value] {
        &self.entries
    }

    /// Consumes the result and returns its valid entries.
    pub fn into_entries(self) -> Vec<Value> {
        self.entries
    }

    /// Whether a truncated, unterminated final JSON Lines entry was skipped.
    pub fn has_incomplete_final_entry(&self) -> bool {
        self.incomplete_final_entry
    }
}

/// Parses a recording in either format: the legacy JSON array or JSON Lines
/// (one object per line). Blank content is an empty recording. In JSON Lines,
/// only a final line without a terminating newline, after at least one valid
/// entry, may be invalid: that is the trace of an interrupted append and is
/// reported through `valid_len`.
/// Any other invalid content is an error.
fn parse_recording_parts(contents: &[u8]) -> Result<ParsedRecording, String> {
    if contents.len() as u64 > MAX_RECORDING_BYTES {
        return Err(format!("recording exceeds {MAX_RECORDING_BYTES} bytes"));
    }
    let first = contents.iter().find(|byte| !byte.is_ascii_whitespace());
    match first {
        None => Ok(ParsedRecording {
            entries: Vec::new(),
            valid_len: contents.len(),
        }),
        Some(b'[') => {
            let entries: Vec<Value> = serde_json::from_slice(contents)
                .map_err(|error| format!("recording is not valid: {error}"))?;
            if entries.iter().any(|entry| !entry.is_object()) {
                return Err("recording array contains a non-object entry".into());
            }
            Ok(ParsedRecording {
                entries,
                valid_len: contents.len(),
            })
        }
        Some(_) => {
            let mut entries = Vec::new();
            let mut offset = 0;
            for line in contents.split_inclusive(|byte| *byte == b'\n') {
                let terminated = line.last() == Some(&b'\n');
                if !line.iter().all(u8::is_ascii_whitespace) {
                    match serde_json::from_slice::<Value>(line) {
                        Ok(value) if value.is_object() => entries.push(value),
                        Ok(_) => return Err("recording line is not an object entry".into()),
                        // Only an unexpected end of input after a valid entry
                        // is evidence of an interrupted append. Syntax errors
                        // and valid non-object JSON are corruption, even when
                        // the final line has no newline.
                        Err(error)
                            if !terminated
                                && !entries.is_empty()
                                && error.classify() == serde_json::error::Category::Eof =>
                        {
                            break;
                        }
                        _ => return Err("recording line is not a valid entry".into()),
                    }
                }
                offset += line.len();
            }
            Ok(ParsedRecording {
                entries,
                valid_len: offset,
            })
        }
    }
}

/// Parses a recording in either format and reports whether a torn final line
/// was skipped. Public so that every consumer shares the same format and
/// recovery rules.
pub fn parse_recording_with_status(contents: &[u8]) -> Result<RecordingReadResult, String> {
    let parsed = parse_recording_parts(contents)?;
    Ok(RecordingReadResult {
        entries: parsed.entries,
        incomplete_final_entry: parsed.valid_len < contents.len(),
    })
}

/// Parses a recording in either format (legacy JSON array or JSON Lines),
/// ignoring only a torn final line. Use `parse_recording_with_status` when the
/// caller needs to tell the user that an incomplete final entry was skipped.
pub fn parse_recording(contents: &[u8]) -> Result<Vec<Value>, String> {
    parse_recording_with_status(contents).map(RecordingReadResult::into_entries)
}

/// Exports a complete recording as the legacy JSON array format for a
/// reversible rollback to versions that cannot read JSON Lines. Incomplete
/// final records are rejected so rollback never silently drops data.
pub fn export_legacy_array(contents: &[u8]) -> Result<Vec<u8>, String> {
    let parsed = parse_recording_parts(contents)?;
    if parsed.valid_len != contents.len() {
        return Err(
            "recording has an incomplete final entry; repair or preserve it before export".into(),
        );
    }
    let mut exported = serde_json::to_vec_pretty(&parsed.entries)
        .map_err(|error| format!("cannot encode legacy recording: {error}"))?;
    exported.push(b'\n');
    if exported.len() as u64 > MAX_RECORDING_BYTES {
        return Err(format!("legacy export exceeds {MAX_RECORDING_BYTES} bytes"));
    }
    Ok(exported)
}

/// Reads an existing recording within the size bound. A missing file is an
/// empty recording; anything unparsable or oversized is an error.
fn read_recording_bytes(path: &str) -> Result<Vec<u8>, String> {
    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("cannot open recording: {error}")),
    };
    let mut contents = Vec::new();
    file.take(MAX_REPLAY_BYTES + 1)
        .read_to_end(&mut contents)
        .map_err(|error| format!("cannot read recording: {error}"))?;
    if contents.len() as u64 > MAX_REPLAY_BYTES {
        return Err(format!("recording exceeds {MAX_REPLAY_BYTES} bytes"));
    }
    Ok(contents)
}

/// Serialises entries as JSON Lines, each terminated by a newline.
fn to_json_lines(entries: &[Value]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    for entry in entries {
        serde_json::to_writer(&mut out, entry).map_err(|e| e.to_string())?;
        out.push(b'\n');
    }
    Ok(out)
}

static NEXT_TEMPORARY: AtomicU64 = AtomicU64::new(0);
const MAX_TEMPORARY_ATTEMPTS: u32 = 100;

/// Reserves a temporary next to `path` that no other writer can share:
/// a process- and call-unique name opened with `create_new`, never truncated.
fn create_temporary(path: &str) -> Result<(String, fs::File), String> {
    for _ in 0..MAX_TEMPORARY_ATTEMPTS {
        let temporary = format!(
            "{path}.tmp-{}-{}",
            std::process::id(),
            NEXT_TEMPORARY.fetch_add(1, Ordering::Relaxed)
        );
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
        {
            Ok(file) => return Ok((temporary, file)),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(format!("cannot create recording temporary: {error}")),
        }
    }
    Err("cannot reserve a unique recording temporary".into())
}

/// Writes `contents` to an exclusive temporary, syncs it and renames it over
/// `path`. On any failure the temporary is removed and `path` is untouched.
fn write_atomically(path: &str, contents: &[u8]) -> Result<(), String> {
    let (temporary, mut file) = create_temporary(path)?;
    let result = file
        .write_all(contents)
        .and_then(|()| file.sync_all())
        .and_then(|()| {
            drop(file);
            fs::rename(&temporary, path)
        });
    if let Err(error) = result {
        let _ = fs::remove_file(&temporary);
        return Err(format!("cannot write recording: {error}"));
    }
    Ok(())
}

/// Holds the exclusive lock on `<recording>.lock` until dropped. The lock
/// file is never removed, so every writer locks the same file.
#[derive(Debug)]
pub struct RecordingLock {
    _file: fs::File,
}

fn recording_lock_path(path: &str) -> String {
    format!("{path}.lock")
}

/// Acquires the per-destination recording lock without waiting. A lock held
/// by another writer (thread or process) is an error, not a wait.
fn acquire_recording_lock(path: &str) -> Result<RecordingLock, String> {
    let lock_path = recording_lock_path(path);
    if let Ok(metadata) = fs::symlink_metadata(&lock_path) {
        if !metadata.is_file() {
            return Err("recording lock path is not a regular file".into());
        }
    }
    let file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&lock_path)
        .map_err(|error| format!("cannot open recording lock: {error}"))?;
    match file.try_lock() {
        Ok(()) => Ok(RecordingLock { _file: file }),
        Err(fs::TryLockError::WouldBlock) => {
            Err("another writer is recording to this destination".into())
        }
        Err(fs::TryLockError::Error(error)) => Err(format!("cannot lock recording: {error}")),
    }
}

fn open_recording_destination(path: &str) -> Result<RecordingLock, String> {
    let lock = acquire_recording_lock(path)?;
    fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|error| format!("cannot open recording: {error}"))?;
    Ok(lock)
}

fn read_request_values(path: &Path) -> Result<RecordingReadResult, ReplayError> {
    let file = File::open(path).map_err(|error| ReplayError::RecordingIo(error.kind()))?;
    read_request_file(file)
}

fn read_request_file(file: File) -> Result<RecordingReadResult, ReplayError> {
    let metadata = file
        .metadata()
        .map_err(|error| ReplayError::RecordingIo(error.kind()))?;
    if !metadata.file_type().is_file() {
        return Err(ReplayError::RecordingIo(ErrorKind::InvalidInput));
    }
    if metadata.len() > MAX_REPLAY_BYTES {
        return Err(ReplayError::RecordingTooLarge);
    }

    let mut contents = Vec::new();
    file.take(MAX_REPLAY_BYTES + 1)
        .read_to_end(&mut contents)
        .map_err(|error| ReplayError::RecordingIo(error.kind()))?;
    if contents.len() as u64 > MAX_REPLAY_BYTES {
        return Err(ReplayError::RecordingTooLarge);
    }
    let parsed =
        parse_recording_with_status(&contents).map_err(|_| ReplayError::InvalidRecording)?;
    if parsed.entries().len() > MAX_REQUEST_RECORDING_ENTRIES {
        return Err(ReplayError::InvalidRecording);
    }
    Ok(parsed)
}

fn parse_replay_entry(value: Value) -> Result<ReplayEntry, ReplayError> {
    let object = value.as_object().ok_or(ReplayError::InvalidSchema)?;
    let request = object
        .get("request")
        .and_then(Value::as_str)
        .filter(|request| !request.is_empty())
        .ok_or(ReplayError::InvalidSchema)?
        .to_owned();
    let response = object
        .get("response")
        .and_then(Value::as_str)
        .ok_or(ReplayError::InvalidSchema)?
        .to_owned();
    let request_type = match object.get("request_type") {
        None | Some(Value::Null) => None,
        Some(value) => {
            Some(serde_json::from_value(value.clone()).map_err(|_| ReplayError::InvalidSchema)?)
        }
    };

    Ok(ReplayEntry {
        request,
        request_type,
        response,
    })
}

fn load_replay_snapshot(path: &Path) -> Result<ReplaySnapshot, ReplayError> {
    build_replay_snapshot(read_request_values(path)?)
}

fn build_replay_snapshot(parsed: RecordingReadResult) -> Result<ReplaySnapshot, ReplayError> {
    let incomplete_final_entry = parsed.has_incomplete_final_entry();
    let entries = parsed
        .into_entries()
        .into_iter()
        .map(parse_replay_entry)
        .collect::<Result<Vec<_>, _>>()?;
    let mut indices_by_request: HashMap<String, Vec<usize>> = HashMap::new();
    for (index, entry) in entries.iter().enumerate() {
        indices_by_request
            .entry(entry.request.clone())
            .or_default()
            .push(index);
    }
    Ok(ReplaySnapshot {
        incomplete_final_entry,
        entries: entries.into(),
        indices_by_request,
        next_by_request: HashMap::new(),
    })
}

fn check_recorded_adapter(recorded_response: &str) -> Result<(), ReplayError> {
    // Classify all fault lines together so a final reset still takes precedence.
    // Keep malformed envelopes intact for the strict recording decoder.
    let response = recorded_response
        .trim_end_matches([' ', '\t', '\r', '\n'])
        .strip_suffix('>')
        .filter(|text| !text.contains('>') && text.bytes().all(is_elm_text_byte))
        .unwrap_or(recorded_response);
    if let Some(error) = adapter_reply_error(response) {
        if matches!(error, crate::Error::VehicleProtocolUnavailable) {
            return Err(ReplayError::ProtocolUnavailable);
        }
        return Err(error
            .adapter_failure_kind()
            .map_or(ReplayError::InvalidResponse, ReplayError::AdapterFailure));
    }
    Ok(())
}

fn matches_request(entry: &ReplayEntry, request_payload: &str, request_type: CommandType) -> bool {
    let command_type_matches = match entry.request_type {
        Some(recorded_type) => recorded_type == request_type,
        None => true,
    };
    entry.request == request_payload && command_type_matches
}

fn write_recording_line(
    bytes: &mut Vec<u8>,
    request: &str,
    request_type: CommandType,
    response: &str,
) -> serde_json::Result<()> {
    #[derive(serde::Serialize)]
    struct Line<'a> {
        request: &'a str,
        request_type: CommandType,
        response: &'a str,
    }

    serde_json::to_writer(
        &mut *bytes,
        &Line {
            request,
            request_type,
            response,
        },
    )?;
    bytes.push(b'\n');
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RequestMode {
    Live,
    Record,
    Replay,
}

#[derive(Debug, thiserror::Error)]
pub enum RequestModeError {
    #[error("request mode is unavailable in this session")]
    Unavailable,
    #[error("the recording destination is unavailable")]
    Destination,
    #[error(transparent)]
    Replay(#[from] ReplayError),
}

impl OBD {
    pub fn source_generation(&self) -> u32 {
        self.source_generation
    }

    /// The watchdog reports an interrupted recording once, even if the
    /// first write failed before the watcher saw the recording start.
    pub fn take_recording_interruption(&mut self) -> bool {
        std::mem::take(&mut self.recording_interrupted)
    }

    pub fn request_mode(&self) -> RequestMode {
        if self.replay_requests {
            RequestMode::Replay
        } else if self.is_recording() {
            RequestMode::Record
        } else {
            RequestMode::Live
        }
    }

    /// An explicit desktop mode change is one operation under the session lock.
    /// Acquire the next file or snapshot before releasing the previous mode.
    /// The caller validates any selected path against the native dialog scope.
    pub fn change_request_mode(
        &mut self,
        mode: RequestMode,
        selected: Option<&Path>,
    ) -> Result<(), RequestModeError> {
        if self.serial_port_name().as_deref() == Some("DEMO MODE") {
            return Err(RequestModeError::Unavailable);
        }
        let next_generation = if mode == RequestMode::Replay || self.replay_requests {
            self.source_generation
                .checked_add(1)
                .ok_or(RequestModeError::Unavailable)?
        } else {
            self.source_generation
        };
        let path = selected.unwrap_or_else(|| self.default_requests_path());
        if mode != RequestMode::Live {
            match fs::symlink_metadata(path) {
                Ok(metadata) if metadata.is_file() => {
                    if mode == RequestMode::Record && metadata.len() >= MAX_RECORDING_BYTES {
                        return Err(RequestModeError::Destination);
                    }
                }
                Err(error)
                    if error.kind() == ErrorKind::NotFound && mode == RequestMode::Record => {}
                _ => return Err(RequestModeError::Destination),
            }
        }
        match mode {
            RequestMode::Live => {
                self.stop_recording();
                self.set_replay_requests(false, ReplayMode::RandomDemo);
            }
            RequestMode::Record => {
                let path = path.to_str().ok_or(RequestModeError::Destination)?;
                if self.is_recording() && self.requests_path == path {
                    return Ok(());
                }
                let lock =
                    open_recording_destination(path).map_err(|_| RequestModeError::Destination)?;
                // Validate while holding the new writer lock. Do not repair or
                // convert a file as a side effect of selecting it.
                let existing = read_request_values(Path::new(path))?;
                if existing.has_incomplete_final_entry()
                    || existing.entries().len() >= MAX_REQUEST_RECORDING_ENTRIES
                {
                    return Err(RequestModeError::Destination);
                }
                for entry in existing.into_entries() {
                    parse_replay_entry(entry)?;
                }
                let path = path.to_owned();
                self.stop_recording();
                self.set_replay_requests(false, ReplayMode::RandomDemo);
                self.requests_path = path;
                self.recording_lock = Some(lock);
                self.record_requests = true;
            }
            RequestMode::Replay => {
                let snapshot = load_replay_snapshot(path)?;
                if snapshot.entries.is_empty() || snapshot.incomplete_final_entry {
                    return Err(ReplayError::InvalidRecording.into());
                }
                let path = path
                    .to_str()
                    .ok_or(RequestModeError::Destination)?
                    .to_owned();
                self.set_replay_requests(true, ReplayMode::OrderedByRequest);
                self.requests_path = path;
                self.replay_snapshot = ReplaySnapshotState::Loaded(snapshot);
            }
        }
        self.source_generation = next_generation;
        self.recording_interrupted = false;
        Ok(())
    }

    /// Load a user-selected recording for offline, per-request ordered reads.
    /// No adapter connection is opened and no recording file is modified.
    pub fn start_ordered_replay_from(&mut self, path: &Path) -> Result<ReplaySummary, ReplayError> {
        if self.is_connected() || self.record_requests || self.replay_requests {
            return Err(ReplayError::SessionBusy);
        }

        let summary = self.load_ordered_recording(read_request_values(path)?)?;
        self.requests_path = path.to_string_lossy().into_owned();
        Ok(summary)
    }

    /// Accept an already checked handle so the desktop never has to reopen a path.
    pub fn start_ordered_replay_file(&mut self, file: File) -> Result<ReplaySummary, ReplayError> {
        if self.is_connected() || self.record_requests || self.replay_requests {
            return Err(ReplayError::SessionBusy);
        }
        self.load_ordered_recording(read_request_file(file)?)
    }

    fn load_ordered_recording(
        &mut self,
        parsed: RecordingReadResult,
    ) -> Result<ReplaySummary, ReplayError> {
        if parsed.entries().iter().any(|entry| {
            entry.as_object().is_some_and(|obj| {
                obj.keys()
                    .any(|key| !matches!(key.as_str(), "request" | "request_type" | "response"))
            })
        }) {
            return Err(ReplayError::InvalidSchema);
        }
        let snapshot = build_replay_snapshot(parsed)?;
        let summary = ReplaySummary {
            incomplete_final_entry: snapshot.incomplete_final_entry,
            entry_count: snapshot.entries.len(),
            non_empty_response_count: snapshot
                .entries
                .iter()
                .filter(|entry| !entry.response.is_empty())
                .count(),
            empty_response_count: snapshot
                .entries
                .iter()
                .filter(|entry| entry.response.is_empty())
                .count(),
        };

        self.record_requests = false;
        self.replay_requests = true;
        self.replay_mode = ReplayMode::OrderedByRequest;
        self.replay_snapshot = ReplaySnapshotState::Loaded(snapshot);
        Ok(summary)
    }

    /// Share only a complete, active offline snapshot. Reading this never advances the cursor.
    pub fn complete_ordered_entries(&self) -> Option<std::sync::Arc<[ReplayEntry]>> {
        if !self.replay_requests || self.replay_mode != ReplayMode::OrderedByRequest {
            return None;
        }
        match &self.replay_snapshot {
            ReplaySnapshotState::Loaded(snapshot) if !snapshot.incomplete_final_entry => {
                Some(std::sync::Arc::clone(&snapshot.entries))
            }
            _ => None,
        }
    }

    /// Single-response compatibility view. Use `next_ordered_live_read` for
    /// all sources, negative replies and the position in the recording.
    pub fn next_ordered_live_response(&mut self, pid: LivePid) -> Result<Response, ReplayError> {
        self.require_ordered_replay()?;
        self.get_recorded_response(&Command::new_pid(pid.command()))
    }

    /// Advance only this request's cursor, even when its next entry is malformed.
    pub fn next_ordered_live_read(
        &mut self,
        pid: LivePid,
    ) -> Result<RecordedLiveRead, ReplayError> {
        self.require_ordered_replay()?;
        let (index, entries) = self.select_recorded_entry(&Command::new_pid(pid.command()))?;
        live::decode(index, pid, entries[index].measurement_body()?)
    }

    fn require_ordered_replay(&self) -> Result<(), ReplayError> {
        if !self.replay_requests || self.replay_mode != ReplayMode::OrderedByRequest {
            return Err(ReplayError::ReplayNotActive);
        }
        Ok(())
    }

    /// Records to the per-user default log resolved from the runtime paths
    /// (#112). Delegates to `record_requests`, the single recording
    /// implementation, so its locking and fail-closed rules apply unchanged.
    pub fn record_requests_to_default(&mut self, state: bool) {
        let path = self.default_requests_path().to_string_lossy().into_owned();
        self.record_requests(state, path);
    }

    pub fn record_requests(&mut self, state: bool, path: String) {
        // Always release the previous session (and its lock) first.
        self.stop_recording();
        if state && self.replay_requests {
            return;
        }
        if state {
            self.requests_path = path;

            match open_recording_destination(&self.requests_path) {
                Ok(lock) => {
                    self.recording_lock = Some(lock);
                    self.record_requests = true;
                }
                Err(e) => {
                    println!("Not recording requests: {e}.");
                }
            }
        }

        println!("Recording requests: {state:?}");
    }

    pub fn replay_requests(&mut self, state: bool) {
        self.set_replay_requests(state, ReplayMode::RandomDemo);
    }

    /// Replay each request's responses in its recorded order. Request types
    /// advance independently, so this preserves ordering per command rather
    /// than simulating a global vehicle session timeline.
    pub fn replay_requests_per_request_in_recorded_order(&mut self, state: bool) {
        let mode = if state {
            ReplayMode::OrderedByRequest
        } else {
            ReplayMode::RandomDemo
        };
        self.set_replay_requests(state, mode);
    }

    fn set_replay_requests(&mut self, state: bool, mode: ReplayMode) {
        if state {
            self.stop_recording();
        }
        self.replay_requests = state;
        self.replay_mode = mode;
        self.replay_snapshot = ReplaySnapshotState::Unloaded;
        println!("Replaying requests: {state:?}");
    }

    /// Appends one request/response pair to the recording.
    ///
    /// The recording is JSON Lines (BUG-018): each pair is one appended line,
    /// so the cost per request no longer grows with the recording. The first
    /// save after recording starts validates the existing file once; a legacy
    /// JSON array or a file without a trailing newline is converted to JSON
    /// Lines through an atomic rename after preserving the original when
    /// conversion is needed. Never panics and never replaces an unreadable,
    /// corrupted or oversized recording. A failed append is rolled back when
    /// possible; if its final state cannot be confirmed, recording stops and
    /// the caller is told to inspect the file (BUG-019).
    pub(crate) fn save_request(&mut self, request: &Command, response: &Response) {
        if let Err(error) = self.try_save_request(request, response) {
            println!(
                "Recording requests stopped after an error; verify the recording before using it: {error}"
            );
            self.stop_recording();
            self.recording_interrupted = true;
        }
    }

    /// Whether a recording session is active and holds its destination lock.
    pub fn is_recording(&self) -> bool {
        self.record_requests && self.recording_lock.is_some()
    }

    /// Ends the recording session and releases the destination lock.
    pub(crate) fn stop_recording(&mut self) {
        self.record_requests = false;
        self.recording_state = None;
        self.recording_lock = None;
    }

    fn try_save_request(&mut self, request: &Command, response: &Response) -> Result<(), String> {
        // Appending or rewriting without the destination lock could race
        // another writer; refuse instead.
        if self.recording_lock.is_none() {
            return Err("recording lock is not held".into());
        }
        let mut line = Vec::new();
        write_recording_line(
            &mut line,
            &request.as_string(),
            *request.command_type(),
            response.raw_response.as_deref().unwrap_or(""),
        )
        .map_err(|e| e.to_string())?;

        let mut expected = match self.recording_state.take() {
            Some(state) => state,
            None => self.prepare_recording()?,
        };
        // Open by path after any conversion, and refuse to append unless the
        // path still names the exact file this writer last saw.
        let mut file = open_for_append(&self.requests_path)?;
        if RecordingState::of(&mut file)? != expected {
            expected = self.prepare_recording()?;
            file = open_for_append(&self.requests_path)?;
            if RecordingState::of(&mut file)? != expected {
                return Err("recording changed while being written".into());
            }
        }
        if expected.len + line.len() as u64 > MAX_REPLAY_BYTES {
            return Err(format!("recording would exceed {MAX_REPLAY_BYTES} bytes"));
        }
        append_line(&mut file, &line, expected.len)?;
        self.recording_state = Some(RecordingState::of(&mut file)?);
        Ok(())
    }

    /// Validates the recording and returns what was observed of it. A legacy
    /// array is backed up for older versions, and a recording whose final line
    /// was torn by an interrupted write is backed up whole; either is then
    /// rewritten as JSON Lines atomically. A file whose last valid line lacks
    /// its newline is normalised the same way.
    fn prepare_recording(&mut self) -> Result<RecordingState, String> {
        let contents = read_recording_bytes(&self.requests_path)?;
        let parsed = parse_recording_parts(&contents)?;
        let is_legacy_array = contents.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'[');
        let is_torn = parsed.valid_len < contents.len();
        let is_json_lines = contents.is_empty()
            || (!is_legacy_array && !is_torn && contents.last() == Some(&b'\n'));
        if !is_json_lines {
            let converted = to_json_lines(&parsed.entries)?;
            if converted.len() as u64 > MAX_REPLAY_BYTES {
                return Err(format!("recording would exceed {MAX_REPLAY_BYTES} bytes"));
            }
            if is_legacy_array {
                back_up_recording(&self.requests_path, "legacy-array", &contents)?;
            } else if is_torn {
                back_up_recording(&self.requests_path, "torn", &contents)?;
            }
            write_atomically(&self.requests_path, &converted)?;
        }
        RecordingState::of(&mut open_for_append(&self.requests_path)?)
    }

    pub(crate) fn get_recorded_response(
        &mut self,
        request: &Command,
    ) -> Result<Response, ReplayError> {
        let (index, entries) = self.select_recorded_entry(request)?;
        let entry = &entries[index];
        let recorded_response = &entry.response;
        if is_explicit_no_data(recorded_response) {
            return Ok(Response::no_data());
        }
        if entry.request_type.unwrap_or(*request.command_type()) == CommandType::PIDCommand {
            if let Some(pid) = LIVE_PIDS
                .into_iter()
                .find(|pid| pid.command().eq_ignore_ascii_case(request.as_slice()))
            {
                return live::decode(index, pid, entry.measurement_body()?)?
                    .single_response(recorded_response);
            }
            if let Some((pid, lengths)) = live::recorded_pid_layout(request.as_slice()) {
                return live::single_mode01_response(pid, lengths, recorded_response);
            }
            return match self.parse_pid_response(recorded_response) {
                Ok(response) => Ok(response),
                Err(crate::Error::NoData) => Ok(Response::no_data()),
                Err(_) => Err(ReplayError::InvalidResponse),
            };
        }
        Ok(Response::new(
            recorded_response.clone(),
            recorded_response.clone(),
        ))
    }

    fn select_recorded_entry(
        &mut self,
        request: &Command,
    ) -> Result<(usize, std::sync::Arc<[ReplayEntry]>), ReplayError> {
        self.ensure_replay_snapshot();
        let snapshot = match &mut self.replay_snapshot {
            ReplaySnapshotState::Loaded(snapshot) => snapshot,
            ReplaySnapshotState::Failed(error) => return Err(*error),
            ReplaySnapshotState::Unloaded => return Err(ReplayError::InvalidRecording),
        };

        let request_payload = request.as_string();
        let request_type = *request.command_type();
        let candidate_indices = snapshot
            .indices_by_request
            .get(&request_payload)
            .ok_or(ReplayError::RequestNotRecorded)?;
        let selected_index = match self.replay_mode {
            ReplayMode::RandomDemo => candidate_indices
                .iter()
                .copied()
                .filter(|&index| {
                    matches_request(&snapshot.entries[index], &request_payload, request_type)
                })
                .collect::<Vec<_>>()
                .choose(&mut rand::rng())
                .copied()
                .ok_or(ReplayError::CommandTypeMismatch)?,
            ReplayMode::OrderedByRequest => {
                let key = (request_payload.clone(), request_type);
                let start = snapshot
                    .next_by_request
                    .get(&key)
                    .copied()
                    .unwrap_or_default();
                let (position, index) = candidate_indices
                    .iter()
                    .enumerate()
                    .skip(start)
                    .find(|(_, &index)| {
                        matches_request(&snapshot.entries[index], &request_payload, request_type)
                    })
                    .map(|(position, &index)| (position, index))
                    .ok_or(if start == 0 {
                        ReplayError::CommandTypeMismatch
                    } else {
                        ReplayError::EndOfRequestStream
                    })?;
                snapshot
                    .next_by_request
                    .insert(key, position.saturating_add(1));
                index
            }
        };

        let entries = std::sync::Arc::clone(&snapshot.entries);
        let recorded_response = &entries[selected_index].response;
        if recorded_response.len() > MAX_ADAPTER_REPLY_BYTES {
            return Err(ReplayError::InvalidResponse);
        }
        check_recorded_adapter(recorded_response)?;
        Ok((selected_index, entries))
    }

    fn ensure_replay_snapshot(&mut self) {
        if !matches!(self.replay_snapshot, ReplaySnapshotState::Unloaded) {
            return;
        }

        self.replay_snapshot = match load_replay_snapshot(Path::new(&self.requests_path)) {
            Ok(snapshot) => ReplaySnapshotState::Loaded(snapshot),
            Err(error) => ReplaySnapshotState::Failed(error),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_FIXTURE: AtomicU64 = AtomicU64::new(0);

    fn fixture(entries: Value) -> (PathBuf, OBD) {
        let id = NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("obdium-legacy-replay-{}-{id}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let path = root.join("requests.json");
        fs::write(&path, serde_json::to_vec(&entries).unwrap()).unwrap();
        let mut obd = OBD::new();
        obd.requests_path = path.to_string_lossy().into_owned();
        (root, obd)
    }

    fn vin_frames(id: &str, value: u8) -> [String; 3] {
        let byte = format!(" {value:02X}");
        [
            format!("{id} 10 14 49 02 01{}", byte.repeat(3)),
            format!("{id} 21{}", byte.repeat(7)),
            format!("{id} 22{}", byte.repeat(7)),
        ]
    }

    fn vin_entry(response: &str) -> Value {
        json!({"request":"0902","request_type":"PIDCommand","response":response})
    }

    #[test]
    fn recorded_vin_compares_only_this_entry_and_keeps_each_source_private() {
        use crate::isotp::CanId::{Extended, Standard};
        use RecordedVinStatus::*;
        let a = vin_frames("7E8", b'A');
        let b = vin_frames("7EA", b'B');
        let c = vin_frames("7EF", b'A');
        let frames = (0..3)
            .flat_map(|i| [&a[i], &b[i], &c[i]])
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join("\r");
        let (root, mut core) = fixture(json!([
            {"request":"0101","request_type":"PIDCommand","response":"NO DATA"},
            vin_entry(&format!("0902\rSEARCHING...\r{frames}\r7EB 03 7F 09 22\r7EC 03 7F 09 78\r>")),
            vin_entry(&format!("{}\r{}", vin_frames("18DAF100", b'B').join("\r"), vin_frames("18DAF1FF", b'B').join("\r"))),
            vin_entry("NO DATA"), vin_entry(""), vin_entry("7E9 03 7F 09 78"),
        ]));
        assert!(matches!(
            core.next_ordered_vin_read(),
            Err(ReplayError::ReplayNotActive)
        ));
        core.start_ordered_replay_from(&root.join("requests.json"))
            .unwrap();
        let read = core.next_ordered_vin_read().unwrap();
        assert_eq!(read.entry, 2);
        let debug = format!("{read:?}");
        for sensitive in [
            "AAAAAAAAAAAAAAAAA",
            "BBBBBBBBBBBBBBBBB",
            "41 41 41",
            "66, 66, 66",
        ] {
            assert!(!debug.contains(sensitive));
        }
        let RecordedCanOutcome::Replies(rows) = read.outcome else {
            panic!()
        };
        assert_eq!(
            rows.iter().map(|r| (r.ecu, r.status)).collect::<Vec<_>>(),
            [
                (Standard(0x7E8), Group(1)),
                (Standard(0x7EA), Group(2)),
                (Standard(0x7EB), Negative(0x22)),
                (Standard(0x7EC), Pending),
                (Standard(0x7EF), Group(1))
            ]
        );
        let RecordedCanOutcome::Replies(rows) = core.next_ordered_vin_read().unwrap().outcome
        else {
            panic!()
        };
        assert_eq!(
            rows.iter().map(|r| (r.ecu, r.status)).collect::<Vec<_>>(),
            [
                (Extended(0x18DAF100), Group(1)),
                (Extended(0x18DAF1FF), Group(1))
            ]
        );
        assert!(matches!(
            core.next_ordered_vin_read().unwrap().outcome,
            RecordedCanOutcome::NoData
        ));
        assert!(matches!(
            core.next_ordered_vin_read().unwrap().outcome,
            RecordedCanOutcome::Empty
        ));
        assert!(
            matches!(core.next_ordered_vin_read().unwrap().outcome, RecordedCanOutcome::Replies(rows)
            if rows.len()==1 && rows[0].status==Pending)
        );
        assert!(matches!(
            core.next_ordered_vin_read(),
            Err(ReplayError::EndOfRequestStream)
        ));
        assert_eq!(core.next_ordered_readiness_read().unwrap().entry, 1);
        assert!(!core.is_connected());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn recorded_vin_rejects_an_entire_ambiguous_transaction_and_consumes_it_once() {
        let good = vin_frames("7E8", b'Z').join("\r");
        let bad = [
            good.replace("49 02 01", "41 02 01"),
            good.replace("49 02 01", "49 04 01"),
            good.replace("49 02 01", "49 02 02"),
            good.replace("10 14", "10 15"),
            good.replace(" 22 ", " 23 "),
            good.replace("7E8", "7E7"),
            good.replace("7E8", "18DAF200"),
            good.replace("7E8", "18 DA F1 10"),
            format!("{good}\r{}", vin_frames("7E9", b'I').join("\r")),
            format!("{good}\r7E8 03 7F 09 22"),
            format!("{good}\r18DAF110 03 7F 09 22"),
            format!("{good}\r7EA 03 7F 01 22"),
            format!("{good}\r7EA 10 14 49 02 01 41 41 41"),
        ];
        let mut entries = bad.iter().map(|s| vin_entry(s)).collect::<Vec<_>>();
        entries.push(json!({"request":"0902","response":good}));
        entries.push(vin_entry(&good));
        let (root, mut core) = fixture(Value::Array(entries));
        core.start_ordered_replay_from(&root.join("requests.json"))
            .unwrap();
        for index in 0..bad.len() {
            assert!(
                matches!(
                    core.next_ordered_vin_read(),
                    Err(ReplayError::InvalidResponse)
                ),
                "invalid transaction {index}"
            );
        }
        assert!(matches!(
            core.next_ordered_vin_read(),
            Err(ReplayError::CommandTypeMismatch)
        ));
        assert_eq!(core.next_ordered_vin_read().unwrap().entry, bad.len() + 2);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn recorded_vin_refuses_wrong_command_types_and_incomplete_recordings() {
        let (root, mut core) = fixture(
            json!([{"request":"0902","request_type":"ServiceQuery","response":"7E8 03 7F 09 78"}]),
        );
        let path = root.join("requests.json");
        core.start_ordered_replay_from(&path).unwrap();
        assert!(matches!(
            core.next_ordered_vin_read(),
            Err(ReplayError::CommandTypeMismatch)
        ));
        core.replay_requests(false);
        fs::write(&path, format!("{}\n{{\"req", vin_entry("7E8 03 7F 09 78"))).unwrap();
        assert!(
            core.start_ordered_replay_from(&path)
                .unwrap()
                .incomplete_final_entry
        );
        assert!(matches!(
            core.next_ordered_vin_read(),
            Err(ReplayError::InvalidRecording)
        ));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn recorded_mode01_sources_reject_mixed_widths_and_wrong_addresses_before_projection() {
        use crate::{isotp::CanId::Standard, live_data::LivePid::EngineSpeed};
        let (root, mut core) = fixture(json!([
            {"request":"010C","request_type":"PIDCommand","response":"7E8 04 41 0C 00 04\r18DAF110 03 7F 01 22"},
            {"request":"010C","request_type":"PIDCommand","response":"7E7 04 41 0C 00 00"},
            {"request":"010C","request_type":"PIDCommand","response":"18DA10F1 03 7F 01 78"},
            {"request":"010C","request_type":"PIDCommand","response":"7E8 04 41 0C 00 00\r7EF 03 7F 01 22"},
            {"request":"010C","request_type":"PIDCommand","response":"41 0C 00 04"}
        ]));
        core.start_ordered_replay_from(&root.join("requests.json"))
            .unwrap();
        for entry in 1..=3 {
            let result = core.next_ordered_live_read(EngineSpeed);
            assert!(
                matches!(result, Err(ReplayError::InvalidResponse)),
                "entry {entry}: {result:?}"
            );
        }
        let RecordedLiveOutcome::Replies(rows) =
            core.next_ordered_live_read(EngineSpeed).unwrap().outcome
        else {
            panic!("missing ECU evidence")
        };
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].source, Some(Standard(0x7E8)));
        assert_eq!(rows[1].source, Some(Standard(0x7EF)));
        assert!(
            matches!(&rows[0].value,RecordedLiveValue::Measurement(scalar) if scalar.value==0.0)
        );
        assert!(matches!(
            rows[1].value,
            RecordedLiveValue::Negative { code: 0x22 }
        ));
        let RecordedLiveOutcome::Replies(rows) =
            core.next_ordered_live_read(EngineSpeed).unwrap().outcome
        else {
            panic!("missing headerless evidence")
        };
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].source, None);
        assert!(
            matches!(&rows[0].value,RecordedLiveValue::Measurement(scalar) if scalar.value==1.0)
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn recorded_mode01_sources_also_guard_fuel_and_torque_compatibility_reads() {
        let (root, mut core) = replay_fixture(json!([
            {"request":"0106","response":"7E0 03 41 06 80"},
            {"request":"0163","response":"18DA11F1 04 41 63 00 04"},
            {"request":"0106","response":"7E8 03 41 06 80"},
            {"request":"0163","response":"18DAF111 04 41 63 00 04"}
        ]));
        for request in [b"0106", b"0163"] {
            let rejected = core.query(Command::new_pid(request));
            assert_eq!(rejected.replay_error(), Some(ReplayError::InvalidResponse));
            assert_eq!(rejected.get_payload(), None);
            assert!(rejected.responding_ecus.is_empty());
        }
        let fuel = core.query(Command::new_pid(b"0106"));
        assert_eq!(fuel.responding_ecus, ["7E8"]);
        assert_eq!(fuel.checked_pid_data::<1>(&[0x41, 0x06]), Ok([0x80]));
        let torque = core.query(Command::new_pid(b"0163"));
        assert_eq!(torque.responding_ecus, ["18DAF111"]);
        assert_eq!(torque.checked_pid_data::<2>(&[0x41, 0x63]), Ok([0, 4]));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn mixed_recorded_dtcs_preserve_valid_codes_zero_and_each_nrc_per_service() {
        use crate::{dtc_transaction::DtcService::*, isotp::CanId::Standard};
        let (root, mut core) = fixture(json!([
            {"request":"03","request_type":"ServiceQuery","response":"7E8 02 43 00\r7E9 03 7F 03 78\r7EA 04 43 01 03 00\r7EB 03 7F 03 22"},
            {"request":"07","request_type":"ServiceQuery","response":"7EA 03 7F 07 22\r7EB 03 7F 07 78"},
            {"request":"0A","request_type":"ServiceQuery","response":"7E9 03 7F 0A 31\r7E8 02 4A 00"},
            {"request":"03","request_type":"ServiceQuery","response":"7E9 02 43 00"}
        ]));
        core.start_ordered_replay_from(&root.join("requests.json"))
            .unwrap();
        let nrc = |id, code| RecordedNrc {
            ecu: Standard(id),
            code,
        };
        let read = core.next_ordered_dtc_read(Confirmed).unwrap();
        let RecordedCanOutcome::Mixed { replies, negatives } = read.outcome else {
            panic!("missing replies")
        };
        assert_eq!(read.entry, 1);
        assert_eq!(replies.len(), 2);
        assert_eq!(replies[0].ecu, Standard(0x7E8));
        assert!(replies[0].codes.is_empty());
        assert_eq!(replies[1].ecu, Standard(0x7EA));
        assert_eq!(replies[1].codes.len(), 1);
        assert_eq!(replies[1].codes[0].code, "P0300");
        assert_eq!(negatives, [nrc(0x7E9, 0x78), nrc(0x7EB, 0x22)]);
        let read = core.next_ordered_dtc_read(Permanent).unwrap();
        assert_eq!(read.entry, 3);
        assert!(
            matches!(read.outcome, RecordedCanOutcome::Mixed { replies,negatives } if
            replies.len()==1 && replies[0].ecu==Standard(0x7E8) && replies[0].codes.is_empty() && negatives==[nrc(0x7E9,0x31)])
        );
        let read = core.next_ordered_dtc_read(Pending).unwrap();
        assert_eq!(read.entry, 2);
        assert!(
            matches!(read.outcome, RecordedCanOutcome::Mixed { replies,negatives } if replies.is_empty() && negatives==[nrc(0x7EA,0x22),nrc(0x7EB,0x78)])
        );
        let next = core.next_ordered_dtc_read(Confirmed).unwrap();
        assert_eq!(next.entry, 4);
        assert!(
            matches!(next.outcome,RecordedCanOutcome::Replies(rows) if rows.len()==1 && rows[0].ecu==Standard(0x7E9) && rows[0].codes.is_empty())
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn mixed_recorded_readiness_keeps_the_responding_ecu_and_both_nrcs() {
        use crate::{isotp::CanId::Extended, pid_support::EcuSource};
        let (root, mut core) = fixture(json!([
            {"request":"0101","request_type":"PIDCommand","response":"18DAF110 03 7F 01 22\r18DAF111 06 41 01 82 01 01 00\r18DAF112 03 7F 01 78"},
            {"request":"0101","request_type":"PIDCommand","response":"18DAF112 06 41 01 00 01 01 00"}
        ]));
        core.start_ordered_replay_from(&root.join("requests.json"))
            .unwrap();
        let read = core.next_ordered_readiness_read().unwrap();
        let RecordedCanOutcome::Mixed { replies, negatives } = read.outcome else {
            panic!("missing replies")
        };
        assert_eq!(replies.len(), 1);
        assert_eq!(replies[0].source, EcuSource::Can29(0x18DA_F111));
        assert!(replies[0].mil_on);
        assert_eq!(replies[0].reported_dtc_count, 2);
        assert_eq!(
            negatives,
            [
                RecordedNrc {
                    ecu: Extended(0x18DA_F110),
                    code: 0x22
                },
                RecordedNrc {
                    ecu: Extended(0x18DA_F112),
                    code: 0x78
                },
            ]
        );
        let next = core.next_ordered_readiness_read().unwrap();
        assert_eq!(next.entry, 2);
        assert!(
            matches!(next.outcome,RecordedCanOutcome::Replies(rows) if rows.len()==1 && rows[0].source==EcuSource::Can29(0x18DA_F112) && !rows[0].mil_on && rows[0].reported_dtc_count==0)
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn recorded_dtc_refusal_cannot_hide_a_later_invalid_reply_or_change_the_stream() {
        use crate::dtc_transaction::DtcService::Confirmed;
        let (root, mut core) = fixture(json!([
            {"request":"03","request_type":"ServiceQuery","response":"7E8 03 7F 03 22\r7E9 02 47 00"},
            {"request":"03","request_type":"ServiceQuery","response":"7E8 03 7F 03 78\r7E9 02 43 01"},
            {"request":"03","request_type":"ServiceQuery","response":"7E8 02 43 00\r18DAF110 02 43 00"},
            {"request":"03","request_type":"ServiceQuery","response":"7E7 02 43 00"},
            {"request":"03","request_type":"ServiceQuery","response":"7E8 02 43 00\r7E8 03 7F 03 78"},
            {"request":"03","request_type":"ServiceQuery","response":"7E9 02 43 00"}
        ]));
        core.start_ordered_replay_from(&root.join("requests.json"))
            .unwrap();
        for entry in 1..=5 {
            let result = core.next_ordered_dtc_read(Confirmed);
            assert!(
                matches!(result, Err(ReplayError::InvalidResponse)),
                "entry {entry}: {result:?}"
            );
        }
        let last = core.next_ordered_dtc_read(Confirmed).unwrap();
        assert_eq!(last.entry, 6);
        assert!(
            matches!(last.outcome, RecordedCanOutcome::Replies(rows) if rows.len()==1 && rows[0].codes.is_empty())
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn recorded_readiness_refusal_cannot_hide_a_wrong_pid_or_unknown_source() {
        let (root, mut core) = fixture(json!([
            {"request":"0101","request_type":"PIDCommand","response":"7E8 03 7F 01 78\r7E9 06 41 02 00 01 01 00"},
            {"request":"0101","request_type":"PIDCommand","response":"7E8 03 7F 01 22\r7E9 03 7F 03 22"},
            {"request":"0101","request_type":"PIDCommand","response":"18DAF110 03 7F 01 22\r18DA1011 06 41 01 00 01 01 00"},
            {"request":"0101","request_type":"PIDCommand","response":"7E8 06 41 01 00 01 01 00\r18DAF110 03 7F 01 22"},
            {"request":"0101","request_type":"PIDCommand","response":"NO DATA"}
        ]));
        core.start_ordered_replay_from(&root.join("requests.json"))
            .unwrap();
        for entry in 1..=4 {
            let result = core.next_ordered_readiness_read();
            assert!(
                matches!(result, Err(ReplayError::InvalidResponse)),
                "entry {entry}: {result:?}"
            );
        }
        let last = core.next_ordered_readiness_read().unwrap();
        assert_eq!(last.entry, 5);
        assert!(matches!(last.outcome, RecordedCanOutcome::NoData));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn recorded_readiness_consumes_only_validated_pid01_observations() {
        use crate::isotp::CanId;
        use RecordedCanOutcome::*;
        let (root, mut core) = fixture(json!([
            {"request":"0101","request_type":"PIDCommand","response":"0101\r7E8 06 41 01 82 01 01 00\r7E9 06 41 01 00 11 00 00\r>"},
            {"request":"0101","request_type":"PIDCommand","response":"7E8 03 7F 01 22"},
            {"request":"0101","request_type":"PIDCommand","response":"NO DATA"},
            {"request":"0101","request_type":"PIDCommand","response":""},
            {"request":"0101","request_type":"PIDCommand","response":"7E8 06 41 02 82 01 01 00"},
            {"request":"0101","request_type":"PIDCommand","response":"7E8 06 41 01 82 01 01 00\r7E9 06 41 01"},
            {"request":"0101","request_type":"ServiceQuery","response":"NO DATA"},
            {"request":"0101","response":"NO DATA"},
            {"request":"0101","request_type":"PIDCommand","response":"BUFFER FULL"}
        ]));
        core.start_ordered_replay_from(&root.join("requests.json"))
            .unwrap();
        let first = core.next_ordered_readiness_read().unwrap();
        assert_eq!(first.entry, 1);
        assert!(
            matches!(first.outcome, Replies(rows) if rows.len()==2 && rows[0].source != rows[1].source)
        );
        assert!(matches!(
            core.next_ordered_readiness_read().unwrap().outcome,
            Negative {
                ecu: CanId::Standard(0x7E8),
                code: 0x22
            }
        ));
        assert!(matches!(
            core.next_ordered_readiness_read().unwrap().outcome,
            NoData
        ));
        assert!(matches!(
            core.next_ordered_readiness_read().unwrap().outcome,
            Empty
        ));
        for _ in 0..2 {
            assert!(matches!(
                core.next_ordered_readiness_read(),
                Err(ReplayError::InvalidResponse)
            ));
        }
        assert!(matches!(
            core.next_ordered_readiness_read(),
            Err(ReplayError::CommandTypeMismatch)
        ));
        assert!(matches!(
            core.next_ordered_readiness_read(),
            Err(ReplayError::AdapterFailure(_))
        ));
        assert!(matches!(
            core.next_ordered_readiness_read(),
            Err(ReplayError::EndOfRequestStream)
        ));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn ordered_dtc_reads_keep_service_source_and_failure_states_distinct() {
        use crate::{dtc_transaction::DtcService::*, isotp::CanId};
        use RecordedCanOutcome::*;
        let (root, mut core) = fixture(json!([
            {"request":"03","request_type":"ServiceQuery","response":"03\r7E8 04 43 01 01 33\r7E9 02 43 00\r>"},
            {"request":"07","request_type":"ServiceQuery","response":"7E8 03 7F 07 22"},
            {"request":"0A","request_type":"ServiceQuery","response":"7E8 04 4A 01 03 00"},
            {"request":"03","request_type":"ServiceQuery","response":"NO DATA"},
            {"request":"03","request_type":"ServiceQuery","response":""},
            {"request":"03","request_type":"ServiceQuery","response":"7E8 02 47 00"},
            {"request":"03","request_type":"ServiceQuery","response":"7E8 02 43 00\r7E9 04 43 01"},
            {"request":"03","request_type":"ServiceQuery","response":"7E8 02 43 00>>"},
            {"request":"03","response":"7E8 02 43 00"},
            {"request":"03","request_type":"ServiceQuery","response":"BUFFER FULL"},
            {"request":"03","request_type":"ServiceQuery","response":"7E8 02 43 00"}
        ]));
        assert!(matches!(
            core.next_ordered_dtc_read(Confirmed),
            Err(ReplayError::ReplayNotActive)
        ));
        core.start_ordered_replay_from(&root.join("requests.json"))
            .unwrap();
        let permanent = core.next_ordered_dtc_read(Permanent).unwrap();
        assert_eq!(permanent.entry, 3);
        assert!(matches!(permanent.outcome, Replies(rows) if rows[0].codes[0].code == "P0300"));
        let first = core.next_ordered_dtc_read(Confirmed).unwrap();
        assert_eq!(first.entry, 1);
        let Replies(rows) = first.outcome else {
            panic!("expected ECU responses")
        };
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].ecu, CanId::Standard(0x7E8));
        assert_eq!(rows[0].codes[0].code, "P0133");
        assert_eq!(rows[1].ecu, CanId::Standard(0x7E9));
        assert!(rows[1].codes.is_empty());
        assert!(matches!(
            core.next_ordered_dtc_read(Pending).unwrap().outcome,
            Negative {
                ecu: CanId::Standard(0x7E8),
                code: 0x22
            }
        ));
        assert!(matches!(
            core.next_ordered_dtc_read(Confirmed).unwrap().outcome,
            NoData
        ));
        assert!(matches!(
            core.next_ordered_dtc_read(Confirmed).unwrap().outcome,
            Empty
        ));
        for _ in 0..3 {
            assert!(matches!(
                core.next_ordered_dtc_read(Confirmed),
                Err(ReplayError::InvalidResponse)
            ));
        }
        assert!(matches!(
            core.next_ordered_dtc_read(Confirmed),
            Err(ReplayError::CommandTypeMismatch)
        ));
        assert!(matches!(
            core.next_ordered_dtc_read(Confirmed),
            Err(ReplayError::AdapterFailure(
                crate::AdapterFailureKind::BufferFull
            ))
        ));
        assert_eq!(core.next_ordered_dtc_read(Confirmed).unwrap().entry, 11);
        assert!(matches!(
            core.next_ordered_dtc_read(Confirmed),
            Err(ReplayError::EndOfRequestStream)
        ));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn can29_recordings_do_not_infer_split_headers_without_a_probe() {
        use crate::{dtc_transaction::DtcService, live_data::LivePid};
        let (root, mut core) = fixture(json!([
            {"request":"0101","request_type":"PIDCommand","response":"18 DA F1 10 06 41 01 00 01 01 00"},
            {"request":"03","request_type":"ServiceQuery","response":"18 DA F1 10 02 43 00"},
            {"request":"010C","request_type":"PIDCommand","response":"18 DA F1 10 04 41 0C 0F A0"},
            {"request":"03","request_type":"ServiceQuery","response":"18DAF110 02 43 00"}
        ]));
        core.start_ordered_replay_from(&root.join("requests.json"))
            .unwrap();
        assert!(matches!(
            core.next_ordered_readiness_read(),
            Err(ReplayError::InvalidResponse)
        ));
        assert!(matches!(
            core.next_ordered_dtc_read(DtcService::Confirmed),
            Err(ReplayError::InvalidResponse)
        ));
        assert!(matches!(
            core.next_ordered_live_read(LivePid::EngineSpeed),
            Err(ReplayError::InvalidResponse)
        ));
        let valid = core.next_ordered_dtc_read(DtcService::Confirmed).unwrap();
        assert!(
            matches!(valid.outcome, RecordedCanOutcome::Replies(rows) if rows.len() == 1 && rows[0].codes.is_empty())
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn legacy_pid_record_is_decoded_by_the_requested_type() {
        let (root, mut obd) = fixture(json!([
            {"request":"010C","response":"7E8 04 41 0C 1A F8\r"},
            {"request":"010C","request_type":"ATCommand","response":"wrong type"}
        ]));
        obd.replay_requests(true);
        let response = obd
            .get_recorded_response(&Command::new_pid(b"010C"))
            .expect("legacy PID record replays");
        assert_eq!(
            response.checked_pid_data::<2>(&[0x41, 0x0C]),
            Ok([0x1A, 0xF8])
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn enabling_replay_never_rewrites_or_creates_the_recording() {
        let (root, mut obd) = fixture(json!([{"request":"ATI","played":true}]));
        let path = root.join("requests.json");
        let before = fs::read(&path).unwrap();
        obd.replay_requests(true);
        assert_eq!(fs::read(&path).unwrap(), before);
        fs::remove_file(&path).unwrap();
        obd.replay_requests(true);
        assert!(!path.exists());
        assert_eq!(
            obd.get_recorded_response(&Command::new_at(b"ATI"))
                .unwrap_err(),
            ReplayError::RecordingIo(ErrorKind::NotFound)
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn replay_cannot_enable_recording_or_replace_the_source() {
        let (root, mut obd) = fixture(json!([
            {"request":"010C","response":"7E8 04 41 0C 1A F8\r"}
        ]));
        let original = root.join("requests.json");
        let before = fs::read(&original).unwrap();
        let other = root.join("other.json");
        obd.replay_requests(true);
        obd.record_requests(true, other.to_string_lossy().into_owned());

        assert!(!obd.record_requests);
        assert!(!other.exists());
        assert_eq!(fs::read(&original).unwrap(), before);
        assert_eq!(
            obd.get_recorded_response(&Command::new_pid(b"010C"))
                .unwrap()
                .checked_pid_data::<2>(&[0x41, 0x0C]),
            Ok([0x1A, 0xF8])
        );
        obd.replay_requests(false);
        obd.record_requests(true, other.to_string_lossy().into_owned());
        assert!(obd.record_requests);
        assert!(other.is_file());
        obd.record_requests(false, String::new());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn invalid_recording_is_read_only_and_returns_no_data() {
        let (root, mut obd) = fixture(json!([]));
        let path = root.join("requests.json");
        let invalid = b"[{\"request\":\"010C\"";
        fs::write(&path, invalid).unwrap();
        obd.replay_requests(true);
        assert_eq!(
            obd.get_recorded_response(&Command::new_pid(b"010C"))
                .unwrap_err(),
            ReplayError::InvalidRecording
        );
        assert_eq!(fs::read(&path).unwrap(), invalid);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn oversized_recording_is_not_loaded_or_modified() {
        let (root, mut obd) = fixture(json!([]));
        let path = root.join("requests.json");
        fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_len(MAX_REPLAY_BYTES + 1)
            .unwrap();
        obd.replay_requests(true);
        assert!(matches!(
            obd.get_recorded_response(&Command::new_at(b"ATI")),
            Err(ReplayError::RecordingTooLarge)
        ));
        assert_eq!(fs::metadata(&path).unwrap().len(), MAX_REPLAY_BYTES + 1);
        fs::remove_dir_all(root).unwrap();
    }

    fn recording_obd(root: &std::path::Path) -> OBD {
        let mut obd = OBD::new();
        obd.record_requests(
            true,
            root.join("requests.json").to_string_lossy().into_owned(),
        );
        assert!(obd.record_requests);
        obd
    }

    fn atz() -> (Command, Response) {
        (
            Command::new_at(b"ATZ"),
            Response::new("ELM327 v1.5\r".into(), "ELM327 v1.5".into()),
        )
    }

    #[test]
    fn recording_appends_entries_in_order() {
        let (root, _) = fixture(json!([]));
        let path = root.join("requests.json");
        fs::write(&path, "").unwrap();
        let mut obd = recording_obd(&root);
        let (command, response) = atz();
        obd.save_request(&command, &response);
        obd.save_request(&Command::new_at(b"ATE0"), &response);

        let entries = parse_recording(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0]["request"], "ATZ");
        assert_eq!(entries[1]["request"], "ATE0");
        assert!(obd.record_requests);
        assert!(!root.join("requests.json.tmp").exists());
        let text = String::from_utf8(fs::read(&path).unwrap()).unwrap();
        assert_eq!(text.lines().count(), 2, "one JSON object per line: {text}");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn appending_keeps_earlier_bytes_and_grows_by_one_line() {
        let (root, _) = fixture(json!([]));
        let path = root.join("requests.json");
        fs::write(&path, "").unwrap();
        let mut obd = recording_obd(&root);
        let (command, response) = atz();
        obd.save_request(&command, &response);
        let first = fs::read(&path).unwrap();
        obd.save_request(&command, &response);
        let second = fs::read(&path).unwrap();
        assert_eq!(&second[..first.len()], first.as_slice());
        assert_eq!(second.len(), first.len() * 2);
        assert_eq!(
            obd.recording_state.as_ref().map(|s| s.len),
            Some(second.len() as u64)
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn legacy_array_recording_is_converted_once_then_appended() {
        let (root, _) = fixture(json!([{"request":"ATI","response":"ELM327"}]));
        let path = root.join("requests.json");
        let mut obd = recording_obd(&root);
        let (command, response) = atz();
        obd.save_request(&command, &response);
        obd.save_request(&command, &response);

        let text = String::from_utf8(fs::read(&path).unwrap()).unwrap();
        assert!(!text.trim_start().starts_with('['));
        let entries = parse_recording(text.as_bytes()).unwrap();
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0]["request"], "ATI");
        assert_eq!(entries[2]["request"], "ATZ");
        assert!(!root.join("requests.json.tmp").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn legacy_array_is_backed_up_byte_for_byte_before_conversion() {
        let (root, _) = fixture(json!([{"request":"ATI","response":"ELM327"}]));
        let path = root.join("requests.json");
        let original = fs::read(&path).unwrap();
        let mut obd = recording_obd(&root);
        let (command, response) = atz();
        obd.save_request(&command, &response);

        let backup = root.join("requests.json.legacy-array.json");
        assert_eq!(fs::read(&backup).unwrap(), original);
        // Older versions can still read the backup as a JSON array.
        let legacy: Vec<Value> = serde_json::from_slice(&fs::read(&backup).unwrap()).unwrap();
        assert_eq!(legacy.len(), 1);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn same_length_replacement_is_detected_and_no_entry_is_lost() {
        let (root, _) = fixture(json!([]));
        let path = root.join("requests.json");
        fs::write(&path, "").unwrap();
        let mut obd = recording_obd(&root);
        let (command, response) = atz();
        obd.save_request(&command, &response);
        let recorded = fs::read(&path).unwrap();

        // Replace the file by rename with different content of equal length.
        let mut replacement = recorded.clone();
        let position = replacement.windows(3).position(|w| w == b"ATZ").unwrap();
        replacement[position..position + 3].copy_from_slice(b"ATI");
        let staged = root.join("staged");
        fs::write(&staged, &replacement).unwrap();
        fs::rename(&staged, &path).unwrap();
        assert_eq!(fs::metadata(&path).unwrap().len(), recorded.len() as u64);

        obd.save_request(&Command::new_at(b"ATE0"), &response);
        let entries = parse_recording(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0]["request"], "ATI");
        assert_eq!(entries[1]["request"], "ATE0");
        assert!(obd.record_requests);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn same_length_conversion_on_first_save_keeps_the_new_entry() {
        let (root, _) = fixture(json!([]));
        let path = root.join("requests.json");
        // No final newline plus one redundant space: normalising it produces
        // a file of exactly the same length but a different inode.
        let original = b"{\"request\":\"ATI\", \"response\":\"x\"}";
        fs::write(&path, original).unwrap();
        let mut obd = recording_obd(&root);
        let (command, response) = atz();
        obd.save_request(&command, &response);

        let entries = parse_recording(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(
            entries.len(),
            2,
            "new entry must reach the file at the path"
        );
        assert_eq!(entries[0]["request"], "ATI");
        assert_eq!(entries[1]["request"], "ATZ");
        assert!(obd.record_requests);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn quota_stops_recording_without_changing_the_file() {
        let (root, _) = fixture(json!([]));
        let path = root.join("requests.json");
        let near_limit = vec![b' '; MAX_REPLAY_BYTES as usize - 10];
        let mut content = b"{}".to_vec();
        content.extend_from_slice(&near_limit[2..]);
        content.push(b'\n');
        fs::write(&path, &content).unwrap();
        let mut obd = recording_obd(&root);
        let (command, response) = atz();
        obd.save_request(&command, &response);
        assert!(!obd.record_requests);
        assert_eq!(fs::read(&path).unwrap(), content);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn invalid_json_lines_entry_is_preserved_and_recording_stops() {
        let (root, _) = fixture(json!([]));
        let path = root.join("requests.json");
        // A corrupted line that is followed by others is not an interrupted
        // append: the recording must be left exactly as it is.
        let corrupted = b"{\"request\":\"ATI\",\"response\":\"x\"}\n{\"request\":\n{\"request\":\"ATZ\",\"response\":\"y\"}\n";
        fs::write(&path, corrupted).unwrap();
        let mut obd = recording_obd(&root);
        let (command, response) = atz();
        obd.save_request(&command, &response);
        assert_eq!(fs::read(&path).unwrap(), corrupted);
        assert!(!obd.record_requests);
        assert!(obd.take_recording_interruption());
        assert!(!obd.take_recording_interruption());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn torn_final_line_is_backed_up_trimmed_and_recording_continues() {
        let (root, _) = fixture(json!([]));
        let path = root.join("requests.json");
        let torn = b"{\"request\":\"ATI\",\"response\":\"x\"}\n{\"request\":\"01";
        fs::write(&path, torn).unwrap();
        let mut obd = recording_obd(&root);
        let (command, response) = atz();
        obd.save_request(&command, &response);

        assert_eq!(
            fs::read(root.join("requests.json.torn.json")).unwrap(),
            torn
        );
        let entries = parse_recording(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0]["request"], "ATI");
        assert_eq!(entries[1]["request"], "ATZ");
        assert!(obd.record_requests);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn replay_ignores_only_a_torn_final_line() {
        let (root, mut obd) = fixture(json!([]));
        fs::write(
            root.join("requests.json"),
            "{\"request\":\"ATI\",\"request_type\":\"ATCommand\",\"response\":\"ELM327\"}\n{\"requ",
        )
        .unwrap();
        obd.replay_requests(true);
        let response = obd
            .get_recorded_response(&Command::new_at(b"ATI"))
            .expect("the valid JSON Lines prefix is replayable");
        assert_eq!(response.raw_response.as_deref(), Some("ELM327"));
        fs::remove_dir_all(root).unwrap();
    }

    /// Accepts `accept` bytes, then fails every write; records truncation.
    struct FailingSink {
        written: Vec<u8>,
        accept: usize,
        fail_truncate: bool,
    }

    impl Write for FailingSink {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            if self.accept == 0 {
                return Err(std::io::Error::other("disk full"));
            }
            let n = buf.len().min(self.accept);
            self.accept -= n;
            self.written.extend_from_slice(&buf[..n]);
            Ok(n)
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl RecordingSink for FailingSink {
        fn truncate_to(&mut self, len: u64) -> std::io::Result<()> {
            if self.fail_truncate {
                return Err(std::io::Error::other("read-only"));
            }
            self.written.truncate(len as usize);
            Ok(())
        }
    }

    #[test]
    fn partial_write_is_truncated_back_to_the_last_valid_entry() {
        let valid = b"{\"request\":\"ATI\"}\n".to_vec();
        let mut sink = FailingSink {
            written: valid.clone(),
            accept: 5,
            fail_truncate: false,
        };
        let error =
            append_line(&mut sink, b"{\"request\":\"ATZ\"}\n", valid.len() as u64).unwrap_err();
        assert!(error.contains("disk full") && error.contains("partial entry removed"));
        assert_eq!(sink.written, valid);
    }

    #[test]
    fn failed_truncation_after_partial_write_is_reported() {
        let mut sink = FailingSink {
            written: Vec::new(),
            accept: 3,
            fail_truncate: true,
        };
        let error = append_line(&mut sink, b"{\"request\":\"ATZ\"}\n", 0).unwrap_err();
        assert!(error.contains("partial entry could not be removed: read-only"));
    }

    #[test]
    fn in_place_corruption_with_same_length_and_mtime_is_detected_by_tail() {
        let (root, _) = fixture(json!([]));
        let path = root.join("requests.json");
        fs::write(&path, "").unwrap();
        let mut obd = recording_obd(&root);
        let (command, response) = atz();
        obd.save_request(&command, &response);

        // Same inode, same length, same modification time: only the content
        // differs, as a platform with coarse timestamps could observe. The
        // writer must revalidate instead of appending to unvalidated content.
        let len = fs::metadata(&path).unwrap().len() as usize;
        let before = fs::metadata(&path).unwrap().modified().unwrap();
        let mut corrupted = vec![b'#'; len - 1];
        corrupted.push(b'\n');
        let file = fs::OpenOptions::new().write(true).open(&path).unwrap();
        (&file).write_all(&corrupted).unwrap();
        file.set_modified(before).unwrap();
        drop(file);
        assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), before);

        obd.save_request(&Command::new_at(b"ATE0"), &response);
        assert_eq!(fs::read(&path).unwrap(), corrupted);
        assert!(!obd.record_requests);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn replay_reads_json_lines_recordings() {
        let (root, mut obd) = fixture(json!([]));
        fs::write(
            root.join("requests.json"),
            "{\"request\":\"010C\",\"request_type\":\"PIDCommand\",\"response\":\"7E8 04 41 0C 1A F8\\r\"}\n",
        )
        .unwrap();
        obd.replay_requests(true);
        let response = obd
            .get_recorded_response(&Command::new_pid(b"010C"))
            .expect("the JSON Lines record is replayable");
        assert_eq!(
            response.checked_pid_data::<2>(&[0x41, 0x0C]),
            Ok([0x1A, 0xF8])
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn corrupted_recording_is_preserved_and_recording_stops() {
        let (root, _) = fixture(json!([]));
        let path = root.join("requests.json");
        let corrupted = b"[{\"request\":\"010C\"";
        fs::write(&path, corrupted).unwrap();
        let mut obd = recording_obd(&root);
        let (command, response) = atz();
        obd.save_request(&command, &response);

        assert_eq!(fs::read(&path).unwrap(), corrupted);
        assert!(!obd.record_requests);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn oversized_recording_is_preserved_and_recording_stops() {
        let (root, _) = fixture(json!([]));
        let path = root.join("requests.json");
        fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_len(MAX_REPLAY_BYTES + 1)
            .unwrap();
        let mut obd = recording_obd(&root);
        let (command, response) = atz();
        obd.save_request(&command, &response);

        assert_eq!(fs::metadata(&path).unwrap().len(), MAX_REPLAY_BYTES + 1);
        assert!(!obd.record_requests);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn unreadable_or_vanished_recording_path_never_panics() {
        let (root, _) = fixture(json!([]));
        let mut obd = recording_obd(&root);
        // A directory in place of the recording file cannot be read or replaced.
        let path = root.join("requests.json");
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        let (command, response) = atz();
        obd.save_request(&command, &response);
        assert!(!obd.record_requests);
        assert!(path.is_dir());

        // A recording deleted while enabled is recreated rather than panicking.
        // Recording is re-enabled through the public API so the destination
        // lock is held, as in production.
        fs::remove_dir(&path).unwrap();
        obd.record_requests(true, path.to_string_lossy().into_owned());
        fs::remove_file(&path).unwrap();
        obd.save_request(&command, &response);
        assert!(obd.record_requests);
        let entries = parse_recording(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(entries.len(), 1);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn second_writer_on_the_same_destination_is_refused_until_release() {
        let (root, _) = fixture(json!([]));
        let path = root.join("requests.json").to_string_lossy().into_owned();
        let mut first = recording_obd(&root);
        let mut second = OBD::new();
        second.record_requests(true, path.clone());
        assert!(!second.is_recording());

        let (command, response) = atz();
        first.save_request(&command, &response);
        second.save_request(&command, &response);
        assert_eq!(parse_recording(&fs::read(&path).unwrap()).unwrap().len(), 1);

        first.record_requests(false, String::new());
        second.record_requests(true, path.clone());
        assert!(second.is_recording());
        second.save_request(&command, &response);
        assert_eq!(parse_recording(&fs::read(&path).unwrap()).unwrap().len(), 2);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn recording_lock_is_per_destination() {
        let (root, _) = fixture(json!([]));
        let mut first = recording_obd(&root);
        let mut other = OBD::new();
        other.record_requests(true, root.join("other.json").to_string_lossy().into_owned());
        assert!(first.is_recording() && other.is_recording());
        let (command, response) = atz();
        first.save_request(&command, &response);
        other.save_request(&command, &response);
        assert!(first.is_recording() && other.is_recording());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn stopping_or_replaying_releases_the_lock() {
        let (root, _) = fixture(json!([]));
        let path = root.join("requests.json").to_string_lossy().into_owned();
        let mut obd = recording_obd(&root);
        obd.replay_requests(true);
        assert!(!obd.is_recording());
        let mut next = OBD::new();
        next.record_requests(true, path);
        assert!(next.is_recording());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn save_without_the_lock_never_writes() {
        let (root, mut obd) = fixture(json!([]));
        let before = fs::read(root.join("requests.json")).unwrap();
        obd.record_requests = true;
        let (command, response) = atz();
        obd.save_request(&command, &response);
        assert!(!obd.record_requests);
        assert_eq!(fs::read(root.join("requests.json")).unwrap(), before);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn temporaries_are_unique_exclusive_and_never_reuse_a_leftover() {
        let (root, _) = fixture(json!([]));
        let path = root.join("requests.json").to_string_lossy().into_owned();
        // A legacy fixed-name temporary left by an older version is ignored.
        fs::write(format!("{path}.tmp"), b"leftover").unwrap();
        let (first, _a) = create_temporary(&path).unwrap();
        let (second, _b) = create_temporary(&path).unwrap();
        assert_ne!(first, second);
        assert_eq!(fs::read(format!("{path}.tmp")).unwrap(), b"leftover");

        write_atomically(&path, b"{}\n").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"{}\n");
        drop((_a, _b));
        let leftovers: Vec<_> = fs::read_dir(&root)
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.contains(".tmp-"))
            .collect();
        // Only the two reserved above remain; write_atomically left nothing.
        assert_eq!(leftovers.len(), 2, "{leftovers:?}");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn failed_atomic_write_removes_its_temporary_and_keeps_the_target() {
        let (root, _) = fixture(json!([]));
        let target = root.join("target-dir");
        fs::create_dir(&target).unwrap();
        fs::write(target.join("keep"), b"x").unwrap();
        let target = target.to_string_lossy().into_owned();
        // Renaming a file over a non-empty directory fails on every platform.
        assert!(write_atomically(&target, b"data").is_err());
        assert!(fs::read_dir(&root)
            .unwrap()
            .filter_map(Result::ok)
            .all(|entry| !entry.file_name().to_string_lossy().contains(".tmp-")));
        assert_eq!(fs::read(format!("{target}/keep")).unwrap(), b"x");
        fs::remove_dir_all(root).unwrap();
    }

    /// Reader contract for other consumers (#128 summaries, #133 replay):
    /// every format the writer can leave behind parses with one reader.
    #[test]
    fn shared_reader_accepts_every_format_the_writer_produces() {
        let entry = r#"{"request":"ATZ","request_type":"ATCommand","response":"ELM327"}"#;
        assert!(parse_recording(b"").unwrap().is_empty());
        assert!(parse_recording(b"[]").unwrap().is_empty());
        assert_eq!(
            parse_recording(format!("[{entry}]").as_bytes())
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            parse_recording(format!("{entry}\n{entry}\n").as_bytes())
                .unwrap()
                .len(),
            2
        );
        assert_eq!(
            parse_recording(format!("{entry}\n{{\"request\":").as_bytes())
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn public_readers_enforce_the_inclusive_recording_limit_before_decoding() {
        for prefix in [b"[{}]".as_slice(), b"{}\n", b""] {
            let mut input = prefix.to_vec();
            input.resize(MAX_RECORDING_BYTES as usize, b' ');
            let expected = usize::from(!prefix.is_empty());
            let read = parse_recording_with_status(&input).unwrap();
            assert_eq!(read.entries().len(), expected);
            assert!(!read.has_incomplete_final_entry());
            assert_eq!(parse_recording(&input).unwrap().len(), expected);

            input.push(b' ');
            let message = format!("recording exceeds {MAX_RECORDING_BYTES} bytes");
            assert_eq!(
                parse_recording(&input).err().as_deref(),
                Some(message.as_str())
            );
            assert_eq!(
                parse_recording_with_status(&input).err().as_deref(),
                Some(message.as_str())
            );
            input[0] = 0xff;
            assert_eq!(
                parse_recording(&input).err().as_deref(),
                Some(message.as_str())
            );
        }
    }

    #[test]
    fn shared_reader_reports_when_it_skips_a_torn_final_entry() {
        let valid = r#"{"request":"ATZ","request_type":"ATCommand","response":"ELM327"}"#;
        let torn = format!("{valid}\n{{\"request\":");
        let parsed = parse_recording_with_status(torn.as_bytes()).unwrap();
        assert_eq!(parsed.entries().len(), 1);
        assert!(parsed.has_incomplete_final_entry());

        for complete in [format!("{valid}\n"), format!("[{valid}]")] {
            let parsed = parse_recording_with_status(complete.as_bytes()).unwrap();
            assert!(!parsed.has_incomplete_final_entry());
        }
    }

    #[test]
    fn legacy_arrays_with_non_object_entries_are_rejected_without_rewriting() {
        let invalid = b"[1]";
        assert!(parse_recording(invalid).is_err());

        let (root, _) = fixture(json!([]));
        let path = root.join("requests.json");
        fs::write(&path, invalid).unwrap();
        let mut obd = recording_obd(&root);
        let (command, response) = atz();
        obd.save_request(&command, &response);

        assert!(!obd.is_recording());
        assert_eq!(fs::read(&path).unwrap(), invalid);
        assert!(!root.join("requests.json.legacy-array.json").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn only_a_truncated_json_prefix_after_a_valid_entry_is_recovered() {
        let valid_entry = r#"{"request":"ATZ","request_type":"ATCommand","response":"ELM327"}"#;
        assert_eq!(
            parse_recording(format!("{valid_entry}\n{{\"request\":").as_bytes())
                .unwrap()
                .len(),
            1
        );

        for invalid in [
            b"{}\n[]".as_slice(),
            b"{}\nnull".as_slice(),
            b"{}\nnot json".as_slice(),
            b"{}\n{\"request\":}".as_slice(),
            b"{\"request\":".as_slice(),
        ] {
            assert!(parse_recording(invalid).is_err(), "accepted {invalid:?}");
        }
    }

    #[test]
    fn backup_comparison_reads_at_most_one_byte_past_expected_length() {
        struct EndlessReader<'a>(&'a Cell<usize>);

        impl Read for EndlessReader<'_> {
            fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
                self.0.set(self.0.get() + buffer.len());
                buffer.fill(b'x');
                Ok(buffer.len())
            }
        }

        let bytes_read = Cell::new(0);
        assert!(!backup_matches(EndlessReader(&bytes_read), b"abc").unwrap());
        assert!(bytes_read.get() <= 4);
    }

    #[test]
    fn oversized_backup_collision_is_preserved_and_uses_a_new_name() {
        let (root, _) = fixture(json!([]));
        let path = root.join("requests.json").to_string_lossy().into_owned();
        let existing = root.join("requests.json.legacy-array.json");
        fs::File::create(&existing)
            .unwrap()
            .set_len(MAX_RECORDING_BYTES + 1)
            .unwrap();

        back_up_recording(&path, "legacy-array", b"{}").unwrap();

        assert_eq!(
            fs::metadata(&existing).unwrap().len(),
            MAX_RECORDING_BYTES + 1
        );
        assert_eq!(
            fs::read(root.join("requests.json.legacy-array.1.json")).unwrap(),
            b"{}"
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn legacy_export_round_trips_complete_recordings_and_rejects_torn_tail() {
        let entries = vec![
            json!({"request":"ATZ","request_type":"ATCommand","response":"ELM327"}),
            json!({"request":"ATE0","request_type":"ATCommand","response":"OK"}),
        ];
        let source = to_json_lines(&entries).unwrap();
        let exported = export_legacy_array(&source).unwrap();
        let decoded: Vec<Value> = serde_json::from_slice(&exported).unwrap();
        assert_eq!(decoded, entries);
        assert_eq!(parse_recording(&exported).unwrap(), entries);
        assert!(export_legacy_array(b"{}\n{\"request\":").is_err());
    }

    #[test]
    fn lone_unterminated_garbage_is_not_an_empty_recording() {
        assert!(parse_recording(b"not json").is_err());
        let (root, _) = fixture(json!([]));
        let path = root.join("requests.json");
        fs::write(&path, b"not json").unwrap();
        let mut obd = recording_obd(&root);
        let (command, response) = atz();
        obd.save_request(&command, &response);
        assert!(!obd.is_recording());
        assert_eq!(fs::read(&path).unwrap(), b"not json");
        assert!(!root.join("requests.json.torn.json").exists());
        fs::remove_dir_all(root).unwrap();
    }

    // Reader tests from #133 (ordered/random replay, typed errors, JSON Lines).
    static NEXT_TEMP_DIR: AtomicU64 = AtomicU64::new(0);

    fn unique_temp_dir() -> PathBuf {
        let sequence = NEXT_TEMP_DIR.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "obdium-replay-path-{}-{sequence}",
            std::process::id()
        ))
    }

    fn replay_fixture(entries: Value) -> (PathBuf, OBD) {
        let root = unique_temp_dir();
        std::fs::create_dir_all(&root).expect("temporary replay directory");
        let path = root.join("requests.json");
        let contents = serde_json::to_vec(&entries).expect("serialize synthetic replay fixture");
        std::fs::write(&path, contents).expect("write synthetic replay fixture");
        let mut obd = OBD::new();
        obd.requests_path = path.to_string_lossy().into_owned();
        obd.replay_requests_per_request_in_recorded_order(true);
        (root, obd)
    }

    fn formatted_response(obd: &mut OBD, request: &Command) -> Option<String> {
        obd.get_recorded_response(request)
            .ok()
            .and_then(|response| response.formatted_response)
    }

    #[test]
    fn request_mode_switch_validates_the_next_file_before_releasing_the_previous_one() {
        let (root, mut obd) = replay_fixture(json!([
            {"request":"ATI","request_type":"ATCommand","response":"fixture"}
        ]));
        let replay = PathBuf::from(&obd.requests_path);
        let recording = root.join("capture.json");
        let bad = root.join("bad.json");
        let mut other = OBD::new();
        assert_eq!(obd.request_mode(), RequestMode::Replay);
        other
            .change_request_mode(RequestMode::Record, Some(&recording))
            .unwrap();
        assert!(obd
            .change_request_mode(RequestMode::Record, Some(&recording))
            .is_err());
        assert_eq!(obd.request_mode(), RequestMode::Replay);
        assert_eq!(
            formatted_response(&mut obd, &Command::new_at(b"ATI")).as_deref(),
            Some("fixture")
        );
        other.change_request_mode(RequestMode::Live, None).unwrap();

        obd.change_request_mode(RequestMode::Record, Some(&recording))
            .unwrap();
        assert!(obd.is_recording());
        assert_eq!(obd.request_mode(), RequestMode::Record);
        for bytes in [
            b"".as_slice(),
            b"[]",
            b"broken\n",
            br#"{"request":"ATI","response":"ok"}
{"request":"#,
        ] {
            std::fs::write(&bad, bytes).unwrap();
            assert!(obd
                .change_request_mode(RequestMode::Replay, Some(&bad))
                .is_err());
            if !bytes.is_empty() && bytes != b"[]" {
                assert!(obd
                    .change_request_mode(RequestMode::Record, Some(&bad))
                    .is_err());
            }
            assert_eq!(std::fs::read(&bad).unwrap(), bytes);
            assert_eq!(obd.request_mode(), RequestMode::Record);
            assert!(other
                .change_request_mode(RequestMode::Record, Some(&recording))
                .is_err());
        }
        obd.change_request_mode(RequestMode::Replay, Some(&replay))
            .unwrap();
        assert_eq!(obd.request_mode(), RequestMode::Replay);
        assert!(!obd.is_recording());
        other
            .change_request_mode(RequestMode::Record, Some(&recording))
            .unwrap();
        other.change_request_mode(RequestMode::Live, None).unwrap();
        std::fs::remove_file(replay).unwrap();
        assert_eq!(
            formatted_response(&mut obd, &Command::new_at(b"ATI")).as_deref(),
            Some("fixture")
        );
        obd.change_request_mode(RequestMode::Live, None).unwrap();
        assert_eq!(obd.request_mode(), RequestMode::Live);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn request_mode_uses_distinct_sources_and_never_resamples_saved_data_at_end() {
        let (root, source) = replay_fixture(json!([
            {"request":"ATI","request_type":"ATCommand","response":"first"},
            {"request":"ATI","request_type":"ATCommand","response":"second"}
        ]));
        let path = PathBuf::from(&source.requests_path);
        let mut obd = OBD::new();
        let recording = root.join("capture.json");
        obd.change_request_mode(RequestMode::Record, Some(&recording))
            .unwrap();
        assert_eq!(obd.source_generation(), 0);
        assert!(obd
            .change_request_mode(RequestMode::Replay, Some(&recording))
            .is_err());
        assert_eq!(obd.source_generation(), 0);
        obd.change_request_mode(RequestMode::Replay, Some(&path))
            .unwrap();
        assert_eq!(obd.source_generation(), 1);
        let command = Command::new_at(b"ATI");
        for expected in ["first", "second"] {
            assert_eq!(
                formatted_response(&mut obd, &command).as_deref(),
                Some(expected)
            );
        }
        assert!(matches!(
            obd.get_recorded_response(&command),
            Err(ReplayError::EndOfRequestStream)
        ));
        obd.change_request_mode(RequestMode::Live, None).unwrap();
        assert_eq!(obd.source_generation(), 2);
        obd.change_request_mode(RequestMode::Replay, Some(&path))
            .unwrap();
        assert_eq!(obd.source_generation(), 3);
        assert_eq!(
            formatted_response(&mut obd, &command).as_deref(),
            Some("first")
        );
        obd.source_generation = u32::MAX;
        assert!(obd.change_request_mode(RequestMode::Live, None).is_err());
        assert_eq!(obd.request_mode(), RequestMode::Replay);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn request_mode_changes_cannot_turn_demo_into_live_or_recorded_input() {
        let mut obd = OBD::new();
        obd.connect("DEMO MODE", 0, 0).unwrap();
        for mode in [RequestMode::Live, RequestMode::Record, RequestMode::Replay] {
            assert!(matches!(
                obd.change_request_mode(mode, None),
                Err(RequestModeError::Unavailable)
            ));
            assert_eq!(obd.request_mode(), RequestMode::Replay);
            assert!(!obd.is_recording());
        }
    }

    #[test]
    fn repeated_requests_consume_responses_in_recording_order() {
        let (root, mut obd) = replay_fixture(json!([
            {"request": "ATI", "request_type": "ATCommand", "response": "first"},
            {"request": "ATI", "request_type": "ATCommand", "response": "second"},
            {"request": "ATI", "request_type": "ATCommand", "response": "third"}
        ]));
        let request = Command::new_at(b"ATI");

        assert_eq!(
            formatted_response(&mut obd, &request).as_deref(),
            Some("first")
        );
        assert_eq!(
            formatted_response(&mut obd, &request).as_deref(),
            Some("second")
        );
        assert_eq!(
            formatted_response(&mut obd, &request).as_deref(),
            Some("third")
        );
        assert!(matches!(
            obd.get_recorded_response(&request),
            Err(ReplayError::EndOfRequestStream)
        ));

        std::fs::remove_dir_all(root).expect("remove temporary replay directory");
    }

    #[test]
    fn unrecorded_request_does_not_consume_a_record() {
        let (root, mut obd) = replay_fixture(json!([
            {"request": "ATI", "request_type": "ATCommand", "response": "first"},
            {"request": "ATDP", "request_type": "ATCommand", "response": "protocol"},
            {"request": "ATI", "request_type": "ATCommand", "response": "second"}
        ]));
        let missing = Command::new_at(b"ATZ");
        let request = Command::new_at(b"ATI");

        assert!(matches!(
            obd.get_recorded_response(&missing),
            Err(ReplayError::RequestNotRecorded)
        ));
        assert_eq!(
            formatted_response(&mut obd, &request).as_deref(),
            Some("first")
        );
        assert_eq!(
            formatted_response(&mut obd, &request).as_deref(),
            Some("second")
        );

        std::fs::remove_dir_all(root).expect("remove temporary replay directory");
    }

    #[test]
    fn matching_payload_with_a_different_recorded_command_type_is_skipped() {
        let (root, mut obd) = replay_fixture(json!([
            {"request": "ATI", "request_type": "PIDCommand", "response": "wrong type"},
            {"request": "ATI", "request_type": "ATCommand", "response": "correct type"}
        ]));
        let request = Command::new_at(b"ATI");

        assert_eq!(
            formatted_response(&mut obd, &request).as_deref(),
            Some("correct type")
        );

        std::fs::remove_dir_all(root).expect("remove temporary replay directory");
    }

    #[test]
    fn command_type_mismatch_is_distinct_from_missing_payload_and_end_of_stream() {
        let (root, mut obd) = replay_fixture(json!([
            {"request": "ATI", "request_type": "PIDCommand", "response": "wrong type"}
        ]));

        assert!(matches!(
            obd.get_recorded_response(&Command::new_at(b"ATI")),
            Err(ReplayError::CommandTypeMismatch)
        ));

        std::fs::remove_dir_all(root).expect("remove temporary replay directory");
    }

    #[test]
    fn restarting_replay_resets_ordered_request_streams() {
        let (root, mut obd) = replay_fixture(json!([
            {"request": "ATI", "request_type": "ATCommand", "response": "first"},
            {"request": "ATI", "request_type": "ATCommand", "response": "second"}
        ]));
        let request = Command::new_at(b"ATI");

        assert_eq!(
            formatted_response(&mut obd, &request).as_deref(),
            Some("first")
        );
        assert_eq!(
            formatted_response(&mut obd, &request).as_deref(),
            Some("second")
        );
        obd.replay_requests_per_request_in_recorded_order(false);
        obd.replay_requests_per_request_in_recorded_order(true);
        assert_eq!(
            formatted_response(&mut obd, &request).as_deref(),
            Some("first")
        );

        std::fs::remove_dir_all(root).expect("remove temporary replay directory");
    }

    #[test]
    fn legacy_record_without_command_type_keeps_payload_matching() {
        let (root, mut obd) = replay_fixture(json!([
            {"request": "ATI", "response": "legacy response"}
        ]));
        let request = Command::new_at(b"ATI");

        assert_eq!(
            formatted_response(&mut obd, &request).as_deref(),
            Some("legacy response")
        );

        std::fs::remove_dir_all(root).expect("remove temporary replay directory");
    }

    #[test]
    fn legacy_pid_record_uses_the_requested_pid_parser() {
        let (root, mut obd) = replay_fixture(json!([
            {"request": "010C", "response": "7E8 04 41 0C 1A F8\r"}
        ]));
        obd.connect("DEMO MODE", 0, 0)
            .expect("synthetic demo connection does not open a port");
        obd.replay_requests_per_request_in_recorded_order(true);

        let rpm = obd.rpm();
        assert_eq!(rpm.value, 1726.0);
        assert_eq!(rpm.unit, crate::scalar::Unit::RPM);

        std::fs::remove_dir_all(root).expect("remove temporary replay directory");
    }

    #[test]
    fn interleaved_request_types_keep_independent_recording_order() {
        let (root, mut obd) = replay_fixture(json!([
            {"request": "010C", "request_type": "PIDCommand", "response": "7E8 04 41 0C 1A F8\r"},
            {"request": "010D", "request_type": "PIDCommand", "response": "7E8 03 41 0D 32\r"},
            {"request": "010C", "request_type": "PIDCommand", "response": "7E8 04 41 0C 1B 00\r"}
        ]));
        let rpm = Command::new_pid(b"010C");
        let speed = Command::new_pid(b"010D");

        assert_eq!(
            formatted_response(&mut obd, &rpm).as_deref(),
            Some("41 0C 1A F8")
        );
        assert_eq!(
            formatted_response(&mut obd, &rpm).as_deref(),
            Some("41 0C 1B 00")
        );
        assert_eq!(
            formatted_response(&mut obd, &speed).as_deref(),
            Some("41 0D 32")
        );

        std::fs::remove_dir_all(root).expect("remove temporary replay directory");
    }

    #[test]
    fn loaded_recording_snapshot_survives_path_replacement() {
        let (root, mut obd) = replay_fixture(json!([
            {"request": "ATI", "request_type": "ATCommand", "response": "first"},
            {"request": "ATDP", "request_type": "ATCommand", "response": "protocol"},
            {"request": "ATI", "request_type": "ATCommand", "response": "pinned second"}
        ]));
        let path = obd.requests_path.clone();
        let replacement_path = root.join("replacement.json");
        let replacement = serde_json::to_vec(&json!([
            {"request": "ATI", "request_type": "ATCommand", "response": "replacement first"},
            {"request": "ATI", "request_type": "ATCommand", "response": "replacement second"}
        ]))
        .expect("serialize replacement replay fixture");
        let request = Command::new_at(b"ATI");

        assert_eq!(
            formatted_response(&mut obd, &request).as_deref(),
            Some("first")
        );
        std::fs::write(&replacement_path, replacement).expect("write replacement recording");
        std::fs::remove_file(&path).expect("remove original recording path");
        std::fs::rename(&replacement_path, &path).expect("replace recording path");

        assert_eq!(
            formatted_response(&mut obd, &request).as_deref(),
            Some("pinned second")
        );

        std::fs::remove_dir_all(root).expect("remove temporary replay directory");
    }

    #[test]
    fn disconnect_invalidates_snapshot_before_the_next_session() {
        let (root, mut obd) = replay_fixture(json!([
            {"request": "ATI", "request_type": "ATCommand", "response": "first session"}
        ]));
        let path = root.join("requests.json");
        let request = Command::new_at(b"ATI");
        assert_eq!(
            formatted_response(&mut obd, &request).as_deref(),
            Some("first session")
        );

        fs::write(
            &path,
            serde_json::to_vec(&json!([
                {"request": "ATI", "request_type": "ATCommand", "response": "next session"}
            ]))
            .unwrap(),
        )
        .unwrap();
        obd.disconnect();

        assert_eq!(
            formatted_response(&mut obd, &request).as_deref(),
            Some("next session")
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn recorded_no_data_and_missing_response_are_distinct() {
        let (root, mut obd) = replay_fixture(json!([
            {"request": "010C", "request_type": "PIDCommand", "response": "NO DATA\r"}
        ]));
        let request = Command::new_pid(b"010C");

        let response = obd
            .get_recorded_response(&request)
            .expect("recorded NO DATA is an observed response");
        assert_eq!(response.formatted_response.as_deref(), Some("NO DATA"));
        assert_eq!(response.replay_error(), None);
        assert!(matches!(
            obd.get_recorded_response(&request),
            Err(ReplayError::EndOfRequestStream)
        ));

        std::fs::remove_dir_all(root).expect("remove temporary replay directory");
    }

    #[test]
    fn malformed_schema_is_not_reported_as_missing_vehicle_data() {
        let (root, mut obd) = replay_fixture(json!([
            {"request": "ATI", "request_type": "unknown", "response": "response"}
        ]));
        let request = Command::new_at(b"ATI");

        assert!(matches!(
            obd.get_recorded_response(&request),
            Err(ReplayError::InvalidSchema)
        ));

        std::fs::remove_dir_all(root).expect("remove temporary replay directory");
    }

    #[test]
    fn malformed_json_is_a_recording_error() {
        let root = unique_temp_dir();
        std::fs::create_dir_all(&root).expect("temporary replay directory");
        let path = root.join("requests.json");
        std::fs::write(&path, b"not json").expect("write malformed recording");
        let mut obd = OBD::new();
        obd.requests_path = path.to_string_lossy().into_owned();
        obd.replay_requests_per_request_in_recorded_order(true);

        assert!(matches!(
            obd.get_recorded_response(&Command::new_at(b"ATI")),
            Err(ReplayError::InvalidRecording)
        ));

        std::fs::remove_dir_all(root).expect("remove temporary replay directory");
    }

    #[test]
    fn query_preserves_the_typed_replay_lookup_error() {
        let (root, mut obd) = replay_fixture(json!([]));
        obd.connect("DEMO MODE", 0, 0)
            .expect("synthetic demo connection does not open a port");
        obd.replay_requests_per_request_in_recorded_order(true);

        let response = obd.query(Command::new_pid(b"010C"));
        assert_eq!(
            response.replay_error(),
            Some(ReplayError::RequestNotRecorded)
        );

        std::fs::remove_dir_all(root).expect("remove temporary replay directory");
    }

    #[test]
    fn replay_io_failure_has_a_distinct_typed_error() {
        let root = unique_temp_dir();
        std::fs::create_dir_all(&root).expect("temporary replay directory");
        let mut obd = OBD::new();
        obd.requests_path = root.join("missing.json").to_string_lossy().into_owned();
        obd.replay_requests_per_request_in_recorded_order(true);

        assert!(matches!(
            obd.get_recorded_response(&Command::new_at(b"ATI")),
            Err(ReplayError::RecordingIo(ErrorKind::NotFound))
        ));

        std::fs::remove_dir_all(root).expect("remove temporary replay directory");
    }

    #[test]
    fn random_demo_keeps_using_matching_recorded_responses() {
        let (root, mut obd) = replay_fixture(json!([
            {"request": "ATI", "request_type": "ATCommand", "response": "first"},
            {"request": "ATI", "request_type": "ATCommand", "response": "second"}
        ]));
        let request = Command::new_at(b"ATI");
        obd.replay_requests(true);

        assert!(matches!(
            formatted_response(&mut obd, &request).as_deref(),
            Some("first" | "second")
        ));

        std::fs::remove_dir_all(root).expect("remove temporary replay directory");
    }

    #[test]
    fn demo_connection_keeps_the_legacy_random_replay_mode() {
        let (root, mut obd) = replay_fixture(json!([
            {"request": "ATI", "request_type": "ATCommand", "response": "first"},
            {"request": "ATI", "request_type": "ATCommand", "response": "second"}
        ]));
        let request = Command::new_at(b"ATI");

        assert_eq!(
            formatted_response(&mut obd, &request).as_deref(),
            Some("first")
        );
        let recording_path = obd.requests_path.clone();
        let original_recording = std::fs::read(&recording_path).expect("read original recording");
        obd.replay_requests_per_request_in_recorded_order(false);
        obd.record_requests(true, recording_path.clone());
        assert!(obd.record_requests);
        obd.connect("DEMO MODE", 0, 0)
            .expect("synthetic demo connection does not open a port");

        assert_eq!(obd.replay_mode, ReplayMode::RandomDemo);
        assert!(!obd.record_requests);
        assert!(matches!(
            formatted_response(&mut obd, &request).as_deref(),
            Some("first" | "second")
        ));
        let _ = obd.rpm();
        assert_eq!(
            std::fs::read(&recording_path).expect("read recording after demo query"),
            original_recording
        );

        std::fs::remove_dir_all(root).expect("remove temporary replay directory");
    }

    #[test]
    fn json_lines_recordings_parse_like_legacy_arrays() {
        let entry =
            r#"{"request":"010C","request_type":"PIDCommand","response":"7E8 04 41 0C 1A F8"}"#;
        let lines = format!("{entry}\n{entry}\n");
        let array = format!("[{entry},{entry}]");
        assert_eq!(
            parse_recording(lines.as_bytes()).unwrap(),
            parse_recording(array.as_bytes()).unwrap()
        );

        let torn = format!("{entry}\n{{\"request\":");
        let result = parse_recording_with_status(torn.as_bytes()).unwrap();
        assert_eq!(result.entries().len(), 1);
        assert!(result.has_incomplete_final_entry());

        for invalid in [
            b"not json".as_slice(),
            format!("{entry}\nnot json\n{entry}\n").as_bytes(),
            b"42\n".as_slice(),
        ] {
            assert!(parse_recording(invalid).is_err());
        }
    }

    #[test]
    fn replay_reads_a_json_lines_recording_in_recorded_order() {
        let (root, _) = replay_fixture(json!([]));
        let path = root.join("requests.json");
        std::fs::write(
            &path,
            concat!(
                r#"{"request":"010C","request_type":"PIDCommand","response":"7E8 04 41 0C 1A F8\r"}"#,
                "\n",
                r#"{"request":"010C","request_type":"PIDCommand","response":"7E8 04 41 0C 0B B8\r"}"#,
                "\n"
            ),
        )
        .unwrap();
        let mut obd = OBD::new();
        obd.requests_path = path.to_string_lossy().into_owned();
        obd.replay_requests_per_request_in_recorded_order(true);
        let request = Command::new_pid(b"010C");
        let first = formatted_response(&mut obd, &request).expect("first replayed response");
        let second = formatted_response(&mut obd, &request).expect("second replayed response");
        assert!(first.contains("1A F8"), "{first}");
        assert!(second.contains("0B B8"), "{second}");
        std::fs::remove_dir_all(root).unwrap();
    }

    // Selected offline replay tests (#154).
    #[test]
    fn recorded_mode06_is_contiguous_and_bound_to_the_active_snapshot() {
        use crate::isotp::CanId;
        use crate::mid::{MonitorReadEvidence, MonitorSupportEvidence, RecordedMonitorError};
        struct RecordingFile(PathBuf);
        impl Drop for RecordingFile {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(&self.0);
                if let Some(parent) = self.0.parent() {
                    let _ = std::fs::remove_dir(parent);
                }
            }
        }
        let root = unique_temp_dir();
        std::fs::create_dir(&root).expect("new test directory");
        let fixture = RecordingFile(root.join("mode06.jsonl"));
        let path = fixture.0.as_path();
        let lines = [
            json!({"request":"ATI","request_type":"ATCommand","response":"ELM"}),
            json!({"request":"0600","request_type":"Arbitrary","response":"0600\r7E8 06 46 00 00 00 00 01\r7E9 06 46 00 00 00 00 01\r>"}),
            json!({"request":"0620","request_type":"Arbitrary","response":"0620\r\n7E8 06 46 20 80 00 00 00\r7E9 06 46 20 80 00 00 00\r>"}),
            json!({"request":"0621","request_type":"Arbitrary","response":"0621\r7E8 10 0A 46 21 80 24 00 64\r7E8 21 00 00 00 C8\r>"}),
        ].map(|v|v.to_string()).join("\n");
        let mut core = OBD::new();
        assert_eq!(
            core.recorded_mode06_monitor(2, 0x21),
            Err(RecordedMonitorError::NoRecording)
        );
        std::fs::write(path, &lines).unwrap();
        core.start_ordered_replay_from(path).unwrap();
        for start in [0, 1, 3, usize::MAX] {
            assert!(core.recorded_mode06_monitor(start, 0x21).is_err());
        }
        let rows = core.recorded_mode06_monitor(2, 0x21).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].ecu, CanId::Standard(0x7E8));
        assert_eq!(rows[0].support, MonitorSupportEvidence::Advertised);
        let MonitorReadEvidence::Reported(records) = &rows[0].read else {
            panic!("missing record")
        };
        assert_eq!(records.len(), 1);
        let record = records[0];
        assert_eq!(
            (record.mid, record.tid, record.scaling_id),
            (0x21, 0x80, 0x24)
        );
        assert_eq!(
            (record.value_raw, record.min_raw, record.max_raw),
            (100, 0, 200)
        );
        assert_eq!(rows[1].ecu, CanId::Standard(0x7E9));
        assert_eq!(rows[1].read, MonitorReadEvidence::NotObserved);
        assert_eq!(core.recorded_mode06_monitor(2, 0x21).unwrap(), rows);
        core.replay_requests_per_request_in_recorded_order(false);
        assert_eq!(
            core.recorded_mode06_monitor(2, 0x21),
            Err(RecordedMonitorError::NoRecording)
        );
        std::fs::write(path, format!("{lines}\n{{")).unwrap();
        assert!(
            core.start_ordered_replay_from(path)
                .unwrap()
                .incomplete_final_entry
        );
        assert_eq!(
            core.recorded_mode06_monitor(2, 0x21),
            Err(RecordedMonitorError::NoRecording)
        );
    }

    #[test]
    fn offline_analysis_and_replay_share_one_immutable_recording() {
        let root = unique_temp_dir();
        std::fs::create_dir_all(&root).expect("temporary replay directory");
        let path = root.join("selected.jsonl");
        let line =
            r#"{"request":"010D","request_type":"PIDCommand","response":"7E8 03 41 0D 32\r"}"#;
        std::fs::write(&path, line).expect("original");
        let mut core = OBD::new();
        assert!(core.complete_ordered_entries().is_none());
        core.start_ordered_replay_from(&path).expect("load");
        let entries = core.complete_ordered_entries().expect("complete recording");
        std::fs::write(&path, line.replace("32", "63")).expect("replace");
        let again = core.complete_ordered_entries().expect("still active");
        assert!(std::sync::Arc::ptr_eq(&entries, &again));
        assert_eq!(again[0].response, "7E8 03 41 0D 32\r");
        let speed = core
            .next_ordered_live_response(LivePid::VehicleSpeed)
            .expect("first");
        assert_eq!(speed.checked_pid_data::<1>(&[0x41, 0x0D]), Ok([0x32]));
        std::fs::write(&path, format!("{line}\n{{")).expect("incomplete");
        let mut partial = OBD::new();
        assert!(
            partial
                .start_ordered_replay_from(&path)
                .expect("summary")
                .incomplete_final_entry
        );
        assert!(partial.complete_ordered_entries().is_none());
        std::fs::remove_dir_all(root).expect("remove temporary replay directory");
    }

    #[test]
    fn selected_recording_replays_allowlisted_live_pids_without_a_connection() {
        let root = unique_temp_dir();
        std::fs::create_dir_all(&root).expect("temporary replay directory");
        let path = root.join("selected-recording.json");
        let contents = serde_json::to_vec(&json!([
            {"request": "010C", "request_type": "PIDCommand", "response": "7E8 04 41 0C 1A F8\r"},
            {"request": "010D", "request_type": "PIDCommand", "response": "7E8 03 41 0D 32\r"},
            {"request": "010C", "request_type": "PIDCommand", "response": "7E8 04 41 0C 1B 00\r"},
            {"request": "0105", "request_type": "PIDCommand", "response": ""}
        ]))
        .expect("serialize synthetic recording");
        std::fs::write(&path, &contents).expect("write synthetic recording");
        let mut obd = OBD::new();

        let summary = obd
            .start_ordered_replay_from(&path)
            .expect("selected recording loads");
        assert_eq!(
            summary,
            ReplaySummary {
                incomplete_final_entry: false,
                entry_count: 4,
                non_empty_response_count: 3,
                empty_response_count: 1,
            }
        );
        assert!(!format!("{summary:?}").contains("010C"));
        assert!(!format!("{summary:?}").contains("1A F8"));
        assert!(!obd.is_connected());

        let first_rpm = obd
            .next_ordered_live_response(LivePid::EngineSpeed)
            .expect("first RPM response exists");
        assert_eq!(
            first_rpm.checked_pid_data::<2>(&[0x41, 0x0C]),
            Ok([0x1A, 0xF8])
        );
        let second_rpm = obd
            .next_ordered_live_response(LivePid::EngineSpeed)
            .expect("second RPM response exists");
        assert_eq!(
            second_rpm.checked_pid_data::<2>(&[0x41, 0x0C]),
            Ok([0x1B, 0x00])
        );
        let speed = obd
            .next_ordered_live_response(LivePid::VehicleSpeed)
            .expect("interleaved speed response remains available");
        assert_eq!(speed.checked_pid_data::<1>(&[0x41, 0x0D]), Ok([0x32]));
        assert!(matches!(
            obd.next_ordered_live_response(LivePid::EngineSpeed),
            Err(ReplayError::EndOfRequestStream)
        ));
        assert!(!obd.is_connected());
        assert_eq!(
            std::fs::read(&path).expect("selected recording remains readable"),
            contents
        );

        std::fs::remove_dir_all(root).expect("remove temporary replay directory");
    }

    #[test]
    fn selected_replay_rejects_directory_paths_without_mutation() {
        let root = unique_temp_dir();
        std::fs::create_dir_all(&root).expect("temporary replay directory");
        let mut obd = OBD::new();

        assert!(matches!(
            obd.start_ordered_replay_from(&root),
            Err(ReplayError::RecordingIo(_))
        ));
        assert!(!obd.replay_requests);

        std::fs::remove_dir_all(root).expect("remove temporary replay directory");
    }

    #[test]
    fn selected_replay_rejects_an_active_session_and_invalid_recording_without_mutation() {
        let root = unique_temp_dir();
        std::fs::create_dir_all(&root).expect("temporary replay directory");
        let path = root.join("selected-recording.json");
        std::fs::write(&path, b"[]").expect("write empty recording");

        let mut connected = OBD::new();
        connected
            .connect("DEMO MODE", 0, 0)
            .expect("demo connection is isolated from hardware");
        assert_eq!(
            connected.start_ordered_replay_from(&path),
            Err(ReplayError::SessionBusy)
        );
        let mut replaying = OBD::new();
        replaying.replay_requests = true;
        assert_eq!(
            replaying.start_ordered_replay_from(&path),
            Err(ReplayError::SessionBusy)
        );

        std::fs::write(&path, b"not json").expect("replace with invalid recording");
        let mut disconnected = OBD::new();
        let original_path = disconnected.requests_path.clone();
        assert_eq!(
            disconnected.start_ordered_replay_from(&path),
            Err(ReplayError::InvalidRecording)
        );
        assert!(!disconnected.replay_requests);
        assert_eq!(disconnected.requests_path, original_path);
        assert!(matches!(
            disconnected.next_ordered_live_response(LivePid::EngineSpeed),
            Err(ReplayError::ReplayNotActive)
        ));

        std::fs::remove_dir_all(root).expect("remove temporary replay directory");
    }

    #[test]
    fn terminal_prompt_does_not_hide_recorded_faults_or_reset_priority() {
        let (root, mut obd) = replay_fixture(json!([
            {"request":"010C","response":"010C\rUNABLE TO CONNECT>"},
            {"request":"010C","response":"BUFFER FULL\rLV RESET>\r\n"},
            {"request":"010C","response":"UNABLE TO CONNECT>>"},
            {"request":"010C","response":"7E8 04 41 0C 00 04>"},
        ]));
        let mut next = || obd.next_ordered_live_read(LivePid::EngineSpeed);
        assert!(matches!(next(), Err(ReplayError::ProtocolUnavailable)));
        assert!(matches!(
            next(),
            Err(ReplayError::AdapterFailure(
                crate::AdapterFailureKind::Reset
            ))
        ));
        assert!(matches!(next(), Err(ReplayError::InvalidResponse)));
        assert_eq!(next().unwrap().entry, 4);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn frame_status_requires_a_bounded_correlated_recording() {
        let entry = |response: &str| ReplayEntry {
            request: "020C01".into(),
            request_type: Some(CommandType::Arbitrary),
            response: response.into(),
        };
        assert!(matches!(
            entry("020C01\rSEARCHING...\rNO DATA\r>").recorded_frame_body(),
            Ok(RecordedFrameBody::NoData)
        ));
        assert!(matches!(
            entry("").recorded_frame_body(),
            Ok(RecordedFrameBody::Empty)
        ));
        for raw in [
            "020C00\rNO DATA>",
            "7E8 05 42 0C 01 00 04\rNO DATA>",
            "NO DATA>>",
            "020C01\r>",
            "SEARCHING...",
            "\u{00a0}NO DATA",
        ] {
            assert!(matches!(
                entry(raw).recorded_frame_body(),
                Err(ReplayError::InvalidResponse)
            ));
        }
        assert!(matches!(
            entry("020C01\rBUFFER FULL>").recorded_frame_body(),
            Err(ReplayError::AdapterFailure(
                crate::AdapterFailureKind::BufferFull
            ))
        ));
        let oversized = format!("{}NO DATA", " ".repeat(MAX_ADAPTER_REPLY_BYTES));
        assert!(matches!(
            entry(&oversized).recorded_frame_body(),
            Err(ReplayError::InvalidResponse)
        ));
        let mut wrong = entry("NO DATA");
        wrong.request_type = Some(CommandType::PIDCommand);
        assert!(matches!(
            wrong.recorded_frame_body(),
            Err(ReplayError::CommandTypeMismatch)
        ));
    }

    #[test]
    fn mode01_replay_checks_echo_prompt_and_preserves_original_response() {
        let raw = "010c\r\nSEARCHING...\r7E8 04 41 0C 00 04\r>";
        let (root, mut obd) = replay_fixture(json!([
            {"request":"010C","request_type":"PIDCommand","response":raw},
            {"request":"010C","response":"010D\r7E8 04 41 0C 00 04\r>"},
            {"request":"010C","response":"010C\r010C\r41 0C 00 04\r>"},
            {"request":"010C","response":"010C\r41 0C 00 04>>"},
            {"request":"010C","response":"41 0C 00 04>\r41 0C 00 00"},
            {"request":"010C","response":"010C\r>"},
            {"request":"010C","response":"010C\r\u{00a0}41 0C 00 04\r>"},
            {"request":"010C","response":"010C\rBUFFER FULL>"},
            {"request":"010C","response":"010C\rNO DATA\r>"},
            {"request":"010C","response":"010C\r7E8 04 41 0C 00 00\r7E9 03 7F 01 22\r>"},
            {"request":"010C","response":raw}
        ]));
        let pid = LivePid::EngineSpeed;
        let first = obd.next_ordered_live_read(pid).unwrap();
        let RecordedLiveOutcome::Replies(rows) = first.outcome else {
            panic!("expected the echoed response");
        };
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].payload, [0x41, 0x0C, 0, 4]);
        for index in 2..=7 {
            assert!(
                matches!(
                    obd.next_ordered_live_read(pid),
                    Err(ReplayError::InvalidResponse)
                ),
                "entry {index}"
            );
        }
        assert!(matches!(
            obd.next_ordered_live_read(pid),
            Err(ReplayError::AdapterFailure(
                crate::AdapterFailureKind::BufferFull
            ))
        ));
        assert!(matches!(
            obd.next_ordered_live_read(pid).unwrap().outcome,
            RecordedLiveOutcome::NoData
        ));
        let multi = obd.next_ordered_live_read(pid).unwrap();
        assert_eq!(multi.entry, 10);
        let RecordedLiveOutcome::Replies(rows) = multi.outcome else {
            panic!("expected both ECU replies");
        };
        assert_eq!(rows.len(), 2);
        assert!(matches!(&rows[0].value, RecordedLiveValue::Measurement(v) if v.value == 0.0));
        assert!(matches!(
            rows[1].value,
            RecordedLiveValue::Negative { code: 0x22 }
        ));
        let last = obd.next_ordered_live_response(pid).unwrap();
        assert_eq!(last.raw_response().as_deref(), Some(raw));
        assert_eq!(last.checked_pid_data::<2>(&[0x41, 0x0C]), Ok([0, 4]));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn typed_ordered_replay_retains_each_source_and_the_recording_position() {
        use crate::isotp::CanId;
        use crate::scalar::Unit;

        let (root, source) = replay_fixture(json!([
            {"request":"010C", "request_type":"Arbitrary", "response":"ignored"},
            {"request":"010D", "response":"7E8 03 41 0D 32"},
            {"request":"010C", "request_type":"PIDCommand", "response":"SEARCHING...\r7E8 04 41 0C 00 00\r7E9 03 7F 01 22\r7EA 04 41 0C 1A F8"},
            {"request":"010C", "response":"18DAF110 04 41 0C 00 04"},
            {"request":"010C", "response":"41 0C 00 08"}
        ]));
        let path = Path::new(&source.requests_path);
        let before = fs::read(path).unwrap();
        let mut obd = OBD::new();
        obd.start_ordered_replay_from(path).unwrap();

        let first = obd.next_ordered_live_read(LivePid::EngineSpeed).unwrap();
        assert_eq!(first.entry, 3);
        assert_eq!(first.pid, LivePid::EngineSpeed);
        let RecordedLiveOutcome::Replies(rows) = first.outcome else {
            panic!("expected replies")
        };
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].source, Some(CanId::Standard(0x7E8)));
        assert_eq!(rows[0].payload, [0x41, 0x0C, 0, 0]);
        assert!(
            matches!(&rows[0].value, RecordedLiveValue::Measurement(v) if v.value == 0.0 && v.unit == Unit::RPM)
        );
        assert_eq!(rows[1].source, Some(CanId::Standard(0x7E9)));
        assert_eq!(rows[1].payload, [0x7F, 0x01, 0x22]);
        assert!(matches!(
            rows[1].value,
            RecordedLiveValue::Negative { code: 0x22 }
        ));
        assert_eq!(rows[2].source, Some(CanId::Standard(0x7EA)));
        assert!(matches!(&rows[2].value, RecordedLiveValue::Measurement(v) if v.value == 1726.0));

        assert_eq!(
            obd.next_ordered_live_read(LivePid::VehicleSpeed)
                .unwrap()
                .entry,
            2
        );
        for (index, ecu, expected) in [(4, Some(CanId::Extended(0x18DAF110)), 1.0), (5, None, 2.0)]
        {
            let reading = obd.next_ordered_live_read(LivePid::EngineSpeed).unwrap();
            assert_eq!(reading.entry, index);
            let RecordedLiveOutcome::Replies(rows) = reading.outcome else {
                panic!("expected reading")
            };
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].source, ecu);
            assert!(
                matches!(&rows[0].value, RecordedLiveValue::Measurement(v) if v.value == expected)
            );
        }
        assert!(matches!(
            obd.next_ordered_live_response(LivePid::EngineSpeed),
            Err(ReplayError::EndOfRequestStream)
        ));
        assert!(!obd.is_connected());
        assert_eq!(fs::read(path).unwrap(), before);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn typed_ordered_replay_rejects_the_whole_bad_transaction_and_keeps_later_entries() {
        let invalid = [
            "7E8 04 41 0C 00 00\r7E9 04 41 0C 00",
            "7E8 04 41 0C 00 00\r7E9 03 41 0D 2A",
            "7E8 04 41 0C 00 00\r7E8 04 41 0C 00 01",
            "7E8 04 41 0C 00 00\rNO DATA",
            "7E8 03 7F 09 22",
            "41 0C 00 00\r41 0C 00 01",
            "41 0C 00 00 00",
            "41 0C 00",
            "7F 01",
            "41 0C 00 Ø",
            "SEARCHING...",
            "   ",
        ];
        let mut entries: Vec<Value> = invalid
            .iter()
            .map(|reply| json!({"request":"010C","response":reply}))
            .collect();
        entries.extend([
            json!({"request":"010C","response":""}),
            json!({"request":"010C","response":"SEARCHING...\rNo Data"}),
            json!({"request":"010C","response":"7E8 04 41 0C 00 00\rBUFFER FULL"}),
            json!({"request":"010C","response":"7E8 04 41 0C 00 00"}),
        ]);
        let (root, mut obd) = replay_fixture(Value::Array(entries));
        let mut next = || obd.next_ordered_live_read(LivePid::EngineSpeed);
        for raw in invalid {
            assert!(
                matches!(next(), Err(ReplayError::InvalidResponse)),
                "{raw:?}"
            );
        }
        assert!(matches!(
            next().unwrap().outcome,
            RecordedLiveOutcome::Empty
        ));
        assert!(matches!(
            next().unwrap().outcome,
            RecordedLiveOutcome::NoData
        ));
        assert!(matches!(
            next(),
            Err(ReplayError::AdapterFailure(
                crate::AdapterFailureKind::BufferFull
            ))
        ));
        let final_read = next().unwrap();
        assert_eq!(final_read.entry, invalid.len() + 4);
        assert!(matches!(
            final_read.outcome,
            RecordedLiveOutcome::Replies(_)
        ));
        assert!(matches!(next(), Err(ReplayError::EndOfRequestStream)));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn typed_ordered_replay_does_not_infer_map_or_maf_scaling_from_a_recording() {
        let (root, mut obd) = replay_fixture(json!([
            {"request":"010B","response":"7E8 03 41 0B 64"},
            {"request":"0110","response":"7E8 04 41 10 00 64"}
        ]));
        for pid in [LivePid::ManifoldAbsolutePressure, LivePid::MassAirFlow] {
            let read = obd.next_ordered_live_read(pid).unwrap();
            let RecordedLiveOutcome::Replies(rows) = read.outcome else {
                panic!("expected payload")
            };
            assert_eq!(rows.len(), 1);
            assert!(matches!(rows[0].value, RecordedLiveValue::ScaleRequired));
            assert_eq!(rows[0].payload[1], pid.number());
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn fuel_replay_preserves_both_trim_layouts_but_never_joins_ecus() {
        let (root, mut obd) = replay_fixture(json!([
            {"request":"0106","response":"7E8 03 41 06 80\r7E9 01 00"},
            {"request":"0106","response":"7E8 03 41 06 80"},
            {"request":"0106","response":"7E9 04 41 06 FF 00"},
            {"request":"0106","response":"41 06 80 GG"},
            {"request":"0106","response":"41 06 80 00 00"},
            {"request":"0106","response":"41 06 00"}
        ]));
        let first = obd.query(Command::new_pid(b"0106"));
        let trim = |obd: &mut OBD| obd.short_term_fuel_trim(&crate::BankNumber::Bank1);
        let one = trim(&mut obd);
        let two = trim(&mut obd);
        let invalid = obd.query(Command::new_pid(b"0106"));
        let oversized = obd.query(Command::new_pid(b"0106"));
        let last = trim(&mut obd);
        fs::remove_dir_all(root).unwrap();
        for response in [first, invalid, oversized] {
            assert_eq!(response.replay_error(), Some(ReplayError::InvalidResponse));
        }
        for (sample, expected) in [(one, 0.0), (two, 99.21875), (last, -100.0)] {
            assert_eq!(sample.unit, crate::scalar::Unit::Percent);
            assert_eq!(sample.value, expected);
        }
    }

    #[test]
    fn fuel_replay_checks_service_pid_and_length_for_each_supported_request() {
        for (command, payload) in [
            ("0107", "41 07 80"),
            ("0108", "41 08 00 FF"),
            ("0109", "41 09 80"),
            ("012E", "41 2E FF"),
            ("0151", "41 51 00"),
            ("0152", "41 52 00"),
            ("015D", "41 5D 00 01"),
            ("01A2", "41 A2 00 01"),
        ] {
            let (root, mut obd) = replay_fixture(json!([
                {"request":command,"response":"41 06 80"},
                {"request":command,"response":payload}
            ]));
            let pid: &[u8; 4] = command.as_bytes().try_into().unwrap();
            let mismatched = obd.query(Command::new_pid(pid));
            let valid = obd.query(Command::new_pid(pid));
            fs::remove_dir_all(root).unwrap();
            assert_eq!(
                mismatched.replay_error(),
                Some(ReplayError::InvalidResponse),
                "{command}"
            );
            assert_eq!(valid.get_payload().as_deref(), Some(payload), "{command}");
        }
    }

    #[test]
    fn torque_replay_distinguishes_negative_no_data_and_invalid_frames() {
        let (root, mut obd) = replay_fixture(json!([
            {"request":"0161","response":"7E8 03 7F 01 22"},
            {"request":"0161","response":"SEARCHING...\rNO DATA"},
            {"request":"0161","response":"7F 02 22"},
            {"request":"0161","response":"41 61 7D 00"},
            {"request":"0161","response":"41 61 7D\r41 61 7E"},
            {"request":"0161","response":"41 61 7D"}
        ]));
        let mut read = || obd.query(Command::new_pid(b"0161"));
        let [negative, empty, wrong_mode, oversize, ambiguous, valid] =
            std::array::from_fn(|_| read());
        fs::remove_dir_all(root).unwrap();
        assert_eq!(negative.get_payload().as_deref(), Some("7F 01 22"));
        assert_eq!(negative.responding_ecus, ["7E8"]);
        assert_eq!(negative.service, *b"7F");
        assert_eq!(empty.replay_error(), None);
        assert_eq!(empty.formatted_response.as_deref(), Some("NO DATA"));
        assert_eq!(
            empty.checked_pid_data::<1>(&[0x41, 0x61]),
            Err(crate::PidPayloadError::Missing)
        );
        for invalid in [wrong_mode, oversize, ambiguous] {
            assert_eq!(invalid.replay_error(), Some(ReplayError::InvalidResponse));
        }
        assert_eq!(valid.checked_pid_data::<1>(&[0x41, 0x61]), Ok([0x7D]));
    }

    #[test]
    fn torque_replay_rejects_split_evidence_and_preserves_later_measurements() {
        let (root, mut obd) = replay_fixture(json!([
            {"request":"0163","response":"7E8 03 41 63 00\r7E9 01 04"},
            {"request":"0163","response":"7E8 04 41 63 00 04\r7E9 03 7F 01 22"},
            {"request":"0163","response":"7E8 04 41 63 00"},
            {"request":"0163","response":"7E8 03 41 61 7D"},
            {"request":"0163","response":"18DAF110 04 41 63 00 04"},
            {"request":"0161","response":"41 61 7D"},
            {"request":"0162","response":"41 62 7C"},
            {"request":"0164","response":"7E8 07 41 64 64 7D 96 E1 FF"}
        ]));
        let bad = std::array::from_fn::<_, 4, _>(|_| obd.query(Command::new_pid(b"0163")));
        let reference = obd.query(Command::new_pid(b"0163"));
        let demand = obd.drivers_demand_engine_torque();
        let actual = obd.actual_engine_torque();
        let points = obd.engine_percent_torque_data();
        fs::remove_dir_all(root).unwrap();
        for response in bad {
            assert_eq!(response.replay_error(), Some(ReplayError::InvalidResponse));
            assert_eq!(response.get_payload(), None);
        }
        assert_eq!(reference.responding_ecus, ["18DAF110"]);
        assert_eq!(reference.checked_pid_data::<2>(&[0x41, 0x63]), Ok([0, 4]));
        assert_eq!(demand.value, 0.0);
        assert_eq!(demand.unit, crate::scalar::Unit::Percent);
        assert_eq!(actual.value, -1.0);
        assert_eq!(
            [points.0, points.1, points.2, points.3, points.4].map(|s| s.value),
            [-25., 0., 25., 100., 130.]
        );
    }

    #[test]
    fn generic_pid_replay_cannot_turn_a_multi_ecu_transaction_into_one_measurement() {
        let (root, mut obd) = replay_fixture(json!([
            {"request":"010C", "response":"7E8 04 41 0C 0F 00\r7E9 03 7F 01 22"},
            {"request":"010C", "response":"7E8 04 41 0C 00 04"},
        ]));
        let first = obd.query(Command::new_pid(b"010C"));
        let second = obd.query(Command::new_pid(b"010C"));
        fs::remove_dir_all(root).unwrap();
        assert_eq!(first.replay_error(), Some(ReplayError::InvalidResponse));
        assert_eq!(first.get_payload(), None);
        assert_eq!(second.checked_pid_data::<2>(&[0x41, 0x0C]), Ok([0, 4]));
    }

    #[test]
    fn compatibility_replay_refuses_mismatched_and_ambiguous_measurements() {
        let (root, mut obd) = replay_fixture(json!([
            {"request":"010C", "response":"7E8 03 41 0D 00"},
            {"request":"010C", "response":"7E8 04 41 0C 0F 00\r7E9 04 41 0C 10 00"},
            {"request":"010C", "response":"7E8 04 41 0C 1A"},
            {"request":"010C", "response":"7E8 04 41 0C 00 00"},
        ]));
        let mut next = || obd.next_ordered_live_response(LivePid::EngineSpeed);
        let results = [next(), next(), next()];
        let valid = next().unwrap();
        fs::remove_dir_all(root).unwrap();
        for result in results {
            assert!(matches!(result, Err(ReplayError::InvalidResponse)));
        }
        assert_eq!(valid.checked_pid_data::<2>(&[0x41, 0x0C]), Ok([0, 0]));
    }

    #[test]
    fn ordered_replay_discards_overflow_before_returning_any_pid_data() {
        let (root, source) = replay_fixture(json!([
            {"request":"010C", "response":"7E8 04 41 0C 1A F8\rBUFFER FULL\r"},
            {"request":"010C", "response":"7E8 04 41 0C 1ABUFFER FULL\r"},
            {"request":"010C", "response":"no data\rbuffer full\r"},
            {"request":"010C", "response":"7E8 04 41 0C 00 00\r"},
            {"request":"010C", "response":"NO DATA\r"},
        ]));
        let path = Path::new(&source.requests_path);
        let before = fs::read(path).unwrap();
        let mut obd = OBD::new();
        assert_eq!(obd.start_ordered_replay_from(path).unwrap().entry_count, 5);
        let mut next = || obd.next_ordered_live_response(LivePid::EngineSpeed);
        for _ in 0..3 {
            assert!(matches!(
                next(),
                Err(ReplayError::AdapterFailure(
                    crate::AdapterFailureKind::BufferFull
                ))
            ));
        }
        assert_eq!(
            next().unwrap().checked_pid_data::<2>(&[0x41, 0x0C]),
            Ok([0, 0])
        );
        assert_eq!(next().unwrap().raw_response().as_deref(), Some("NO DATA"));
        assert!(matches!(next(), Err(ReplayError::EndOfRequestStream)));
        assert!(!obd.is_connected());
        assert_eq!(fs::read(path).unwrap(), before);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn replay_checks_each_reply_limit_and_reset_precedence_before_decoding() {
        use crate::AdapterFailureKind;
        let (root, mut obd) = replay_fixture(json!([
            {"request":"ATI", "response":"X".repeat(MAX_ADAPTER_REPLY_BYTES)},
            {"request":"ATI", "response":"X".repeat(MAX_ADAPTER_REPLY_BYTES + 1)},
            {"request":"ATI", "response":"CAN ERROR\rBUFFER FULL\rLV RESET\r"},
            {"request":"ATI", "response":"CAN ERROR\rBUFFER FULL\r"},
            {"request":"ATI", "response":"CAN ERROR\r"},
            {"request":"ATI", "response":"NOT BUFFER FULL\r"},
        ]));
        let request = Command::new_at(b"ATI");
        let mut next = || obd.get_recorded_response(&request);
        assert_eq!(
            next().unwrap().raw_response().unwrap().len(),
            MAX_ADAPTER_REPLY_BYTES
        );
        assert!(matches!(next(), Err(ReplayError::InvalidResponse)));
        for kind in [
            AdapterFailureKind::Reset,
            AdapterFailureKind::BufferFull,
            AdapterFailureKind::CanError,
        ] {
            assert_eq!(next().unwrap_err(), ReplayError::AdapterFailure(kind));
        }
        assert_eq!(
            next().unwrap().raw_response().as_deref(),
            Some("NOT BUFFER FULL\r")
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn recorded_elm_faults_and_mixed_no_data_never_produce_a_pid_sample() {
        use crate::AdapterFailureKind;
        let cases = [
            ("BUS BUSY", AdapterFailureKind::BusBusy),
            ("bus error", AdapterFailureKind::BusError),
            ("CAN ERROR", AdapterFailureKind::CanError),
            ("7E8 04 41<DATA ERROR", AdapterFailureKind::DataError),
            ("7E8 04 41<RX ERROR", AdapterFailureKind::RxError),
            ("FB ERROR", AdapterFailureKind::FeedbackError),
            ("STOPPED", AdapterFailureKind::Stopped),
        ];
        let mut entries: Vec<Value> = cases.iter().map(|(line, _)| {
            json!({"request":"010C", "response":format!("7E9 04 41 0C 00 00\r{line}\r")})
        }).collect();
        entries.extend([
            json!({"request":"010C", "response":"SEARCHING...\rUNABLE TO CONNECT"}),
            json!({"request":"010C", "response":"7E8 04 41 0C 00 00\rNO DATA"}),
            json!({"request":"010C", "response":"NO DATA ERROR"}),
            json!({"request":"010C", "response":"searching...\rNo Data"}),
            json!({"request":"010C", "response":"SEARCHING...\r7E8 04 41 0C 00 00"}),
        ]);
        let (root, mut obd) = replay_fixture(Value::Array(entries));
        let mut next = || obd.next_ordered_live_response(LivePid::EngineSpeed);
        for (_, expected) in cases {
            assert_eq!(next().unwrap_err(), ReplayError::AdapterFailure(expected));
        }
        assert!(matches!(next(), Err(ReplayError::ProtocolUnavailable)));
        assert!(matches!(next(), Err(ReplayError::InvalidResponse)));
        assert!(matches!(next(), Err(ReplayError::InvalidResponse)));
        assert_eq!(next().unwrap().raw_response().as_deref(), Some("NO DATA"));
        assert_eq!(
            next().unwrap().checked_pid_data::<2>(&[0x41, 0x0C]),
            Ok([0, 0])
        );
        assert!(matches!(next(), Err(ReplayError::EndOfRequestStream)));
        assert!(!obd.is_connected());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn selected_replay_rejects_malformed_non_ascii_pid_response() {
        let root = unique_temp_dir();
        std::fs::create_dir_all(&root).expect("temporary replay directory");
        let path = root.join("selected-recording.json");
        std::fs::write(
            &path,
            serde_json::to_vec(&json!([
                {"request": "010C", "request_type": "PIDCommand", "response": "€"}
            ]))
            .expect("serialize hostile synthetic recording"),
        )
        .expect("write hostile synthetic recording");
        let mut obd = OBD::new();

        obd.start_ordered_replay_from(&path)
            .expect("recording schema is valid");
        assert!(matches!(
            obd.next_ordered_live_response(LivePid::EngineSpeed),
            Err(ReplayError::InvalidResponse)
        ));
        assert!(!obd.is_connected());

        std::fs::remove_dir_all(root).expect("remove temporary replay directory");
    }

    #[test]
    fn selected_replay_rejects_recordings_over_the_entry_limit() {
        let root = unique_temp_dir();
        std::fs::create_dir_all(&root).expect("temporary replay directory");
        let path = root.join("selected-recording.json");
        let entry = r#"{"request":"010C","response":""}"#;
        let contents = format!(
            "[{}]",
            std::iter::repeat_n(entry, MAX_REQUEST_RECORDING_ENTRIES + 1)
                .collect::<Vec<_>>()
                .join(",")
        );
        std::fs::write(&path, contents).expect("write bounded synthetic recording");
        let mut obd = OBD::new();

        assert_eq!(
            obd.start_ordered_replay_from(&path),
            Err(ReplayError::InvalidRecording)
        );
        assert!(!obd.replay_requests);

        std::fs::remove_dir_all(root).expect("remove temporary replay directory");
    }

    #[test]
    fn selected_replay_reports_the_file_size_limit_separately() {
        let root = unique_temp_dir();
        std::fs::create_dir_all(&root).expect("temporary replay directory");
        let path = root.join("selected-recording.json");
        std::fs::write(&path, vec![b' '; (MAX_REPLAY_BYTES + 1) as usize])
            .expect("write oversized synthetic recording");
        let mut obd = OBD::new();

        assert_eq!(
            obd.start_ordered_replay_from(&path),
            Err(ReplayError::RecordingTooLarge)
        );

        std::fs::remove_dir_all(root).expect("remove temporary replay directory");
    }

    #[test]
    fn production_writer_output_replays_in_order_without_mutating_source() {
        let root = unique_temp_dir();
        fs::create_dir_all(&root).unwrap();
        let path = root.join("requests.json");
        let path_string = path.to_string_lossy().into_owned();
        let request = Command::new_at(b"ATI");
        let first = Response::new("ELM327 v1.5\r".into(), "ELM327 v1.5".into());
        let second = Response::new("ELM327 v2.0\r".into(), "ELM327 v2.0".into());

        let mut writer = OBD::new();
        writer.record_requests(true, path_string.clone());
        writer.save_request(&request, &first);
        writer.save_request(&request, &second);
        writer.stop_recording();
        let before = fs::read(&path).unwrap();
        assert_eq!(parse_recording(&before).unwrap().len(), 2);

        let mut replay = OBD::new();
        replay.requests_path = path_string;
        replay.replay_requests_per_request_in_recorded_order(true);
        assert_eq!(
            formatted_response(&mut replay, &request).as_deref(),
            Some("ELM327 v1.5")
        );
        assert_eq!(
            formatted_response(&mut replay, &request).as_deref(),
            Some("ELM327 v2.0")
        );
        assert_eq!(fs::read(&path).unwrap(), before);

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn disconnect_releases_recording_lock_for_the_next_writer() {
        let root = unique_temp_dir();
        fs::create_dir_all(&root).unwrap();
        let path = root.join("requests.json").to_string_lossy().into_owned();
        let mut first = OBD::new();
        first.record_requests(true, path.clone());
        assert!(first.is_recording());

        let mut second = OBD::new();
        second.record_requests(true, path.clone());
        assert!(!second.is_recording());

        first.disconnect();
        second.record_requests(true, path);
        assert!(second.is_recording());
        second.stop_recording();

        fs::remove_dir_all(root).unwrap();
    }
}
