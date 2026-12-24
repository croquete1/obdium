//! Read-only ISO 13400-2 (DoIP) client over an injected link.
//! Only UDS ReadDataByIdentifier can be sent. Nothing connects automatically.

use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant};

pub const DOIP_PORT: u16 = 13400;

const HEADER_BYTES: usize = 8;
const MAX_PAYLOAD_BYTES: usize = 4 + 4095;
const MAX_IGNORED_MESSAGES: usize = 32;

const GENERIC_NACK: u16 = 0x0000;
const VEHICLE_ANNOUNCEMENT: u16 = 0x0004;
const ROUTING_REQUEST: u16 = 0x0005;
const ROUTING_RESPONSE: u16 = 0x0006;
const ALIVE_REQUEST: u16 = 0x0007;
const ALIVE_RESPONSE: u16 = 0x0008;
const DIAGNOSTIC: u16 = 0x8001;
const DIAGNOSTIC_ACK: u16 = 0x8002;
const DIAGNOSTIC_NACK: u16 = 0x8003;

#[derive(Debug, thiserror::Error)]
pub enum DoipError {
    #[error("DoIP link failure: {0}")]
    Io(#[from] io::Error),
    #[error("DoIP deadline exceeded")]
    Timeout,
    #[error("Malformed or unsupported DoIP message")]
    Malformed,
    #[error("DoIP address is not a single physical ECU or tester")]
    InvalidAddress,
    #[error("Gateway rejected the message header: {0:#04x}")]
    HeaderRejected(u8),
    #[error("Routing activation refused: {0:#04x}")]
    RoutingRefused(u8),
    #[error("Gateway rejected the diagnostic message: {0:#04x}")]
    DiagnosticRejected(u8),
    #[error("ECU negative response: {0:#04x}")]
    NegativeResponse(u8),
    #[error("Response does not belong to the requested identifier")]
    UnexpectedResponse,
    #[error("Session is closed after an earlier failure")]
    Closed,
}

/// Owned byte link with an absolute deadline for every operation.
/// Implementations must release their transport when dropped.
pub trait DoipLink {
    fn send(&mut self, bytes: &[u8], deadline: Instant) -> Result<(), DoipError>;
    fn receive(&mut self, buffer: &mut [u8], deadline: Instant) -> Result<(), DoipError>;
}

fn remaining(deadline: Instant) -> Result<Duration, DoipError> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|left| !left.is_zero())
        .ok_or(DoipError::Timeout)
}

fn io_error(error: io::Error) -> DoipError {
    match error.kind() {
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut => DoipError::Timeout,
        _ => DoipError::Io(error),
    }
}

impl DoipLink for TcpStream {
    fn send(&mut self, bytes: &[u8], deadline: Instant) -> Result<(), DoipError> {
        let mut rest = bytes;
        while !rest.is_empty() {
            // Renew per write, so a slow peer cannot extend the total deadline.
            self.set_write_timeout(Some(remaining(deadline)?))?;
            match self.write(rest) {
                Ok(0) => return Err(io::Error::from(io::ErrorKind::WriteZero).into()),
                Ok(count) => rest = &rest[count..],
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(io_error(error)),
            }
        }
        remaining(deadline)?;
        Ok(())
    }

    fn receive(&mut self, buffer: &mut [u8], deadline: Instant) -> Result<(), DoipError> {
        let mut filled = 0;
        while filled < buffer.len() {
            // Renew per read, so a slow peer cannot extend the total deadline.
            self.set_read_timeout(Some(remaining(deadline)?))?;
            match self.read(&mut buffer[filled..]) {
                Ok(0) => return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into()),
                Ok(count) => filled += count,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(io_error(error)),
            }
        }
        remaining(deadline)?;
        Ok(())
    }
}

/// Limits for one session. No message can extend an exchange beyond `total`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DoipTimeouts {
    /// Connection and activation together, and each gateway acknowledgement.
    pub control: Duration,
    /// ECU response after the acknowledgement.
    pub response: Duration,
    /// ECU response after each "response pending" message.
    pub pending: Duration,
    /// One complete read, including every pending period.
    pub total: Duration,
}

