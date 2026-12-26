//! Explicit Mode 02, frame 00 transactions on a previously verified CAN profile.
//! No I/O. The caller owns the session, deadline and cancellation checks at
//! every step. Separate responses for one frame are not an atomic snapshot.

use crate::diagnostics::{
    decode_identity_reply, decode_measurement_reply, recorded_measurement_pid, FreezeFrameError,
    FreezeFrameIdentity, RecordedMeasurement,
};
use crate::isotp::CanReply;
use crate::live_data::LivePid;
use crate::pid_support::{
    bitmap_support, parse_probed_can_replies, EcuPid00, EcuSource, Pid00Inventory, PidSupport,
};
use crate::protocol::ObdProtocol;
use std::collections::BTreeMap;

pub const FRAME_NUMBER: u8 = 0;

#[derive(Debug, thiserror::Error)]
pub enum FrameError {
    #[error("A verified classic CAN probe is required")]
    UnsupportedProbe,
    #[error("This parameter has no verified freeze-frame scale")]
    UnsupportedParameter,
    #[error("Unexpected Mode 02 source: {0:?}")]
    UnexpectedSource(EcuSource),
    #[error(transparent)]
    InvalidReply(#[from] FreezeFrameError),
}

#[derive(Debug, PartialEq, Eq)]
pub struct FrameSupport {
    payload: [u8; 7],
}

impl FrameSupport {
    fn decode(reply: CanReply) -> Result<Self, FreezeFrameError> {
        let payload: [u8; 7] = reply
            .payload
            .try_into()
            .map_err(|_| FreezeFrameError::UnexpectedPayload)?;
        if !matches!(payload, [0x42, 0x00, FRAME_NUMBER, ..]) {
            return Err(FreezeFrameError::UnexpectedPayload);
        }
        Ok(Self { payload })
    }

    pub fn payload(&self) -> &[u8; 7] {
        &self.payload
    }

    pub fn support(&self, pid: u8) -> PidSupport {
        let [_, _, _, a, b, c, d] = self.payload;
        bitmap_support(0, [a, b, c, d], pid)
    }
}

/// A missing reply from one source differs from adapter-wide NO DATA.
/// A negative response echoes only the service. Its PID is request context.
#[derive(Debug)]
pub enum Observation<T> {
    NotRequested,
    Unsupported,
    Missing,
    NoData,
    Negative([u8; 3]),
    Value(T),
}

#[derive(Debug)]
pub struct EcuFrame {
    pub availability: Observation<FrameSupport>,
    pub identity: Observation<FreezeFrameIdentity>,
    pub measurement: Observation<RecordedMeasurement>,
}

impl EcuFrame {
    fn plan_identity(&mut self, requested: Option<LivePid>, complete: bool) {
        let Observation::Value(report) = &self.availability else {
            return;
        };
        if report.support(0x02) != PidSupport::ReportedSupported {
            self.identity = Observation::Unsupported;
        } else if complete {
            self.identity = Observation::Missing;
        }
        if requested
            .is_some_and(|pid| report.support(pid.number()) != PidSupport::ReportedSupported)
        {
            self.measurement = Observation::Unsupported;
        }
    }

    fn plan_measurement(&mut self, pid: LivePid) {
        if matches!(&self.identity, Observation::Value(id) if id.code.is_some())
            && matches!(&self.availability, Observation::Value(report)
                if report.support(pid.number()) == PidSupport::ReportedSupported)
        {
            self.measurement = Observation::Missing;
        }
    }
}

/// Immutable result tied to the protocol, selection and sources of one request.
#[derive(Debug)]
pub struct FrameRead {
    protocol: ObdProtocol,
    requested: Option<LivePid>,
    sources: BTreeMap<EcuSource, EcuFrame>,
}

impl FrameRead {
    pub fn protocol(&self) -> ObdProtocol {
        self.protocol
    }

    pub fn requested(&self) -> Option<LivePid> {
        self.requested
    }

    pub fn sources(&self) -> &BTreeMap<EcuSource, EcuFrame> {
        &self.sources
    }
}

#[derive(Debug, Clone, Copy)]
enum Stage {
    Availability,
    Identity,
    Measurement(LivePid),
}

#[derive(Debug)]
pub struct FrameRequest {
    stage: Stage,
    read: FrameRead,
}

#[derive(Debug)]
pub enum FrameStep {
    Next(FrameRequest),
    Complete(FrameRead),
}

impl FrameRequest {
    /// Detached probe evidence can drive offline decoding only.
    pub fn from_probe(
        probe: &Pid00Inventory,
        requested: Option<LivePid>,
    ) -> Result<Self, FrameError> {
        Self::new(probe.protocol(), probe.ecus(), requested)
    }

