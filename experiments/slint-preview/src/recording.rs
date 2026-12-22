//! Exercise the selected replay reader through its public boundary with synthetic files.
use obdium::{ReplayError, ReplaySummary as RecordingSummary, OBD};
use std::path::Path;

const MAX_RECORDING_BYTES: u64 = 16 * 1024 * 1024;
const MAX_RECORDING_ENTRIES: usize = 100_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RecordingImportError {
    TooLarge,
    Read,
    Invalid,
}

fn import_recording(path: &Path) -> Result<RecordingSummary, RecordingImportError> {
    OBD::new()
        .start_ordered_replay_from(path)
        .map_err(|err| match err {
            ReplayError::RecordingTooLarge => RecordingImportError::TooLarge,
            ReplayError::RecordingIo(_) => RecordingImportError::Read,
            ReplayError::InvalidRecording | ReplayError::InvalidSchema => {
                RecordingImportError::Invalid
            }
            other => panic!("unexpected replay error: {other:?}"),
        })
}

mod tests {
    use super::{
        import_recording, RecordingImportError, RecordingSummary, MAX_RECORDING_BYTES,
        MAX_RECORDING_ENTRIES,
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
                entry_count: 2,
                non_empty_response_count: 1,
                empty_response_count: 1,
                incomplete_final_entry: false,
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
                entry_count: 3,
                non_empty_response_count: 0,
                empty_response_count: 3,
                incomplete_final_entry: false,
            })
        );
    }

    #[test]
    fn file_import_is_read_only_and_returns_only_the_bounded_summary() {
        let mut contents = Vec::new();
        append_writer_entry(&mut contents, "0902", "ServiceQuery", "VIN-SYNTHETIC-123");
        append_writer_entry(&mut contents, "010C", "PIDCommand", "");
        let path = TemporaryRecording::new(&contents);

        let summary = import_recording(&path.0).expect("synthetic recording can be read");

        assert_eq!(summary.entry_count, 2);
        assert_eq!(summary.non_empty_response_count, 1);
        assert_eq!(summary.empty_response_count, 1);
        assert!(!summary.incomplete_final_entry);
        assert_eq!(
            fs::read(&path.0).expect("recording remains readable"),
            contents
        );
    }

    #[test]
    fn file_import_rejects_files_over_the_limit() {
        let path = TemporaryRecording::new(&vec![b' '; MAX_RECORDING_BYTES as usize + 1]);

        assert_eq!(
            import_recording(&path.0),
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
    fn legacy_entries_without_request_type_remain_supported() {
        let contents = br#"[{"request":"010C","response":""}]"#;
        let summary = summarize_bytes(contents).expect("legacy entry omits request type");

        assert_eq!(summary.entry_count, 1);
        assert_eq!(summary.empty_response_count, 1);
        assert!(!summary.incomplete_final_entry);
    }

    #[test]
    fn entry_count_is_bounded() {
        let entry = r#"{"request":"X","request_type":"Default","response":""}"#;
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

    fn summarize_bytes(contents: &[u8]) -> Result<RecordingSummary, RecordingImportError> {
        import_recording(&TemporaryRecording::new(contents).0)
    }

    struct TemporaryRecording(PathBuf);

    fn append_writer_entry(
        contents: &mut Vec<u8>,
        request: &str,
        request_type: &str,
        response: &str,
    ) {
        let mut line = serde_json::to_vec(&serde_json::json!({
            "request": request,
            "request_type": request_type,
            "response": response,
        }))
        .expect("serialize production writer shape");
        line.push(b'\n');
        contents.extend(line);
    }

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
        let summary = summarize_bytes(torn.as_bytes()).expect("only the EOF tail is skipped");
        assert_eq!(summary.entry_count, 1);
        assert!(summary.incomplete_final_entry);
        let corrupt_middle = format!("{ENTRY_WITH_RESPONSE}\nnot json\n{ENTRY_WITH_RESPONSE}\n");
        assert_eq!(
            summarize_bytes(corrupt_middle.as_bytes()),
            Err(RecordingImportError::Invalid)
        );
    }

    #[test]
    fn final_valid_non_object_and_arbitrary_syntax_error_are_rejected() {
        let valid_non_object = format!("{ENTRY_WITH_RESPONSE}\n42");
        assert_eq!(
            summarize_bytes(valid_non_object.as_bytes()),
            Err(RecordingImportError::Invalid)
        );

        let syntax_error = format!("{ENTRY_WITH_RESPONSE}\n{{\"request\": }}");
        assert_eq!(
            summarize_bytes(syntax_error.as_bytes()),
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
