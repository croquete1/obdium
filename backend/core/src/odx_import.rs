//! Restricted offline importer for ODX-D documents and PDX archives.
//! Only constant UDS ReadDataByIdentifier services with fixed numeric fields.
//! An imported definition is never permission to contact an ECU.

use crate::ddt_field::{DecodeError, Measurement, ReadProfile};
use quick_xml::events::{BytesStart, Event};
use quick_xml::name::{NamespaceResolver, ResolveResult};
use quick_xml::reader::NsReader;
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::str::FromStr;

const MAX_DOCUMENT_BYTES: usize = 64 * 1024 * 1024;
const MAX_ARCHIVE_BYTES: usize = 64 * 1024 * 1024;
const MAX_NODES: usize = 1_000_000;
const MAX_DEPTH: usize = 64;
const XSI_NAMESPACE: &str = "http://www.w3.org/2001/XMLSchema-instance";
const LAYERS: [&str; 5] = [
    "PROTOCOL",
    "FUNCTIONAL-GROUP",
    "ECU-SHARED-DATA",
    "BASE-VARIANT",
    "ECU-VARIANT",
];

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum OdxError {
    #[error("ODX content exceeds its size limit")]
    TooLarge,
    #[error("Invalid or unsupported PDX archive")]
    InvalidArchive,
    #[error("Invalid or unsafe ODX document")]
    InvalidXml,
    #[error("No unique diagnostic layer with this name")]
    LayerNotFound,
    #[error("Unsupported ODX service semantics")]
    Unsupported,
    #[error("Measurement outside declared limits: {0}")]
    OutsideRange(String),
    #[error("Normalized profile: {0}")]
    Profile(#[from] DecodeError),
}

#[derive(Debug, Default)]
struct Node {
    name: String,
    attributes: Vec<(String, String)>,
    text: String,
    children: Vec<Node>,
}

impl Node {
    // ODX elements/fields are unqualified in this supported profile; `xsi:type`
    // supplies the one namespaced attribute the importer interprets.
    fn from_start(start: &BytesStart<'_>, resolver: &NamespaceResolver) -> Result<Self, OdxError> {
        let mut attributes = Vec::new();
        let mut names = BTreeSet::new();
        for attribute in start.attributes() {
            let attribute = attribute.map_err(|_| OdxError::InvalidXml)?;
            if attribute.key.as_namespace_binding().is_some() {
                continue;
            }
            let (namespace, local_name) = resolver.resolve_attribute(attribute.key);
            let key = match namespace {
                ResolveResult::Unbound if local_name.as_ref() != "type" => local_name,
                ResolveResult::Bound(namespace)
                    if namespace.as_ref() == XSI_NAMESPACE && local_name.as_ref() == "type" =>
                {
                    local_name
                }
                ResolveResult::Bound(namespace)
                    if namespace.as_ref() == XSI_NAMESPACE
                        && matches!(
                            local_name.as_ref(),
                            "schemaLocation" | "noNamespaceSchemaLocation"
                        ) =>
                {
                    continue;
                }
                _ => return Err(OdxError::InvalidXml),
            }
            .as_ref()
            .to_owned();
            if !names.insert(key.clone()) {
                return Err(OdxError::InvalidXml);
            }
            attributes.push((key, attribute.value.into_owned()));
        }
        Ok(Self {
            name: start.local_name().into_inner().to_owned(),
            attributes,
            ..Self::default()
        })
    }

    fn attribute(&self, key: &str) -> Option<&str> {
        let found = self.attributes.iter().find(|(name, _)| name == key);
        found.map(|(_, value)| value.as_str())
    }

    fn named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Node> {
        self.children.iter().filter(move |node| node.name == name)
    }

    fn child(&self, name: &str) -> Option<&Node> {
        self.children.iter().find(|node| node.name == name)
    }

    fn value(&self, name: &str) -> Option<&str> {
        self.child(name).map(|node| node.text.trim())
    }

    fn number<T: FromStr>(&self, name: &str) -> Option<T> {
        self.value(name)?.parse().ok()
    }

    /// Absent is the default; present but malformed is an error.
    fn number_or<T: FromStr>(&self, name: &str, default: T) -> Result<T, OdxError> {
        match self.value(name) {
            None => Ok(default),
            Some(text) => text.parse().map_err(|_| OdxError::Unsupported),
        }
    }
}

// These fields are read through single-value accessors. List members are
// exempted only under their ODX list container.
fn is_singleton_child(parent: &str, name: &str) -> bool {
    if matches!(
        (parent, name),
        ("UNIT-REFS", "UNIT-REF") | ("CODED-VALUES", "CODED-VALUE")
    ) {
        return false;
    }
    matches!(
        name,
        "BASE-VARIANTS"
            | "BIT-LENGTH"
            | "BIT-MASK"
            | "BIT-POSITION"
            | "BYTE-LENGTH"
            | "BYTE-POSITION"
            | "CATEGORY"
            | "CODED-VALUE"
            | "COMPU-DENOMINATOR"
            | "COMPU-INTERNAL-TO-PHYS"
            | "COMPU-METHOD"
            | "COMPU-NUMERATOR"
            | "COMPU-RATIONAL-COEFFS"
            | "COMPU-SCALES"
            | "DATA-OBJECT-PROPS"
            | "DIAG-CODED-TYPE"
            | "DIAG-COMMS"
            | "DIAG-DATA-DICTIONARY-SPEC"
            | "DISPLAY-NAME"
            | "DOP-REF"
            | "INTERNAL-CONSTR"
            | "LOWER-LIMIT"
            | "PARAMS"
            | "POS-RESPONSE-REFS"
            | "PRE-CONDITION-STATE-REFS"
            | "REQUEST-BYTE-POS"
            | "REQUEST-REF"
            | "SCALE-CONSTRS"
            | "SHORT-NAME"
            | "STATE-TRANSITION-REFS"
            | "UNIT-REF"
            | "UNIT-SPEC"
            | "UNITS"
            | "UPPER-LIMIT"
    )
}

fn validate_unambiguous_children(node: &Node) -> Result<(), OdxError> {
    if node.children.len() > 1 {
        let mut seen = BTreeSet::new();
        for child in &node.children {
            if is_singleton_child(&node.name, &child.name) && !seen.insert(child.name.as_str()) {
                return Err(OdxError::InvalidXml);
            }
        }
    }
    node.children
        .iter()
        .try_for_each(validate_unambiguous_children)
}

fn parse_xml(xml: &str) -> Result<Node, OdxError> {
    if xml.len() > MAX_DOCUMENT_BYTES {
        return Err(OdxError::TooLarge);
    }
    let mut reader = NsReader::from_str(xml.trim_start_matches('\u{feff}'));
    let mut stack = vec![Node::default()];
    let mut nodes = 0;
    loop {
        let (namespace, event) = reader
            .read_resolved_event()
            .map_err(|_| OdxError::InvalidXml)?;
        if matches!(event, Event::Start(_) | Event::Empty(_)) {
            nodes += 1;
            if nodes > MAX_NODES || stack.len() > MAX_DEPTH {
                return Err(OdxError::TooLarge);
            }
        }
        let Some(current) = stack.last_mut() else {
            return Err(OdxError::InvalidXml);
        };
        if matches!(event, Event::Start(_) | Event::Empty(_) | Event::End(_))
            && !matches!(&namespace, ResolveResult::Unbound)
        {
            return Err(OdxError::InvalidXml);
        }
        match event {
            Event::Start(start) => stack.push(Node::from_start(&start, reader.resolver())?),
            Event::Empty(start) => current
                .children
                .push(Node::from_start(&start, reader.resolver())?),
            Event::End(_) => {
                let node = stack.pop().ok_or(OdxError::InvalidXml)?;
                let parent = stack.last_mut().ok_or(OdxError::InvalidXml)?;
                parent.children.push(node);
            }
            Event::Text(text) => current.text.push_str(&text),
            Event::CData(text) => current.text.push_str(&text),
            Event::GeneralRef(reference) => {
                let character = match &*reference {
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    _ => reference.resolve_char_ref().ok().flatten(),
                };
                current.text.push(character.ok_or(OdxError::InvalidXml)?);
            }
            // Never process document types or declared entities.
            Event::DocType(_) => return Err(OdxError::InvalidXml),
            Event::Eof => break,
            _ => {}
        }
    }
    match (stack.pop(), stack.is_empty()) {
        (Some(mut wrapper), true)
            if wrapper.children.len() == 1 && wrapper.text.trim().is_empty() =>
        {
            let root = wrapper.children.pop().ok_or(OdxError::InvalidXml)?;
            validate_unambiguous_children(&root)?;
            Ok(root)
        }
        _ => Err(OdxError::InvalidXml),
    }
}

type Index<'a> = BTreeMap<&'a str, &'a Node>;

fn index_ids<'a>(node: &'a Node, index: &mut Index<'a>) -> Result<(), OdxError> {
    if let Some(id) = node.attribute("ID") {
        if index.insert(id, node).is_some() {
            return Err(OdxError::InvalidXml);
        }
    }
    node.children
        .iter()
        .try_for_each(|child| index_ids(child, index))
}

