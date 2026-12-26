//! SAE J1979 (May 2007), section 6.9 and tables G1–G2.
//! An InfoType count is not an ISO-TP sequence number.

use super::{
    decode_characters, EcuVinReply, VinRead, VinReadStatus, VinRequest, VinTransactionError,
    VinValue, VIN_LENGTH,
};
use crate::pid_support::EcuSource;
use crate::protocol::LegacyReply;
use std::collections::BTreeMap;

const MESSAGE_COUNT: u8 = 5;
const VIN_TYPES: u8 = 0b1100_0000;

pub(crate) struct LegacyVinRequest {
    request: VinRequest,
    expected: Vec<EcuSource>,
    unsupported: Vec<EcuSource>,
}

pub(crate) enum LegacyVinStep {
    Next(LegacyVinRequest),
    Complete(VinRead),
}

impl LegacyVinRequest {
    pub(crate) fn new(expected: Vec<EcuSource>) -> Self {
        Self {
            request: VinRequest::Support,
            expected,
            unsupported: Vec::new(),
        }
    }

    pub(crate) fn command(&self) -> &'static [u8; 4] {
        self.request.command()
    }

    pub(crate) fn no_data(self) -> VinRead {
        VinRead {
            status: VinReadStatus::NoData,
            request: self.request,
            replies: Vec::new(),
            missing_sources: self.expected,
            unsupported_sources: self.unsupported,
        }
    }

    pub(crate) fn advance(
        mut self,
        frames: Vec<LegacyReply>,
    ) -> Result<LegacyVinStep, VinTransactionError> {
        use VinTransactionError::InvalidMessage;
        let mut groups = BTreeMap::<EcuSource, Vec<Vec<u8>>>::new();
        for frame in frames {
            let ecu = EcuSource::Legacy(frame.source);
            if !self.expected.contains(&ecu) {
                return Err(VinTransactionError::UnexpectedSource(ecu));
            }
            let group = groups.entry(ecu).or_default();
            if group.len() == usize::from(MESSAGE_COUNT) {
                return Err(InvalidMessage(ecu));
            }
            group.push(frame.payload);
        }

        let mut replies = Vec::new();
        let mut refusals = Vec::new();
        let mut positives = Vec::new();
        let mut missing = Vec::new();
        let mut eligible = Vec::new();
        for &ecu in &self.expected {
            let Some(messages) = groups.get(&ecu) else {
                missing.push(ecu);
                continue;
            };
            if let [only] = messages.as_slice() {
                if let [0x7F, 0x09, code] = only.as_slice() {
                    refusals.push((ecu, *code));
                    continue;
                }
            }
            match self.request {
                VinRequest::Support => {
                    let [only] = messages.as_slice() else {
                        return Err(InvalidMessage(ecu));
                    };
                    let [0x49, 0x00, 0x01, flags, _, _, _] = only.as_slice() else {
                        return Err(InvalidMessage(ecu));
                    };
                    if flags & VIN_TYPES == VIN_TYPES {
                        eligible.push(ecu);
                    } else {
                        self.unsupported.push(ecu);
                    }
                }
                VinRequest::Count => {
                    let [only] = messages.as_slice() else {
                        return Err(InvalidMessage(ecu));
                    };
                    if only.as_slice() != [0x49, 0x01, MESSAGE_COUNT] {
                        return Err(InvalidMessage(ecu));
                    }
                }
                VinRequest::Value => replies.push(EcuVinReply {
                    source: ecu,
                    vin: decode_sequence(ecu, messages)?,
                }),
            }
            positives.push(ecu);
        }
        if !refusals.is_empty() {
            return Err(VinTransactionError::Refusals {
                request: self.request,
                replies: refusals,
                positives,
            });
        }
        // Every prerequisite must be observed before issuing the next
        // functional request. An ECU that declared no support is tracked apart.
        let status = match self.request {
            VinRequest::Value => VinReadStatus::Observed,
            _ if !missing.is_empty() => VinReadStatus::Incomplete,
            VinRequest::Support if eligible.is_empty() => VinReadStatus::Unsupported,
            VinRequest::Support => {
                self.expected = eligible;
                self.request = VinRequest::Count;
                return Ok(LegacyVinStep::Next(self));
            }
            VinRequest::Count => {
                self.request = VinRequest::Value;
                return Ok(LegacyVinStep::Next(self));
            }
        };
        Ok(LegacyVinStep::Complete(VinRead {
            status,
            request: self.request,
            replies,
            missing_sources: missing,
            unsupported_sources: self.unsupported,
        }))
    }
}

fn decode_sequence(ecu: EcuSource, messages: &[Vec<u8>]) -> Result<VinValue, VinTransactionError> {
    use VinTransactionError::InvalidMessage;
    if messages.len() != usize::from(MESSAGE_COUNT) {
        return Err(InvalidMessage(ecu));
    }
    let mut bytes = Vec::with_capacity(VIN_LENGTH);
    for (number, message) in (1..=MESSAGE_COUNT).zip(messages) {
        match message.as_slice() {
            [0x49, 0x02, 1, 0, 0, 0, first] if number == 1 => bytes.push(*first),
            [0x49, 0x02, index, block @ ..]
                if number > 1 && *index == number && block.len() == 4 =>
            {
                bytes.extend_from_slice(block)
            }
            _ => return Err(InvalidMessage(ecu)),
        }
    }
    decode_characters(ecu, &bytes)
}
