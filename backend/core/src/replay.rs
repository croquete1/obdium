use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::{
    cmd::{Command, CommandType},
    live_data::LivePid,
    obd::{ReplayError, ReplayMode, OBD},
    response::{is_explicit_no_data, Response},
};
use rand::seq::IndexedRandom;
use serde_json::{json, Value};

const MAX_REQUEST_RECORDING_BYTES: u64 = 16 * 1024 * 1024;
const MAX_REQUEST_RECORDING_ENTRIES: usize = 100_000;
const MAX_TEMP_FILE_ATTEMPTS: usize = 8;
static NEXT_TEMP_FILE_ID: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReplaySummary {
    pub entry_count: usize,
    pub non_empty_response_count: usize,
    pub empty_response_count: usize,
}

#[derive(Clone, Debug)]
pub(crate) struct ReplayEntry {
    request: String,
    request_type: Option<CommandType>,
    response: String,
}

#[derive(Debug, Default)]
pub(crate) struct ReplaySnapshot {
    entries: Vec<ReplayEntry>,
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

impl OBD {
    /// Load a user-selected recording for offline, per-request ordered reads.
    /// No adapter connection is opened and no recording file is modified.
    pub fn start_ordered_replay_from(&mut self, path: &Path) -> Result<ReplaySummary, ReplayError> {
        if self.is_connected() || self.record_requests || self.replay_requests {
            return Err(ReplayError::SessionBusy);
        }

        let snapshot = load_replay_snapshot(path)?;
        let summary = ReplaySummary {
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

        self.requests_path = path.to_path_buf();
        self.record_requests = false;
        self.replay_requests = true;
        self.replay_mode = ReplayMode::OrderedByRequest;
        self.replay_snapshot = ReplaySnapshotState::Loaded(snapshot);
        Ok(summary)
    }

    /// Return the next recorded response for one existing standard live PID.
    /// Each PID advances independently; this does not reconstruct chronology.
    pub fn next_ordered_live_response(&mut self, pid: LivePid) -> Result<Response, ReplayError> {
        if !self.replay_requests || self.replay_mode != ReplayMode::OrderedByRequest {
            return Err(ReplayError::ReplayNotActive);
        }

        self.get_recorded_response(&Command::new_pid(pid.command()))
    }

    pub fn record_requests_to_default(&mut self, state: bool) {
        if state {
            self.enable_request_recording(self.default_requests_path().to_path_buf());
        } else {
            self.record_requests = false;
        }
        println!("Recording requests: {state:?}");
    }

    pub fn record_requests(&mut self, state: bool, path: String) {
        if state {
            self.enable_request_recording(path.into());
        } else {
            self.record_requests = false;
        }

        println!("Recording requests: {state:?}");
    }

    fn enable_request_recording(&mut self, path: std::path::PathBuf) {
        if self.replay_requests {
            self.record_requests = false;
            eprintln!("Request recording cannot be enabled during replay");
            return;
        }

        self.record_requests = match open_recording_file(&path).and_then(|file| {
            drop(file);
            read_request_entries(&path).map(|_| ())
        }) {
            Ok(()) => {
                self.requests_path = path;
                true
            }
            Err(error) => {
                eprintln!("Request recording could not be enabled: {error}");
                false
            }
        };
    }

    pub fn replay_requests(&mut self, state: bool) {
        self.set_replay_requests(state, ReplayMode::RandomDemo);
    }

    /// Replay each request's responses in their recorded order.
    /// Different request types advance independently; this is not global chronology.
    pub fn replay_requests_per_request_in_recorded_order(&mut self, state: bool) {
        let mode = if state {
            ReplayMode::OrderedByRequest
        } else {
            ReplayMode::RandomDemo
        };
        self.set_replay_requests(state, mode);
    }

    fn set_replay_requests(&mut self, state: bool, mode: ReplayMode) {
        // stop recording when replaying
        if state {
            self.record_requests = false;
        }

        self.replay_requests = state;
        self.replay_snapshot = ReplaySnapshotState::Unloaded;
        self.replay_mode = mode;
        println!("Replaying requests: {state:?}");
    }

    pub(crate) fn record_request_if_enabled(&mut self, request: &Command, response: &Response) {
        if !self.record_requests {
            return;
        }

        if let Err(error) = self.save_request(request, response) {
            eprintln!("Request recording stopped after a storage error: {error}");
            self.record_requests = false;
        }
    }

    fn save_request(&self, request: &Command, response: &Response) -> io::Result<()> {
        let mut entries = read_request_entries(&self.requests_path)?;
        entries.push(json!({
            "request": request.as_string(),
            "request_type": request.command_type(),
            "response": response.raw_response.as_deref().unwrap_or("")
        }));

        let serialized = serde_json::to_vec_pretty(&entries)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        if serialized.len() as u64 > MAX_REQUEST_RECORDING_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "request recording reached its size limit",
            ));
        }

