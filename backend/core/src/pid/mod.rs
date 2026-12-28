pub mod aftertreatment;
pub mod air;
pub mod diagnostics;
pub mod engine;
pub mod exhaust;
pub mod fuel;
pub(crate) mod parameter;
#[cfg(test)]
mod parameter_tests;
pub mod scaling;
pub mod sensors;

use crate::{
    isotp::{parse_elm_obd_can_reply, CanId, CanReply, IsoTpError},
    pid_support::{EcuSource, Pid00Inventory, PidSupport},
    protocol::{ProtocolSelection, CAN_11_RESPONSE_IDS, CAN_29_RESPONSE_IDS},
    Command, Error, Response, OBD,
};

#[derive(Debug, Clone, thiserror::Error)]
pub enum PidAddressError {
    #[error("configured protocol is invalid: {0}")]
    InvalidProtocol(u8),
    #[error("configured protocol does not support this CAN response layout: {0}")]
    UnsupportedProtocol(u8),
    #[error("no ECU in the current inventory reports support for PID {0:#04x}")]
    UnsupportedPid(u8),
    #[error("unexpected CAN response source for this PID request: {0:?}")]
    UnexpectedEcu(EcuSource),
}

/// Capture the eligible CAN sources before dispatch retires the PID 00 probe.
#[derive(Default)]
pub(crate) struct PidAddressing {
    width: Option<u8>,
    sources: Option<Vec<EcuSource>>,
}

impl PidAddressing {
    fn capture(obd: &OBD, pid: u8) -> Result<Self, PidAddressError> {
        // A replay record has no binding to any attached live adapter.
        if obd.replay_requests {
            return Ok(Self::default());
        }
        Self::resolve(obd.get_protocol_number(), obd.current_pid00(), Some(pid))
    }

    fn for_protocol(
        protocol_number: u8,
        inventory: Option<&Pid00Inventory>,
    ) -> Result<Self, PidAddressError> {
        let selection = ProtocolSelection::try_from(protocol_number)
            .map_err(|_| PidAddressError::InvalidProtocol(protocol_number))?;
        let protocol = match selection {
            ProtocolSelection::Manual(protocol) => Some(protocol),
            ProtocolSelection::Automatic => inventory.map(Pid00Inventory::protocol),
        };
        let width = match protocol {
            Some(protocol) => Some(
                protocol
                    .can_parameters()
                    .ok_or(PidAddressError::UnsupportedProtocol(protocol as u8))?
                    .0,
            ),
            None => None,
        };
        Ok(Self {
            width,
            sources: None,
        })
    }

    fn parse_frames(&self, data: &str) -> Result<Vec<CanReply>, Error> {
        let frames = parse_elm_obd_can_reply(data, self.width == Some(29))
            .map_err(|_| Error::InvalidResponse)?;
        self.validate(&frames)?;
        Ok(frames)
    }

    fn resolve(
        protocol_number: u8,
        inventory: Option<&Pid00Inventory>,
        pid: Option<u8>,
    ) -> Result<Self, PidAddressError> {
        let width = Self::for_protocol(protocol_number, inventory)?.width;
        let sources = inventory.map(|probe| {
            probe
                .ecus()
                .iter()
                // PID 00 says nothing about higher pages. Unknown is not unsupported.
                .filter(|ecu| {
                    pid.is_none_or(|pid| ecu.support(pid) != PidSupport::ReportedUnsupported)
                })
                .map(|ecu| ecu.source())
                .collect::<Vec<_>>()
        });
        if let Some(pid) = pid.filter(|_| sources.as_ref().is_some_and(Vec::is_empty)) {
            return Err(PidAddressError::UnsupportedPid(pid));
        }
        Ok(Self { width, sources })
    }

    fn missing_supporting_source(&self, pid: u8, observed: usize) -> bool {
        // PID 00 only confirms support for the first page. For higher PIDs
        // it constrains source identity but cannot establish who must answer.
        (1..=0x20).contains(&pid)
            && self
                .sources
                .as_ref()
                .is_some_and(|sources| observed < sources.len())
    }

    fn validate(&self, frames: &[CanReply]) -> Result<(), PidAddressError> {
        let mut width = self.width;
        for frame in frames {
            let source = EcuSource::from(frame.ecu);
            let bits = match frame.ecu {
                CanId::Standard(id) if CAN_11_RESPONSE_IDS.contains(&u32::from(id)) => 11,
                CanId::Extended(id) if CAN_29_RESPONSE_IDS.contains(&id) => 29,
                _ => return Err(PidAddressError::UnexpectedEcu(source)),
            };
            if width.is_some_and(|expected| expected != bits)
                || self
                    .sources
                    .as_ref()
                    .is_some_and(|known| !known.contains(&source))
            {
                return Err(PidAddressError::UnexpectedEcu(source));
            }
            width = Some(bits);
        }
        Ok(())
    }
}

