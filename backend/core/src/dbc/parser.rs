use super::{
    dbc_id, identifier, BitOrder, CanId, DbcError, DbcMessage, DbcSignal, Multiplex,
    SignalOccupancy,
};
use std::collections::{BTreeMap, BTreeSet};

const MAX_SOURCE_BYTES: usize = 2 * 1024 * 1024;
const MAX_LINE_BYTES: usize = 4096;
const MAX_LINES: usize = 65536;
const MAX_MESSAGES: usize = 4096;
const MAX_SIGNALS: usize = 4096;
const MAX_UNIT_BYTES: usize = 64;
const BAD_RECORD: DbcError = DbcError::Syntax("invalid record");

fn decimal<T: std::str::FromStr>(input: &str) -> Result<T, DbcError> {
    if input.is_empty() || !input.bytes().all(|c| c.is_ascii_digit()) {
        return Err(DbcError::Layout);
    }
    input.parse().map_err(|_| DbcError::Layout)
}

fn header(body: &str) -> Result<(CanId, usize), DbcError> {
    let (left, right) = body.split_once(':').ok_or(BAD_RECORD)?;
    let mut left = left.split_ascii_whitespace();
    let id = dbc_id(decimal(left.next().ok_or(BAD_RECORD)?)?)?;
    let mut right = right.split_ascii_whitespace();
    let size = decimal(right.next().ok_or(BAD_RECORD)?)?;
    if !(1..=super::MAX_FRAME_BYTES).contains(&size)
        || !left.next().is_some_and(identifier)
        || left.next().is_some()
        || !right.next().is_some_and(identifier)
        || right.next().is_some()
    {
        return Err(DbcError::Layout);
    }
    Ok((id, size))
}

fn pair(source: &str, delimiters: (char, char, char)) -> Result<(f64, f64, &str), DbcError> {
    let (open, split, close) = delimiters;
    let (values, rest) = source
        .trim_start()
        .strip_prefix(open)
        .and_then(|s| s.split_once(close))
        .ok_or(BAD_RECORD)?;
    let (left, right) = values.split_once(split).ok_or(BAD_RECORD)?;
    let finite = |value: &str| {
        value
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
            .ok_or(DbcError::Scaling)
    };
    Ok((finite(left)?, finite(right)?, rest))
}

fn unit_and_receivers(source: &str) -> Result<String, DbcError> {
    let (unit, receivers) = source
        .trim_start()
        .strip_prefix('"')
        .and_then(|s| s.split_once('"'))
        .ok_or(BAD_RECORD)?;
    if unit.len() > MAX_UNIT_BYTES
        || unit.contains('\\')
        || unit.chars().any(char::is_control)
        || !receivers.starts_with([' ', '\t'])
        || !receivers.split(',').all(|s| identifier(s.trim()))
    {
        return Err(BAD_RECORD);
    }
    Ok(unit.to_owned())
}

fn signal(body: &str) -> Result<(&str, DbcSignal), DbcError> {
    let (label, fields) = body.split_once(':').ok_or(BAD_RECORD)?;
    let mut label = label.split_ascii_whitespace();
    let name = label.next().ok_or(BAD_RECORD)?;
    if !identifier(name) {
        return Err(DbcError::Layout);
    }
    let multiplex = match label.next() {
        None => Multiplex::None,
        Some("M") => Multiplex::Selector,
        Some(token) => Multiplex::Branch(decimal(token.strip_prefix('m').ok_or(BAD_RECORD)?)?),
    };
    if label.next().is_some() {
        return Err(BAD_RECORD);
    }
    let (start, fields) = fields.trim_start().split_once('|').ok_or(BAD_RECORD)?;
    let (width, fields) = fields.split_once('@').ok_or(BAD_RECORD)?;
    let (format, fields) = fields.split_at_checked(2).ok_or(BAD_RECORD)?;
    let (order, signed) = match format {
        "0+" => (BitOrder::Motorola, false),
        "0-" => (BitOrder::Motorola, true),
        "1+" => (BitOrder::Intel, false),
        "1-" => (BitOrder::Intel, true),
        _ => return Err(BAD_RECORD),
    };
    let (factor, offset, fields) = pair(fields, ('(', ',', ')'))?;
    let (minimum, maximum, fields) = pair(fields, ('[', '|', ']'))?;
    if minimum > maximum {
        return Err(DbcError::Scaling);
    }
    Ok((
        name,
        DbcSignal {
            start: decimal(start)?,
            width: decimal(width)?,
            order,
            signed,
            factor,
            offset,
            multiplex,
            unit: unit_and_receivers(fields)?,
        },
    ))
}

struct Builder {
    message: DbcMessage,
    occupied: SignalOccupancy,
}

impl Builder {
    fn new(id: CanId, size: usize) -> Self {
        Self {
            message: DbcMessage {
                id,
                size,
                selector: None,
                signals: BTreeMap::new(),
            },
            occupied: SignalOccupancy::default(),
        }
    }