        write_file_atomically(&self.requests_path, &serialized)
    }

    pub(crate) fn get_recorded_response(
        &mut self,
        request: &Command,
    ) -> Result<Response, ReplayError> {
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
        if !candidate_indices
            .iter()
            .any(|&index| matches_request(&snapshot.entries[index], &request_payload, request_type))
        {
            return Err(ReplayError::CommandTypeMismatch);
        }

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
                    .ok_or(ReplayError::EndOfRequestStream)?;
                snapshot
                    .next_by_request
                    .insert(key, position.saturating_add(1));
                index
            }
        };

        let recorded_type = snapshot.entries[selected_index].request_type;
        let recorded_response = snapshot.entries[selected_index].response.clone();
        if is_explicit_no_data(&recorded_response) {
            return Ok(Response::no_data());
        }

        // Old recordings omit request_type. Their parser is selected from the
        // validated command that matched the stored request payload.
        if recorded_type.unwrap_or(request_type) == CommandType::PIDCommand {
            return self
                .parse_pid_response(&recorded_response)
                .map_err(|_| ReplayError::InvalidResponse);
        }

        Ok(Response::new(recorded_response.clone(), recorded_response))
    }

    fn ensure_replay_snapshot(&mut self) {
        if !matches!(self.replay_snapshot, ReplaySnapshotState::Unloaded) {
            return;
        }

        self.replay_snapshot = match load_replay_snapshot(&self.requests_path) {
            Ok(snapshot) => ReplaySnapshotState::Loaded(snapshot),
            Err(error) => ReplaySnapshotState::Failed(error),
        };
    }
}

fn matches_request(entry: &ReplayEntry, request_payload: &str, request_type: CommandType) -> bool {
    let command_type_matches = match entry.request_type {
        Some(recorded_type) => recorded_type == request_type,
        None => true,
    };
    entry.request == request_payload && command_type_matches
}

fn load_replay_snapshot(path: &Path) -> Result<ReplaySnapshot, ReplayError> {
    let values = read_request_values(path)?;
    let entries = values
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
        entries,
        indices_by_request,
        next_by_request: HashMap::new(),
    })
}

