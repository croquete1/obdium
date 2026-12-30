//! Explicit, bounded native recording. Only accepted operations enter the
//! buffer. Stopping isolates it from later observations and connections.
use super::{
    report::selection_current, DiagnosticSession, DiagnosticSessionError, DiagnosticSessionPhase,
};
use crate::replay::{RecordedRead, MAX_RECORDING_BYTES, MAX_REQUEST_RECORDING_ENTRIES};
use std::sync::{Arc, Weak};
use std::time::Instant;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RecordingPhase {
    #[default]
    Idle,
    Recording,
    Stopped,
    Interrupted,
    LimitReached,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecordingSummary {
    pub phase: RecordingPhase,
    pub entries: usize,
    pub bytes: usize,
}

#[derive(Default)]
struct Buffer {
    entries: usize,
    bytes: Vec<u8>,
}

/// Whole percentages of the exchange and legacy-compatible storage budgets.
/// A full bar describes capacity only. The session owns the stop decision.
pub fn recording_usage(bytes: usize, entries: usize) -> (i32, i32) {
    fn percent(value: usize, limit: usize) -> i32 {
        (value.min(limit) * 100 / limit) as i32
    }
    (
        percent(entries, MAX_REQUEST_RECORDING_ENTRIES),
        percent(
            legacy_size(bytes, entries).unwrap_or(usize::MAX),
            MAX_RECORDING_BYTES as usize,
        ),
    )
}

// The three string fields in each compact JSON line gain indentation,
// separators and spaces when exported as a pretty-printed legacy array.
// Reserve that expansion so every completed recording can be rolled back.
fn legacy_size(bytes: usize, entries: usize) -> Option<usize> {
    const ARRAY_OVERHEAD: usize = 3;
    const PER_ENTRY: usize = 24;
    bytes
        .checked_add(entries.checked_mul(PER_ENTRY)?)?
        .checked_add(ARRAY_OVERHEAD)
}

impl Buffer {
    fn append(&mut self, read: RecordedRead) -> Result<(), RecordingPhase> {
        let limit = RecordingPhase::LimitReached;
        let entries = self.entries.checked_add(read.entry_count()).ok_or(limit)?;
        let size = self
            .bytes
            .len()
            .checked_add(read.json_lines().len())
            .ok_or(limit)?;
        if entries > MAX_REQUEST_RECORDING_ENTRIES
            || legacy_size(size, entries).ok_or(limit)? > MAX_RECORDING_BYTES as usize
        {
            return Err(limit);
        }
        // Grow geometrically, keeping the whole group out on allocation failure.
        if size > self.bytes.capacity() {
            let capacity = size.checked_next_power_of_two().ok_or(limit)?;
            self.bytes
                .try_reserve_exact(capacity - self.bytes.len())
                .map_err(|_| RecordingPhase::Interrupted)?;
        }
        self.bytes.extend_from_slice(read.json_lines());
        self.entries = entries;
        Ok(())
    }
}

#[derive(Default)]
enum State {
    #[default]
    Idle,
    Active {
        generation: u64,
        buffer: Buffer,
    },
    Finished {
        phase: RecordingPhase,
        buffer: Arc<Buffer>,
        owner: Arc<()>,
    },
}

#[derive(Default)]
pub(super) struct SessionRecording(State);

impl SessionRecording {
    pub(super) fn active(&self, generation: u64) -> bool {
        matches!(&self.0, State::Active { generation: owner, .. } if *owner == generation)
    }

    pub(super) fn accept(&mut self, generation: u64, read: Option<RecordedRead>) {
        let State::Active {
            generation: owner,
            buffer,
        } = &mut self.0
        else {
            // The operator may have stopped while this read was in flight.
            return;
        };
        let result = match read {
            Some(read) if *owner == generation => buffer.append(read),
            _ => Err(RecordingPhase::Interrupted),
        };
        if let Err(phase) = result {
            self.finish(phase);
        }
    }

    pub(super) fn revoke_export(&mut self) {
        if let State::Finished { owner, .. } = &mut self.0 {
            *owner = Arc::new(());
        }
    }

    pub(super) fn finish(&mut self, phase: RecordingPhase) {
        if let State::Active { buffer, .. } = &mut self.0 {
            self.0 = State::Finished {
                phase,
                buffer: Arc::new(std::mem::take(buffer)),
                owner: Arc::new(()),
            };
        }
    }
}

/// Immutable handoff to a background file picker. An export is revoked when
/// its buffer is discarded, the session is dropped or selection times out.
#[derive(Clone)]
pub struct RecordingExport {
    owner: Weak<()>,
    requested: Instant,
    buffer: Arc<Buffer>,
}

impl RecordingExport {
    pub fn json_lines(&self) -> Option<&[u8]> {
        selection_current(&self.owner, self.requested, Instant::now())
            .then_some(self.buffer.bytes.as_slice())
    }
}

impl DiagnosticSession {
    pub fn recording_summary(&self) -> RecordingSummary {
        let (phase, buffer) = match &self.recording.0 {
            State::Idle => {
                return RecordingSummary {
                    phase: RecordingPhase::Idle,
                    entries: 0,
                    bytes: 0,
                }
            }
            State::Active { buffer, .. } => (RecordingPhase::Recording, buffer),
            State::Finished { phase, buffer, .. } => (*phase, buffer.as_ref()),
        };
        RecordingSummary {
            phase,
            entries: buffer.entries,
            bytes: buffer.bytes.len(),
        }
    }

    pub fn can_start_recording(&self) -> bool {
        let summary = self.recording_summary();
        self.phase == DiagnosticSessionPhase::Connected
            && self.pending.is_none()
            && !self.closing
            && summary.phase != RecordingPhase::Recording
            && summary.entries == 0
    }

    /// Does not query the adapter, touch a file or change probe eligibility.
    pub fn start_recording(&mut self) -> Result<(), DiagnosticSessionError> {
        if !self.can_start_recording() {
            return Err(DiagnosticSessionError::InvalidState);
        }
        self.recording.0 = State::Active {
            generation: self.generation,
            buffer: Buffer::default(),
        };
        Ok(())
    }

    /// Do not wait for, cancel or include a pending reply.
    pub fn stop_recording(&mut self) -> Result<(), DiagnosticSessionError> {
        if !self.recording.active(self.generation) {
            return Err(DiagnosticSessionError::InvalidState);
        }
        self.recording.finish(RecordingPhase::Stopped);
        Ok(())
    }

    pub fn prepare_recording_export(&self) -> Option<RecordingExport> {
        let State::Finished { owner, buffer, .. } = &self.recording.0 else {
            return None;
        };
        if self.closing || buffer.entries == 0 {
            return None;
        }
        Some(RecordingExport {
            owner: Arc::downgrade(owner),
            requested: Instant::now(),
            buffer: Arc::clone(buffer),
        })
    }

    /// A delayed acknowledgement must never clear a later recording, even
    /// if both contain exactly the same bytes. Publication has already ended.
    pub fn release_saved_recording(&mut self, saved: &RecordingExport) -> bool {
        let State::Finished { owner, buffer, .. } = &self.recording.0 else {
            return false;
        };
        if !saved.owner.ptr_eq(&Arc::downgrade(owner)) || !Arc::ptr_eq(&saved.buffer, buffer) {
            return false;
        }
        self.recording.0 = State::Idle;
        true
    }

    pub fn discard_recording(&mut self) -> Result<(), DiagnosticSessionError> {
        if !matches!(self.recording.0, State::Finished { .. }) {
            return Err(DiagnosticSessionError::InvalidState);
        }
        self.recording.0 = State::Idle;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::replay::{export_legacy_array, ReadCapture};
    use crate::Command;

    fn group(raw: &str, entries: usize) -> RecordedRead {
        let mut capture = ReadCapture::default();
        for _ in 0..entries {
            capture.sent(&Command::new_pid(b"010D"));
            capture.received(raw);
        }
        capture.finish().unwrap()
    }

    #[test]
    fn pretty_array_budget_matches_the_existing_exporter_and_checks_overflow() {
        for count in [1, 2, 10] {
            let read = group("A\r\n\\\"\t", count);
            let exported = export_legacy_array(read.json_lines()).unwrap();
            assert_eq!(
                legacy_size(read.json_lines().len(), count),
                Some(exported.len())
            );
        }
        assert_eq!(legacy_size(usize::MAX, 1), None);
        assert_eq!(legacy_size(0, usize::MAX), None);
    }

    #[test]
    fn the_entry_ceiling_rejects_an_entire_group_and_keeps_a_replayable_prefix() {
        let mut buffer = Buffer::default();
        let raw = "7E8 03 41 0D 00";
        for _ in 0..(MAX_REQUEST_RECORDING_ENTRIES - 1) / 10 {
            buffer.append(group(raw, 10)).unwrap();
        }
        buffer.append(group(raw, 9)).unwrap();
        assert_eq!(buffer.entries, MAX_REQUEST_RECORDING_ENTRIES - 1);
        let before = buffer.bytes.len();
        assert_eq!(
            buffer.append(group(raw, 2)),
            Err(RecordingPhase::LimitReached)
        );
        assert_eq!(buffer.bytes.len(), before);
        buffer.append(group(raw, 1)).unwrap();
        assert_eq!(buffer.entries, MAX_REQUEST_RECORDING_ENTRIES);
        assert_eq!(
            buffer.append(group(raw, 1)),
            Err(RecordingPhase::LimitReached)
        );
        let rows = buffer.bytes.iter().filter(|&&b| b == b'\n').count();
        assert_eq!(rows, MAX_REQUEST_RECORDING_ENTRIES);
    }

    #[test]
    fn a_full_legacy_array_is_exportable_and_the_next_group_stops_recording() {
        let mut buffer = Buffer::default();
        let ceiling = MAX_RECORDING_BYTES as usize;
        let empty = group("", 1);
        let overhead =
            legacy_size(empty.json_lines().len(), 1).unwrap() - legacy_size(0, 0).unwrap();
        let max = crate::obd::MAX_ADAPTER_REPLY_BYTES;
        let raw = "x".repeat(max);
        // Keep enough room for two last entries even when the remainder is tiny.
        while ceiling - legacy_size(buffer.bytes.len(), buffer.entries).unwrap()
            >= max + 3 * overhead
        {
            buffer.append(group(&raw, 1)).unwrap();
        }
        let space =
            ceiling - legacy_size(buffer.bytes.len(), buffer.entries).unwrap() - 2 * overhead;
        buffer.append(group(&raw[..space / 2], 1)).unwrap();
        buffer.append(group(&raw[..space - space / 2], 1)).unwrap();
        let before = buffer.bytes.len();
        let count = buffer.entries;
        let mut recording = SessionRecording(State::Active {
            generation: 1,
            buffer,
        });
        recording.accept(1, Some(group("7E8 03 41 0D 00", 1)));
        let State::Finished { phase, buffer, .. } = recording.0 else {
            panic!("capture did not stop at the byte limit");
        };
        assert_eq!(phase, RecordingPhase::LimitReached);
        assert_eq!(buffer.entries, count);
        assert_eq!(buffer.bytes.len(), before);
        assert_eq!(export_legacy_array(&buffer.bytes).unwrap().len(), ceiling);
    }
}
