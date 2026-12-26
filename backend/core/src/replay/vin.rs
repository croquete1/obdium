//! VIN comparison within one historical transaction. No discovery, transport or VIN lookup.
use crate::{
    cmd::Command,
    isotp::CanId,
    pid_support::EcuSource,
    protocol::recorded_can_sources_valid,
    replay::RecordedCanOutcome,
    vin_transaction::{decode_vin_payload, parse_vin_replies, VinTransactionError},
    ReplayError, OBD,
};

#[derive(Debug)]
pub struct RecordedVinRead {
    pub entry: usize,
    pub outcome: RecordedCanOutcome<RecordedVinReply>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecordedVinReply {
    pub ecu: CanId,
    pub status: RecordedVinStatus,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordedVinStatus {
    /// Equal VINs share a one-based number only within this entry.
    Group(usize),
    Negative(u8),
    Pending,
}

impl RecordedVinStatus {
    pub fn from_nrc(code: u8) -> Self {
        match code {
            0x78 => Self::Pending,
            other => Self::Negative(other),
        }
    }
}

impl OBD {
    pub fn next_ordered_vin_read(&mut self) -> Result<RecordedVinRead, ReplayError> {
        let (entry, outcome) =
            self.next_complete_can_response(&Command::new_pid(b"0902"), compare_vin_replies)?;
        Ok(RecordedVinRead { entry, outcome })
    }
}

fn compare_vin_replies(body: &str) -> Result<RecordedCanOutcome<RecordedVinReply>, ReplayError> {
    // No probe establishes a width here. Require compact, unambiguous response IDs.
    let frames = parse_vin_replies(body, false).map_err(|_| ReplayError::InvalidResponse)?;
    if !recorded_can_sources_valid(&frames) {
        return Err(ReplayError::InvalidResponse);
    }
    // Keep actual VINs local to the comparison. Never export reusable fingerprints.
    let mut groups = Vec::new();
    let mut rows = Vec::with_capacity(frames.len());
    for frame in frames {
        let ecu = frame.ecu;
        let status = match decode_vin_payload(EcuSource::from(ecu), &frame.payload) {
            Ok(vin) => {
                let number = if let Some(index) = groups.iter().position(|other| other == &vin) {
                    index + 1
                } else {
                    groups.push(vin);
                    groups.len()
                };
                RecordedVinStatus::Group(number)
            }
            Err(VinTransactionError::NegativeResponse { code, .. }) => {
                RecordedVinStatus::from_nrc(code)
            }
            Err(_) => return Err(ReplayError::InvalidResponse),
        };
        rows.push(RecordedVinReply { ecu, status });
    }
    Ok(RecordedCanOutcome::Replies(rows))
}
