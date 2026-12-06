use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::{
    cmd::{Command, CommandType},
    obd::OBD,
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
        if self.replay_requests {
            self.record_requests = false;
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
        // stop recording when replaying
        if state {
            self.record_requests = false;
        }

        self.replay_requests = state;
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

    pub(crate) fn get_recorded_response(&self, request: &Command) -> Response {
        let contents_json = match read_request_entries(&self.requests_path) {
            Ok(entries) => entries,
            Err(_) => return Response::no_data(),
        };

        let payload = request.as_string();
        let kind = json!(request.command_type());
        let related: Vec<_> = contents_json
            .iter()
            .filter(|value| {
                value["request"].as_str() == Some(payload.as_str())
                    && (value["request_type"].is_null() || value["request_type"] == kind)
                    && value["response"].is_string()
            })
            .collect();

        let Some(value) = related.choose(&mut rand::rng()) else {
            return Response::no_data();
        };
        let Some(raw) = value["response"].as_str() else {
            return Response::no_data();
        };
        if *request.command_type() == CommandType::PIDCommand {
            return self
                .parse_pid_response(raw)
                .unwrap_or_else(|_| Response::no_data());
        }
        Response::new(raw.to_string(), raw.to_string())
    }
}

fn read_request_entries(path: &Path) -> io::Result<Vec<Value>> {
    if !fs::symlink_metadata(path)?.file_type().is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "request recording path is not a regular file",
        ));
    }
    let file = File::open(path)?;
    let metadata = file.metadata()?;
    if !metadata.file_type().is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "request recording path is not a regular file",
        ));
    }
    if metadata.len() > MAX_REQUEST_RECORDING_BYTES {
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

    fn fixture(entries: Value) -> (PathBuf, OBD) {
        let id = NEXT_TEMP_DIR.fetch_add(1, Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("obdium-legacy-replay-{}-{id}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let path = root.join("requests.json");
        fs::write(&path, serde_json::to_vec(&entries).unwrap()).unwrap();
        let mut obd = OBD::new();
        obd.requests_path = path;
        (root, obd)
    }

    #[test]
    fn legacy_pid_record_is_decoded_by_the_requested_type() {
        let (root, mut obd) = fixture(json!([
            {"request":"010C","response":"7E8 04 41 0C 1A F8\r"},
            {"request":"010C","request_type":"ATCommand","response":"wrong type"}
        ]));
        obd.replay_requests(true);
        let response = obd.get_recorded_response(&Command::new_pid(b"010C"));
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
                .formatted_response
                .as_deref(),
            Some("NO DATA")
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
                .formatted_response
                .as_deref(),
            Some("NO DATA")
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
            .set_len(MAX_REQUEST_RECORDING_BYTES + 1)
            .unwrap();
        obd.replay_requests(true);
        assert_eq!(
            obd.get_recorded_response(&Command::new_at(b"ATI"))
                .formatted_response
                .as_deref(),
            Some("NO DATA")
        );
        assert_eq!(
            fs::metadata(&path).unwrap().len(),
            MAX_REQUEST_RECORDING_BYTES + 1
        );
        fs::remove_dir_all(root).unwrap();
    }
}