/// Follow a reference inside this document. Other documents are not guessed.
fn follow<'a>(index: &Index<'a>, reference: &Node, name: &str) -> Result<&'a Node, OdxError> {
    if reference.attribute("DOCREF").is_some() {
        return Err(OdxError::Unsupported);
    }
    reference
        .attribute("ID-REF")
        .and_then(|id| index.get(id).copied())
        .filter(|node| node.name == name)
        .ok_or(OdxError::Unsupported)
}

fn params(node: &Node) -> impl Iterator<Item = &Node> {
    node.child("PARAMS")
        .into_iter()
        .flat_map(|params| params.named("PARAM"))
}

fn little_endian(value: Option<&str>) -> Option<bool> {
    let value = value
        .unwrap_or("true")
        .trim_matches(|character| matches!(character, ' ' | '\t' | '\r' | '\n'));
    match value {
        "true" | "1" => Some(false),
        "false" | "0" => Some(true),
        _ => None,
    }
}

/// Byte position and big-endian bytes of a constant parameter.
fn constant(param: &Node) -> Option<(usize, Vec<u8>)> {
    let coded = param.child("DIAG-CODED-TYPE")?;
    let bits: usize = coded.number("BIT-LENGTH")?;
    let value: u32 = param.number("CODED-VALUE")?;
    let little = little_endian(coded.attribute("IS-HIGHLOW-BYTE-ORDER"))?;
    if param.attribute("type") != Some("CODED-CONST")
        || !matches!(bits, 8 | 16 | 24)
        || value >> bits != 0
        || param.value("BIT-POSITION").is_some_and(|bit| bit != "0")
        || (bits > 8 && little)
    {
        return None;
    }
    let bytes = value.to_be_bytes()[4 - bits / 8..].to_vec();
    Some((param.number("BYTE-POSITION")?, bytes))
}

/// `None` for services other than ReadDataByIdentifier.
fn requested_did(request: &Node) -> Result<Option<u16>, OdxError> {
    let service = params(request)
        .filter_map(constant)
        .find(|(position, _)| *position == 0)
        .and_then(|(_, bytes)| bytes.first().copied());
    if service != Some(0x22) {
        return Ok(None);
    }
    let mut message = [None; 3];
    for param in params(request) {
        let (position, bytes) = constant(param).ok_or(OdxError::Unsupported)?;
        for (offset, byte) in bytes.into_iter().enumerate() {
            let slot = position
                .checked_add(offset)
                .and_then(|at| message.get_mut(at))
                .ok_or(OdxError::Unsupported)?;
            if slot.replace(byte).is_some() {
                return Err(OdxError::Unsupported);
            }
        }
    }
    match message {
        [Some(_), Some(high), Some(low)] => Ok(Some(u16::from_be_bytes([high, low]))),
        _ => Err(OdxError::Unsupported),
    }
}

#[derive(Debug, Default)]
struct Limits {
    lower: Option<i64>,
    upper: Option<i64>,
}

impl Limits {
    fn parse(node: &Node) -> Result<Self, OdxError> {
        let limit = |name: &str, inward: i64| {
            let Some(limit) = node.child(name) else {
                return Ok(None);
            };
            let shift = match limit.attribute("INTERVAL-TYPE") {
                None | Some("CLOSED") => 0,
                Some("OPEN") => inward,
                Some("INFINITE") => return Ok(None),
                Some(_) => return Err(OdxError::Unsupported),
            };
            let value: i64 = limit
                .text
                .trim()
                .parse()
                .map_err(|_| OdxError::Unsupported)?;
            value
                .checked_add(shift)
                .map(Some)
                .ok_or(OdxError::Unsupported)
        };
        Ok(Self {
            lower: limit("LOWER-LIMIT", 1)?,
            upper: limit("UPPER-LIMIT", -1)?,
        })
    }

