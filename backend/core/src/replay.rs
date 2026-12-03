use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::{
    cmd::{Command, CommandType},
    obd::{ReplayMode, OBD},
    response::Response,
};
use rand::seq::IndexedRandom;
use serde_json::{json, Value};

const MAX_REQUEST_RECORDING_BYTES: u64 = 16 * 1024 * 1024;
const MAX_TEMP_FILE_ATTEMPTS: usize = 8;
static NEXT_TEMP_FILE_ID: AtomicU64 = AtomicU64::new(0);

impl OBD {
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

    /// Replay recorded responses in their original order.
    pub fn replay_requests_in_recorded_order(&mut self, state: bool) {
        let mode = if state {
            ReplayMode::Chronological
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
        self.replay_cursor = 0;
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

    pub(crate) fn get_recorded_response(&mut self, request: &Command) -> Response {
        let contents_json = match read_request_entries(&self.requests_path) {
            Ok(entries) => entries,
            Err(_) => return Response::no_data(),
        };

        if contents_json.is_empty() {
            return Response::no_data();
        }

        let request_payload = request.as_string();
        let request_type = json!(request.command_type());
        let pid_command_type = json!(CommandType::PIDCommand);
        let value = match self.replay_mode {
            ReplayMode::RandomDemo => {
                let matching_entries: Vec<&Value> = contents_json
                    .iter()
                    .filter(|value| matches_request(value, &request_payload, &request_type))
                    .collect();
                matching_entries.choose(&mut rand::rng()).copied()
            }
            ReplayMode::Chronological => {
                let next_index = self.replay_cursor;
                contents_json
                    .iter()
                    .enumerate()
                    .skip(next_index)
                    .find(|(_, value)| matches_request(value, &request_payload, &request_type))
                    .map(|(index, value)| {
                        self.replay_cursor = index.saturating_add(1);
                        value
                    })
            }
        };
        let Some(value) = value else {
            return Response::no_data();
        };

        let Some(escaped_response) = value["response"].as_str() else {
            return Response::no_data();
        };
        if value["request_type"] == pid_command_type {
            return self
                .parse_pid_response(escaped_response)
                .unwrap_or(Response::no_data());
        }
        Response::new(escaped_response.to_string(), escaped_response.to_string())
    }
}

fn matches_request(value: &Value, request_payload: &str, request_type: &Value) -> bool {
    if value["request"].as_str() != Some(request_payload) {
        return false;
    }

    let recorded_type = &value["request_type"];
    recorded_type.is_null() || recorded_type == request_type
}

fn read_request_entries(path: &Path) -> io::Result<Vec<Value>> {
    let file = File::open(path)?;
    if file.metadata()?.len() > MAX_REQUEST_RECORDING_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "request recording exceeds its size limit",
        ));
    }

    let mut contents = Vec::new();
    file.take(MAX_REQUEST_RECORDING_BYTES + 1)
        .read_to_end(&mut contents)?;
    if contents.len() as u64 > MAX_REQUEST_RECORDING_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "request recording exceeds its size limit",
        ));
    }
    if contents.iter().all(u8::is_ascii_whitespace) {
        return Ok(Vec::new());
    }

    serde_json::from_slice(&contents)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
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
        obd.replay_requests_in_recorded_order(true);
        (root, obd)
    }

    fn formatted_response(obd: &mut OBD, request: &Command) -> Option<String> {
        obd.get_recorded_response(request).formatted_response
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
        assert_eq!(
            formatted_response(&mut obd, &request).as_deref(),
            Some("NO DATA")
        );

        std::fs::remove_dir_all(root).expect("remove temporary replay directory");
    }

    #[test]
    fn unmatched_requests_do_not_advance_the_replay_cursor() {
        let (root, mut obd) = replay_fixture(json!([
            {"request": "ATI", "request_type": "ATCommand", "response": "first"},
            {"request": "ATDP", "request_type": "ATCommand", "response": "protocol"},
            {"request": "ATI", "request_type": "ATCommand", "response": "second"}
        ]));
        let missing = Command::new_at(b"ATZ");
        let request = Command::new_at(b"ATI");

        assert_eq!(
            formatted_response(&mut obd, &missing).as_deref(),
            Some("NO DATA")
        );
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
            {"request": "ATI", "request_type": "Arbitrary", "response": "wrong type"},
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
    fn restarting_replay_resets_the_ordered_cursor() {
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
        obd.replay_requests_in_recorded_order(false);
        obd.replay_requests_in_recorded_order(true);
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
        obd.connect("DEMO MODE", 0, 0)
            .expect("synthetic demo connection does not open a port");

        assert_eq!(obd.replay_mode, ReplayMode::RandomDemo);
        assert!(matches!(
            formatted_response(&mut obd, &request).as_deref(),
            Some("first" | "second")
        ));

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
}
