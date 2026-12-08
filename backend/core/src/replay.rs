use std::fs;
use std::io::{ErrorKind, Read, Seek, SeekFrom, Write};

use crate::{
    cmd::{Command, CommandType},
    obd::OBD,
    response::Response,
};
use rand::seq::IndexedRandom;
use serde_json::{json, Value};

const MAX_REPLAY_BYTES: u64 = 16 * 1024 * 1024;
const MAX_LEGACY_BACKUPS: u32 = 100;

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
    for index in 0..MAX_LEGACY_BACKUPS {
        let backup = match index {
            0 => format!("{path}.{kind}.json"),
            n => format!("{path}.{kind}.{n}.json"),
        };
        match fs::read(&backup) {
            Ok(existing) if existing == contents => return Ok(()),
            Ok(_) => continue,
            Err(error) if error.kind() == ErrorKind::NotFound => {
                return write_atomically(&backup, contents);
            }
            Err(error) => return Err(format!("cannot inspect recording backup: {error}")),
        }
    }
    Err(format!("too many {kind} recording backups"))
}

/// A parsed recording. `valid_len` is the length of the content that parsed;
/// it is shorter than the input only when the final line was torn.
struct ParsedRecording {
    entries: Vec<Value>,
    valid_len: usize,
}

/// Parses a recording in either format: the legacy JSON array or JSON Lines
/// (one object per line). Blank content is an empty recording. In JSON Lines,
/// only a final line without a terminating newline may be invalid: that is
/// the trace of an interrupted append and is reported through `valid_len`.
/// Any other invalid content is an error.
fn parse_recording_parts(contents: &[u8]) -> Result<ParsedRecording, String> {
    let first = contents.iter().find(|byte| !byte.is_ascii_whitespace());
    match first {
        None => Ok(ParsedRecording {
            entries: Vec::new(),
            valid_len: contents.len(),
        }),
        Some(b'[') => Ok(ParsedRecording {
            entries: serde_json::from_slice(contents)
                .map_err(|error| format!("recording is not valid: {error}"))?,
            valid_len: contents.len(),
        }),
        Some(_) => {
            let mut entries = Vec::new();
            let mut offset = 0;
            for line in contents.split_inclusive(|byte| *byte == b'\n') {
                let terminated = line.last() == Some(&b'\n');
                if !line.iter().all(u8::is_ascii_whitespace) {
                    match serde_json::from_slice::<Value>(line) {
                        Ok(value) if value.is_object() => entries.push(value),
                        _ if !terminated => break,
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

/// Parses a recording in either format (legacy JSON array or JSON Lines),
/// ignoring only a torn final line. Public so that every consumer of
/// recordings shares one reader for both formats.
pub fn parse_recording(contents: &[u8]) -> Result<Vec<Value>, String> {
    parse_recording_parts(contents).map(|parsed| parsed.entries)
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

fn write_atomically(path: &str, contents: &[u8]) -> Result<(), String> {
    let temporary = format!("{path}.tmp");
    let result = fs::write(&temporary, contents).and_then(|()| fs::rename(&temporary, path));
    if let Err(error) = result {
        let _ = fs::remove_file(&temporary);
        return Err(format!("cannot write recording: {error}"));
    }
    Ok(())
}

impl OBD {
    pub fn record_requests(&mut self, state: bool, path: String) {
        if state && self.replay_requests {
            self.record_requests = false;
            return;
        }
        self.recording_state = None;
        if state {
            self.requests_path = path;

            match fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&self.requests_path)
            {
                Ok(_) => {
                    self.record_requests = true;
                }
                Err(e) => {
                    println!("File creation to save requests failed: {e}. Not recording requests.");
                    self.record_requests = false;
                }
            }
        } else {
            self.record_requests = false;
        }

        println!("Recording requests: {state:?}");
    }

    pub fn replay_requests(&mut self, state: bool) {
        // stop recording when replaying
        if state {
            self.record_requests = false;
            self.recording_state = None;
        }

        self.replay_requests = state;
        println!("Replaying requests: {state:?}");
    }

    /// Appends one request/response pair to the recording.
    ///
    /// The recording is JSON Lines (BUG-018): each pair is one appended line,
    /// so the cost per request no longer grows with the recording. The first
    /// save after recording starts validates the existing file once; a legacy
    /// JSON array or a file without a trailing newline is converted to JSON
    /// Lines through an atomic rename. Never panics and never replaces a
    /// recording it cannot fully read and parse: on an unreadable, corrupted
    /// or oversized file, or a failed write, recording is disabled and the
    /// file is left as it was (BUG-019).
    pub(crate) fn save_request(&mut self, request: &Command, response: &Response) {
        if let Err(error) = self.try_save_request(request, response) {
            println!("Recording requests stopped; recording left unchanged: {error}");
            self.record_requests = false;
            self.recording_state = None;
        }
    }

    fn try_save_request(&mut self, request: &Command, response: &Response) -> Result<(), String> {
        let mut line = serde_json::to_vec(&json!({
            "request": request.as_string(),
            "request_type": request.command_type(),
            "response": response.raw_response.as_deref().unwrap_or("")
        }))
        .map_err(|e| e.to_string())?;
        line.push(b'\n');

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

    pub(crate) fn get_recorded_response(&self, request: &Command) -> Response {
        let Ok(file) = fs::File::open(&self.requests_path) else {
            return Response::no_data();
        };
        let mut contents = Vec::new();
        if file
            .take(MAX_REPLAY_BYTES + 1)
            .read_to_end(&mut contents)
            .is_err()
            || contents.len() as u64 > MAX_REPLAY_BYTES
        {
            return Response::no_data();
        }
        let Ok(entries) = parse_recording(&contents) else {
            return Response::no_data();
        };

        let payload = request.as_string();
        let kind = json!(request.command_type());
        let related: Vec<_> = entries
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

#[cfg(test)]
mod tests {
    use super::*;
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
            .set_len(MAX_REPLAY_BYTES + 1)
            .unwrap();
        obd.replay_requests(true);
        assert_eq!(
            obd.get_recorded_response(&Command::new_at(b"ATI"))
                .formatted_response
                .as_deref(),
            Some("NO DATA")
        );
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
        let response = obd.get_recorded_response(&Command::new_at(b"ATI"));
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
        let response = obd.get_recorded_response(&Command::new_pid(b"010C"));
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
        fs::remove_dir(&path).unwrap();
        obd.record_requests = true;
        obd.save_request(&command, &response);
        assert!(obd.record_requests);
        let entries = parse_recording(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(entries.len(), 1);
        fs::remove_dir_all(root).unwrap();
    }
}