    fn allows(&self, raw: i64) -> bool {
        self.lower.is_none_or(|lower| raw >= lower) && self.upper.is_none_or(|upper| raw <= upper)
    }
}

struct Scaling {
    step: f64,
    offset: f64,
    divisor: f64,
    limits: Limits,
}

fn scaling(dop: &Node) -> Result<Scaling, OdxError> {
    let method = dop.child("COMPU-METHOD").ok_or(OdxError::Unsupported)?;
    let mut result = Scaling {
        step: 1.0,
        offset: 0.0,
        divisor: 1.0,
        limits: Limits::default(),
    };
    match method.value("CATEGORY") {
        Some("IDENTICAL") => return Ok(result),
        Some("LINEAR") => {}
        _ => return Err(OdxError::Unsupported),
    }
    let scales: Vec<&Node> = method
        .child("COMPU-INTERNAL-TO-PHYS")
        .and_then(|node| node.child("COMPU-SCALES"))
        .map(|node| node.named("COMPU-SCALE").collect())
        .unwrap_or_default();
    let [scale] = scales[..] else {
        return Err(OdxError::Unsupported);
    };
    let coefficients = scale
        .child("COMPU-RATIONAL-COEFFS")
        .ok_or(OdxError::Unsupported)?;
    let values = |name: &str| -> Result<Vec<f64>, OdxError> {
        let Some(node) = coefficients.child(name) else {
            return Ok(Vec::new());
        };
        node.named("V")
            .map(|value| value.text.trim().parse())
            .collect::<Result<_, _>>()
            .map_err(|_| OdxError::Unsupported)
    };
    let [offset, step] = values("COMPU-NUMERATOR")?[..] else {
        return Err(OdxError::Unsupported);
    };
    result.offset = offset;
    result.step = step;
    result.divisor = match values("COMPU-DENOMINATOR")?[..] {
        [] => 1.0,
        [divisor] => divisor,
        _ => return Err(OdxError::Unsupported),
    };
    result.limits = Limits::parse(scale)?;
    Ok(result)
}

/// One read whose request, response layout and scaling are fully defined.
#[derive(Debug)]
pub struct OdxRead {
    pub name: String,
    pub did: u16,
    pub response_bytes: usize,
    profile: ReadProfile,
    limits: Vec<[Limits; 2]>,
}

impl OdxRead {
    /// The caller must correlate the response with its ECU and session.
    pub fn decode(&self, response: &[u8]) -> Result<Vec<Measurement<'_>>, OdxError> {
        let measurements = self.profile.decode(response)?;
        for (measurement, limits) in measurements.iter().zip(&self.limits) {
            if !limits.iter().all(|limit| limit.allows(measurement.raw)) {
                return Err(OdxError::OutsideRange(measurement.name.to_owned()));
            }
        }
        Ok(measurements)
    }

    fn from_service(service: &Node, index: &Index<'_>) -> Result<Option<Self>, OdxError> {
        let request = service.child("REQUEST-REF").ok_or(OdxError::Unsupported)?;
        let request = follow(index, request, "REQUEST")?;
        let Some(did) = requested_did(request)? else {
            return Ok(None);
        };
        // Session, security and functional requirements are never discarded.
        if service.child("PRE-CONDITION-STATE-REFS").is_some()
            || service.child("STATE-TRANSITION-REFS").is_some()
            || service.attribute("SECURITY-ACCESS-LEVEL").is_some()
            || service.attribute("ADDRESSING") == Some("FUNCTIONAL")
        {
            return Err(OdxError::Unsupported);
        }
        let responses: Vec<&Node> = service
            .child("POS-RESPONSE-REFS")
            .map(|node| node.named("POS-RESPONSE-REF").collect())
            .unwrap_or_default();
        let [response] = responses[..] else {
            return Err(OdxError::Unsupported);
        };
        let response = follow(index, response, "POS-RESPONSE")?;

        let mut fields = Vec::new();
        let mut limits = Vec::new();
        let mut response_bytes = 3;
        let [high, low] = did.to_be_bytes();
        let expected = [0x62, high, low];
        let request_header = [0x22, high, low];
        let mut covered = [false; 3];
        for param in params(response) {
            let position: usize = param.number("BYTE-POSITION").ok_or(OdxError::Unsupported)?;
            let bit: usize = param.number_or("BIT-POSITION", 0)?;
            let bits = match param.attribute("type") {
                // Service and identifier echo, checked by ReadProfile.
                Some("CODED-CONST") => {
                    let (_, bytes) = constant(param).ok_or(OdxError::Unsupported)?;
                    if bit != 0 {
                        return Err(OdxError::Unsupported);
                    }
                    check_echo(position, &bytes, &expected, &mut covered)?
                }
                Some("MATCHING-REQUEST-PARAM") => {
                    let length: usize = param.number("BYTE-LENGTH").ok_or(OdxError::Unsupported)?;
                    let start: usize = param
                        .number("REQUEST-BYTE-POS")
                        .ok_or(OdxError::Unsupported)?;
                    if bit != 0 || length == 0 {
                        return Err(OdxError::Unsupported);
                    }
                    let end = start.checked_add(length).ok_or(OdxError::Unsupported)?;
                    let bytes = request_header
                        .get(start..end)
                        .ok_or(OdxError::Unsupported)?;
                    check_echo(position, bytes, &expected, &mut covered)?
                }
                Some("RESERVED") if position >= 3 && bit <= 7 => {
                    param.number("BIT-LENGTH").ok_or(OdxError::Unsupported)?
                }
                Some("VALUE") if position >= 3 => {
                    let dop = param.child("DOP-REF").ok_or(OdxError::Unsupported)?;
                    let dop = follow(index, dop, "DATA-OBJECT-PROP")?;
                    let (field, bits, field_limits) = field(param, dop, position, bit, index)?;
                    fields.push(field);
                    limits.push(field_limits);
                    bits
                }
                _ => return Err(OdxError::Unsupported),
            };
            let end = bit
                .checked_add(bits)
                .and_then(|used| position.checked_add(used.div_ceil(8)))
                .ok_or(OdxError::Unsupported)?;
            response_bytes = response_bytes.max(end);
        }
        if !covered.iter().all(|byte| *byte) {
            return Err(OdxError::Unsupported);
        }
        let normalized = json!({
            "did": did, "response_bytes": response_bytes, "fields": fields
        });
        let encoded = serde_json::to_vec(&normalized).map_err(|_| OdxError::Unsupported)?;
        Ok(Some(Self {
            name: short_name(service),
            did,
            response_bytes,
            profile: ReadProfile::from_json(&encoded)?,
            limits,
        }))
    }
}

