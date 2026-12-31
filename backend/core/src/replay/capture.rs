//! Per-operation recording. Only the worker handling an opted-in, typed read
//! activates this collector. It never writes a file or issues a command.
use super::{Command, CommandType, MAX_ADAPTER_REPLY_BYTES};

/// A full PID inventory needs at most ten exchanges. A configured MAP/MAF
/// read adds one configuration request and one measurement request.
const MAX_EXCHANGES: usize = 8 + 2 + 2;

/// A complete, ordered group of prompt-delimited responses. The raw bytes
/// can contain identifiers and must not be logged.
pub struct RecordedRead {
    bytes: Vec<u8>,
    entries: usize,
}

impl RecordedRead {
    pub fn json_lines(&self) -> &[u8] {
        &self.bytes
    }

    pub fn entry_count(&self) -> usize {
        self.entries
    }

    /// Build a test delivery through the same bounded collector as a real probe.
    #[cfg(feature = "test-support")]
    #[doc(hidden)]
    pub fn test_probe(response: &str, protocol: &str) -> Option<Self> {
        let mut group = ReadCapture::default();
        group.sent(&Command::new_pid(b"0100"));
        group.received(response);
        group.sent(&Command::new_at(b"AT DPN"));
        group.received(protocol);
        group.finish()
    }
}

impl std::fmt::Debug for RecordedRead {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RecordedRead")
            .field("entries", &self.entries)
            .field("size", &self.bytes.len())
            .finish_non_exhaustive()
    }
}

#[derive(Default)]
pub(crate) struct ReadCapture {
    bytes: Vec<u8>,
    entries: usize,
    pending: Option<(String, CommandType)>,
    transaction_id: Option<u64>,
    failed: bool,
}

impl ReadCapture {
    pub(crate) fn for_transaction(transaction_id: u64) -> Self {
        Self {
            transaction_id: Some(transaction_id),
            ..Self::default()
        }
    }

    pub(crate) fn sent(&mut self, command: &Command) {
        if self.failed
            || self.pending.is_some()
            || self.entries >= MAX_EXCHANGES
            || !command.allowed_for_dispatch()
        {
            self.failed = true;
            return;
        }
        let kind = match (*command.command_type(), command.as_slice()) {
            (CommandType::PIDCommand, [b'0', b'1', _, _]) => CommandType::PIDCommand,
            (CommandType::ServiceQuery, b"03" | b"07" | b"0A") => CommandType::ServiceQuery,
            (CommandType::ATCommand, b"AT DPN") => CommandType::ATCommand,
            // Only the offline format uses Arbitrary for frame reads. Never
            // serialize or reconstruct the internal dispatch capability.
            (CommandType::FreezeFrameRead, _) => CommandType::Arbitrary,
            _ => {
                self.failed = true;
                return;
            }
        };
        self.pending = Some((command.as_string(), kind));
    }

    pub(crate) fn received(&mut self, response: &str) {
        let Some((request, kind)) = self.pending.take() else {
            self.failed = true;
            return;
        };
        if self.failed
            || response.len() > MAX_ADAPTER_REPLY_BYTES
            || super::write_recording_line(
                &mut self.bytes,
                &request,
                kind,
                response,
                self.transaction_id,
            )
            .is_err()
        {
            self.failed = true;
            return;
        }
        self.entries += 1;
    }

    pub(crate) fn finish(self) -> Option<RecordedRead> {
        (!self.failed && self.pending.is_none() && self.entries != 0).then_some(RecordedRead {
            bytes: self.bytes,
            entries: self.entries,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::replay::parse_recording;

    #[test]
    fn only_a_complete_bounded_group_can_leave_the_collector() {
        let request = Command::new_pid(b"010D");
        let mut group = ReadCapture::default();
        for _ in 0..MAX_EXCHANGES {
            group.sent(&request);
            group.received("7E8 03 41 0D 00");
        }
        group.sent(&request);
        group.received("7E8 03 41 0D 01");
        assert!(group.finish().is_none());

        let mut group = ReadCapture::default();
        group.sent(&request);
        group.received("7E8 03 41 0D 00");
        group.sent(&request);
        assert!(group.finish().is_none());

        let mut group = ReadCapture::default();
        group.received("unsolicited");
        group.sent(&request);
        group.received("7E8 03 41 0D 00");
        assert!(group.finish().is_none());
    }

    #[test]
    fn captured_exchanges_share_the_explicit_operation_identity() {
        let mut group = ReadCapture::for_transaction(19);
        group.sent(&Command::new_pid(b"0100"));
        group.received("7E8 06 41 00 00 21 00 01");
        group.sent(&Command::new_at(b"AT DPN"));
        group.received("A6");
        let lines = parse_recording(group.finish().unwrap().json_lines()).unwrap();
        assert_eq!(lines.len(), 2);
        assert!(lines
            .iter()
            .all(|line| line["transaction_id"] == serde_json::json!(19)));
    }

    #[test]
    fn the_reply_bound_applies_to_raw_bytes_and_json_preserves_escaping() {
        for size in [MAX_ADAPTER_REPLY_BYTES, MAX_ADAPTER_REPLY_BYTES + 1] {
            let raw = "\r\n\\\"".repeat(size / 4) + &"x".repeat(size % 4);
            let mut group = ReadCapture::default();
            group.sent(&Command::new_pid(b"010D"));
            group.received(&raw);
            let recording = group.finish();
            if size > MAX_ADAPTER_REPLY_BYTES {
                assert!(recording.is_none());
            } else {
                let recording = recording.unwrap();
                assert_eq!(
                    parse_recording(recording.json_lines()).unwrap()[0]["response"],
                    raw
                );
            }
        }
    }

    #[test]
    fn an_unexpected_command_invalidates_prior_lines_too() {
        for command in [
            Command::new_at(b"ATI"),
            Command::new_at(b"ATZ"),
            Command::new_pid(b"0902"),
            Command::new_mode22(0xF40D),
            Command::new_arb("010D"),
            Command::new_arb("020D00"),
            Command::new_pid(b"01GG"),
            Command::new_svc(b"06"),
        ] {
            let mut group = ReadCapture::default();
            group.sent(&Command::new_pid(b"0100"));
            group.received("7E8 06 41 00 80 10 00 00");
            group.sent(&command);
            group.received("unexpected");
            assert!(group.finish().is_none());
        }
    }
}