impl Default for DoipTimeouts {
    fn default() -> Self {
        Self {
            control: Duration::from_secs(2),
            response: Duration::from_secs(2),
            pending: Duration::from_secs(5),
            total: Duration::from_secs(30),
        }
    }
}

fn after(timeout: Duration) -> Result<Instant, DoipError> {
    Instant::now()
        .checked_add(timeout)
        .ok_or(DoipError::Timeout)
}

/// Protocol generation, sent in every header and required in every reply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DoipVersion {
    Iso2012,
    Iso2019,
}

impl DoipVersion {
    fn byte(self) -> u8 {
        match self {
            Self::Iso2012 => 0x02,
            Self::Iso2019 => 0x03,
        }
    }
}

/// Identity reported by a gateway, not proof of its diagnostic capability.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VehicleAnnouncement {
    /// `None` when the gateway has no valid VIN to report.
    pub vin: Option<String>,
    pub logical_address: u16,
    pub entity_id: [u8; 6],
}

impl VehicleAnnouncement {
    /// Parse one complete UDP vehicle identification response.
    pub fn parse(version: DoipVersion, datagram: &[u8]) -> Result<Self, DoipError> {
        let (header, payload) = datagram
            .split_first_chunk::<HEADER_BYTES>()
            .ok_or(DoipError::Malformed)?;
        let (kind, length) = parse_header(version, header)?;
        // Optional trailing byte: VIN/GID synchronization status.
        if kind != VEHICLE_ANNOUNCEMENT
            || length != payload.len()
            || !matches!(payload.len(), 32 | 33)
        {
            return Err(DoipError::Malformed);
        }
        let vin = std::str::from_utf8(&payload[..17])
            .ok()
            .filter(|vin| vin.bytes().all(is_vin_byte))
            .map(str::to_owned);
        let mut entity_id = [0; 6];
        entity_id.copy_from_slice(&payload[19..25]);
        Ok(Self {
            vin,
            logical_address: word(payload, 17),
            entity_id,
        })
    }
}

fn is_vin_byte(byte: u8) -> bool {
    matches!(byte, b'0'..=b'9' | b'A'..=b'Z') && !matches!(byte, b'I' | b'O' | b'Q')
}

fn word(bytes: &[u8], at: usize) -> u16 {
    u16::from_be_bytes([bytes[at], bytes[at + 1]])
}

fn parse_header(
    version: DoipVersion,
    header: &[u8; HEADER_BYTES],
) -> Result<(u16, usize), DoipError> {
    let length = u32::from_be_bytes([header[4], header[5], header[6], header[7]]);
    let length = usize::try_from(length).map_err(|_| DoipError::Malformed)?;
    if header[0] != version.byte() || header[1] != !header[0] || length > MAX_PAYLOAD_BYTES {
        return Err(DoipError::Malformed);
    }
    Ok((word(header, 2), length))
}

fn is_tester(address: u16) -> bool {
    (0x0e00..=0x0fff).contains(&address)
}

fn is_ecu(address: u16) -> bool {
    // E000..=E3FF are functional groups, never a single ECU.
    (0x0001..=0x0dff).contains(&address) || (0x1000..=0x7fff).contains(&address)
}

/// One activated tester session. Any ambiguous failure closes it, so a late
/// reply can never be attributed to a newer request.
pub struct DoipClient<L: DoipLink, C = fn() -> Instant> {
    now: C,
    link: Option<L>,
    version: DoipVersion,
    tester: u16,
    timeouts: DoipTimeouts,
}

impl DoipClient<TcpStream> {
    /// Connect to an address the operator explicitly selected.
    pub fn connect(
        address: SocketAddr,
        version: DoipVersion,
        tester: u16,
        timeouts: DoipTimeouts,
    ) -> Result<Self, DoipError> {
        if !is_tester(tester) {
            return Err(DoipError::InvalidAddress);
        }
        let deadline = after(timeouts.control)?;
        let stream =
            TcpStream::connect_timeout(&address, remaining(deadline)?).map_err(io_error)?;
        Self::activate_by(stream, version, tester, timeouts, deadline, Instant::now)
    }
}

