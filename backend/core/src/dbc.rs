//! Passive decoding of an explicitly selected DBC definition and recorded CAN frame.
//! The caller owns the source text. There is no file access, bus I/O or discovery.
//! Bit extraction and occupancy retain the OBDium implementation from PR #13.
//! See docs/decisions/dbc-offline-subset.md for grammar and limits.

use crate::isotp::{CanFrame, CanId};
use std::collections::BTreeMap;

mod parser;
#[cfg(test)]
mod tests;

pub use parser::parse_dbc_message;

const MAX_IDENTIFIER_BYTES: usize = 128;
const MAX_FRAME_BYTES: usize = 64;
const BITS_PER_WORD: usize = u64::BITS as usize;
const MASK_WORDS: usize = (MAX_FRAME_BYTES * 8).div_ceil(BITS_PER_WORD);

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum DbcError {
    #[error("DBC input exceeds the supported limits")]
    TooLarge,
    #[error("invalid DBC identifier or signal layout")]
    Layout,
    #[error("invalid or unsupported DBC definition: {0}")]
    Syntax(&'static str),
    #[error("frame identifier does not match the selected message")]
    WrongFrame,
    #[error("the signal is inactive for this selector value")]
    InactiveSignal,
    #[error("simultaneously active signals overlap")]
    SignalOverlap,
    #[error("frame or signal length does not match the definition")]
    Truncated,
    #[error("invalid scaling or non-finite result")]
    Scaling,
}

fn identifier(name: &str) -> bool {
    name.len() <= MAX_IDENTIFIER_BYTES
        && matches!(
            name.as_bytes().first(),
            Some(b'a'..=b'z' | b'A'..=b'Z' | b'_')
        )
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

fn dbc_id(encoded: u32) -> Result<CanId, DbcError> {
    match encoded {
        0..=0x7ff => Ok(CanId::Standard(encoded as u16)),
        0x8000_0000..=0x9fff_ffff => Ok(CanId::Extended(encoded & 0x1fff_ffff)),
        _ => Err(DbcError::Layout),
    }
}

#[derive(Clone, Copy, Debug)]
enum BitOrder {
    Intel,
    Motorola,
}

#[derive(Debug, PartialEq)]
pub struct DecodedSignal {
    /// Exact integer after sign extension.
    pub raw: i128,
    /// Floating-point projection. Large integers may round, so retain the raw value.
    pub scaled: f64,
}

fn next_signal_bit(bit: usize, order: BitOrder) -> usize {
    match order {
        BitOrder::Intel => bit + 1,
        BitOrder::Motorola if bit.is_multiple_of(8) => bit + 15,
        BitOrder::Motorola => bit - 1,
    }
}

// Occupancy and extraction must traverse exactly the same bits.
fn signal_bits(
    size: usize,
    start: usize,
    width: u8,
    order: BitOrder,
    factor: f64,
    offset: f64,
) -> Result<impl Iterator<Item = usize>, DbcError> {
    if size > MAX_FRAME_BYTES || !(1..=64).contains(&width) || start >= MAX_FRAME_BYTES * 8 {
        return Err(DbcError::Layout);
    }
    if factor == 0.0 || !factor.is_finite() || !offset.is_finite() {
        return Err(DbcError::Scaling);
    }
    Ok(
        std::iter::successors(Some(start), move |&bit| Some(next_signal_bit(bit, order)))
            .take(usize::from(width)),
    )
}

/// DBC start-bit semantics: Intel starts at LSB; Motorola at MSB (sawtooth).
/// No frame transmission, multiplex selection or checksum inference.
fn decode_signal(
    payload: &[u8],
    start: usize,
    width: u8,
    order: BitOrder,
    signed: bool,
    factor: f64,
    offset: f64,
) -> Result<DecodedSignal, DbcError> {
    let mut raw = 0u64;
    let bits = signal_bits(payload.len(), start, width, order, factor, offset)?;
    for (index, bit) in bits.enumerate() {
        let byte = payload.get(bit / 8).ok_or(DbcError::Truncated)?;
        let value = u64::from((byte >> (bit % 8)) & 1);
        match order {
            BitOrder::Intel => raw |= value << index,
            BitOrder::Motorola => raw = (raw << 1) | value,
        }
    }
    let raw = if signed && raw & (1u64 << (width - 1)) != 0 {
        i128::from(raw) - (1i128 << width)
    } else {
        i128::from(raw)
    };
    let scaled = (raw as f64) * factor + offset;
    if !scaled.is_finite() {
        return Err(DbcError::Scaling);
    }
    Ok(DecodedSignal { raw, scaled })
}

#[derive(Clone, Copy)]
enum Multiplex {
    None,
    Selector,
    Branch(u64),
}

struct DbcSignal {
    unit: String,
    start: usize,
    width: u8,
    order: BitOrder,
    signed: bool,
    factor: f64,
    offset: f64,
    multiplex: Multiplex,
}

type BitMask = [u64; MASK_WORDS];

fn masks_overlap(left: &BitMask, right: &BitMask) -> bool {
    left.iter().zip(right).any(|(a, b)| a & b != 0)
}

fn merge_mask(target: &mut BitMask, source: &BitMask) {
    for (word, bits) in target.iter_mut().zip(source) {
        *word |= bits;
    }
}

#[derive(Default)]
struct SignalOccupancy {
    common: BitMask,
    all_branches: BitMask,
    branches: BTreeMap<u64, BitMask>,
}

impl SignalOccupancy {
    fn add(&mut self, signal: &DbcSignal, size: usize) -> Result<(), DbcError> {
        let mask = signal.bit_mask(size)?;
        match signal.multiplex {
            Multiplex::Branch(value) => {
                let branch = self.branches.entry(value).or_default();
                if masks_overlap(&self.common, &mask) || masks_overlap(branch, &mask) {
                    return Err(DbcError::SignalOverlap);
                }
                merge_mask(branch, &mask);
                merge_mask(&mut self.all_branches, &mask);
            }
            Multiplex::None | Multiplex::Selector => {
                if masks_overlap(&self.common, &mask) || masks_overlap(&self.all_branches, &mask) {
                    return Err(DbcError::SignalOverlap);
                }
                merge_mask(&mut self.common, &mask);
            }
        }
        Ok(())
    }
}

impl DbcSignal {
    fn bit_mask(&self, size: usize) -> Result<BitMask, DbcError> {
        let mut mask = [0; MASK_WORDS];
        for bit in signal_bits(
            size,
            self.start,
            self.width,
            self.order,
            self.factor,
            self.offset,
        )? {
            if bit >= size * 8 {
                return Err(DbcError::Truncated);
            }
            mask[bit / BITS_PER_WORD] |= 1u64 << (bit % BITS_PER_WORD);
        }
        Ok(mask)
    }

    fn decode(&self, payload: &[u8]) -> Result<DecodedSignal, DbcError> {
        decode_signal(
            payload,
            self.start,
            self.width,
            self.order,
            self.signed,
            self.factor,
            self.offset,
        )
    }
}

/// A reusable definition with no cached observations.
pub struct DbcMessage {
    id: CanId,
    size: usize,
    signals: BTreeMap<String, DbcSignal>,
    selector: Option<(usize, u8, BitOrder)>,
}

impl DbcMessage {
    pub fn id(&self) -> CanId {
        self.id
    }

    /// The unit is untrusted metadata from the supplied definition.
    pub fn unit(&self, name: &str) -> Option<&str> {
        if !identifier(name) {
            return None;
        }
        self.signals.get(name).map(|signal| signal.unit.as_str())
    }

    /// Match the identifier width, value and exact data length for every observation.
    pub fn decode(&self, name: &str, frame: CanFrame<'_>) -> Result<DecodedSignal, DbcError> {
        if !identifier(name) {
            return Err(DbcError::Layout);
        }
        if self.id != frame.ecu {
            return Err(DbcError::WrongFrame);
        }
        if self.size != frame.data.len() {
            return Err(DbcError::Truncated);
        }
        let definition = self
            .signals
            .get(name)
            .ok_or(DbcError::Syntax("unknown signal"))?;
        if let Multiplex::Branch(value) = definition.multiplex {
            let (start, width, order) =
                self.selector.ok_or(DbcError::Syntax("missing selector"))?;
            let selector = decode_signal(frame.data, start, width, order, false, 1.0, 0.0)?;
            if selector.raw != i128::from(value) {
                return Err(DbcError::InactiveSignal);
            }
        }
        definition.decode(frame.data)
    }
}

/// One-shot passive decoding. Use a parsed message to decode multiple observations.
pub fn decode_dbc_signal(
    dbc: &str,
    name: &str,
    frame: CanFrame<'_>,
) -> Result<DecodedSignal, DbcError> {
    if !identifier(name) || !frame.ecu.is_valid() {
        return Err(DbcError::Layout);
    }
    parse_dbc_message(dbc, frame.ecu)?.decode(name, frame)
}