fn check_echo(
    position: usize,
    bytes: &[u8],
    expected: &[u8; 3],
    covered: &mut [bool; 3],
) -> Result<usize, OdxError> {
    let end = position
        .checked_add(bytes.len())
        .ok_or(OdxError::Unsupported)?;
    if bytes.is_empty() || expected.get(position..end) != Some(bytes) {
        return Err(OdxError::Unsupported);
    }
    for slot in &mut covered[position..end] {
        if *slot {
            return Err(OdxError::Unsupported);
        }
        *slot = true;
    }
    Ok(bytes.len() * 8)
}

fn short_name(node: &Node) -> String {
    node.value("SHORT-NAME").unwrap_or_default().to_owned()
}

fn field(
    param: &Node,
    dop: &Node,
    position: usize,
    bit: usize,
    index: &Index<'_>,
) -> Result<(serde_json::Value, usize, [Limits; 2]), OdxError> {
    let coded = dop.child("DIAG-CODED-TYPE").ok_or(OdxError::Unsupported)?;
    let signed = match coded.attribute("BASE-DATA-TYPE") {
        Some("A_UINT32") => false,
        Some("A_INT32") => true,
        _ => return Err(OdxError::Unsupported),
    };
    let encoding = coded.attribute("BASE-TYPE-ENCODING");
    let bits: usize = coded.number("BIT-LENGTH").ok_or(OdxError::Unsupported)?;
    if coded.attribute("type") != Some("STANDARD-LENGTH-TYPE")
        || coded.child("BIT-MASK").is_some()
        || !matches!(encoding, None | Some("NONE" | "2C"))
        || bit > 7
        || !(1..=32).contains(&bits)
    {
        return Err(OdxError::Unsupported);
    }
    let constraint = match dop.child("INTERNAL-CONSTR") {
        None => Limits::default(),
        Some(node) if node.child("SCALE-CONSTRS").is_none() => Limits::parse(node)?,
        Some(_) => return Err(OdxError::Unsupported),
    };
    // A missing unit is unknown, not dimensionless.
    let unit = match dop.child("UNIT-REF") {
        None => "unspecified",
        Some(reference) => follow(index, reference, "UNIT")?
            .value("DISPLAY-NAME")
            .ok_or(OdxError::Unsupported)?,
    };
    let scaling = scaling(dop)?;
    let little =
        little_endian(coded.attribute("IS-HIGHLOW-BYTE-ORDER")).ok_or(OdxError::Unsupported)?;
    let field = json!({
        "name": short_name(param), "unit": unit,
        "first_byte": position.checked_add(1).ok_or(OdxError::Unsupported)?,
        "byte_width": (bit + bits).div_ceil(8),
        "endian": if little { "little" } else { "big" },
        "bit_window": {"lsb_offset": bit, "bit_count": bits},
        "signed": signed, "step": scaling.step,
        "offset": scaling.offset, "divisor": scaling.divisor
    });
    Ok((field, bits, [constraint, scaling.limits]))
}

/// Supported reads, with the reason for every read service left out.
#[derive(Debug)]
pub struct OdxSelection {
    pub reads: Vec<OdxRead>,
    pub rejected: Vec<(String, OdxError)>,
}

#[derive(Debug)]
pub struct OdxDocument {
    root: Node,
}

impl OdxDocument {
    pub fn parse(xml: &str) -> Result<Self, OdxError> {
        let root = parse_xml(xml)?;
        if root.name != "ODX" {
            return Err(OdxError::InvalidXml);
        }
        Ok(Self { root })
    }

    fn layers(&self) -> impl Iterator<Item = &Node> {
        self.root
            .named("DIAG-LAYER-CONTAINER")
            .flat_map(|container| &container.children)
            .flat_map(|group| &group.children)
            .filter(|node| LAYERS.contains(&node.name.as_str()))
    }

    pub fn layer_names(&self) -> Vec<String> {
        self.layers().map(short_name).collect()
    }

    /// Reads defined directly in one layer. Inherited services are not merged,
    /// because a variant may replace or remove them.
    pub fn reads(&self, layer: &str) -> Result<OdxSelection, OdxError> {
        let found: Vec<&Node> = self
            .layers()
            .filter(|node| node.value("SHORT-NAME") == Some(layer))
            .collect();
        let [found] = found[..] else {
            return Err(OdxError::LayerNotFound);
        };
        let mut index = Index::new();
        index_ids(&self.root, &mut index)?;
        let mut selection = OdxSelection {
            reads: Vec::new(),
            rejected: Vec::new(),
        };
        let services = found
            .child("DIAG-COMMS")
            .into_iter()
            .flat_map(|comms| comms.named("DIAG-SERVICE"));
        for service in services {
            match OdxRead::from_service(service, &index) {
                Ok(Some(read)) => selection.reads.push(read),
                Ok(None) => {}
                Err(error) => selection.rejected.push((short_name(service), error)),
            }
        }
        Ok(selection)
    }
}

fn little(bytes: &[u8], at: usize, width: usize) -> Result<usize, OdxError> {
    let end = at.checked_add(width).ok_or(OdxError::InvalidArchive)?;
    let field = bytes.get(at..end).ok_or(OdxError::InvalidArchive)?;
    Ok(field
        .iter()
        .rev()
        .fold(0, |value, byte| (value << 8) | usize::from(*byte)))
}

struct ArchiveDocument<'a> {
    name: &'a str,
    data: &'a [u8],
    method: usize,
    checksum: usize,
    size: usize,
}