impl<L: DoipLink> DoipClient<L> {
    /// Request default routing activation. Activation that needs authentication
    /// or in-vehicle confirmation is refused, never bypassed.
    pub fn activate(
        link: L,
        version: DoipVersion,
        tester: u16,
        timeouts: DoipTimeouts,
    ) -> Result<Self, DoipError> {
        let deadline = after(timeouts.control)?;
        Self::activate_by(link, version, tester, timeouts, deadline, Instant::now)
    }
}

impl<L: DoipLink, C: Fn() -> Instant> DoipClient<L, C> {
    fn activate_by(
        link: L,
        version: DoipVersion,
        tester: u16,
        timeouts: DoipTimeouts,
        deadline: Instant,
        now: C,
    ) -> Result<Self, DoipError> {
        if !is_tester(tester) {
            return Err(DoipError::InvalidAddress);
        }
        let mut client = Self {
            link: Some(link),
            now,
            version,
            tester,
            timeouts,
        };
        let [high, low] = tester.to_be_bytes();
        client.send(ROUTING_REQUEST, &[high, low, 0, 0, 0, 0, 0], deadline)?;
        let payload = client.expect(ROUTING_RESPONSE, deadline)?;
        if !matches!(payload.len(), 9 | 13) || word(&payload, 0) != tester {
            return Err(DoipError::Malformed);
        }
        client.check_deadline(deadline)?;
        match payload[4] {
            0x10 => Ok(client),
            code => Err(DoipError::RoutingRefused(code)),
        }
    }

    /// Read one identifier and return the complete positive UDS response.
    pub fn read_data(&mut self, ecu: u16, did: u16) -> Result<Vec<u8>, DoipError> {
        if !is_ecu(ecu) {
            return Err(DoipError::InvalidAddress);
        }
        if self.link.is_none() {
            return Err(DoipError::Closed);
        }
        let result = self.exchange(ecu, did);
        // Only a completed exchange permits reuse. Drop the owned transport on
        // ambiguous failure, preserving the original error without retransmission.
        if !matches!(
            result,
            Ok(_) | Err(DoipError::NegativeResponse(_) | DoipError::DiagnosticRejected(_))
        ) {
            drop(self.link.take());
        }
        result
    }

    fn check_deadline(&self, deadline: Instant) -> Result<Instant, DoipError> {
        let now = (self.now)();
        (now < deadline).then_some(now).ok_or(DoipError::Timeout)
    }

    fn exchange(&mut self, ecu: u16, did: u16) -> Result<Vec<u8>, DoipError> {
        let start = (self.now)();
        let total = start
            .checked_add(self.timeouts.total)
            .ok_or(DoipError::Timeout)?;
        let mut deadline = start
            .checked_add(self.timeouts.control)
            .ok_or(DoipError::Timeout)?
            .min(total);
        let [did_high, did_low] = did.to_be_bytes();
        let mut request = Vec::with_capacity(7);
        request.extend(self.tester.to_be_bytes());
        request.extend(ecu.to_be_bytes());
        request.extend([0x22, did_high, did_low]);
        self.send(DIAGNOSTIC, &request, deadline)?;

        let mut acknowledged = false;
        for _ in 0..MAX_IGNORED_MESSAGES {
            let (kind, payload) = self.receive(deadline)?;
            if !matches!(kind, DIAGNOSTIC | DIAGNOSTIC_ACK | DIAGNOSTIC_NACK)
                || payload.len() < 5
                || word(&payload, 0) != ecu
                || word(&payload, 2) != self.tester
            {
                return Err(DoipError::UnexpectedResponse);
            }
            self.check_deadline(deadline)?;
            match (kind, &payload[4..]) {
                (DIAGNOSTIC_ACK, [0, ..]) if !acknowledged => {
                    acknowledged = true;
                    deadline = self
                        .check_deadline(deadline)?
                        .checked_add(self.timeouts.response)
                        .ok_or(DoipError::Timeout)?
                        .min(total);
                }
                (DIAGNOSTIC_NACK, [code, ..]) if !acknowledged => {
                    return Err(DoipError::DiagnosticRejected(*code));
                }
                (DIAGNOSTIC, [0x7f, 0x22, 0x78]) if acknowledged => {
                    deadline = self
                        .check_deadline(deadline)?
                        .checked_add(self.timeouts.pending)
                        .ok_or(DoipError::Timeout)?
                        .min(total);
                }
                (DIAGNOSTIC, [0x7f, 0x22, code]) if acknowledged => {
                    return Err(DoipError::NegativeResponse(*code));
                }
                (DIAGNOSTIC, [0x62, high, low, _, ..])
                    if acknowledged && [*high, *low] == [did_high, did_low] =>
                {
                    let data = payload[4..].to_vec();
                    self.check_deadline(deadline)?;
                    return Ok(data);
                }
                _ => return Err(DoipError::UnexpectedResponse),
            }
        }
        Err(DoipError::UnexpectedResponse)
    }