    fn add(&mut self, body: &str) -> Result<(), DbcError> {
        if self.message.signals.len() >= MAX_SIGNALS {
            return Err(DbcError::TooLarge);
        }
        let (name, value) = signal(body)?;
        if self.message.signals.contains_key(name) {
            return Err(DbcError::Syntax("duplicate signal"));
        }
        self.occupied.add(&value, self.message.size)?;
        if matches!(value.multiplex, Multiplex::Selector) {
            if self.message.selector.is_some() || value.signed {
                return Err(DbcError::Syntax("invalid or multiple selectors"));
            }
            self.message.selector = Some((value.start, value.width, value.order));
        }
        self.message.signals.insert(name.to_owned(), value);
        Ok(())
    }

    fn finish(self) -> Result<DbcMessage, DbcError> {
        if self.message.signals.is_empty() {
            return Err(DbcError::Syntax("missing signals"));
        }
        if let Some(value) = self.occupied.branches.keys().next_back() {
            let (_, width, _) = self
                .message
                .selector
                .ok_or(DbcError::Syntax("missing selector"))?;
            if u64::BITS - value.leading_zeros() > u32::from(width) {
                return Err(DbcError::Syntax("branch outside selector range"));
            }
        }
        Ok(self.message)
    }
}

// Scan the quoted body of a CM_ statement, not its prefix. A semicolon
// inside the string is text; escaped quotes do not close the comment.
fn closing_quote(body: &str) -> Result<Option<&str>, DbcError> {
    let mut escaped = false;
    for (index, byte) in body.bytes().enumerate() {
        if escaped {
            escaped = false;
        } else if byte == b'\\' {
            escaped = true;
        } else if byte == b'"' {
            return Ok(Some(&body[index + 1..]));
        }
    }
    if escaped {
        return Err(DbcError::Syntax("dangling comment escape"));
    }
    Ok(None)
}

fn dbc_comment_closed(body: &str) -> Result<bool, DbcError> {
    match closing_quote(body)? {
        None => Ok(false),
        Some(rest) if rest.trim() == ";" => Ok(true),
        Some(_) => Err(DbcError::Syntax("invalid comment terminator")),
    }
}

// These are declarations in NS_, not actual metadata records.
const NAMESPACE_SYMBOLS: &[&str] = &[
    "NS_DESC_",
    "CM_",
    "BA_DEF_",
    "BA_",
    "VAL_",
    "CAT_DEF_",
    "CAT_",
    "FILTER",
    "BA_DEF_DEF_",
    "EV_DATA_",
    "ENVVAR_DATA_",
    "SGTYPE_",
    "SGTYPE_VAL_",
    "BA_DEF_SGTYPE_",
    "BA_SGTYPE_",
    "SIG_TYPE_REF_",
    "VAL_TABLE_",
    "SIG_GROUP_",
    "SIG_VALTYPE_",
    "SIGTYPE_VALTYPE_",
    "BO_TX_BU_",
    "BA_DEF_REL_",
    "BA_REL_",
    "BA_DEF_DEF_REL_",
    "BU_SG_REL_",
    "BU_EV_REL_",
    "BU_BO_REL_",
    "SG_MUL_VAL_",
];

fn comment_start(body: &str) -> Result<bool, DbcError> {
    let (prefix, content) = body.split_once('"').ok_or(BAD_RECORD)?;
    let mut fields = prefix.split_ascii_whitespace();
    match fields.next() {
        None => (),
        Some("BO_") => {
            dbc_id(decimal(fields.next().ok_or(BAD_RECORD)?)?)?;
        }
        Some("SG_") => {
            dbc_id(decimal(fields.next().ok_or(BAD_RECORD)?)?)?;
            if !fields.next().is_some_and(identifier) {
                return Err(BAD_RECORD);
            }
        }
        Some("BU_" | "EV_") if fields.next().is_some_and(identifier) => (),
        _ => return Err(BAD_RECORD),
    }
    if fields.next().is_some() {
        return Err(BAD_RECORD);
    }
    dbc_comment_closed(content)
}

// Consume an entire inert metadata record. Counting quotes alone would
// accept a second definition tucked between a label and its terminator.
fn after_string(input: &str) -> Result<&str, DbcError> {
    let body = input.strip_prefix('"').ok_or(BAD_RECORD)?;
    closing_quote(body)?.ok_or(BAD_RECORD)
}

fn word(input: &str) -> Result<(&str, &str), DbcError> {
    let (value, rest) = input.split_once([' ', '\t']).ok_or(BAD_RECORD)?;
    Ok((value, rest.trim_start()))
}

