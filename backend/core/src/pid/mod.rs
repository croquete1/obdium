pub mod aftertreatment;
pub mod air;
pub mod diagnostics;
pub mod engine;
pub mod exhaust;
pub mod fuel;
pub mod scaling;
pub mod sensors;

use crate::{
    isotp::CanId,
    pid_support::{EcuSource, Pid00Inventory},
    protocol::{ProtocolSelection, CAN_11_RESPONSE_IDS, CAN_29_RESPONSE_IDS},
    vin_transaction::parse_vin_replies as parse_addressed_replies,
    Command, OBD,
};

impl OBD {
    fn read_addressed_pid_data<const N: usize>(
        &mut self,
        pid: u8,
        command: &[u8; 4],
    ) -> Option<[u8; N]> {
        // A send retires the probe. Retain only the evidence for this read.
        let inventory = self.current_pid00();
        let protocol = match ProtocolSelection::try_from(self.get_protocol_number()).ok()? {
            ProtocolSelection::Manual(protocol) => Some(protocol),
            ProtocolSelection::Automatic => inventory.map(Pid00Inventory::protocol),
        };
        let width = match protocol {
            Some(protocol) => Some(protocol.can_parameters()?.0),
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
        // Use the addressed frame. The flattened legacy payload can lose
        // bytes when measurement data contains the textual ECU identifier.
        let raw = response.raw_response.as_deref()?;
        let replies = parse_addressed_replies(raw, width == Some(29)).ok()?;
        let [reply] = replies.as_slice() else {
            return None;
        };
        let bits = match reply.ecu {
            CanId::Standard(id) if CAN_11_RESPONSE_IDS.contains(&u32::from(id)) => 11,
            CanId::Extended(id) if CAN_29_RESPONSE_IDS.contains(&id) => 29,
            _ => return None,
        };
        if width.is_some_and(|expected| expected != bits)
            || sources.is_some_and(|known| !known.contains(&EcuSource::from(reply.ecu)))
        {
            return None;
        }
        match reply.payload.as_slice() {
            [0x41, actual, data @ ..] if *actual == pid => data.try_into().ok(),
            _ => None,
        }
    }
}
