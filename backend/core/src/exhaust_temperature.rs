//! Read-only decoding for the historical classic-CAN Mode 01 EGT profile.
//!
//! The caller owns request/session correlation and must pass one complete ELM
//! transaction. This module never sends commands or infers sensor locations.

use crate::{
    isotp::{parse_elm_classic_can_reply, CanId, IsoTpError},
    response::{is_explicit_no_data, prepare_can_reply, CanAdapterError},
};

const PID_BANK_1: u8 = 0x78;
const PID_BANK_2: u8 = 0x79;
const MODE_01_POSITIVE_RESPONSE: u8 = 0x41;
const MODE_01_REQUEST: u8 = 0x01;
const SENSOR_COUNT: usize = 4;
const SENSOR_DATA_LENGTH: usize = 9;
const CELSIUS_OFFSET_TENTHS: i32 = 400;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExhaustTemperatureReading {
    /// Exact 11-bit or 29-bit CAN source identifier.
    pub ecu: CanId,
    pub pid: u8,
    /// The nine bytes following the positive-response service and PID.
    pub raw_data: [u8; SENSOR_DATA_LENGTH],
    /// Signed tenths of a degree Celsius; unsupported sensors remain `None`.
    pub tenths_celsius: [Option<i32>; SENSOR_COUNT],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ExhaustTemperatureDecodeError {
    #[error("Unsupported exhaust-temperature PID {0:#04x}")]
    UnsupportedPid(u8),
    #[error(transparent)]
    Transport(#[from] IsoTpError),
    #[error(transparent)]
    Adapter(#[from] CanAdapterError),
    #[error("Adapter reported no exhaust-temperature data")]
    NoData,
    #[error("ECU {ecu:?} returned service {actual:#04x}, expected 41")]
    UnexpectedService { ecu: CanId, actual: u8 },
    #[error("ECU {ecu:?} returned PID {actual:#04x}, expected 78 or 79")]
    UnexpectedPid { ecu: CanId, actual: u8 },
    #[error("ECU {ecu:?} returned a negative response for service 01: {code:#04x}")]
    NegativeResponse { ecu: CanId, code: u8 },
    #[error("ECU {0:?} returned an invalid negative response for service 01")]
    InvalidNegativeResponse(CanId),
    #[error("ECU {ecu:?} returned {actual} EGT data bytes, expected 9")]
    InvalidLength { ecu: CanId, actual: usize },
    #[error("ECU {ecu:?} set reserved EGT support bits: {support_bits:#04x}")]
    ReservedSupportBits { ecu: CanId, support_bits: u8 },
}

/// Decode all complete ECU replies for one Mode 01 PID 78 or 79 transaction.
///
/// ISO-TP frames are reassembled by the shared core parser and their ECU IDs
/// stay attached to each reading. Any malformed ECU reply fails the batch.
pub fn decode_elm_exhaust_temperature_transaction(
    requested_pid: u8,
    raw: &str,
) -> Result<Vec<ExhaustTemperatureReading>, ExhaustTemperatureDecodeError> {
    if !matches!(requested_pid, PID_BANK_1 | PID_BANK_2) {
        return Err(ExhaustTemperatureDecodeError::UnsupportedPid(requested_pid));
    }
    let raw = prepare_can_reply::<ExhaustTemperatureDecodeError>(raw)?;
    if is_explicit_no_data(&raw) {
        return Err(ExhaustTemperatureDecodeError::NoData);
    }

    parse_elm_classic_can_reply(&raw)?
        .into_iter()
        .map(|reply| decode_reply(requested_pid, reply.ecu, &reply.payload))
        .collect()
}

fn decode_reply(
    requested_pid: u8,
    ecu: CanId,
    payload: &[u8],
) -> Result<ExhaustTemperatureReading, ExhaustTemperatureDecodeError> {
    if let [0x7F, MODE_01_REQUEST, code] = payload {
        return Err(ExhaustTemperatureDecodeError::NegativeResponse { ecu, code: *code });
    }
    if matches!(payload, [0x7F, MODE_01_REQUEST, ..]) {
        return Err(ExhaustTemperatureDecodeError::InvalidNegativeResponse(ecu));
    }

    let Some(&service) = payload.first() else {
        return Err(ExhaustTemperatureDecodeError::InvalidLength { ecu, actual: 0 });
    };
    if service != MODE_01_POSITIVE_RESPONSE {
        return Err(ExhaustTemperatureDecodeError::UnexpectedService {
            ecu,
            actual: service,
        });
    }

    let Some(&actual_pid) = payload.get(1) else {
        return Err(ExhaustTemperatureDecodeError::InvalidLength { ecu, actual: 0 });
    };
    if actual_pid != requested_pid {
        return Err(ExhaustTemperatureDecodeError::UnexpectedPid {
            ecu,
            actual: actual_pid,
        });
    }

    let data = &payload[2..];
    let raw_data: [u8; SENSOR_DATA_LENGTH] =
        data.try_into()
            .map_err(|_| ExhaustTemperatureDecodeError::InvalidLength {
                ecu,
                actual: data.len(),
            })?;
    let support_bits = raw_data[0];
    if support_bits & 0xF0 != 0 {
        return Err(ExhaustTemperatureDecodeError::ReservedSupportBits { ecu, support_bits });
    }

    let tenths_celsius = std::array::from_fn(|sensor| {
        if support_bits & (1 << sensor) == 0 {
            return None;
        }

        let offset = 1 + sensor * 2;
        let encoded = u16::from_be_bytes([raw_data[offset], raw_data[offset + 1]]);
        Some(i32::from(encoded) - CELSIUS_OFFSET_TENTHS)
    });

    Ok(ExhaustTemperatureReading {
        ecu,
        pid: requested_pid,
        raw_data,
        tenths_celsius,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interleaved_ecus_keep_independent_sensor_slots_and_raw_bytes() {
        let raw = "18DAF110 10 0B 41 78 02 00 00 01\r7E8 10 0B 41 78 05 01 90 FF\r18DAF110 21 91 FF FF 00 00\r7E8 21 FF 19 00 00 00";
        let readings = decode_elm_exhaust_temperature_transaction(PID_BANK_1, raw)
            .expect("valid two-ECU EGT transaction");

        assert_eq!(readings.len(), 2);
        assert_eq!(readings[0].ecu, CanId::Standard(0x7E8));
        assert_eq!(readings[0].pid, PID_BANK_1);
        assert_eq!(
            readings[0].raw_data,
            [0x05, 0x01, 0x90, 0xFF, 0xFF, 0x19, 0x00, 0x00, 0x00]
        );
        assert_eq!(
            readings[0].tenths_celsius,
            [Some(0), None, Some(6000), None]
        );
        assert_eq!(readings[1].ecu, CanId::Extended(0x18DAF110));
        assert_eq!(readings[1].tenths_celsius, [None, Some(1), None, None]);
    }

    #[test]
    fn bank_two_preserves_signed_tenths_and_unsupported_sensors() {
        let raw = "7E8 10 0B 41 79 0F 00 00 01\r7E8 21 8F 01 91 FF FF 00 00";
        let reading = decode_elm_exhaust_temperature_transaction(PID_BANK_2, raw)
            .expect("valid PID 79 transaction")
            .remove(0);

        assert_eq!(
            reading.tenths_celsius,
            [Some(-400), Some(-1), Some(1), Some(65135)]
        );

        let absent = "7E8 10 0B 41 79 00 FF FF FF\r7E8 21 FF FF FF FF FF";
        let reading = decode_elm_exhaust_temperature_transaction(PID_BANK_2, absent)
            .expect("valid reply with no supported sensors")
            .remove(0);
        assert_eq!(reading.tenths_celsius, [None; SENSOR_COUNT]);
    }

    #[test]
    fn exhaust_status_is_bounded_before_normalization_and_never_joins_lines() {
        use ExhaustTemperatureDecodeError as E;
        let decode = |raw: &str| decode_elm_exhaust_temperature_transaction(PID_BANK_2, raw);
        assert_eq!(decode("SEARCHING...\rNO DATA"), Err(E::NoData));
        assert_eq!(
            decode(&format!(
                "{}NO DATA",
                " ".repeat(crate::obd::MAX_ADAPTER_REPLY_BYTES)
            )),
            Err(E::Transport(IsoTpError::ReplyTooLarge))
        );
        let valid = "7E8 10 0B 41 79 0F 00 00 01\r7E8 21 8F 01 91 FF FF 00 00";
        assert_eq!(decode(&format!("SEARCHING...\r{valid}")), decode(valid));
        assert_eq!(
            decode(&format!("{valid}\rBUFFER FULL")),
            Err(E::Adapter(CanAdapterError::Fault(
                crate::AdapterFailureKind::BufferFull
            )))
        );
        assert_eq!(
            decode("SEARCHING...\rUNABLE TO CONNECT"),
            Err(E::Adapter(CanAdapterError::ProtocolUnavailable))
        );
        assert!(decode(&format!("{valid}\rNO DATA")).is_err());
        assert!(decode(&valid.replace("41 79", "41 SEARCHING...79")).is_err());
    }

    #[test]
    fn malformed_headers_lengths_and_transport_remain_errors() {
        assert_eq!(
            decode_elm_exhaust_temperature_transaction(0x77, ""),
            Err(ExhaustTemperatureDecodeError::UnsupportedPid(0x77))
        );
        assert_eq!(
            decode_elm_exhaust_temperature_transaction(PID_BANK_1, "7E8 03 7F 01 11"),
            Err(ExhaustTemperatureDecodeError::NegativeResponse {
                ecu: CanId::Standard(0x7E8),
                code: 0x11,
            })
        );
        assert_eq!(
            decode_elm_exhaust_temperature_transaction(PID_BANK_1, "7E8 04 7F 01 11 00"),
            Err(ExhaustTemperatureDecodeError::InvalidNegativeResponse(
                CanId::Standard(0x7E8)
            ))
        );
        assert_eq!(
            decode_elm_exhaust_temperature_transaction(PID_BANK_1, "7E8 03 42 78 00"),
            Err(ExhaustTemperatureDecodeError::UnexpectedService {
                ecu: CanId::Standard(0x7E8),
                actual: 0x42,
            })
        );
        assert_eq!(
            decode_elm_exhaust_temperature_transaction(PID_BANK_1, "7E8 03 41 79 00"),
            Err(ExhaustTemperatureDecodeError::UnexpectedPid {
                ecu: CanId::Standard(0x7E8),
                actual: PID_BANK_2,
            })
        );
        assert_eq!(
            decode_elm_exhaust_temperature_transaction(PID_BANK_1, "7E8 02 41 78"),
            Err(ExhaustTemperatureDecodeError::InvalidLength {
                ecu: CanId::Standard(0x7E8),
                actual: 0,
            })
        );
        let short_payload = "7E8 10 0A 41 78 01 00 00 00\r7E8 21 00 00 00 00";
        assert_eq!(
            decode_elm_exhaust_temperature_transaction(PID_BANK_1, short_payload),
            Err(ExhaustTemperatureDecodeError::InvalidLength {
                ecu: CanId::Standard(0x7E8),
                actual: 8,
            })
        );
        let long_payload = "7E8 10 0C 41 78 01 00 00 00\r7E8 21 00 00 00 00 00 00";
        assert_eq!(
            decode_elm_exhaust_temperature_transaction(PID_BANK_1, long_payload),
            Err(ExhaustTemperatureDecodeError::InvalidLength {
                ecu: CanId::Standard(0x7E8),
                actual: 10,
            })
        );
        assert_eq!(
            decode_elm_exhaust_temperature_transaction(PID_BANK_1, "NO DATA"),
            Err(ExhaustTemperatureDecodeError::NoData)
        );
        assert_eq!(
            decode_elm_exhaust_temperature_transaction(PID_BANK_1, "NODATA"),
            Err(ExhaustTemperatureDecodeError::NoData)
        );
        assert_eq!(
            decode_elm_exhaust_temperature_transaction(PID_BANK_1, ""),
            Err(ExhaustTemperatureDecodeError::Transport(
                IsoTpError::NoFrames
            ))
        );
    }

    #[test]
    fn invalid_multi_frame_and_reserved_support_bits_fail_closed() {
        let incomplete = "7E8 10 0B 41 78 01 00 00 00";
        assert_eq!(
            decode_elm_exhaust_temperature_transaction(PID_BANK_1, incomplete),
            Err(ExhaustTemperatureDecodeError::Transport(
                IsoTpError::Incomplete(CanId::Standard(0x7E8))
            ))
        );

        let wrong_sequence = "7E8 10 0B 41 78 01 00 00 00\r7E8 22 00 00 00 00 00";
        assert_eq!(
            decode_elm_exhaust_temperature_transaction(PID_BANK_1, wrong_sequence),
            Err(ExhaustTemperatureDecodeError::Transport(
                IsoTpError::Sequence(CanId::Standard(0x7E8))
            ))
        );

        let reserved = "7E8 10 0B 41 78 80 00 00 00\r7E8 21 00 00 00 00 00";
        assert_eq!(
            decode_elm_exhaust_temperature_transaction(PID_BANK_1, reserved),
            Err(ExhaustTemperatureDecodeError::ReservedSupportBits {
                ecu: CanId::Standard(0x7E8),
                support_bits: 0x80,
            })
        );
    }
}
