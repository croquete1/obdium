//! Bounded, read-only summaries for user-selected request recordings.
//!
//! This module never replays requests or connects an adapter. Recorded entries
//! are only returned for offline decoding, never for display as raw data.

use serde::de::{Deserializer, SeqAccess, Visitor};
use std::fmt;
use std::fs::File;
use std::io::Read;
use std::path::Path;

const MAX_RECORDING_BYTES: u64 = 16 * 1024 * 1024;
const MAX_RECORDING_ENTRIES: usize = 100_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct RecordingSummary {
    pub(crate) incomplete: bool,
    pub(crate) entry_count: usize,
    pub(crate) non_empty_response_count: usize,
    pub(crate) empty_response_count: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RecordingImportError {
    TooLarge,
    Read,
    Invalid,
}

/// Keep the summary and offline analysis tied to the same bounded input.
pub(crate) struct ImportedRecording {
    pub(crate) summary: RecordingSummary,
    pub(crate) entries: Option<Vec<RecordingEntry>>,
}

pub(crate) fn import_recording(path: &Path) -> Result<ImportedRecording, RecordingImportError> {
    let contents = read_recording(path)?;
    let mut entries = Vec::new();
    let summary = visit_recording(&contents, &mut |entry| entries.push(entry))?;
    Ok(ImportedRecording {
        summary,
        entries: (!summary.incomplete).then_some(entries),
    })
}

fn read_recording(path: &Path) -> Result<Vec<u8>, RecordingImportError> {
    let file = File::open(path).map_err(|_| RecordingImportError::Read)?;
    let metadata = file.metadata().map_err(|_| RecordingImportError::Read)?;
    if !metadata.file_type().is_file() {
        return Err(RecordingImportError::Read);
    }
    if metadata.len() > MAX_RECORDING_BYTES {
        return Err(RecordingImportError::TooLarge);
    }

    let mut contents = Vec::new();
    file.take(MAX_RECORDING_BYTES + 1)
        .read_to_end(&mut contents)
        .map_err(|_| RecordingImportError::Read)?;
    if contents.len() as u64 > MAX_RECORDING_BYTES {
        return Err(RecordingImportError::TooLarge);
    }

    Ok(contents)
}

#[cfg(test)]
fn summarize_bytes(contents: &[u8]) -> Result<RecordingSummary, RecordingImportError> {
    visit_recording(contents, &mut |_| {})
}

fn visit_recording(
    contents: &[u8],
    accept: &mut dyn FnMut(RecordingEntry),
) -> Result<RecordingSummary, RecordingImportError> {
    if contents.len() as u64 > MAX_RECORDING_BYTES {
        return Err(RecordingImportError::TooLarge);
    }
    if contents.iter().all(u8::is_ascii_whitespace) {
        return Ok(RecordingSummary::default());
    }

    let first = contents.iter().find(|byte| !byte.is_ascii_whitespace());
    if first != Some(&b'[') {
        return summarize_json_lines(contents, accept);
    }

    let mut deserializer = serde_json::Deserializer::from_slice(contents);
    let summary = deserializer
        .deserialize_seq(RecordingVisitor(accept))
        .map_err(|_| RecordingImportError::Invalid)?;
    deserializer
        .end()
        .map_err(|_| RecordingImportError::Invalid)?;
    Ok(summary)
}

/// JSON Lines recordings (written by the core since BUG-018, #173): one entry
/// per line. Only a final line
/// without a terminating newline, after at least one valid entry, may be
/// incomplete (an interrupted append) and is flagged; any other invalid content
/// rejects the whole recording.
/// Replace with that shared reader once this chain is reconciled with main.
fn summarize_json_lines(
    contents: &[u8],
    accept: &mut dyn FnMut(RecordingEntry),
) -> Result<RecordingSummary, RecordingImportError> {
    let mut summary = RecordingSummary::default();
    for line in contents.split_inclusive(|byte| *byte == b'\n') {
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let terminated = line.last() == Some(&b'\n');
        let entry = match serde_json::from_slice::<RecordingEntry>(line) {
            Ok(entry) => entry,
            Err(error) if error.is_eof() && !terminated && summary.entry_count > 0 => {
                summary.incomplete = true;
                break;
            }
            Err(_) => return Err(RecordingImportError::Invalid),
        };
        summary.accept(entry, accept)?;
    }
    Ok(summary)
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RecordingEntry {
    pub(crate) request: String,
    request_type: RecordedCommandType,
    pub(crate) response: String,
}

#[derive(serde::Deserialize)]
enum RecordedCommandType {
    PIDCommand,
    ATCommand,
    ServiceQuery,
    Arbitrary,
    Default,
}

impl RecordingSummary {
    fn accept(
        &mut self,
        entry: RecordingEntry,
        accept: &mut dyn FnMut(RecordingEntry),
    ) -> Result<(), RecordingImportError> {
        if self.entry_count == MAX_RECORDING_ENTRIES {
            return Err(RecordingImportError::Invalid);
        }
        let _ = &entry.request_type;
        self.entry_count += 1;
        if entry.response.is_empty() {
            self.empty_response_count += 1;
        } else {
            self.non_empty_response_count += 1;
        }
        accept(entry);
        Ok(())
    }
}

struct RecordingVisitor<'a>(&'a mut dyn FnMut(RecordingEntry));

impl<'de> Visitor<'de> for RecordingVisitor<'_> {
    type Value = RecordingSummary;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a bounded list of OBDium recording entries")
    }

    fn visit_seq<A>(self, mut sequence: A) -> Result<Self::Value, A::Error>
    where
        A: SeqAccess<'de>,
    {
        let mut summary = RecordingSummary::default();
        while let Some(entry) = sequence.next_element::<RecordingEntry>()? {
            summary
                .accept(entry, self.0)
                .map_err(|_| serde::de::Error::custom("recording contains too many entries"))?;
        }
        Ok(summary)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        import_recording, summarize_bytes, RecordingImportError, RecordingSummary,
        MAX_RECORDING_BYTES, MAX_RECORDING_ENTRIES,
    };
    use std::fs::{self, OpenOptions};
    use std::io::Write;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_TEST_FILE: AtomicU64 = AtomicU64::new(0);

    const ENTRY_WITH_RESPONSE: &str =
        r#"{"request":"0902","request_type":"ServiceQuery","response":"VIN-SYNTHETIC-123"}"#;
    const ENTRY_WITHOUT_RESPONSE: &str =
        r#"{"request":"010C","request_type":"PIDCommand","response":""}"#;

    #[test]
    fn summary_contains_counts_but_never_recorded_values() {
        let contents = format!("[{ENTRY_WITH_RESPONSE},{ENTRY_WITHOUT_RESPONSE}]");
        let summary = summarize_bytes(contents.as_bytes()).expect("valid synthetic recording");

        assert_eq!(
            summary,
            RecordingSummary {
                incomplete: false,
                entry_count: 2,
                non_empty_response_count: 1,
                empty_response_count: 1,
            }
        );
        let visible_summary = format!("{summary:?}");
        assert!(!visible_summary.contains("0902"));
        assert!(!visible_summary.contains("010C"));
        assert!(!visible_summary.contains("VIN-SYNTHETIC-123"));
    }

    #[test]
    fn importer_accepts_every_recorded_command_type() {
        let entries = ["ATCommand", "Arbitrary", "Default"]
            .map(|request_type| {
                format!(
                    r#"{{"request":"synthetic","request_type":"{request_type}","response":""}}"#
                )
            })
            .join(",");
        let contents = format!("[{entries}]");

        assert_eq!(
            summarize_bytes(contents.as_bytes()),
            Ok(RecordingSummary {
                incomplete: false,
                entry_count: 3,
                non_empty_response_count: 0,
                empty_response_count: 3,
            })
        );
    }

    #[test]
    fn file_import_is_read_only_and_returns_only_the_bounded_summary() {
        let contents = format!("[{ENTRY_WITH_RESPONSE},{ENTRY_WITHOUT_RESPONSE}]").into_bytes();
        let path = TemporaryRecording::new(&contents);

        let summary = import_recording(&path.0)
            .expect("synthetic recording can be read")
            .summary;

        assert_eq!(summary.entry_count, 2);
        assert_eq!(summary.non_empty_response_count, 1);
        assert_eq!(summary.empty_response_count, 1);
        assert_eq!(
            fs::read(&path.0).expect("recording remains readable"),
            contents
        );
    }

    #[test]
    fn file_import_rejects_files_over_the_limit() {
        let path = TemporaryRecording::new(&vec![b' '; MAX_RECORDING_BYTES as usize + 1]);

        assert_eq!(
            import_recording(&path.0).map(|recording| recording.summary),
            Err(RecordingImportError::TooLarge)
        );
    }

    #[test]
    fn empty_recording_formats_produce_an_empty_summary() {
        for contents in [b"[]".as_slice(), b"  \n\t".as_slice()] {
            assert_eq!(summarize_bytes(contents), Ok(RecordingSummary::default()));
        }
    }

    #[test]
    fn malformed_schema_and_unknown_fields_are_rejected() {
        for contents in [
            b"not json".as_slice(),
            br#"[{"request":"010C","request_type":"PIDCommand","response":"","vin":"unexpected"}]"#
                .as_slice(),
            br#"[{"request":"010C","request_type":"Unknown","response":""}]"#.as_slice(),
            br#"[{"request":"010C","request_type":"PIDCommand","response":""}] []"#.as_slice(),
        ] {
            assert_eq!(
                summarize_bytes(contents),
                Err(RecordingImportError::Invalid)
            );
        }
    }

    #[test]
    fn entry_count_is_bounded() {
        let entry = r#"{"request":"","request_type":"Default","response":""}"#;
        let contents = format!(
            "[{}]",
            std::iter::repeat_n(entry, MAX_RECORDING_ENTRIES + 1)
                .collect::<Vec<_>>()
                .join(",")
        );

        assert_eq!(
            summarize_bytes(contents.as_bytes()),
            Err(RecordingImportError::Invalid)
        );
    }

    #[test]
    fn byte_limit_is_enforced_before_parsing() {
        let contents = vec![b' '; MAX_RECORDING_BYTES as usize + 1];

        assert_eq!(
            summarize_bytes(&contents),
            Err(RecordingImportError::TooLarge)
        );
    }

    struct TemporaryRecording(PathBuf);

    impl TemporaryRecording {
        fn new(contents: &[u8]) -> Self {
            loop {
                let id = NEXT_TEST_FILE.fetch_add(1, Ordering::Relaxed);
                let path = std::env::temp_dir().join(format!(
                    "obdium-recording-test-{}-{id}.json",
                    std::process::id()
                ));
                match OpenOptions::new().write(true).create_new(true).open(&path) {
                    Ok(mut file) => {
                        file.write_all(contents).expect("write synthetic recording");
                        return Self(path);
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                    Err(error) => panic!("create synthetic recording: {error}"),
                }
            }
        }
    }

    impl Drop for TemporaryRecording {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    #[test]
    fn offline_analysis_uses_the_imported_recording_even_after_replacement() {
        let path = TemporaryRecording::new(ENTRY_WITH_RESPONSE.as_bytes());
        let imported = import_recording(&path.0).unwrap();
        let summary = imported.summary;
        assert_eq!(summary.non_empty_response_count, 1);
        fs::write(&path.0, ENTRY_WITHOUT_RESPONSE).unwrap();
        let entries = imported.entries.unwrap();
        assert_eq!(entries[0].request, "0902");
        assert_eq!(entries[0].response, "VIN-SYNTHETIC-123");
    }

    #[test]
    fn offline_entries_accept_both_formats_and_reject_partial_data() {
        for data in [
            format!("[{ENTRY_WITH_RESPONSE},{ENTRY_WITHOUT_RESPONSE}]"),
            format!("{ENTRY_WITH_RESPONSE}\r\n\n{ENTRY_WITHOUT_RESPONSE}"),
        ] {
            let path = TemporaryRecording::new(data.as_bytes());
            let entries = import_recording(&path.0)
                .unwrap()
                .entries
                .expect("complete recording");
            assert_eq!(entries.len(), 2);
            assert_eq!(entries[0].request, "0902");
            assert_eq!(entries[0].response, "VIN-SYNTHETIC-123");
            assert_eq!(entries[1].request, "010C");
            assert!(entries[1].response.is_empty());
            assert_eq!(fs::read(&path.0).unwrap(), data.as_bytes());
        }
        let partial = TemporaryRecording::new(format!("{ENTRY_WITH_RESPONSE}\n{{").as_bytes());
        let imported = import_recording(&partial.0).unwrap();
        assert!(imported.summary.incomplete);
        assert!(imported.entries.is_none());
    }

    #[test]
    fn json_lines_recordings_are_summarized_like_arrays() {
        let lines = format!("{ENTRY_WITH_RESPONSE}\n{ENTRY_WITHOUT_RESPONSE}\n");
        let array = format!("[{ENTRY_WITH_RESPONSE},{ENTRY_WITHOUT_RESPONSE}]");
        assert_eq!(
            summarize_bytes(lines.as_bytes()),
            summarize_bytes(array.as_bytes())
        );
        assert_eq!(summarize_bytes(lines.as_bytes()).unwrap().entry_count, 2);
    }

    #[test]
    fn json_lines_ignore_only_a_torn_final_line() {
        let torn = format!("{ENTRY_WITH_RESPONSE}\n{{\"request\":\"01");
        let summary = summarize_bytes(torn.as_bytes()).unwrap();
        assert_eq!(summary.entry_count, 1);
        assert!(summary.incomplete);
        for tail in ["not json", "{}", "{\"extra\":1}", "{\n"] {
            let invalid = format!("{ENTRY_WITH_RESPONSE}\n{tail}");
            assert_eq!(
                summarize_bytes(invalid.as_bytes()),
                Err(RecordingImportError::Invalid)
            );
        }
        let corrupt_middle = format!("{ENTRY_WITH_RESPONSE}\nnot json\n{ENTRY_WITH_RESPONSE}\n");
        assert_eq!(
            summarize_bytes(corrupt_middle.as_bytes()),
            Err(RecordingImportError::Invalid)
        );
    }

    #[test]
    fn json_lines_keep_schema_and_count_limits() {
        let unknown =
            "{\"request\":\"ATZ\",\"request_type\":\"ATCommand\",\"response\":\"\",\"extra\":1}\n";
        assert_eq!(
            summarize_bytes(unknown.as_bytes()),
            Err(RecordingImportError::Invalid)
        );
        let too_many = format!("{ENTRY_WITH_RESPONSE}\n").repeat(MAX_RECORDING_ENTRIES + 1);
        assert_eq!(
            summarize_bytes(too_many.as_bytes()),
            Err(RecordingImportError::Invalid)
        );
    }
}