/// Restricted single-disk PDX subset. Nothing is written to disk.
pub fn pdx_documents(bytes: &[u8]) -> Result<Vec<(String, String)>, OdxError> {
    if bytes.len() > MAX_ARCHIVE_BYTES {
        return Err(OdxError::TooLarge);
    }
    let last = bytes
        .len()
        .checked_sub(22)
        .ok_or(OdxError::InvalidArchive)?;
    let end = (last.saturating_sub(0xffff)..=last)
        .rev()
        .find(|at| {
            bytes[*at..].starts_with(b"PK\x05\x06")
                && little(bytes, *at + 20, 2).ok() == Some(last - *at)
        })
        .ok_or(OdxError::InvalidArchive)?;
    let entries = little(bytes, end + 10, 2)?;
    let central_size = little(bytes, end + 12, 4)?;
    let central_start = little(bytes, end + 16, 4)?;
    if little(bytes, end + 4, 2)? != 0
        || little(bytes, end + 6, 2)? != 0
        || little(bytes, end + 8, 2)? != entries
        || entries == 0xffff
        || central_start.checked_add(central_size) != Some(end)
    {
        return Err(OdxError::InvalidArchive);
    }
    let central = bytes
        .get(central_start..end)
        .ok_or(OdxError::InvalidArchive)?;
    let local_area = &bytes[..central_start];
    let mut at = 0;
    let mut budget = MAX_DOCUMENT_BYTES;
    let mut documents = Vec::new();
    let mut archived_documents = Vec::new();
    let mut names = BTreeSet::new();
    let mut spans = Vec::new();
    for _ in 0..entries {
        let header = central.get(at..).ok_or(OdxError::InvalidArchive)?;
        if little(header, 0, 4)? != 0x0201_4b50 || little(header, 34, 2)? != 0 {
            return Err(OdxError::InvalidArchive);
        }
        let name_length = little(header, 28, 2)?;
        let name = header
            .get(46..46 + name_length)
            .and_then(|name| std::str::from_utf8(name).ok())
            .ok_or(OdxError::InvalidArchive)?;
        let lower = name.to_ascii_lowercase();
        if name.is_empty()
            || name.contains(['\\', ':'])
            || name.chars().any(char::is_control)
            || name
                .trim_end_matches('/')
                .split('/')
                .any(|part| part.is_empty() || matches!(part, "." | ".."))
            || !names.insert(lower.clone())
        {
            return Err(OdxError::InvalidArchive);
        }
        let record_size = 46 + name_length + little(header, 30, 2)? + little(header, 32, 2)?;
        at = at
            .checked_add(record_size)
            .ok_or(OdxError::InvalidArchive)?;
        if at > central.len() {
            return Err(OdxError::InvalidArchive);
        }

        let flags = little(header, 8, 2)?;
        let method = little(header, 10, 2)?;
        let checksum = little(header, 16, 4)?;
        let compressed = little(header, 20, 4)?;
        let size = little(header, 24, 4)?;
        let local = little(header, 42, 4)?;
        // No encryption, data descriptors, ZIP64 or unsupported flag semantics.
        if flags & !0x0800 != 0
            || !matches!(method, 0 | 8)
            || compressed == 0xffff_ffff
            || size == 0xffff_ffff
            || (method == 0 && compressed != size)
        {
            return Err(OdxError::InvalidArchive);
        }
        let local_header = local_area.get(local..).ok_or(OdxError::InvalidArchive)?;
        if little(local_header, 0, 4)? != 0x0403_4b50
            || little(local_header, 6, 2)? != flags
            || little(local_header, 8, 2)? != method
            || little(local_header, 14, 4)? != checksum
            || little(local_header, 18, 4)? != compressed
            || little(local_header, 22, 4)? != size
            || little(local_header, 26, 2)? != name_length
            || local_header.get(30..30 + name_length) != Some(name.as_bytes())
        {
            return Err(OdxError::InvalidArchive);
        }
        let start = 30 + name_length + little(local_header, 28, 2)?;
        let finish = start
            .checked_add(compressed)
            .ok_or(OdxError::InvalidArchive)?;
        let data = local_header
            .get(start..finish)
            .ok_or(OdxError::InvalidArchive)?;
        spans.push((
            local,
            local.checked_add(finish).ok_or(OdxError::InvalidArchive)?,
        ));
        if lower.ends_with(".odx-d") || lower.ends_with(".odx") {
            archived_documents.push(ArchiveDocument {
                name,
                data,
                method,
                checksum,
                size,
            });
        }
    }
    spans.sort_unstable();
    if at != central.len() || spans.windows(2).any(|pair| pair[0].1 > pair[1].0) {
        return Err(OdxError::InvalidArchive);
    }

    for archived in archived_documents {
        let content = extract(
            archived.data,
            archived.method,
            archived.checksum,
            archived.size,
            budget,
        )?;
        budget -= content.len();
        let text = String::from_utf8(content).map_err(|_| OdxError::InvalidXml)?;
        documents.push((archived.name.to_owned(), text));
    }
    Ok(documents)
}