    pub(crate) fn new(
        protocol: ObdProtocol,
        ecus: &[EcuPid00],
        requested: Option<LivePid>,
    ) -> Result<Self, FrameError> {
        let Some((width, _)) = protocol.can_parameters() else {
            return Err(FrameError::UnsupportedProbe);
        };
        if ecus.is_empty()
            || ecus.iter().any(|ecu| {
                !matches!(
                    (width, ecu.source()),
                    (11, EcuSource::Can11(_)) | (29, EcuSource::Can29(_))
                )
            })
        {
            return Err(FrameError::UnsupportedProbe);
        }
        if requested.is_some_and(|pid| recorded_measurement_pid(pid.number()) != Some(pid)) {
            return Err(FrameError::UnsupportedParameter);
        }
        let sources: BTreeMap<_, _> = ecus
            .iter()
            .map(|ecu| {
                (
                    ecu.source(),
                    EcuFrame {
                        availability: Observation::Missing,
                        identity: Observation::NotRequested,
                        measurement: Observation::NotRequested,
                    },
                )
            })
            .collect();
        if sources.len() != ecus.len() {
            return Err(FrameError::UnsupportedProbe);
        }
        Ok(Self {
            stage: Stage::Availability,
            read: FrameRead {
                protocol,
                requested,
                sources,
            },
        })
    }

    pub fn command(&self) -> String {
        let pid = match self.stage {
            Stage::Availability => 0x00,
            Stage::Identity => 0x02,
            Stage::Measurement(pid) => pid.number(),
        };
        format!("02{pid:02X}{FRAME_NUMBER:02X}")
    }

    /// Consuming the request prevents a second delivery to the same step.
    /// No follow-up on an incomplete transaction, a refusal or NRC 78.
    pub fn advance(mut self, raw: &str) -> Result<FrameStep, FrameError> {
        if raw.len() > crate::isotp::MAX_ELM_REPLY_BYTES {
            return Err(
                FreezeFrameError::Transport(crate::isotp::IsoTpError::ReplyTooLarge).into(),
            );
        }
        let sources = &mut self.read.sources;
        match self.stage {
            Stage::Availability => {
                let complete = observe(
                    sources,
                    raw,
                    |row| &mut row.availability,
                    FrameSupport::decode,
                )?;
                for row in sources.values_mut() {
                    row.plan_identity(self.read.requested, complete);
                }
                if sources
                    .values()
                    .any(|row| matches!(row.identity, Observation::Missing))
                {
                    self.stage = Stage::Identity;
                    return Ok(FrameStep::Next(self));
                }
            }
            Stage::Identity => {
                let complete = observe(
                    sources,
                    raw,
                    |row| &mut row.identity,
                    |reply| decode_identity_reply(reply, Some(FRAME_NUMBER)),
                )?;
                if let Some(pid) = self.read.requested.filter(|_| complete) {
                    for row in sources.values_mut() {
                        row.plan_measurement(pid);
                    }
                    if sources
                        .values()
                        .any(|row| matches!(row.measurement, Observation::Missing))
                    {
                        self.stage = Stage::Measurement(pid);
                        return Ok(FrameStep::Next(self));
                    }
                }
            }
            Stage::Measurement(pid) => {
                observe(
                    sources,
                    raw,
                    |row| &mut row.measurement,
                    |reply| decode_measurement_reply(reply, pid, FRAME_NUMBER),
                )?;
            }
        }
        Ok(FrameStep::Complete(self.read))
    }
}

fn observe<T>(
    sources: &mut BTreeMap<EcuSource, EcuFrame>,
    raw: &str,
    slot: fn(&mut EcuFrame) -> &mut Observation<T>,
    decode: impl Fn(CanReply) -> Result<T, FreezeFrameError>,
) -> Result<bool, FrameError> {
    let expected: Vec<_> = sources
        .iter_mut()
        .filter_map(|(&source, row)| matches!(slot(row), Observation::Missing).then_some(source))
        .collect();
    if crate::response::is_explicit_no_data(raw) {
        for row in sources.values_mut() {
            if matches!(slot(row), Observation::Missing) {
                *slot(row) = Observation::NoData;
            }
        }
        return Ok(false);
    }
    let replies = parse_probed_can_replies(
        raw,
        &expected,
        |error| FrameError::InvalidReply(FreezeFrameError::Transport(error)),
        FrameError::UnexpectedSource,
    )?;
    let mut complete = replies.len() == expected.len();
    for reply in replies {
        let source = EcuSource::from(reply.ecu);
        let row = sources
            .get_mut(&source)
            .ok_or(FrameError::UnexpectedSource(source))?;
        *slot(row) = if let [0x7F, 0x02, nrc] = reply.payload.as_slice() {
            complete = false;
            Observation::Negative([0x7F, 0x02, *nrc])
        } else {
            Observation::Value(decode(reply)?)
        };
    }
    Ok(complete)
}

#[cfg(test)]
mod tests;