    fn send(&mut self, kind: u16, payload: &[u8], deadline: Instant) -> Result<(), DoipError> {
        let length = u32::try_from(payload.len()).map_err(|_| DoipError::Malformed)?;
        let version = self.version.byte();
        let mut message = Vec::with_capacity(HEADER_BYTES + payload.len());
        message.extend([version, !version]);
        message.extend(kind.to_be_bytes());
        message.extend(length.to_be_bytes());
        message.extend(payload);
        self.check_deadline(deadline)?;
        self.link
            .as_mut()
            .ok_or(DoipError::Closed)?
            .send(&message, deadline)?;
        self.check_deadline(deadline)?;
        Ok(())
    }

    fn expect(&mut self, expected: u16, deadline: Instant) -> Result<Vec<u8>, DoipError> {
        match self.receive(deadline)? {
            (kind, payload) if kind == expected => Ok(payload),
            _ => Err(DoipError::UnexpectedResponse),
        }
    }

    /// Next message, answering alive checks so the gateway keeps the session.
    fn receive(&mut self, deadline: Instant) -> Result<(u16, Vec<u8>), DoipError> {
        for _ in 0..MAX_IGNORED_MESSAGES {
            let mut header = [0; HEADER_BYTES];

            self.check_deadline(deadline)?;
            self.link
                .as_mut()
                .ok_or(DoipError::Closed)?
                .receive(&mut header, deadline)?;
            self.check_deadline(deadline)?;
            let (kind, length) = parse_header(self.version, &header)?;
            let mut payload = vec![0; length];
            self.check_deadline(deadline)?;
            self.link
                .as_mut()
                .ok_or(DoipError::Closed)?
                .receive(&mut payload, deadline)?;
            self.check_deadline(deadline)?;
            match (kind, payload.as_slice()) {
                (GENERIC_NACK, [code]) => return Err(DoipError::HeaderRejected(*code)),
                (GENERIC_NACK, _) => return Err(DoipError::Malformed),
                (ALIVE_REQUEST, []) => {
                    let tester = self.tester.to_be_bytes();
                    self.send(ALIVE_RESPONSE, &tester, deadline)?;
                }
                _ => return Ok((kind, payload)),
            }
        }
        Err(DoipError::UnexpectedResponse)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::rc::Rc;

    const TESTER: u16 = 0x0e80;
    const ECU: u16 = 0x1001;
    const ACTIVE: [u8; 9] = [0x0e, 0x80, 0x10, 0x00, 0x10, 0, 0, 0, 0];

    #[derive(Default)]
    struct FakeLinkState {
        incoming: VecDeque<u8>,
        sent: Vec<Vec<u8>>,
        deadlines: Vec<Instant>,
        dropped: bool,
        late_send: bool,
        late_at: Option<usize>,
        delivery: Option<Instant>,
    }

    #[derive(Default)]
    struct FakeLink {
        state: Rc<RefCell<FakeLinkState>>,
    }

    impl Drop for FakeLink {
        fn drop(&mut self) {
            self.state.borrow_mut().dropped = true;
        }
    }

    impl DoipLink for FakeLink {
        fn send(&mut self, bytes: &[u8], deadline: Instant) -> Result<(), DoipError> {
            if self.state.borrow().late_send {
                self.state.borrow_mut().delivery = Some(deadline);
            }
            self.state.borrow_mut().sent.push(bytes.to_vec());
            Ok(())
        }

        fn receive(&mut self, buffer: &mut [u8], deadline: Instant) -> Result<(), DoipError> {
            let mut state = self.state.borrow_mut();
            state.deadlines.push(deadline);
            if state.late_at == Some(state.deadlines.len()) {
                state.delivery = Some(deadline);
            }
            for byte in buffer {
                *byte = state.incoming.pop_front().ok_or(DoipError::Timeout)?;
            }
            Ok(())
        }
    }

    fn message(kind: u16, payload: &[u8]) -> Vec<u8> {
        let mut bytes = vec![0x02, 0xfd];
        bytes.extend(kind.to_be_bytes());
        bytes.extend((payload.len() as u32).to_be_bytes());
        bytes.extend(payload);
        bytes
    }

    fn from_ecu(kind: u16, data: &[u8]) -> Vec<u8> {
        let mut payload = vec![0x10, 0x01, 0x0e, 0x80];
        payload.extend(data);
        message(kind, &payload)
    }

    fn activate(messages: &[Vec<u8>]) -> Result<DoipClient<FakeLink>, DoipError> {
        let link = FakeLink::default();
        link.state.borrow_mut().incoming = messages.concat().into();
        let timeouts = DoipTimeouts::default();
        DoipClient::activate(link, DoipVersion::Iso2012, TESTER, timeouts)
    }

    fn client(messages: &[Vec<u8>]) -> DoipClient<FakeLink> {
        let mut all = vec![message(ROUTING_RESPONSE, &ACTIVE)];
        all.extend_from_slice(messages);
        activate(&all).unwrap()
    }

    #[test]
    fn late_send_stops_before_reading() {
        let link = FakeLink::default();
        let state = link.state.clone();
        state.borrow_mut().late_send = true;
        let start = Instant::now();
        let timeouts = DoipTimeouts::default();
        let result = DoipClient::activate_by(
            link,
            DoipVersion::Iso2012,
            TESTER,
            timeouts,
            start + timeouts.control,
            || state.borrow().delivery.unwrap_or(start),
        );
        assert!(matches!(result, Err(DoipError::Timeout)));
        assert!(state.borrow().dropped);
        assert!(state.borrow().deadlines.is_empty());
    }

    #[test]
    fn late_delivery_cannot_renew_or_publish_an_exchange() {
        for late_at in 1..=8 {
            let link = FakeLink::default();
            let state = Rc::clone(&link.state);
            state.borrow_mut().late_at = Some(late_at);
            state.borrow_mut().incoming = [
                message(ROUTING_RESPONSE, &ACTIVE),
                from_ecu(DIAGNOSTIC_ACK, &[0]),
                from_ecu(DIAGNOSTIC, &[0x7f, 0x22, 0x78]),
                from_ecu(DIAGNOSTIC, &[0x62, 0x12, 0x34, 1]),
            ]
            .concat()
            .into();
            let start = Instant::now();
            let timeouts = DoipTimeouts::default();
            let now = || state.borrow().delivery.unwrap_or(start);
            let result = DoipClient::activate_by(
                link,
                DoipVersion::Iso2012,
                TESTER,
                timeouts,
                start + timeouts.control,
                now,
            );
            if late_at <= 2 {
                assert!(matches!(result, Err(DoipError::Timeout)));
            } else {
                let mut client = result.unwrap();
                assert!(matches!(
                    client.read_data(ECU, 0x1234),
                    Err(DoipError::Timeout)
                ));
                assert!(matches!(
                    client.read_data(ECU, 0x1234),
                    Err(DoipError::Closed)
                ));
            }
            let trace = state.borrow();
            assert!(trace.dropped);
            assert_eq!(trace.sent.len(), if late_at <= 2 { 1 } else { 2 });
            assert_eq!(trace.deadlines.len(), late_at);
        }
    }

    #[test]
    fn only_a_timely_refusal_keeps_the_link_reusable() {
        for margin in [Duration::ZERO, Duration::from_nanos(1)] {
            let link = FakeLink::default();
            let state = Rc::clone(&link.state);
            state.borrow_mut().late_at = Some(6);
            state.borrow_mut().incoming = [
                message(ROUTING_RESPONSE, &ACTIVE),
                from_ecu(DIAGNOSTIC_ACK, &[0]),
                from_ecu(DIAGNOSTIC, &[0x7f, 0x22, 0x31]),
                from_ecu(DIAGNOSTIC_ACK, &[0]),
                from_ecu(DIAGNOSTIC, &[0x62, 0x12, 0x34, 1]),
            ]
            .concat()
            .into();
            let start = Instant::now();
            let timeouts = DoipTimeouts::default();
            let now = || {
                state
                    .borrow()
                    .delivery
                    .map_or(start, |deadline| deadline - margin)
            };
            let mut client = DoipClient::activate_by(
                link,
                DoipVersion::Iso2012,
                TESTER,
                timeouts,
                start + timeouts.control,
                now,
            )
            .unwrap();
            let refusal = client.read_data(ECU, 0x1234);
            if margin.is_zero() {
                assert!(matches!(refusal, Err(DoipError::Timeout)));
                assert!(state.borrow().dropped);
                assert!(matches!(
                    client.read_data(ECU, 0x1234),
                    Err(DoipError::Closed)
                ));
                assert_eq!(state.borrow().sent.len(), 2);
            } else {
                assert!(matches!(refusal, Err(DoipError::NegativeResponse(0x31))));
                assert!(!state.borrow().dropped);
                assert_eq!(
                    client.read_data(ECU, 0x1234).unwrap(),
                    [0x62, 0x12, 0x34, 1]
                );
                assert_eq!(state.borrow().sent.len(), 3);
            }
        }
    }

    #[test]
    fn reads_one_identifier_with_exact_request_bytes() {
        let mut c = client(&[
            from_ecu(DIAGNOSTIC_ACK, &[0]),
            from_ecu(DIAGNOSTIC, &[0x7f, 0x22, 0x78]),
            message(ALIVE_REQUEST, &[]),
            from_ecu(DIAGNOSTIC, &[0x62, 0x12, 0x34, 0x00]),
        ]);
        assert_eq!(c.read_data(ECU, 0x1234).unwrap(), [0x62, 0x12, 0x34, 0x00]);
        let expected = [
            message(ROUTING_REQUEST, &[0x0e, 0x80, 0, 0, 0, 0, 0]),
            message(DIAGNOSTIC, &[0x0e, 0x80, 0x10, 0x01, 0x22, 0x12, 0x34]),
            message(ALIVE_RESPONSE, &[0x0e, 0x80]),
        ];
        assert_eq!(c.link.as_ref().unwrap().state.borrow().sent, expected);
    }

    #[test]
    fn activation_requiring_confirmation_or_refused_is_not_usable() {
        for code in [0x00, 0x04, 0x11] {
            let mut payload = ACTIVE;
            payload[4] = code;
            assert!(matches!(
                activate(&[message(ROUTING_RESPONSE, &payload)]),
                Err(DoipError::RoutingRefused(found)) if found == code
            ));
        }
    }

    #[test]
    fn final_refusals_are_distinct_and_keep_the_session() {
        let mut c = client(&[
            from_ecu(DIAGNOSTIC_ACK, &[0]),
            from_ecu(DIAGNOSTIC, &[0x7f, 0x22, 0x31]),
            from_ecu(DIAGNOSTIC_NACK, &[0x06]),
        ]);
        assert!(matches!(
            c.read_data(ECU, 0x1234),
            Err(DoipError::NegativeResponse(0x31))
        ));
        assert!(matches!(
            c.read_data(ECU, 0x1234),
            Err(DoipError::DiagnosticRejected(0x06))
        ));
    }

    #[test]
    fn timeout_closes_the_session_before_a_late_reply_can_be_reused() {
        let mut c = client(&[from_ecu(DIAGNOSTIC_ACK, &[0])]);
        let state = Rc::clone(&c.link.as_ref().unwrap().state);
        assert!(matches!(c.read_data(ECU, 0x1234), Err(DoipError::Timeout)));
        assert!(c.link.is_none());
        assert!(state.borrow().dropped);
        state.borrow_mut().incoming = [
            from_ecu(DIAGNOSTIC_ACK, &[0]),
            from_ecu(DIAGNOSTIC, &[0x62, 0x12, 0x34, 1]),
        ]
        .concat()
        .into();
        assert!(matches!(c.read_data(ECU, 0x1234), Err(DoipError::Closed)));
        assert_eq!(state.borrow().sent.len(), 2);
    }

    #[test]
    fn pending_replies_renew_the_deadline_only_up_to_the_total() {
        let pending = from_ecu(DIAGNOSTIC, &[0x7f, 0x22, 0x78]);
        let mut c = client(&[from_ecu(DIAGNOSTIC_ACK, &[0]), pending]);
        c.timeouts.pending = c.timeouts.total * 2;
        let state = Rc::clone(&c.link.as_ref().unwrap().state);
        state.borrow_mut().deadlines.clear();
        let start = Instant::now();
        assert!(matches!(c.read_data(ECU, 0x1234), Err(DoipError::Timeout)));
        let end = Instant::now();
        // Header and payload of the acknowledgement and the pending reply,
        // then the header that never arrives.
        let trace = state.borrow();
        assert!(trace.dropped);
        let deadlines = &trace.deadlines;
        assert_eq!(deadlines.len(), 5);
        for (at, limit) in [
            (0, c.timeouts.control),
            (2, c.timeouts.response),
            (4, c.timeouts.total),
        ] {
            assert!((start + limit..=end + limit).contains(&deadlines[at]));
        }
    }

    #[test]
    fn replies_from_another_ecu_or_identifier_are_rejected() {
        let other_ecu = message(DIAGNOSTIC_ACK, &[0x10, 0x02, 0x0e, 0x80, 0]);
        let mut c = client(&[other_ecu]);
        assert!(matches!(
            c.read_data(ECU, 0x1234),
            Err(DoipError::UnexpectedResponse)
        ));
        let mut c = client(&[
            from_ecu(DIAGNOSTIC_ACK, &[0]),
            from_ecu(DIAGNOSTIC, &[0x62, 0x12, 0x35, 1]),
        ]);
        assert!(matches!(
            c.read_data(ECU, 0x1234),
            Err(DoipError::UnexpectedResponse)
        ));
    }

    #[test]
    fn functional_and_tester_addresses_are_never_sent() {
        let mut c = client(&[]);
        for address in [0x0000, TESTER, 0xe000, 0xffff] {
            assert!(matches!(
                c.read_data(address, 0x1234),
                Err(DoipError::InvalidAddress)
            ));
        }
        assert_eq!(c.link.as_ref().unwrap().state.borrow().sent.len(), 1);
    }

    #[test]
    fn hostile_headers_are_rejected_before_allocation() {
        let mut oversized = message(ROUTING_RESPONSE, &[]);
        oversized[4..8].copy_from_slice(&u32::MAX.to_be_bytes());
        let mut inverse = message(ROUTING_RESPONSE, &ACTIVE);
        inverse[1] = 0x02;
        let mut version = message(ROUTING_RESPONSE, &ACTIVE);
        version[..2].copy_from_slice(&[0x03, 0xfc]);
        for hostile in [oversized, inverse, version] {
            assert!(matches!(activate(&[hostile]), Err(DoipError::Malformed)));
        }
    }

    #[test]
    fn announcement_distinguishes_missing_vin() {
        let mut payload = b"TSTZZZAB1CD000001".to_vec();
        payload.extend([0x10, 0x01, 1, 2, 3, 4, 5, 6, 0, 0, 0, 0, 0, 0, 0]);
        let parse = |payload: &[u8]| {
            VehicleAnnouncement::parse(
                DoipVersion::Iso2012,
                &message(VEHICLE_ANNOUNCEMENT, payload),
            )
        };
        let found = parse(&payload).unwrap();
        assert_eq!(found.vin.as_deref(), Some("TSTZZZAB1CD000001"));
        assert_eq!(found.logical_address, ECU);
        assert_eq!(found.entity_id, [1, 2, 3, 4, 5, 6]);
        for invalid in [0xff, 0, b' ', b'O', b'a'] {
            payload[..17].fill(invalid);
            assert_eq!(parse(&payload).unwrap().vin, None);
        }
        assert!(parse(&payload[..31]).is_err());
    }

    #[test]
    fn invalid_tester_is_rejected_before_tcp_connection() {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = listener.local_addr().unwrap();
        let result =
            DoipClient::connect(address, DoipVersion::Iso2012, ECU, DoipTimeouts::default());
        assert!(matches!(result, Err(DoipError::InvalidAddress)));
        assert!(matches!(
            listener.accept(),
            Err(error) if error.kind() == io::ErrorKind::WouldBlock
        ));
    }

    #[test]
    fn invalid_tester_is_rejected_before_deadline_calculation() {
        let address = SocketAddr::from(([127, 0, 0, 1], 0));
        let timeouts = DoipTimeouts {
            control: Duration::ZERO,
            ..DoipTimeouts::default()
        };
        assert!(matches!(
            DoipClient::connect(address, DoipVersion::Iso2012, ECU, timeouts),
            Err(DoipError::InvalidAddress)
        ));
    }

    #[test]
    fn ambiguous_failure_releases_tcp_before_client_drop() {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let address = listener.local_addr().unwrap();
        let gateway = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            stream
                .set_write_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut request = [0; 15];
            stream.read_exact(&mut request).unwrap();
            stream
                .write_all(&message(ROUTING_RESPONSE, &ACTIVE))
                .unwrap();
            stream.read_exact(&mut request).unwrap();
            let unexpected = from_ecu(DIAGNOSTIC_ACK, &[1]);
            stream.write_all(&unexpected).unwrap();
            let mut next = [0; 1];
            stream.read(&mut next).unwrap()
        });
        let timeouts = DoipTimeouts {
            control: Duration::from_secs(10),
            ..DoipTimeouts::default()
        };
        let mut client =
            DoipClient::connect(address, DoipVersion::Iso2012, TESTER, timeouts).unwrap();
        assert!(matches!(
            client.read_data(ECU, 0x1234),
            Err(DoipError::UnexpectedResponse)
        ));
        assert_eq!(gateway.join().unwrap(), 0);
        assert!(matches!(
            client.read_data(ECU, 0x1234),
            Err(DoipError::Closed)
        ));
    }

    #[test]
    fn tcp_link_activates_over_loopback() {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let address = listener.local_addr().unwrap();
        let gateway = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 15];
            stream.read_exact(&mut request).unwrap();
            let reply = message(ROUTING_RESPONSE, &ACTIVE);
            stream.write_all(&reply).unwrap();
            request
        });
        let timeouts = DoipTimeouts {
            control: Duration::from_secs(10),
            ..DoipTimeouts::default()
        };
        let client = DoipClient::connect(address, DoipVersion::Iso2012, TESTER, timeouts);
        assert!(client.is_ok());
        let expected = message(ROUTING_REQUEST, &[0x0e, 0x80, 0, 0, 0, 0, 0]);
        assert_eq!(gateway.join().unwrap().to_vec(), expected);
    }
}
