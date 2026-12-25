//! Interpret one contiguous discovery and read in a complete offline recording.
use super::{Mode06ParseError, MonitorDiscoveryError, MonitorInventory, MonitorObservation};
use crate::{obd::MAX_ADAPTER_REPLY_BYTES, replay::ReplayEntry, OBD};

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RecordedMonitorError {
    #[error("A complete ordered recording is required")]
    NoRecording,
    #[error("Missing recording entry")]
    MissingEntry,
    #[error("Unexpected request type, service or MID")]
    UnexpectedRequest,
    #[error("Invalid adapter envelope")]
    InvalidEnvelope,
    #[error("Adapter reply exceeds the recording limit")]
    ReplyTooLarge,
    #[error("No response was recorded")]
    EmptyResponse,
    #[error("MID was not advertised")]
    NotAdvertised,
    #[error(transparent)]
    Discovery(#[from] MonitorDiscoveryError),
    #[error(transparent)]
    Result(#[from] Mode06ParseError),
}

/// Remove only a matching initial echo and a single terminal prompt. Borrow the
/// remaining text so that line boundaries and ISO-TP framing stay intact.
fn reply(entry: &ReplayEntry, mid: u8) -> Result<&str, RecordedMonitorError> {
    if !entry.is_arbitrary()
        || entry.request.len() != 4
        || !entry.request.eq_ignore_ascii_case(&format!("06{mid:02X}"))
    {
        return Err(RecordedMonitorError::UnexpectedRequest);
    }
    let raw = &entry.response;
    if raw.len() > MAX_ADAPTER_REPLY_BYTES {
        return Err(RecordedMonitorError::ReplyTooLarge);
    }
    if !raw
        .bytes()
        .all(|b| b.is_ascii_graphic() || matches!(b, b' ' | b'\t' | b'\r' | b'\n'))
    {
        return Err(RecordedMonitorError::InvalidEnvelope);
    }
    let text = raw.trim_ascii();
    let text = text.strip_suffix('>').unwrap_or(text).trim_ascii_end();
    if text.contains('>') {
        return Err(RecordedMonitorError::InvalidEnvelope);
    }
    let (first, rest) = text.split_once(['\r', '\n']).unwrap_or((text, ""));
    let body = if first.trim_ascii_end().eq_ignore_ascii_case(&entry.request) {
        rest.trim_ascii()
    } else {
        text
    };
    if body.is_empty() {
        return Err(RecordedMonitorError::EmptyResponse);
    }
    Ok(body)
}

impl OBD {
    /// Read a recorded discovery starting at a one-based entry, then the
    /// immediately following selected MID. Never query, skip entries or advance
    /// replay cursors. A single snapshot cannot prove physical vehicle identity.
    pub fn recorded_mode06_monitor(
        &self,
        first_entry: usize,
        mid: u8,
    ) -> Result<Vec<MonitorObservation>, RecordedMonitorError> {
        let snapshot = self
            .complete_ordered_entries()
            .ok_or(RecordedMonitorError::NoRecording)?;
        let start = first_entry
            .checked_sub(1)
            .ok_or(RecordedMonitorError::MissingEntry)?;
        let entries = snapshot
            .get(start..)
            .ok_or(RecordedMonitorError::MissingEntry)?;
        decode(entries, mid)
    }
}

fn decode(
    entries: &[ReplayEntry],
    mid: u8,
) -> Result<Vec<MonitorObservation>, RecordedMonitorError> {
    if mid & 0x1F == 0 {
        return Err(Mode06ParseError::SupportBitmap(mid).into());
    }
    let mut entries = entries.iter();
    let mut next = |number| {
        reply(
            entries.next().ok_or(RecordedMonitorError::MissingEntry)?,
            number,
        )
    };
    let mut inventory = MonitorInventory::from_initial_reply(next(0)?)?;
    // next_base advances by 0x20 with checked arithmetic, at most seven more pages.
    while let Some(base) = inventory.next_base() {
        inventory.append_reply(next(base)?)?;
    }
    if !inventory
        .pages
        .iter()
        .any(|page| page.reports_monitor(mid) == Some(true))
    {
        return Err(RecordedMonitorError::NotAdvertised);
    }
    Ok(inventory.correlate_results(next(mid)?, mid)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mid::MonitorReadEvidence;

    fn entry(request: &str, response: &str) -> ReplayEntry {
        serde_json::from_value(
            serde_json::json!({"request":request,"response":response,"request_type":"Arbitrary"}),
        )
        .unwrap()
    }

    #[test]
    fn padded_reply_without_echo_preserves_raw_words_and_unknown_scale() {
        let entries = [
            entry("0600", "7E8 06 46 00 80 00 00 00\r>"),
            entry(
                "0601",
                "7E8 10 0A 46 01 A1 FE 80 01 \r7E8 21 00 00 FF FF 00 00 00 \r\r>",
            ),
        ];
        let rows = decode(&entries, 1).unwrap();
        let MonitorReadEvidence::Reported(records) = &rows[0].read else {
            panic!("expected monitor data");
        };
        assert_eq!(records.len(), 1);
        let record = records[0];
        assert_eq!((record.tid, record.scaling_id), (0xA1, 0xFE));
        assert_eq!(
            (record.value_raw, record.min_raw, record.max_raw),
            (0x8001, 0, 0xFFFF)
        );
        assert!(record.scale().is_none());
    }

    #[test]
    fn rejects_interleaving_unadvertised_mids_and_invalid_envelopes() {
        let start = entry("0600", "7E8 06 46 00 80 00 00 00");
        let mut entries = [start, entry("0601", "0601\rNO DATA\r>")];
        assert_eq!(
            decode(&entries, 1).unwrap()[0].read,
            MonitorReadEvidence::AdapterNoData
        );
        assert_eq!(
            decode(&entries, 2),
            Err(RecordedMonitorError::NotAdvertised)
        );
        assert_eq!(
            decode(&entries[..1], 1),
            Err(RecordedMonitorError::MissingEntry)
        );
        assert!(matches!(
            decode(&entries, 0x20),
            Err(RecordedMonitorError::Result(
                Mode06ParseError::SupportBitmap(0x20)
            ))
        ));
        entries[1] = entry("0101", "NO DATA");
        assert_eq!(
            decode(&entries, 1),
            Err(RecordedMonitorError::UnexpectedRequest)
        );
        entries[1] = serde_json::from_value(
            serde_json::json!({"request":"0601","response":"NO DATA","request_type":"ATCommand"}),
        )
        .unwrap();
        assert_eq!(
            decode(&entries, 1),
            Err(RecordedMonitorError::UnexpectedRequest)
        );
        for (raw, err) in [
            ("0601\r>", RecordedMonitorError::EmptyResponse),
            ("NO DATA\r>\rNO DATA", RecordedMonitorError::InvalidEnvelope),
            ("NO DATA\0", RecordedMonitorError::InvalidEnvelope),
        ] {
            entries[1] = entry("0601", raw);
            assert_eq!(decode(&entries, 1), Err(err));
        }
        entries[1] = entry("0601", &" ".repeat(MAX_ADAPTER_REPLY_BYTES + 1));
        assert_eq!(
            decode(&entries, 1),
            Err(RecordedMonitorError::ReplyTooLarge)
        );
        for raw in [
            "0602\rNO DATA",
            "0601\r0601\rNO DATA",
            "7E8 03 7F 06 11",
            "7E8 10 0A 46 02 80 24 00 64\r7E8 21 00 00 00 C8",
        ] {
            entries[1] = entry("0601", raw);
            assert!(matches!(
                decode(&entries, 1),
                Err(RecordedMonitorError::Result(_))
            ));
        }
        entries[0] = entry("0600", "7E8 06 46 00 80 00 00 01");
        assert_eq!(
            decode(&entries, 1),
            Err(RecordedMonitorError::UnexpectedRequest)
        );
    }
}
