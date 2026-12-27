use crate::cmd::{Command, CommandType};
use std::time::{Duration, Instant};

const MAX_OBSERVATIONS_PER_POLL: usize = 64;

/// A validated standard OBD read identifier. It contains no adapter response data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Ord, PartialOrd)]
pub struct PollCommandId {
    service: u8,
    parameter: u16,
}

impl PollCommandId {
    pub fn service(self) -> u8 {
        self.service
    }

    pub fn parameter(self) -> u16 {
        self.parameter
    }

    /// Return the canonical validated command (for example `010C` or `22F40D`).
    pub fn command(self) -> String {
        if self.service == 0x22 {
            format!("{:02X}{:04X}", self.service, self.parameter)
        } else {
            format!("{:02X}{:02X}", self.service, self.parameter)
        }
    }

    /// Validate a typed command and return its standard diagnostic identifier.
    pub fn from_command(command: &Command) -> Option<Self> {
        if !matches!(
            command.command_type(),
            CommandType::PIDCommand | CommandType::Arbitrary
        ) {
            return None;
        }
        let bytes = command.as_slice();
        if !Command::is_parameter_read(bytes) {
            return None;
        }
        match bytes {
            [b'0', b'1', _, _] => Some(Self {
                service: u8::try_from(parse_hex(&bytes[..2])?).ok()?,
                parameter: parse_hex(&bytes[2..])?,
            }),
            [b'2', b'2', _, _, _, _] => Some(Self {
                service: 0x22,
                parameter: parse_hex(&bytes[2..])?,
            }),
            _ => None,
        }
    }
}

fn parse_hex(bytes: &[u8]) -> Option<u16> {
    bytes.iter().try_fold(0_u16, |value, byte| {
        let digit = match *byte {
            b'0'..=b'9' => *byte - b'0',
            b'A'..=b'F' => *byte - b'A' + 10,
            b'a'..=b'f' => *byte - b'a' + 10,
            _ => return None,
        };
        value.checked_mul(16)?.checked_add(u16::from(digit))
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PollQueryOutcome {
    /// A complete reply was returned; this does not assert a positive ECU payload.
    Reply,
    NoData,
    /// `OBD::query` returned a typed query error rather than a completed reply.
    TransactionError,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PollQueryObservation {
    pub command: PollCommandId,
    pub started_at: Instant,
    pub elapsed: Duration,
    pub outcome: PollQueryOutcome,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PollQueryBatch {
    pub observations: Vec<PollQueryObservation>,
    pub dropped: u64,
}

#[derive(Debug, Default)]
pub(crate) struct PollQueryCollector {
    batch: PollQueryBatch,
}

impl PollQueryCollector {
    pub(crate) fn record(&mut self, observation: PollQueryObservation) {
        if self.batch.observations.len() < MAX_OBSERVATIONS_PER_POLL {
            self.batch.observations.push(observation);
        } else {
            self.batch.dropped = self.batch.dropped.saturating_add(1);
        }
    }

    pub(crate) fn finish(self) -> PollQueryBatch {
        self.batch
    }
}

#[cfg(test)]
mod tests {
    use super::{PollCommandId, PollQueryCollector, PollQueryObservation, PollQueryOutcome};
    use crate::Command;
    use std::time::{Duration, Instant};

    #[test]
    fn command_ids_accept_only_standard_parameter_read_shapes() {
        assert_eq!(
            PollCommandId::from_command(&Command::new_pid(b"010C"))
                .map(PollCommandId::command)
                .as_deref(),
            Some("010C")
        );
        assert!(PollCommandId::from_command(&Command::new_arb("0902")).is_none());
        assert_eq!(
            PollCommandId::from_command(&Command::new_mode22(0xF40D))
                .map(PollCommandId::command)
                .as_deref(),
            Some("22F40D")
        );
        for command in ["03", "0404", "ATZ", "010G", "220F", "23F40D"] {
            assert!(PollCommandId::from_command(&Command::new_arb(command)).is_none());
        }
        assert!(PollCommandId::from_command(&Command::new_at(b"010C")).is_none());
    }

    #[test]
    fn collector_keeps_a_fixed_observation_bound_and_counts_overflow() {
        let command =
            PollCommandId::from_command(&Command::new_pid(b"010C")).expect("standard PID is valid");
        let start = Instant::now();
        let mut collector = PollQueryCollector::default();
        for index in 0..65 {
            collector.record(PollQueryObservation {
                command,
                started_at: start + Duration::from_millis(index),
                elapsed: Duration::from_millis(index),
                outcome: PollQueryOutcome::Reply,
            });
        }
        let batch = collector.finish();
        assert_eq!(batch.observations.len(), 64);
        assert_eq!(batch.dropped, 1);
    }
}