/// A checked legacy PID read keeps transaction, framing and ECU failures
/// distinct until a caller deliberately chooses the compatibility projection.
#[derive(Debug, thiserror::Error)]
pub(crate) enum AddressedPidReadError {
    #[error("adapter or transaction failed: {0}")]
    Transport(#[source] Error),
    #[error("adapter reported no data")]
    NoData,
    #[error(transparent)]
    Address(#[from] PidAddressError),
    #[error("response framing failed: {0}")]
    Framing(#[from] IsoTpError),
    #[error("ECU {ecu:?} rejected the Mode 01 request with NRC {code:#04x}")]
    NegativeResponse { ecu: EcuSource, code: u8 },
    #[error("a supported PID source did not reply")]
    IncompleteResponders,
    #[error("more than one ECU replied to a single-ECU PID read")]
    MultipleResponders,
    #[error("response payload does not match the requested PID")]
    InvalidPayload,
    #[error("response did not contain a complete observation")]
    InvalidResponse,
}

impl OBD {
    pub(crate) fn read_addressed_pid_data_checked<const N: usize>(
        &mut self,
        pid: u8,
        command: &[u8; 4],
    ) -> Result<[u8; N], AddressedPidReadError> {
        let addressing = PidAddressing::capture(self, pid)?;
        if crate::pid::parameter::Parameter::parse(command)
            != Some(parameter::Parameter::Mode01(pid))
        {
            return Err(AddressedPidReadError::InvalidPayload);
        }
        let response = self.query_raw_pid(Command::new_pid(command));
        decode_addressed_pid_response(&response, pid, &addressing)
    }

    /// Old scalar getters intentionally project every read failure to no-data.
    /// New checked consumers must use `read_addressed_pid_data_checked`.
    fn read_addressed_pid_data<const N: usize>(
        &mut self,
        pid: u8,
        command: &[u8; 4],
    ) -> Option<[u8; N]> {
        self.read_addressed_pid_data_checked(pid, command).ok()
    }
}

fn decode_addressed_pid_response<const N: usize>(
    response: &Response,
    pid: u8,
    addressing: &PidAddressing,
) -> Result<[u8; N], AddressedPidReadError> {
    if let Some(error) = response.query_error() {
        return match error {
            Error::NoData => Err(AddressedPidReadError::NoData),
            other => Err(AddressedPidReadError::Transport(other.clone())),
        };
    }

    // Retain typed framing, ECU and NRC errors before any scalar projection.
    let raw = response
        .raw_response
        .as_deref()
        .ok_or(AddressedPidReadError::InvalidResponse)?;
    if crate::response::is_explicit_no_data(raw) {
        return Err(AddressedPidReadError::NoData);
    }
    let replies = parse_elm_obd_can_reply(raw, addressing.width == Some(29))?;
    addressing.validate(&replies)?;
    let reply = match replies.as_slice() {
        [reply] => reply,
        [] => return Err(AddressedPidReadError::NoData),
        _ => return Err(AddressedPidReadError::MultipleResponders),
    };
    if addressing.missing_supporting_source(pid, replies.len()) {
        return Err(AddressedPidReadError::IncompleteResponders);
    }
    match reply.payload.as_slice() {
        [0x7F, 0x01, code] => Err(AddressedPidReadError::NegativeResponse {
            ecu: EcuSource::from(reply.ecu),
            code: *code,
        }),
        [0x41, actual, data @ ..] if *actual == pid => data
            .try_into()
            .map_err(|_| AddressedPidReadError::InvalidPayload),
        _ => Err(AddressedPidReadError::InvalidPayload),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        decode_addressed_pid_response, AddressedPidReadError, PidAddressError, PidAddressing,
    };
    use crate::{pid_support::EcuSource, Error, Response};

    fn can11() -> PidAddressing {
        PidAddressing {
            width: Some(11),
            sources: None,
        }
    }

    fn response(raw: &str) -> Response {
        Response::new(raw.to_owned(), raw.to_owned())
    }

    #[test]
    fn addressed_pid_read_preserves_query_failures_and_no_data_separately() {
        let timeout = Response::with_query_error(Error::ReplyIdleTimeout);
        assert!(matches!(
            decode_addressed_pid_response::<1>(&timeout, 0x0C, &can11()),
            Err(AddressedPidReadError::Transport(Error::ReplyIdleTimeout))
        ));

        assert!(matches!(
            decode_addressed_pid_response::<1>(&Response::no_data(), 0x0C, &can11()),
            Err(AddressedPidReadError::NoData)
        ));
    }

    #[test]
    fn addressed_pid_read_keeps_iso_tp_and_source_errors_typed() {
        let incomplete = response("7E8 10 08 41 0C 00 01 02 03");
        assert!(matches!(
            decode_addressed_pid_response::<1>(&incomplete, 0x0C, &can11()),
            Err(AddressedPidReadError::Framing(_))
        ));

        let unexpected_source = response("7E9 03 41 0C 00");
        assert!(matches!(
            decode_addressed_pid_response::<1>(
                &unexpected_source,
                0x0C,
                &PidAddressing {
                    sources: Some(vec![EcuSource::Can11(0x7E8)]),
                    ..can11()
                }
            ),
            Err(AddressedPidReadError::Address(
                PidAddressError::UnexpectedEcu(EcuSource::Can11(0x7E9))
            ))
        ));

        let multiple = response("7E8 03 41 0C 00\r7E9 03 41 0C 01");
        assert!(matches!(
            decode_addressed_pid_response::<1>(&multiple, 0x0C, &can11()),
            Err(AddressedPidReadError::MultipleResponders)
        ));
    }

    #[test]
    fn addressed_pid_read_accepts_a_real_zero_measurement() {
        let observed = response("7E8 03 41 0C 00");
        assert!(matches!(
            decode_addressed_pid_response::<1>(
                &observed,
                0x0C,
                &PidAddressing {
                    sources: Some(vec![EcuSource::Can11(0x7E8)]),
                    ..can11()
                }
            ),
            Ok([0])
        ));
    }
}