fn metadata(keyword: &str, body: &str) -> Result<(), DbcError> {
    if keyword == "VERSION" {
        return if after_string(body)?.is_empty() {
            Ok(())
        } else {
            Err(BAD_RECORD)
        };
    }
    let body = body.strip_suffix(';').ok_or(BAD_RECORD)?.trim_end();
    match keyword {
        "VAL_" => {
            let (id, rest) = word(body)?;
            dbc_id(decimal(id)?)?;
            let (name, mut values) = word(rest)?;
            if !identifier(name) || values.is_empty() {
                return Err(BAD_RECORD);
            }
            loop {
                let (number, label) = word(values)?;
                number.parse::<i64>().map_err(|_| BAD_RECORD)?;
                let rest = after_string(label)?;
                if rest.is_empty() {
                    break;
                }
                if !rest.starts_with([' ', '\t']) {
                    return Err(BAD_RECORD);
                }
                values = rest.trim_start();
            }
        }
        "BA_" => {
            let value = after_string(body)?;
            if !value.starts_with([' ', '\t']) || !after_string(value.trim_start())?.is_empty() {
                return Err(BAD_RECORD);
            }
        }
        "SIG_VALTYPE_" => {
            let (name, kind) = body.split_once(':').ok_or(BAD_RECORD)?;
            if !identifier(name.trim()) || !matches!(kind.trim(), "0" | "1" | "2") {
                return Err(BAD_RECORD);
            }
        }
        _ => return Err(BAD_RECORD),
    }
    Ok(())
}

#[derive(Default)]
struct Document {
    seen: BTreeSet<CanId>,
    selected: Option<Builder>,
    current: Option<CanId>,
    namespace: Option<bool>,
    comment: bool,
}

impl Document {
    fn line(&mut self, input: &str, wanted: CanId) -> Result<(), DbcError> {
        if input.len() > MAX_LINE_BYTES {
            return Err(DbcError::TooLarge);
        }
        if input.chars().any(|c| c.is_control() && c != '\t') {
            return Err(BAD_RECORD);
        }
        if self.comment {
            self.comment = !dbc_comment_closed(input)?;
            return Ok(());
        }
        let line = input.trim();
        if line.is_empty() {
            return Ok(());
        }
        if line.strip_prefix("NS_").is_some_and(|s| s.trim() == ":") {
            if self.namespace.is_some() || self.current.is_some() {
                return Err(BAD_RECORD);
            }
            self.namespace = Some(true);
            return Ok(());
        }
        if self.namespace == Some(true) {
            if NAMESPACE_SYMBOLS.contains(&line) {
                return Ok(());
            }
            self.namespace = Some(false);
        }
        let (keyword, body) = line
            .split_once([' ', '\t'])
            .map_or((line, ""), |(k, s)| (k, s.trim_start()));
        match keyword {
            "CM_" => self.comment = !comment_start(body)?,
            "VERSION" if self.current.is_none() => metadata(keyword, body)?,
            "BS_:" if body.is_empty() && self.current.is_none() => (),
            "BU_:" if self.current.is_none() && body.split_ascii_whitespace().all(identifier) => (),
            "VAL_" | "BA_" => metadata(keyword, body)?,
            "BO_" => {
                if self.seen.len() >= MAX_MESSAGES {
                    return Err(DbcError::TooLarge);
                }
                let (id, size) = header(body)?;
                if !self.seen.insert(id) {
                    return Err(DbcError::Syntax("duplicate message"));
                }
                self.current = Some(id);
                if id == wanted {
                    self.selected = Some(Builder::new(id, size));
                }
            }
            "SG_" => {
                let current = self.current.ok_or(BAD_RECORD)?;
                if current == wanted {
                    self.selected.as_mut().ok_or(BAD_RECORD)?.add(body)?;
                } else {
                    // A broken string outside the selected message can hide a header.
                    let _ = signal(body)?;
                }
            }
            "SG_MUL_VAL_" | "SIG_VALTYPE_" => {
                let (id, attributes) = body.split_once([' ', '\t']).ok_or(BAD_RECORD)?;
                if dbc_id(decimal(id)?)? == wanted {
                    return Err(DbcError::Syntax("extended signal metadata"));
                }
                metadata(keyword, attributes.trim_start())?;
            }
            _ => return Err(BAD_RECORD),
        }
        Ok(())
    }
}

/// Parse the selected message, including all its inactive branches.
/// Extended identifiers in the file carry the DBC high bit. Callers use a typed CAN ID.
pub fn parse_dbc_message(source: &str, wanted: CanId) -> Result<DbcMessage, DbcError> {
    if source.len() > MAX_SOURCE_BYTES {
        return Err(DbcError::TooLarge);
    }
    if !wanted.is_valid() {
        return Err(DbcError::Layout);
    }
    let mut document = Document::default();
    for (index, line) in source.lines().enumerate() {
        if index >= MAX_LINES {
            return Err(DbcError::TooLarge);
        }
        document.line(line, wanted)?;
    }
    if document.comment {
        return Err(DbcError::Syntax("unterminated comment"));
    }
    document
        .selected
        .ok_or(DbcError::Syntax("unknown message"))?
        .finish()
}