fn parse_replay_entry(value: Value) -> Result<ReplayEntry, ReplayError> {
    validate_replay_entry(&value)?;
    let object = value.as_object().ok_or(ReplayError::InvalidSchema)?;
    let request = object
        .get("request")
        .and_then(Value::as_str)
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

fn validate_replay_entry(value: &Value) -> Result<(), ReplayError> {
    let object = value.as_object().ok_or(ReplayError::InvalidSchema)?;
    let request = object
        .get("request")
        .and_then(Value::as_str)
        .ok_or(ReplayError::InvalidSchema)?;
    if request.is_empty() || object.get("response").and_then(Value::as_str).is_none() {
        return Err(ReplayError::InvalidSchema);
    }

    match object.get("request_type") {
        None | Some(Value::Null) => Ok(()),
        Some(value) => serde_json::from_value::<CommandType>(value.clone())
            .map(|_| ())
            .map_err(|_| ReplayError::InvalidSchema),
    }
}

fn read_request_entries(path: &Path) -> io::Result<Vec<Value>> {
    let values = read_request_values(path).map_err(replay_error_to_io)?;
    values
        .iter()
        .try_for_each(validate_replay_entry)
        .map_err(replay_error_to_io)?;
    Ok(values)
}

fn read_request_values(path: &Path) -> Result<Vec<Value>, ReplayError> {
    let file = File::open(path).map_err(|error| ReplayError::RecordingIo(error.kind()))?;
    let metadata = file
        .metadata()
        .map_err(|error| ReplayError::RecordingIo(error.kind()))?;
    if !metadata.file_type().is_file() {
        return Err(ReplayError::RecordingIo(io::ErrorKind::InvalidInput));
    }
    if metadata.len() > MAX_REQUEST_RECORDING_BYTES {
        return Err(ReplayError::RecordingTooLarge);
    }

    let mut contents = Vec::new();
    file.take(MAX_REQUEST_RECORDING_BYTES + 1)
        .read_to_end(&mut contents)
        .map_err(|error| ReplayError::RecordingIo(error.kind()))?;
    if contents.len() as u64 > MAX_REQUEST_RECORDING_BYTES {
        return Err(ReplayError::RecordingTooLarge);
    }
    if contents.iter().all(u8::is_ascii_whitespace) {
        return Ok(Vec::new());
    }

    let entries: Vec<Value> =
        serde_json::from_slice(&contents).map_err(|_| ReplayError::InvalidRecording)?;
    if entries.len() > MAX_REQUEST_RECORDING_ENTRIES {
        return Err(ReplayError::InvalidRecording);
    }
    Ok(entries)
}

fn replay_error_to_io(error: ReplayError) -> io::Error {
    let kind = match error {
        ReplayError::RecordingIo(kind) => kind,
        _ => io::ErrorKind::InvalidData,
    };
    io::Error::new(kind, error)
}

fn open_recording_file(path: &Path) -> io::Result<File> {
    for _ in 0..2 {
        match fs::symlink_metadata(path) {
            Ok(metadata) if metadata.file_type().is_file() => {
                return OpenOptions::new().append(true).open(path);
            }
            Ok(_) => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "recording path is not a regular file",
                ));
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                match create_private_file(path) {
                    Ok(file) => return Ok(file),
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                    Err(error) => return Err(error),
                }
            }
            Err(error) => return Err(error),
        }
    }

    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "recording file changed while it was opened",
    ))
}

fn write_file_atomically(path: &Path, contents: &[u8]) -> io::Result<()> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));

    for _ in 0..MAX_TEMP_FILE_ATTEMPTS {
        let sequence = NEXT_TEMP_FILE_ID.fetch_add(1, Ordering::Relaxed);
        let temporary_path = parent.join(format!(
            ".obdium-requests-{}-{sequence}.tmp",
            std::process::id()
        ));
        let mut temporary_file = match create_private_file(&temporary_path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        };

        let write_result = temporary_file
            .write_all(contents)
            .and_then(|()| temporary_file.sync_all());
        drop(temporary_file);
        if let Err(error) = write_result {
            let _ = fs::remove_file(&temporary_path);
            return Err(error);
        }

        if let Err(error) = fs::rename(&temporary_path, path) {
            let _ = fs::remove_file(&temporary_path);
            return Err(error);
        }
        return Ok(());
    }

    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "could not allocate a temporary request recording file",
    ))
}

