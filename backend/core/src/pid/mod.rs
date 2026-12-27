pub mod aftertreatment;
pub mod air;
pub mod diagnostics;
pub mod engine;
pub mod exhaust;
pub mod fuel;
pub mod scaling;
pub mod sensors;

use crate::{
    isotp::{CanId, IsoTpError},
    pid_support::{EcuSource, Pid00Inventory},
    protocol::{ProtocolSelection, CAN_11_RESPONSE_IDS, CAN_29_RESPONSE_IDS},
    vin_transaction::parse_vin_replies as parse_addressed_replies,
    Command, Error, Response, OBD,
};

/// A checked legacy PID read keeps transaction, framing and ECU failures
/// distinct until a caller deliberately chooses the compatibility projection.
#[derive(Debug, thiserror::Error)]
pub(crate) enum AddressedPidReadError {
    #[error("adapter or transaction failed: {0}")]
    Transport(#[source] Error),
    #[error("adapter reported no data")]
    NoData,
    #[error("configured protocol is invalid: {0}")]
    InvalidProtocol(u8),
    #[error("configured protocol does not support this CAN response layout: {0}")]
    UnsupportedProtocol(u8),
    #[error("response framing failed: {0}")]
    Framing(#[from] IsoTpError),
    #[error("response came from an ECU outside the current inventory: {0:?}")]
    UnexpectedEcu(EcuSource),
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
        // A send retires the probe. Retain only the evidence for this read.
        let inventory = self.current_pid00();
        let protocol_number = self.get_protocol_number();
        let selection = ProtocolSelection::try_from(protocol_number)
            .map_err(|_| AddressedPidReadError::InvalidProtocol(protocol_number))?;
        let protocol = match selection {
            ProtocolSelection::Manual(protocol) => Some(protocol),
            ProtocolSelection::Automatic => inventory.map(Pid00Inventory::protocol),
        };
        let width = match protocol {
            Some(protocol) => Some(
                protocol
                    .can_parameters()
                    .ok_or(AddressedPidReadError::UnsupportedProtocol(protocol as u8))?
                    .0,
            ),
            None => None,
        };
        let sources = inventory.map(|probe| {
            probe
                .ecus()
                .iter()
                .map(|ecu| ecu.source())
                .collect::<Vec<_>>()
        });

        let response = self.query(Command::new_pid(command));
        decode_addressed_pid_response(&response, pid, width, sources.as_deref())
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
    width: Option<u8>,
    sources: Option<&[EcuSource]>,
) -> Result<[u8; N], AddressedPidReadError> {
    if let Some(error) = response.query_error() {
        return match error {
            Error::NoData => Err(AddressedPidReadError::NoData),
            other => Err(AddressedPidReadError::Transport(other.clone())),
        };
    }

    // Use the addressed frame. The flattened legacy payload can lose
    // bytes when measurement data contains the textual ECU identifier.
    let raw = response
        .raw_response
        .as_deref()
        .ok_or(AddressedPidReadError::InvalidResponse)?;
    if crate::response::is_explicit_no_data(raw) {
        return Err(AddressedPidReadError::NoData);
    }
    let replies = parse_addressed_replies(raw, width == Some(29))?;
    let reply = match replies.as_slice() {
        [reply] => reply,
        [] => return Err(AddressedPidReadError::NoData),
        _ => return Err(AddressedPidReadError::MultipleResponders),
    };
    let source = EcuSource::from(reply.ecu);
    let bits = match reply.ecu {
        CanId::Standard(id) if CAN_11_RESPONSE_IDS.contains(&u32::from(id)) => 11,
        CanId::Extended(id) if CAN_29_RESPONSE_IDS.contains(&id) => 29,
        _ => return Err(AddressedPidReadError::UnexpectedEcu(source)),
    };
    if width.is_some_and(|expected| expected != bits)
        || sources.is_some_and(|known| !known.contains(&source))
    {
        return Err(AddressedPidReadError::UnexpectedEcu(source));
    }
    match reply.payload.as_slice() {
        [0x41, actual, data @ ..] if *actual == pid => data
            .try_into()
            .map_err(|_| AddressedPidReadError::InvalidPayload),
        _ => Err(AddressedPidReadError::InvalidPayload),
    }
}

#[cfg(test)]
mod tests {
    use super::{decode_addressed_pid_response, AddressedPidReadError};
    use crate::{pid_support::EcuSource, Error, Response};

    fn response(raw: &str) -> Response {
        Response::new(raw.to_owned(), raw.to_owned())
    }

    #[test]
    fn addressed_pid_read_preserves_query_failures_and_no_data_separately() {
        let timeout = Response::with_query_error(Error::ReplyIdleTimeout);
        assert!(matches!(
            decode_addressed_pid_response::<1>(&timeout, 0x0C, Some(11), None),
            Err(AddressedPidReadError::Transport(Error::ReplyIdleTimeout))
        ));

        assert!(matches!(
            decode_addressed_pid_response::<1>(&Response::no_data(), 0x0C, Some(11), None),
            Err(AddressedPidReadError::NoData)
        ));
    }

    #[test]
    fn addressed_pid_read_keeps_iso_tp_and_source_errors_typed() {
        let incomplete = response("7E8 10 08 41 0C 00 01 02 03");
        assert!(matches!(
            decode_addressed_pid_response::<1>(&incomplete, 0x0C, Some(11), None),
            Err(AddressedPidReadError::Framing(_))
        ));

        let unexpected_source = response("7E9 03 41 0C 00");
        assert!(matches!(
            decode_addressed_pid_response::<1>(
                &unexpected_source,
                0x0C,
                Some(11),
                Some(&[EcuSource::Can11(0x7E8)])
            ),
            Err(AddressedPidReadError::UnexpectedEcu(EcuSource::Can11(
                0x7E9
            )))
        ));

        let multiple = response("7E8 03 41 0C 00\r7E9 03 41 0C 01");
        assert!(matches!(
            decode_addressed_pid_response::<1>(&multiple, 0x0C, Some(11), None),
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
                Some(11),
                Some(&[EcuSource::Can11(0x7E8)])
            ),
            Ok([0])
        ));
    }
}
