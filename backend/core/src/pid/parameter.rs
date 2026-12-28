//! Correlate a diagnostic reply with the command that owns the prompt.
//! Multi-ECU consumers must use the per-source decoders instead.

use super::{PidAddressError, PidAddressing};
use crate::{
    dtc_transaction::{decode_dtc_replies, DtcService},
    pid_support::Pid00Inventory,
    response::parse_hex_byte,
    Error, Response,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Parameter {
    Mode01(u8),
    Mode09(u8),
    Mode22([u8; 2]),
}

impl Parameter {
    pub(crate) fn parse(command: &[u8]) -> Option<Self> {
        match command {
            [b'0', b'1', high, low] => Some(Self::Mode01(parse_hex_byte(&[*high, *low])?)),
            [b'0', b'9', high, low] => Some(Self::Mode09(parse_hex_byte(&[*high, *low])?)),
            [b'2', b'2', a, b, c, d] => Some(Self::Mode22([
                parse_hex_byte(&[*a, *b])?,
                parse_hex_byte(&[*c, *d])?,
            ])),
            _ => None,
        }
    }

    pub(crate) fn torque_or_fuel_layout(self) -> Option<(u8, std::ops::RangeInclusive<usize>)> {
        let Self::Mode01(pid) = self else { return None };
        let lengths = super::engine::torque_data_len(pid)
            .map(|len| len..=len)
            .or_else(|| super::fuel::fuel_data_lengths(pid))?;
        Some((pid, lengths))
    }

    fn accepts_mode01_data(self, pid: u8, data: &[u8]) -> bool {
        if let Some(live) = crate::live_data::LIVE_PIDS
            .iter()
            .find(|live| live.number() == pid)
        {
            return live.decode_data(data, None).is_some();
        }
        if pid == 0x01 || pid.is_multiple_of(0x20) {
            return data.len() == 4;
        }
        // Preserve the two historical fuel-trim sizes. Other identifiers
        // still require the consumer's own exact layout, never an inferred one.
        self.torque_or_fuel_layout()
            .is_none_or(|(_, lengths)| lengths.contains(&data.len()))
    }

    fn accepts(self, payload: &[u8]) -> bool {
        match (self, payload) {
            (Self::Mode01(pid), [0x41, actual, data @ ..]) => {
                *actual == pid && !data.is_empty() && self.accepts_mode01_data(pid, data)
            }
            (Self::Mode09(pid), [0x49, actual, _, ..]) => *actual == pid,
            (Self::Mode22([high, low]), [0x62, a, b, _, ..]) => [*a, *b] == [high, low],
            (Self::Mode01(_), [0x7F, 0x01, _])
            | (Self::Mode09(_), [0x7F, 0x09, _])
            | (Self::Mode22(_), [0x7F, 0x22, _]) => true,
            _ => false,
        }
    }

    pub(crate) fn addressing(
        self,
        protocol: u8,
        inventory: Option<&Pid00Inventory>,
    ) -> Result<PidAddressing, PidAddressError> {
        // A Mode 01 support bitmap cannot describe Mode 09 or Mode 22.
        let pid = match self {
            Self::Mode01(pid) => Some(pid),
            _ => None,
        };
        PidAddressing::resolve(protocol, inventory, pid)
    }

    pub(crate) fn decode(self, raw: &str, addressing: &PidAddressing) -> Result<Response, Error> {
        let data = crate::obd::diagnostic_reply_data(raw)?;
        let frames = addressing.parse_frames(&data)?;
        let frame = match frames.as_slice() {
            [frame] => frame,
            [] => return Err(Error::InvalidResponse),
            _ => return Err(Error::MultiplePidResponders),
        };
        if let Self::Mode01(pid) = self {
            if addressing.missing_supporting_source(pid, frames.len()) {
                return Err(Error::IncompletePidResponders);
            }
        }
        if !self.accepts(&frame.payload) {
            return Err(Error::InvalidResponse);
        }
        // Keep the historical line endings of live recordings.
        Response::from_pid_payload(Some(frame.ecu), &frame.payload, data.replace('\r', "\n"))
            .ok_or(Error::InvalidResponse)
    }
}

/// The read-only terminal historically consumes DTC services through the same
/// entry point as PIDs. Keep the two contracts disjoint, including on failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReadTarget {
    Parameter(Parameter),
    TroubleCodes(DtcService),
}

impl ReadTarget {
    pub(crate) fn parse(bytes: &[u8]) -> Option<Self> {
        Parameter::parse(bytes)
            .map(Self::Parameter)
            .or_else(|| Self::trouble_codes(bytes))
    }

    pub(crate) fn trouble_codes(bytes: &[u8]) -> Option<Self> {
        [
            DtcService::Confirmed,
            DtcService::Pending,
            DtcService::Permanent,
        ]
        .into_iter()
        .find(|service| bytes == service.request())
        .map(Self::TroubleCodes)
    }

    pub(crate) fn addressing(
        self,
        protocol: u8,
        inventory: Option<&Pid00Inventory>,
    ) -> Result<PidAddressing, PidAddressError> {
        match self {
            Self::Parameter(parameter) => parameter.addressing(protocol, inventory),
            // PID 00 establishes the bus layout, not which modules store DTCs.
            Self::TroubleCodes(_) => PidAddressing::for_protocol(protocol, inventory),
        }
    }

    pub(crate) fn decode(self, raw: &str, addressing: &PidAddressing) -> Result<Response, Error> {
        let service = match self {
            Self::Parameter(parameter) => return parameter.decode(raw, addressing),
            Self::TroubleCodes(service) => service,
        };
        let data = crate::obd::diagnostic_reply_data(raw)?;
        let frames = addressing.parse_frames(&data)?;
        let replies = decode_dtc_replies(frames, service)
            .map_err(|error| Error::DtcResponse(Box::new(error)))?;
        Ok(Response {
            raw_response: Some(data.replace('\r', "\n")),
            responding_ecus: replies.into_iter().map(|reply| reply.ecu).collect(),
            ..Response::default()
        })
    }
}