fn create_private_file(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{RuntimePaths, OBD};
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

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
        obd.requests_path = path;
        obd.replay_requests_per_request_in_recorded_order(true);
        (root, obd)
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
        std::fs::write(
            &path,
            vec![b' '; (MAX_REQUEST_RECORDING_BYTES + 1) as usize],
        )
        .expect("write oversized synthetic recording");
        let mut obd = OBD::new();

        assert_eq!(
            obd.start_ordered_replay_from(&path),
            Err(ReplayError::RecordingTooLarge)
        );

        std::fs::remove_dir_all(root).expect("remove temporary replay directory");
    }

    fn formatted_response(obd: &mut OBD, request: &Command) -> Option<String> {
        obd.get_recorded_response(request)
            .ok()
            .and_then(|response| response.formatted_response)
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
        obd.requests_path = path;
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
        obd.requests_path = root.join("missing.json");
        obd.replay_requests_per_request_in_recorded_order(true);

        assert!(matches!(
            obd.get_recorded_response(&Command::new_at(b"ATI")),
            Err(ReplayError::RecordingIo(io::ErrorKind::NotFound))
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
        obd.record_requests(true, recording_path.to_string_lossy().into_owned());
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
    fn enabling_replay_does_not_modify_bundled_fixture() {
        let root = unique_temp_dir();
        let resource_root = root.join("resources");
        std::fs::create_dir_all(&resource_root).unwrap();
        let fixture_path = resource_root.join("requests.json");
        let fixture_contents = br#"[{"request":"0100","played":true}]"#;
        std::fs::write(&fixture_path, fixture_contents).unwrap();

        let runtime_paths = RuntimePaths::new(&resource_root, root.join("user-data")).unwrap();
        let mut obd = OBD::new_with_runtime_paths(runtime_paths);

        obd.replay_requests(true);

        assert!(obd.replay_requests);
        assert_eq!(std::fs::read(&fixture_path).unwrap(), fixture_contents);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn corrupt_recording_is_preserved_and_rejected() {
        let root = unique_temp_dir();
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("requests.json");
        let original = b"not valid json";
        std::fs::write(&path, original).unwrap();
        let mut obd = OBD::new();

        obd.record_requests(true, path.to_string_lossy().into_owned());

        assert!(!obd.record_requests);
        assert_eq!(std::fs::read(&path).unwrap(), original);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn recording_replaces_atomically_and_keeps_valid_json() {
        let root = unique_temp_dir();
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("requests.json");
        let mut obd = OBD::new();
        let command = Command::new_pid(b"0100");

        obd.record_requests(true, path.to_string_lossy().into_owned());
        obd.record_request_if_enabled(&command, &Response::no_data());
        obd.record_request_if_enabled(&command, &Response::no_data());

        let entries = read_request_entries(&path).unwrap();
        assert!(obd.record_requests);
        assert_eq!(entries.len(), 2);
        assert!(entries
            .iter()
            .all(|entry| entry["request"] == command.as_string()));
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn missing_recording_file_disables_recording_without_panicking() {
        let root = unique_temp_dir();
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("requests.json");
        let mut obd = OBD::new();
        let command = Command::new_pid(b"0100");

        obd.record_requests(true, path.to_string_lossy().into_owned());
        std::fs::remove_file(&path).unwrap();
        obd.record_request_if_enabled(&command, &Response::no_data());

        assert!(!obd.record_requests);
        assert!(!path.exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn new_and_replaced_recordings_are_private() {
        use std::os::unix::fs::PermissionsExt;

        let root = unique_temp_dir();
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("requests.json");
        let mut obd = OBD::new();
        let command = Command::new_pid(b"0100");

        obd.record_requests(true, path.to_string_lossy().into_owned());
        let initial_mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        obd.record_request_if_enabled(&command, &Response::no_data());
        let replaced_mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;

        assert_eq!(initial_mode, 0o600);
        assert_eq!(replaced_mode, 0o600);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn recording_cannot_be_enabled_while_replay_is_active() {
        let (root, mut obd) = replay_fixture(json!([
            {"request": "ATI", "request_type": "ATCommand", "response": "recorded"}
        ]));
        let path = obd.requests_path.clone();
        let original = std::fs::read(&path).expect("read original recording");

        obd.record_requests(true, path.to_string_lossy().into_owned());

        assert!(!obd.record_requests);
        assert_eq!(std::fs::read(&path).expect("read recording"), original);

        std::fs::remove_dir_all(root).expect("remove temporary replay directory");
    }
}