fn extract(
    data: &[u8],
    method: usize,
    checksum: usize,
    size: usize,
    budget: usize,
) -> Result<Vec<u8>, OdxError> {
    if size > budget {
        return Err(OdxError::TooLarge);
    }
    let mut content = Vec::new();
    match method {
        0 if data.len() == size => content.extend_from_slice(data),
        8 => {
            let limit = u64::try_from(size).map_err(|_| OdxError::TooLarge)? + 1;
            let mut decoder = flate2::read::DeflateDecoder::new(data);
            (&mut decoder)
                .take(limit)
                .read_to_end(&mut content)
                .map_err(|_| OdxError::InvalidArchive)?;
            if decoder.total_in() != data.len() as u64 {
                return Err(OdxError::InvalidArchive);
            }
        }
        _ => return Err(OdxError::InvalidArchive),
    }
    let mut crc = flate2::Crc::new();
    crc.update(&content);
    if content.len() != size || usize::try_from(crc.sum()) != Ok(checksum) {
        return Err(OdxError::InvalidArchive);
    }
    Ok(content)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const DOCUMENT: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<ODX xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xsi:noNamespaceSchemaLocation="odx.xsd">
<DIAG-LAYER-CONTAINER ID="C"><BASE-VARIANTS><BASE-VARIANT ID="L">
<SHORT-NAME>Synthetic</SHORT-NAME>
<DIAG-DATA-DICTIONARY-SPEC><DATA-OBJECT-PROPS><DATA-OBJECT-PROP ID="DOP">
<COMPU-METHOD><CATEGORY>LINEAR</CATEGORY><COMPU-INTERNAL-TO-PHYS><COMPU-SCALES><COMPU-SCALE>
<COMPU-RATIONAL-COEFFS><COMPU-NUMERATOR><V>-400</V><V>1</V></COMPU-NUMERATOR>
<COMPU-DENOMINATOR><V>10</V></COMPU-DENOMINATOR></COMPU-RATIONAL-COEFFS>
</COMPU-SCALE></COMPU-SCALES></COMPU-INTERNAL-TO-PHYS></COMPU-METHOD>
<DIAG-CODED-TYPE BASE-DATA-TYPE="A_UINT32" xsi:type="STANDARD-LENGTH-TYPE"><BIT-LENGTH>16</BIT-LENGTH></DIAG-CODED-TYPE>
<INTERNAL-CONSTR><UPPER-LIMIT INTERVAL-TYPE="OPEN">65535</UPPER-LIMIT></INTERNAL-CONSTR>
<UNIT-REF ID-REF="U"/></DATA-OBJECT-PROP></DATA-OBJECT-PROPS>
<UNIT-SPEC><UNITS><UNIT ID="U"><DISPLAY-NAME>&#176;C</DISPLAY-NAME></UNIT></UNITS></UNIT-SPEC>
</DIAG-DATA-DICTIONARY-SPEC>
<DIAG-COMMS><DIAG-SERVICE ID="S"><SHORT-NAME>Read_Temperature</SHORT-NAME><REQUEST-REF ID-REF="RQ"/>
<POS-RESPONSE-REFS><POS-RESPONSE-REF ID-REF="PR"/></POS-RESPONSE-REFS></DIAG-SERVICE></DIAG-COMMS>
<REQUESTS><REQUEST ID="RQ"><PARAMS>
<PARAM xsi:type="CODED-CONST"><BYTE-POSITION>0</BYTE-POSITION><CODED-VALUE>34</CODED-VALUE>
<DIAG-CODED-TYPE><BIT-LENGTH>8</BIT-LENGTH></DIAG-CODED-TYPE></PARAM>
<PARAM xsi:type="CODED-CONST"><BYTE-POSITION>1</BYTE-POSITION><CODED-VALUE>4660</CODED-VALUE>
<DIAG-CODED-TYPE><BIT-LENGTH>16</BIT-LENGTH></DIAG-CODED-TYPE></PARAM>
</PARAMS></REQUEST></REQUESTS>
<POS-RESPONSES><POS-RESPONSE ID="PR"><PARAMS>
<PARAM xsi:type="CODED-CONST"><BYTE-POSITION>0</BYTE-POSITION><CODED-VALUE>98</CODED-VALUE>
<DIAG-CODED-TYPE><BIT-LENGTH>8</BIT-LENGTH></DIAG-CODED-TYPE></PARAM>
<PARAM xsi:type="MATCHING-REQUEST-PARAM"><BYTE-POSITION>1</BYTE-POSITION><REQUEST-BYTE-POS>1</REQUEST-BYTE-POS><BYTE-LENGTH>2</BYTE-LENGTH></PARAM>
<PARAM xsi:type="VALUE"><SHORT-NAME>Temperature</SHORT-NAME><BYTE-POSITION>3</BYTE-POSITION><DOP-REF ID-REF="DOP"/></PARAM>
</PARAMS></POS-RESPONSE></POS-RESPONSES>
</BASE-VARIANT></BASE-VARIANTS></DIAG-LAYER-CONTAINER></ODX>"#;

    fn select(xml: &str) -> OdxSelection {
        OdxDocument::parse(xml)
            .unwrap_or_else(|error| panic!("ODX parse failed: {error:?}"))
            .reads("Synthetic")
            .unwrap()
    }

    fn changed(from: &str, to: &str) -> String {
        assert!(DOCUMENT.contains(from), "{from}");
        DOCUMENT.replacen(from, to, 1)
    }

    #[test]
    fn imports_one_scaled_read_with_its_exact_layout() {
        let document = OdxDocument::parse(DOCUMENT).unwrap();
        assert_eq!(document.layer_names(), ["Synthetic"]);
        let selection = select(DOCUMENT);
        assert!(!selection.reads.is_empty(), "{:?}", selection.rejected);
        assert!(selection.rejected.is_empty());
        let read = &selection.reads[0];
        assert_eq!((read.did, read.response_bytes), (0x1234, 5));
        assert_eq!(read.name, "Read_Temperature");
        let values = read.decode(&[0x62, 0x12, 0x34, 0x02, 0x58]).unwrap();
        assert_eq!(values[0].name, "Temperature");
        assert_eq!(values[0].unit, "\u{b0}C");
        assert_eq!(values[0].value, 20.0);
    }

    #[test]
    fn byte_order_uses_xml_boolean_values_and_rejects_malformed_values() {
        let declaration =
            "<DIAG-CODED-TYPE BASE-DATA-TYPE=\"A_UINT32\" xsi:type=\"STANDARD-LENGTH-TYPE\">";
        for (value, little_endian) in [
            ("false", true),
            ("0", true),
            (" false ", true),
            ("true", false),
            ("1", false),
            (" 1 ", false),
        ] {
            let replacement = format!(
                "<DIAG-CODED-TYPE BASE-DATA-TYPE=\"A_UINT32\" IS-HIGHLOW-BYTE-ORDER=\"{value}\" xsi:type=\"STANDARD-LENGTH-TYPE\">"
            );
            let document = changed(declaration, &replacement);
            let selection = select(&document);
            assert!(selection.rejected.is_empty(), "{value}");
            let decoded = selection.reads[0]
                .decode(&[0x62, 0x12, 0x34, 0x58, 0x02])
                .unwrap();
            assert_eq!(
                decoded[0].value,
                if little_endian { 20.0 } else { 2_213.0 },
                "{value}"
            );
        }

        for value in ["maybe", "TRUE", ""] {
            let replacement = format!(
                "<DIAG-CODED-TYPE BASE-DATA-TYPE=\"A_UINT32\" IS-HIGHLOW-BYTE-ORDER=\"{value}\" xsi:type=\"STANDARD-LENGTH-TYPE\">"
            );
            let document = changed(declaration, &replacement);
            let selection = select(&document);
            assert!(selection.reads.is_empty(), "{value}");
            assert_eq!(selection.rejected[0].1, OdxError::Unsupported, "{value}");
        }
    }

    #[test]
    fn request_constants_reject_malformed_or_little_endian_flags() {
        let declaration = r#"<PARAM xsi:type="CODED-CONST"><BYTE-POSITION>1</BYTE-POSITION><CODED-VALUE>4660</CODED-VALUE>
<DIAG-CODED-TYPE><BIT-LENGTH>16</BIT-LENGTH></DIAG-CODED-TYPE></PARAM>"#;

        for value in ["maybe", "TRUE", "", "false", "0"] {
            let replacement = declaration.replace(
                "<DIAG-CODED-TYPE>",
                &format!("<DIAG-CODED-TYPE IS-HIGHLOW-BYTE-ORDER=\"{value}\">"),
            );
            let document = changed(declaration, &replacement);
            let selection = select(&document);
            assert!(selection.reads.is_empty(), "{value}");
            assert_eq!(selection.rejected[0].1, OdxError::Unsupported, "{value}");
        }
    }

    #[test]
    fn xml_rejects_foreign_namespaces_duplicate_fields_and_outside_text() {
        for (from, to) in [
            (
                "<SHORT-NAME>Synthetic</SHORT-NAME>",
                "<foreign:SHORT-NAME xmlns:foreign=\"urn:attacker\">Synthetic</foreign:SHORT-NAME>",
            ),
            (
                "xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"",
                "xmlns:xsi=\"urn:attacker\"",
            ),
            (
                "xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"",
                "xmlns=\"urn:attacker\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"",
            ),
            (
                "<PARAM xsi:type=\"CODED-CONST\">",
                "<PARAM xsi:type=\"CODED-CONST\" xmlns:foreign=\"urn:attacker\" foreign:type=\"CODED-CONST\">",
            ),
            (
                "<BIT-LENGTH>16</BIT-LENGTH>",
                "<BIT-LENGTH>16</BIT-LENGTH><BIT-LENGTH>8</BIT-LENGTH>",
            ),
        ] {
            let document = changed(from, to);
            assert_eq!(
                OdxDocument::parse(&document).unwrap_err(),
                OdxError::InvalidXml,
                "{to}"
            );
        }

        for document in [
            format!("unexpected text{DOCUMENT}"),
            format!("{DOCUMENT}unexpected text"),
        ] {
            assert_eq!(
                OdxDocument::parse(&document).unwrap_err(),
                OdxError::InvalidXml
            );
        }
    }

    #[test]
    fn xml_accepts_repeated_members_only_inside_odx_list_containers() {
        let valid = r#"<ODX><UNIT-REFS><UNIT-REF ID-REF="a"/><UNIT-REF ID-REF="b"/></UNIT-REFS><CODED-VALUES><CODED-VALUE>1</CODED-VALUE><CODED-VALUE>2</CODED-VALUE></CODED-VALUES></ODX>"#;
        assert!(parse_xml(valid).is_ok());

        for invalid in [
            r#"<ODX><WRAPPER><UNIT-REF ID-REF="a"/><UNIT-REF ID-REF="b"/></WRAPPER></ODX>"#,
            r#"<ODX><WRAPPER><CODED-VALUE>1</CODED-VALUE><CODED-VALUE>2</CODED-VALUE></WRAPPER></ODX>"#,
        ] {
            assert!(matches!(parse_xml(invalid), Err(OdxError::InvalidXml)));
        }
    }

    #[test]
    fn declared_limits_and_negative_responses_are_errors() {
        let selection = select(DOCUMENT);
        let read = &selection.reads[0];
        assert_eq!(
            read.decode(&[0x62, 0x12, 0x34, 0xff, 0xff]),
            Err(OdxError::OutsideRange("Temperature".into()))
        );
        assert_eq!(
            read.decode(&[0x7f, 0x22, 0x31]),
            Err(OdxError::Profile(DecodeError::NegativeResponse(0x31)))
        );
    }

    #[test]
    fn unsupported_read_semantics_are_reported_not_approximated() {
        for (from, to) in [
            ("<REQUEST-REF", "<PRE-CONDITION-STATE-REFS/><REQUEST-REF"),
            ("LINEAR", "TEXTTABLE"),
            ("A_UINT32", "A_FLOAT32"),
            ("STANDARD-LENGTH-TYPE", "MIN-MAX-LENGTH-TYPE"),
            (
                "<UNIT-REF ID-REF=\"U\"",
                "<UNIT-REF DOCREF=\"X\" ID-REF=\"U\"",
            ),
            ("<BYTE-POSITION>3</BYTE-POSITION>", ""),
        ] {
            let selection = select(&changed(from, to));
            assert!(selection.reads.is_empty(), "{to}");
            let expected = ("Read_Temperature".to_owned(), OdxError::Unsupported);
            assert_eq!(selection.rejected, [expected], "{to}");
        }
    }

    #[test]
    fn inconsistent_positive_header_is_rejected() {
        for (from, to) in [
            (
                "<CODED-VALUE>98</CODED-VALUE>",
                "<CODED-VALUE>99</CODED-VALUE>",
            ),
            (
                "<REQUEST-BYTE-POS>1</REQUEST-BYTE-POS>",
                "<REQUEST-BYTE-POS>0</REQUEST-BYTE-POS>",
            ),
            ("<REQUEST-BYTE-POS>1</REQUEST-BYTE-POS>", ""),
            (
                "<BYTE-LENGTH>2</BYTE-LENGTH>",
                "<BYTE-LENGTH>1</BYTE-LENGTH>",
            ),
            (
                "<REQUEST-BYTE-POS>1</REQUEST-BYTE-POS>",
                "<BIT-POSITION>1</BIT-POSITION><REQUEST-BYTE-POS>1</REQUEST-BYTE-POS>",
            ),
        ] {
            let selection = select(&changed(from, to));
            assert!(selection.reads.is_empty(), "{to}");
            assert_eq!(selection.rejected[0].1, OdxError::Unsupported);
        }
        let constant = changed(
            "<PARAM xsi:type=\"MATCHING-REQUEST-PARAM\"><BYTE-POSITION>1</BYTE-POSITION><REQUEST-BYTE-POS>1</REQUEST-BYTE-POS><BYTE-LENGTH>2</BYTE-LENGTH></PARAM>",
            "<PARAM xsi:type=\"CODED-CONST\"><BYTE-POSITION>1</BYTE-POSITION><CODED-VALUE>4661</CODED-VALUE><DIAG-CODED-TYPE><BIT-LENGTH>16</BIT-LENGTH></DIAG-CODED-TYPE></PARAM>",
        );
        assert!(select(&constant).reads.is_empty());
    }

    #[test]
    fn write_services_are_never_imported() {
        let selection = select(&changed(
            "<CODED-VALUE>34</CODED-VALUE>",
            "<CODED-VALUE>46</CODED-VALUE>",
        ));
        assert!(selection.reads.is_empty());
        assert!(selection.rejected.is_empty());
    }

    #[test]
    fn unsafe_or_malformed_xml_is_rejected() {
        let deep = "<A>".repeat(MAX_DEPTH + 2);
        let entity = "<!DOCTYPE ODX [<!ENTITY x \"y\">]><ODX>&x;</ODX>";
        for xml in [deep.as_str(), entity, "<ODX>&x;</ODX>", "<ODX>", "<A/>", ""] {
            assert!(OdxDocument::parse(xml).is_err(), "{xml}");
        }
        let duplicate = changed("UNIT ID=\"U\"", "UNIT ID=\"DOP\"");
        let document = OdxDocument::parse(&duplicate).unwrap();
        assert_eq!(
            document.reads("Synthetic").unwrap_err(),
            OdxError::InvalidXml
        );
        assert_eq!(
            document.reads("Other").unwrap_err(),
            OdxError::LayerNotFound
        );
    }

    fn pdx(declared_size: usize) -> Vec<u8> {
        let name = b"synthetic.odx-d";
        let mut encoder =
            flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(DOCUMENT.as_bytes()).unwrap();
        let data = encoder.finish().unwrap();
        let mut crc = flate2::Crc::new();
        crc.update(DOCUMENT.as_bytes());

        // Fields shared by the local and central headers, from flags onwards.
        let mut shared = vec![0, 0, 8, 0, 0, 0, 0, 0];
        shared.extend(crc.sum().to_le_bytes());
        shared.extend((data.len() as u32).to_le_bytes());
        shared.extend((declared_size as u32).to_le_bytes());
        shared.extend((name.len() as u16).to_le_bytes());
        shared.extend([0, 0]);

        let mut archive = b"PK\x03\x04\x14\x00".to_vec();
        archive.extend(&shared);
        archive.extend(name);
        archive.extend(&data);
        let central = archive.len() as u32;
        archive.extend(b"PK\x01\x02\x14\x00\x14\x00");
        archive.extend(&shared);
        archive.extend([0; 14]);
        archive.extend(name);
        let size = archive.len() as u32 - central;
        archive.extend(b"PK\x05\x06\x00\x00\x00\x00\x01\x00\x01\x00");
        archive.extend(size.to_le_bytes());
        archive.extend(central.to_le_bytes());
        archive.extend([0, 0]);
        archive
    }

    fn overlapping_pdx() -> Vec<u8> {
        fn local_entry(name: &[u8], data: &[u8], method: u16, checksum: u32, size: u32) -> Vec<u8> {
            let mut entry = b"PK\x03\x04\x14\x00".to_vec();
            entry.extend([0, 0]);
            entry.extend(method.to_le_bytes());
            entry.extend([0; 4]);
            entry.extend(checksum.to_le_bytes());
            entry.extend((data.len() as u32).to_le_bytes());
            entry.extend(size.to_le_bytes());
            entry.extend((name.len() as u16).to_le_bytes());
            entry.extend([0, 0]);
            entry.extend(name);
            entry.extend(data);
            entry
        }

        fn central_entry(
            archive: &mut Vec<u8>,
            name: &[u8],
            method: u16,
            checksum: u32,
            compressed: u32,
            size: u32,
            local: u32,
        ) {
            archive.extend(b"PK\x01\x02\x14\x00\x14\x00");
            archive.extend([0, 0]);
            archive.extend(method.to_le_bytes());
            archive.extend([0; 4]);
            archive.extend(checksum.to_le_bytes());
            archive.extend(compressed.to_le_bytes());
            archive.extend(size.to_le_bytes());
            archive.extend((name.len() as u16).to_le_bytes());
            archive.extend([0; 6]);
            archive.extend([0; 2]);
            archive.extend([0; 4]);
            archive.extend(local.to_le_bytes());
            archive.extend(name);
        }

        let nested_name = b"nested.odx-d";
        let nested_data = [0xff];
        let nested_size = (MAX_DOCUMENT_BYTES + 1) as u32;
        let nested = local_entry(nested_name, &nested_data, 8, 0, nested_size);
        let outer_name = b"outer.bin";
        let mut crc = flate2::Crc::new();
        crc.update(&nested);
        let outer_crc = crc.sum();
        let mut archive = local_entry(outer_name, &nested, 0, outer_crc, nested.len() as u32);

        let central_start = archive.len() as u32;
        central_entry(
            &mut archive,
            outer_name,
            0,
            outer_crc,
            nested.len() as u32,
            nested.len() as u32,
            0,
        );
        central_entry(
            &mut archive,
            nested_name,
            8,
            0,
            nested_data.len() as u32,
            nested_size,
            (30 + outer_name.len()) as u32,
        );
        let central_size = archive.len() as u32 - central_start;
        archive.extend(b"PK\x05\x06\x00\x00\x00\x00\x02\x00\x02\x00");
        archive.extend(central_size.to_le_bytes());
        archive.extend(central_start.to_le_bytes());
        archive.extend([0, 0]);
        archive
    }

    #[test]
    fn reads_documents_from_a_compressed_archive() {
        let documents = pdx_documents(&pdx(DOCUMENT.len())).unwrap();
        assert_eq!(documents.len(), 1);
        assert_eq!(documents[0].0, "synthetic.odx-d");
        assert_eq!(select(&documents[0].1).reads.len(), 1);
    }

    #[test]
    fn inconsistent_archive_headers_are_rejected() {
        let archive = pdx(DOCUMENT.len());
        let end = archive.len() - 22;
        let central = little(&archive, end + 16, 4).unwrap();
        for (at, value) in [
            (end + 4, 1),
            (end + 8, 2),
            (end + 12, 0),
            (central + 34, 1),
            (14, archive[14] ^ 1),
            (30, b'x'),
        ] {
            let mut changed = archive.clone();
            changed[at] = value;
            assert_eq!(pdx_documents(&changed), Err(OdxError::InvalidArchive));
        }
        let mut stored = archive.clone();
        stored[8] = 0;
        stored[central + 10] = 0;
        assert_eq!(pdx_documents(&stored), Err(OdxError::InvalidArchive));
    }

    #[test]
    fn overlapping_pdx_spans_are_rejected_before_decompression() {
        assert_eq!(
            pdx_documents(&overlapping_pdx()),
            Err(OdxError::InvalidArchive)
        );
    }

    #[test]
    fn false_sizes_and_truncated_archives_are_rejected() {
        assert_eq!(pdx_documents(&pdx(10)), Err(OdxError::InvalidArchive));
        assert_eq!(
            pdx_documents(&pdx(MAX_DOCUMENT_BYTES + 1)),
            Err(OdxError::TooLarge)
        );
        let archive = pdx(DOCUMENT.len());
        for length in 0..archive.len() {
            assert!(pdx_documents(&archive[..length]).is_err());
        }
    }
}
