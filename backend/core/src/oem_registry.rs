//! Offline registry that matches verified vehicle and ECU identity to one
//! read definition file. A match is never permission to contact an ECU.

use crate::ddt_field::Measurement;
use crate::ddt_import::{DdtDocument, ImportError};
use crate::isotp::CanId;
use crate::obdb_import::{
    select_reads, EcuAddress, ObdbError, ObdbMeasurement, ObdbRead, ObdbSelection, YearFilter,
};
use crate::odx_import::{pdx_documents, OdxDocument, OdxError, OdxSelection};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

const MAX_REGISTRY_BYTES: usize = 4 * 1024 * 1024;
const MAX_PROFILES: usize = 10_000;
const MAX_ITEMS: usize = 256;
const MAX_TEXT_BYTES: usize = 256;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum RegistryError {
    #[error("Registry exceeds its size limit")]
    TooLarge,
    #[error("Invalid registry JSON")]
    InvalidJson,
    #[error("Invalid registry profile identifier")]
    InvalidProfileId,
    #[error("Invalid registry profile: {0}")]
    InvalidProfile(String),
    #[error("No profile matches this vehicle and ECU")]
    NotFound,
    #[error("Model year or ECU software version is missing for an exact match")]
    IncompleteEvidence,
    #[error("Invalid ECU software version reply")]
    InvalidSoftware,
    #[error("Conflicting ECU software versions")]
    ConflictingSoftware,
    #[error("Negative response to the software version request")]
    SoftwareNegativeResponse,
    #[error("More than one profile matches this vehicle and ECU")]
    Ambiguous,
    #[error("Definition file differs from the registered content")]
    IntegrityMismatch,
    #[error("Registered definition file is not available")]
    DefinitionMissing,
    #[error("Definition file: {0}")]
    Definition(#[from] ObdbError),
    #[error("ODX definition file: {0}")]
    Odx(#[from] OdxError),
    #[error("DDT definition file: {0}")]
    Ddt(#[from] ImportError),
    #[error("Response length is not the registered one, or is not registered")]
    ResponseLength,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "lowercase", deny_unknown_fields)]
enum Format {
    #[default]
    Obdb,
    Ddt,
    /// Reads of one named diagnostic layer in an ODX or PDX file.
    Odx {
        layer: String,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRegistry {
    version: u8,
    profiles: Vec<RawProfile>,
}

/// VIN patterns that identify the model, in the given years if restricted.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct VinRule {
    patterns: Vec<String>,
    #[serde(default)]
    model_years: Option<YearFilter>,
    /// The source states that VIN position 10 holds the model year in the
    /// 30-year cycle of ISO 3779. The year range must resolve the cycle.
    #[serde(default)]
    year_from_vin: bool,
}

/// Model years that VIN position 10 can encode, one per 30-year cycle.
fn vin_year_candidates(vin: &str) -> Option<[u16; 3]> {
    const CODES: &[u8] = b"ABCDEFGHJKLMNPRSTVWXY123456789";
    let code = vin.as_bytes().get(9)?;
    let offset = u16::try_from(CODES.iter().position(|found| found == code)?).ok()?;
    Some([1980 + offset, 2010 + offset, 2040 + offset])
}

impl VinRule {
    fn is_valid(&self) -> bool {
        (1..=MAX_ITEMS).contains(&self.patterns.len())
            && (!self.year_from_vin
                || self
                    .model_years
                    .as_ref()
                    .is_some_and(YearFilter::is_bounded))
            && self
                .patterns
                .iter()
                .all(|pattern| valid_vin_pattern(pattern))
    }

    /// `None` means the model year is needed to decide.
    fn matches(&self, evidence: &VehicleEvidence<'_>) -> Option<bool> {
        let patterns = &self.patterns;
        if !patterns.iter().any(|vin| vin_matches(vin, evidence.vin)) {
            return Some(false);
        }
        match &self.model_years {
            None => Some(true),
            Some(years) => match (evidence.model_year, self.year_from_vin) {
                (Some(year), _) => Some(years.contains(year)),
                (None, true) => {
                    let candidates = vin_year_candidates(evidence.vin)?;
                    let mut found = candidates.into_iter().filter(|year| years.contains(*year));
                    // Two cycles in range would leave the year undecided.
                    match (found.next(), found.next()) {
                        (Some(_), None) => Some(true),
                        (None, _) => Some(false),
                        (Some(_), Some(_)) => None,
                    }
                }
                (None, false) => None,
            },
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawProfile {
    id: String,
    source: String,
    revision: String,
    license: String,
    sha256: String,
    vins: Vec<VinRule>,
    #[serde(default)]
    format: Format,
    /// Verified length of the complete response, by hexadecimal identifier.
    #[serde(default)]
    response_bytes: BTreeMap<String, usize>,
    ecus: Vec<RawEcu>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawEcu {
    request: String,
    #[serde(default)]
    extension: Option<u8>,
    /// Required when the response does not use a legislated OBD identifier.
    #[serde(default)]
    response: Option<String>,
    /// Exact versions, or only `*` when the source covers every version.
    software: Vec<String>,
}

#[derive(Debug)]
struct EcuRule {
    request: EcuAddress,
    response: Option<CanId>,
    /// `None` is an explicit declaration that every version is covered.
    software: Option<Vec<String>>,
}

#[derive(Debug)]
pub struct OemProfile {
    pub id: String,
    pub source: String,
    pub revision: String,
    pub license: String,
    sha256: String,
    vins: Vec<VinRule>,
    format: Format,
    response_bytes: BTreeMap<u16, usize>,
    ecus: Vec<EcuRule>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OemValue {
    pub name: String,
    pub unit: String,
    /// `None` when the source defines the reported value as "no value".
    pub value: Option<f64>,
}

enum Reads {
    Obdb(ObdbSelection),
    Odx(OdxSelection),
    Ddt(Box<DdtDocument>),
}

/// Reads for one ECU from any supported definition format.
pub struct OemReads {
    reads: Reads,
    response_bytes: BTreeMap<u16, usize>,
}

impl OemReads {
    /// Whether the source or the registry fixes the complete response length.
    /// Otherwise the definition only bounds it from below.
    pub fn length_verified(&self, did: u16) -> bool {
        matches!(self.reads, Reads::Odx(_)) || self.response_bytes.contains_key(&did)
    }

    /// `None` means the definition has no read for this data identifier.
    pub fn decode(
        &self,
        did: u16,
        response: CanId,
        payload: &[u8],
    ) -> Option<Result<Vec<OemValue>, RegistryError>> {
        let expected = self.response_bytes.get(&did).copied();
        let negative = payload.first() == Some(&0x7f);
        if expected.is_some_and(|length| !negative && length != payload.len()) {
            return Some(Err(RegistryError::ResponseLength));
        }
        match &self.reads {
            Reads::Obdb(selection) => {
                if let Some(read) = selection.reads.iter().find(|read| read.did == did) {
                    return Some(decode_obdb(read, response, payload));
                }
                selection.rejected.iter().find(|(id, _)| *id == did)?;
                Some(Err(RegistryError::Definition(ObdbError::Unsupported)))
            }
            Reads::Odx(selection) => {
                let mut reads = selection.reads.iter().filter(|read| read.did == did);
                let read = reads.next()?;
                if reads.next().is_some() {
                    return Some(Err(RegistryError::Ambiguous));
                }
                let values = read.decode(payload).map(owned_values);
                Some(values.map_err(RegistryError::Odx))
            }
            Reads::Ddt(document) => {
                // DDT declares only a minimum, so the length must be registered.
                let read = document.read(did, expected.unwrap_or(payload.len()))?;
                if expected.is_none() {
                    return Some(Err(RegistryError::ResponseLength));
                }
                Some(read.map_err(RegistryError::Ddt).and_then(|read| {
                    let values = read.profile.decode(payload).map(owned_values);
                    values.map_err(|error| RegistryError::Ddt(error.into()))
                }))
            }
        }
    }
}

fn owned_values(values: Vec<Measurement<'_>>) -> Vec<OemValue> {
    let value = |value: Measurement<'_>| OemValue {
        name: value.name.to_owned(),
        unit: value.unit.to_owned(),
        value: Some(value.value),
    };
    values.into_iter().map(value).collect()
}

fn decode_obdb(
    read: &ObdbRead,
    response: CanId,
    payload: &[u8],
) -> Result<Vec<OemValue>, RegistryError> {
    let source = EcuAddress {
        id: response,
        extension: None,
    };
    let profile = read.clone().bind_observed(payload)?;
    let values = profile.decode(source, payload)?;
    let value = |value: ObdbMeasurement<'_>| OemValue {
        name: value.name.to_owned(),
        unit: value.unit.to_owned(),
        value: value.value,
    };
    Ok(values.into_iter().map(value).collect())
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Evidence read from the vehicle in the current session.
#[derive(Debug, Clone, Copy)]
pub struct VehicleEvidence<'a> {
    pub vin: &'a str,
    /// Verified year only. VIN position 10 is not a year in every market.
    pub model_year: Option<u16>,
    pub ecu: EcuAddress,
    pub software: Option<&'a str>,
}

#[derive(Debug)]
pub struct OemRegistry {
    profiles: Vec<OemProfile>,
}

fn valid_text(value: &str) -> bool {
    !value.trim().is_empty()
        && value.len() <= MAX_TEXT_BYTES
        && !value.chars().any(char::is_control)
}

fn is_vin_byte(byte: u8) -> bool {
    matches!(byte, b'0'..=b'9' | b'A'..=b'Z') && !matches!(byte, b'I' | b'O' | b'Q')
}

fn is_complete_vin(vin: &str) -> bool {
    vin.len() == 17 && vin.bytes().all(is_vin_byte)
}

/// 17 characters, `?` for any. The manufacturer alone never identifies a model.
fn valid_vin_pattern(pattern: &str) -> bool {
    let bytes = pattern.as_bytes();
    bytes.len() == 17
        && bytes.iter().all(|byte| *byte == b'?' || is_vin_byte(*byte))
        && !bytes[..3].contains(&b'?')
        // Z is filler in the descriptor section of many European VINs.
        && bytes[3..9].iter().any(|byte| !matches!(byte, b'?' | b'Z'))
}

fn vin_matches(pattern: &str, vin: &str) -> bool {
    pattern
        .bytes()
        .zip(vin.bytes())
        .all(|(expected, found)| expected == b'?' || expected == found)
}

/// Three hex digits are an 11-bit identifier, eight are a 29-bit identifier.
fn request_id(text: &str) -> Option<CanId> {
    if !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let id = u32::from_str_radix(text, 16).ok()?;
    match text.len() {
        3 if id <= 0x7ff => u16::try_from(id).ok().map(CanId::Standard),
        8 if id <= 0x1fff_ffff => Some(CanId::Extended(id)),
        _ => None,
    }
}

/// Response identifiers fixed by ISO 15765-4 for legislated OBD requests.
fn legislated_response(request: EcuAddress) -> Option<CanId> {
    match (request.extension, request.id) {
        (None, CanId::Standard(id @ 0x7e0..=0x7e7)) => Some(CanId::Standard(id + 8)),
        (None, CanId::Extended(id)) if id & 0xffff_00ff == 0x18da_00f1 => {
            Some(CanId::Extended(0x18da_f100 | ((id >> 8) & 0xff)))
        }
        _ => None,
    }
}

impl RawProfile {
    fn validate(self) -> Option<OemProfile> {
        let texts = [&self.id, &self.source, &self.revision, &self.license];
        let hash = self.sha256.to_ascii_lowercase();
        if !texts.iter().all(|text| valid_text(text))
            || hash.len() != 64
            || !hash.bytes().all(|byte| byte.is_ascii_hexdigit())
            || !(1..=MAX_ITEMS).contains(&self.vins.len())
            || !self.vins.iter().all(VinRule::is_valid)
            || !(1..=MAX_ITEMS).contains(&self.ecus.len())
            || matches!(&self.format, Format::Odx { layer } if !valid_text(layer))
        {
            return None;
        }
        let mut response_bytes = BTreeMap::new();
        for (did, length) in &self.response_bytes {
            let valid = did.len() == 4 && did.bytes().all(|byte| byte.is_ascii_hexdigit());
            let did = u16::from_str_radix(did, 16).ok().filter(|_| valid)?;
            if !(4..=4095).contains(length) || response_bytes.insert(did, *length).is_some() {
                return None;
            }
        }
        let mut ecus = Vec::with_capacity(self.ecus.len());
        for ecu in self.ecus {
            let request = EcuAddress {
                id: request_id(&ecu.request)?,
                extension: ecu.extension,
            };
            let response = match &ecu.response {
                Some(_) if ecu.extension.is_some() => return None,
                Some(text) => Some(request_id(text)?),
                None => legislated_response(request),
            };
            // Two rules for one ECU could hide a software restriction.
            if ecus.iter().any(|rule: &EcuRule| rule.request == request)
                || !(1..=MAX_ITEMS).contains(&ecu.software.len())
                || !ecu.software.iter().all(|version| valid_text(version))
            {
                return None;
            }
            let any = ecu.software.iter().any(|version| version == "*");
            if any && ecu.software.len() != 1 {
                return None;
            }
            ecus.push(EcuRule {
                request,
                response,
                software: (!any).then_some(ecu.software),
            });
        }
        Some(OemProfile {
            id: self.id,
            source: self.source,
            revision: self.revision,
            license: self.license,
            sha256: hash,
            vins: self.vins,
            format: self.format,
            response_bytes,
            ecus,
        })
    }
}

impl OemProfile {
    /// `None` means the evidence is insufficient to decide.
    fn matches(&self, evidence: &VehicleEvidence<'_>) -> Option<bool> {
        let Some(rule) = self.ecus.iter().find(|rule| rule.request == evidence.ecu) else {
            return Some(false);
        };
        let mut vehicle = Some(false);
        for rule in &self.vins {
            match rule.matches(evidence) {
                Some(true) => {
                    vehicle = Some(true);
                    break;
                }
                Some(false) => {}
                None => vehicle = None,
            }
        }
        let software = match &rule.software {
            None => Some(true),
            Some(versions) => evidence
                .software
                .map(|found| versions.iter().any(|version| version == found)),
        };
        match (vehicle, software) {
            (Some(false), _) | (_, Some(false)) => Some(false),
            (Some(true), Some(true)) => Some(true),
            _ => None,
        }
    }

    pub(crate) fn definition_hash(&self) -> &str {
        &self.sha256
    }

    /// Verify the registered file content, then select this ECU's reads.
    pub fn definitions(
        &self,
        file: &[u8],
        evidence: &VehicleEvidence<'_>,
    ) -> Result<OemReads, RegistryError> {
        if !is_complete_vin(evidence.vin) {
            return Err(RegistryError::IncompleteEvidence);
        }
        if self.matches(evidence) != Some(true) {
            return Err(RegistryError::NotFound);
        }
        if sha256_hex(file) != self.sha256 {
            return Err(RegistryError::IntegrityMismatch);
        }
        let reads = match &self.format {
            Format::Obdb => Reads::Obdb(select_reads(file, evidence.ecu, evidence.model_year)?),
            Format::Ddt => Reads::Ddt(Box::new(DdtDocument::parse(file)?)),
            Format::Odx { layer } => Reads::Odx(odx_reads(file, layer)?),
        };
        Ok(OemReads {
            reads,
            response_bytes: self.response_bytes.clone(),
        })
    }
}

fn odx_reads(file: &[u8], layer: &str) -> Result<OdxSelection, RegistryError> {
    let documents = if file.starts_with(b"PK") {
        pdx_documents(file)?
    } else {
        let xml = std::str::from_utf8(file).map_err(|_| OdxError::InvalidXml)?;
        vec![(String::new(), xml.to_owned())]
    };
    let mut found = None;
    for (_, xml) in &documents {
        let document = OdxDocument::parse(xml)?;
        if document.layer_names().iter().any(|name| name == layer)
            && found.replace(document.reads(layer)?).is_some()
        {
            return Err(RegistryError::Ambiguous);
        }
    }
    found.ok_or(RegistryError::Odx(OdxError::LayerNotFound))
}

impl OemRegistry {
    pub fn from_json(bytes: &[u8]) -> Result<Self, RegistryError> {
        if bytes.len() > MAX_REGISTRY_BYTES {
            return Err(RegistryError::TooLarge);
        }
        let raw: RawRegistry =
            serde_json::from_slice(bytes).map_err(|_| RegistryError::InvalidJson)?;
        if raw.version != 1 {
            return Err(RegistryError::InvalidJson);
        }
        if raw.profiles.len() > MAX_PROFILES {
            return Err(RegistryError::TooLarge);
        }
        let mut ids = BTreeSet::new();
        let mut profiles = Vec::with_capacity(raw.profiles.len());
        for profile in raw.profiles {
            if !valid_text(&profile.id) {
                return Err(RegistryError::InvalidProfileId);
            }
            let id = profile.id.clone();
            if !ids.insert(id.clone()) {
                return Err(RegistryError::InvalidProfile(id));
            }
            let profile = profile
                .validate()
                .ok_or(RegistryError::InvalidProfile(id))?;
            profiles.push(profile);
        }
        Ok(Self { profiles })
    }

    /// Exactly one profile must match. Never choose by order or similarity.
    pub fn find(&self, evidence: &VehicleEvidence<'_>) -> Result<&OemProfile, RegistryError> {
        self.find_candidate(evidence, None)
    }

    fn find_candidate(
        &self,
        evidence: &VehicleEvidence<'_>,
        response: Option<CanId>,
    ) -> Result<&OemProfile, RegistryError> {
        if !is_complete_vin(evidence.vin) {
            return Err(RegistryError::IncompleteEvidence);
        }
        let mut found = None;
        let mut undecided = false;
        for profile in &self.profiles {
            // Exclude only a known different responder. An unspecified response
            // must not silently resolve an otherwise ambiguous match.
            if let Some(observed) = response {
                if profile.ecus.iter().any(|rule| {
                    rule.request == evidence.ecu && rule.response.is_some_and(|id| id != observed)
                }) {
                    continue;
                }
            }
            match profile.matches(evidence) {
                Some(true) if found.is_some() => return Err(RegistryError::Ambiguous),
                Some(true) => found = Some(profile),
                Some(false) => {}
                None => undecided = true,
            }
        }
        if undecided {
            return Err(RegistryError::IncompleteEvidence);
        }
        found.ok_or(RegistryError::NotFound)
    }

    /// Select the profile of the ECU that answered from this CAN identifier.
    pub fn find_responder<'e>(
        &self,
        vin: &'e str,
        model_year: Option<u16>,
        response: CanId,
        software: Option<&'e str>,
    ) -> Result<(&OemProfile, VehicleEvidence<'e>), RegistryError> {
        let mut requests = Vec::new();
        for rule in self.profiles.iter().flat_map(|profile| &profile.ecus) {
            if rule.response == Some(response) && !requests.contains(&rule.request) {
                requests.push(rule.request);
            }
        }
        let mut found = None;
        for ecu in requests {
            let evidence = VehicleEvidence {
                vin,
                model_year,
                ecu,
                software,
            };
            let profile = match self.find_candidate(&evidence, Some(response)) {
                Ok(profile) => profile,
                Err(RegistryError::NotFound) => continue,
                Err(error) => return Err(error),
            };
            let responds = |rule: &EcuRule| rule.request == ecu && rule.response == Some(response);
            if profile.ecus.iter().any(responds) && found.replace((profile, evidence)).is_some() {
                return Err(RegistryError::Ambiguous);
            }
        }
        found.ok_or(RegistryError::NotFound)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    const VIN: &str = "TSTZZZAB1CD000001";
    const ECU: EcuAddress = EcuAddress {
        id: CanId::Standard(0x700),
        extension: None,
    };

    fn signalset() -> Vec<u8> {
        let catalog = json!({"commands": [{
            "hdr": "700", "rax": "708", "cmd": {"22": "1234"}, "freq": 1,
            "signals": [{"id": "SYNTHETIC", "name": "Synthetic",
                "fmt": {"len": 8, "max": 255, "unit": "scalar"}}]
        }]});
        serde_json::to_vec(&catalog).unwrap()
    }

    fn profile(id: &str) -> Value {
        json!({
            "id": id, "source": "synthetic", "revision": "1", "license": "GPL-3.0",
            "sha256": sha256_hex(&signalset()), "vins": [{"patterns": ["TSTZZZAB?????????"]}], "ecus": [{"request": "700", "software": ["*"]}]
        })
    }

    fn registry(profiles: Vec<Value>) -> Result<OemRegistry, RegistryError> {
        let value = json!({"version": 1, "profiles": profiles});
        OemRegistry::from_json(&serde_json::to_vec(&value).unwrap())
    }

    fn evidence() -> VehicleEvidence<'static> {
        VehicleEvidence {
            vin: VIN,
            model_year: None,
            ecu: ECU,
            software: None,
        }
    }

    fn find(profiles: Vec<Value>, evidence: VehicleEvidence<'_>) -> Result<String, RegistryError> {
        let registry = registry(profiles)?;
        registry.find(&evidence).map(|profile| profile.id.clone())
    }

    #[test]
    fn vin_and_ecu_select_reads_from_the_registered_file() {
        let registry = registry(vec![profile("a")]).unwrap();
        let profile = registry.find(&evidence()).unwrap();
        let reads = profile.definitions(&signalset(), &evidence()).ok().unwrap();
        let response = CanId::Standard(0x708);
        let values = reads.decode(0x1234, response, &[0x62, 0x12, 0x34, 7]);
        assert_eq!(values.unwrap().unwrap()[0].value, Some(7.0));
        assert!(!reads.length_verified(0x1234));
        let mut changed = signalset();
        changed.push(b' ');
        assert_eq!(
            profile.definitions(&changed, &evidence()).err(),
            Some(RegistryError::IntegrityMismatch)
        );
    }

    #[test]
    fn other_vehicle_or_ecu_is_not_found() {
        let mut other_vin = evidence();
        other_vin.vin = "TSTZZZAC1CD000001";
        let mut other_ecu = evidence();
        other_ecu.ecu.extension = Some(0x12);
        for other in [other_vin, other_ecu] {
            assert_eq!(
                find(vec![profile("a")], other),
                Err(RegistryError::NotFound)
            );
        }
        let mut invalid = evidence();
        invalid.vin = "TSTZZZAB1CD00000";
        assert_eq!(
            find(vec![profile("a")], invalid),
            Err(RegistryError::IncompleteEvidence)
        );
    }

    #[test]
    fn software_version_separates_profiles_for_one_ecu() {
        let mut old = profile("old");
        old["ecus"][0]["software"] = json!(["0100"]);
        let mut new = profile("new");
        new["ecus"][0]["software"] = json!(["0200", "0201"]);
        let profiles = vec![old, new];
        for (software, expected) in [
            (Some("0100"), Ok("old".to_owned())),
            (Some("0201"), Ok("new".to_owned())),
            (Some("0300"), Err(RegistryError::NotFound)),
            (None, Err(RegistryError::IncompleteEvidence)),
        ] {
            let mut evidence = evidence();
            evidence.software = software;
            assert_eq!(find(profiles.clone(), evidence), expected);
        }
    }

    #[test]
    fn model_year_is_required_only_by_profiles_that_restrict_it() {
        let mut restricted = profile("a");
        restricted["vins"][0]["model_years"] = json!({"from": 2018, "to": 2020});
        for (year, expected) in [
            (Some(2019), Ok("a".to_owned())),
            (Some(2021), Err(RegistryError::NotFound)),
            (None, Err(RegistryError::IncompleteEvidence)),
        ] {
            let mut evidence = evidence();
            evidence.model_year = year;
            assert_eq!(find(vec![restricted.clone()], evidence), expected);
        }
    }

    #[test]
    fn responder_distinguishes_profiles_sharing_a_request_address() {
        let mut a = profile("a");
        a["ecus"][0]["response"] = json!("77A");
        let mut b = profile("b");
        b["ecus"][0]["response"] = json!("77B");
        let both = registry(vec![a.clone(), b.clone()]).unwrap();
        assert!(matches!(
            both.find(&evidence()),
            Err(RegistryError::Ambiguous)
        ));
        for (id, expected) in [(0x77a, "a"), (0x77b, "b")] {
            let (selected, _) = both
                .find_responder(VIN, None, CanId::Standard(id), None)
                .unwrap();
            assert_eq!(selected.id, expected);
        }
        b["ecus"][0]["response"] = json!("77A");
        let overlap = registry(vec![a.clone(), b.clone()]).unwrap();
        assert!(matches!(
            overlap.find_responder(VIN, None, CanId::Standard(0x77a), None),
            Err(RegistryError::Ambiguous)
        ));
        b["ecus"][0]["software"] = json!(["0100"]);
        let incomplete = registry(vec![a, b]).unwrap();
        assert!(matches!(
            incomplete.find_responder(VIN, None, CanId::Standard(0x77a), None),
            Err(RegistryError::IncompleteEvidence)
        ));
    }

    #[test]
    fn response_identifier_selects_the_ecu() {
        let mut explicit = profile("a");
        explicit["ecus"][0]["response"] = json!("77A");
        let mut legislated = profile("b");
        legislated["ecus"] = json!([{"request": "18DA10F1", "software": ["*"]}]);
        let registry = registry(vec![explicit, legislated]).unwrap();
        for (response, expected) in [
            (CanId::Standard(0x77a), Some("a")),
            (CanId::Extended(0x18da_f110), Some("b")),
            (CanId::Standard(0x708), None),
        ] {
            let found = registry.find_responder(VIN, None, response, None).ok();
            assert_eq!(found.map(|(profile, _)| profile.id.as_str()), expected);
        }
    }

    #[test]
    fn odx_profile_decodes_its_registered_layer() {
        let document = include_str!("../../../tests/fixtures/odx/synthetic-positive-read.odx-d");
        let mut odx = profile("odx");
        odx["sha256"] = json!(sha256_hex(document.as_bytes()));
        odx["format"] = json!({"odx": {"layer": "Synthetic"}});
        let registry = registry(vec![odx]).unwrap();
        let profile = registry.find(&evidence()).unwrap();
        let reads = profile
            .definitions(document.as_bytes(), &evidence())
            .ok()
            .unwrap();
        let response = CanId::Standard(0x708);
        let payload = [0x62, 0x12, 0x34, 0x02, 0x58];
        let values = reads.decode(0x1234, response, &payload).unwrap().unwrap();
        assert_eq!(values[0].value, Some(20.0));
        assert!(reads.decode(0x9999, response, &payload).is_none());
    }

    #[test]
    fn registered_length_rejects_another_response_layout() {
        let mut exact = profile("a");
        exact["response_bytes"] = json!({"1234": 4});
        let registry = registry(vec![exact]).unwrap();
        let profile = registry.find(&evidence()).unwrap();
        let reads = profile.definitions(&signalset(), &evidence()).ok().unwrap();
        let decode = |payload: &[u8]| reads.decode(0x1234, CanId::Standard(0x708), payload);
        assert!(reads.length_verified(0x1234));
        assert!(decode(&[0x62, 0x12, 0x34, 7]).unwrap().is_ok());
        assert_eq!(
            decode(&[0x62, 0x12, 0x34, 7, 0]),
            Some(Err(RegistryError::ResponseLength))
        );
        assert!(matches!(
            decode(&[0x7f, 0x22, 0x31]),
            Some(Err(RegistryError::Definition(_)))
        ));
    }

    #[test]
    fn ddt_profile_needs_a_registered_response_length() {
        let document = serde_json::to_vec(&json!({
            "ecuname": "Synthetic", "endian": "Big",
            "obd": {"protocol": "CAN"}, "devices": [], "autoidents": [],
            "data": {"measurement": {
                "bitscount": 16, "bytescount": 2, "scaled": true,
                "step": 2, "offset": 10, "divideby": 5, "unit": "g"
            }},
            "requests": [{
                "name": "Read synthetic", "sentbytes": "221234",
                "replybytes": "621234", "minbytes": 3,
                "receivebyte_dataitems": {"measurement": {"firstbyte": 4}}
            }]
        }))
        .unwrap();
        let payload = [0x62, 0x12, 0x34, 0, 100];
        for (lengths, expected) in [(json!({"1234": 5}), Some(42.0)), (json!({}), None)] {
            let mut ddt = profile("ddt");
            ddt["sha256"] = json!(sha256_hex(&document));
            ddt["format"] = json!("ddt");
            ddt["response_bytes"] = lengths;
            let registry = registry(vec![ddt]).unwrap();
            let profile = registry.find(&evidence()).unwrap();
            let reads = profile.definitions(&document, &evidence()).ok().unwrap();
            let response = CanId::Standard(0x708);
            let values = reads.decode(0x1234, response, &payload).unwrap();
            assert_eq!(values.ok().and_then(|values| values[0].value), expected);
            assert!(reads.decode(0x9999, response, &payload).is_none());
        }
    }

    #[test]
    fn invalid_profile_ids_are_not_echoed() {
        for id in [
            "x".repeat(MAX_TEXT_BYTES + 1),
            "bad\n\u{001b}[31m".to_owned(),
        ] {
            let error = registry(vec![profile(&id)]).unwrap_err();
            assert_eq!(error, RegistryError::InvalidProfileId);
        }
    }

    #[test]
    fn definitions_need_a_complete_vin() {
        let registry = registry(vec![profile("a")]).unwrap();
        let profile = registry.find(&evidence()).unwrap();
        for vin in ["TST", "", "TSTZZZAB1CD00000Q"] {
            let mut invalid = evidence();
            invalid.vin = vin;
            assert_eq!(
                profile.definitions(&signalset(), &invalid).err(),
                Some(RegistryError::IncompleteEvidence)
            );
        }
    }

    #[test]
    fn declared_vin_year_selects_one_cycle_inside_the_range() {
        let mut european = profile("a");
        european["vins"] = json!([{
            "patterns": ["TSTZZZAB?????????"], "year_from_vin": true,
            "model_years": {"from": 2010, "to": 2020}
        }]);
        for (vin, expected) in [
            ("TSTZZZAB1CD000001", Ok("a".to_owned())),
            ("TSTZZZAB1MD000001", Err(RegistryError::NotFound)),
            ("TSTZZZAB10D000001", Err(RegistryError::IncompleteEvidence)),
        ] {
            let mut evidence = evidence();
            evidence.vin = vin;
            assert_eq!(find(vec![european.clone()], evidence), expected, "{vin}");
        }
        let mut unbounded = profile("b");
        unbounded["vins"] = json!([{
            "patterns": ["TSTZZZAB?????????"], "year_from_vin": true,
            "model_years": {"from": 2010}
        }]);
        assert!(registry(vec![unbounded]).is_err());
    }

    #[test]
    fn overlapping_profiles_are_ambiguous() {
        assert_eq!(
            find(vec![profile("a"), profile("b")], evidence()),
            Err(RegistryError::Ambiguous)
        );
    }

    #[test]
    fn incomplete_or_brand_wide_profiles_are_rejected() {
        for (key, value) in [
            ("license", json!("")),
            ("sha256", json!("00")),
            ("vins", json!([{"patterns": ["TST??????????????"]}])),
            ("vins", json!([{"patterns": ["TSTZZZ???????????"]}])),
            ("vins", json!([])),
            ("response_bytes", json!({"123": 5})),
            ("format", json!({"odx": {"layer": " "}})),
            ("ecus", json!([{"request": "7000", "software": ["*"]}])),
            ("ecus", json!([{"request": "700", "software": []}])),
            ("ecus", json!([{"request": "700", "software": ["*", "1"]}])),
            (
                "ecus",
                json!([
                    {"request": "700", "software": ["*"]},
                    {"request": "700", "software": ["1"]}
                ]),
            ),
        ] {
            let mut invalid = profile("a");
            invalid[key] = value;
            assert_eq!(
                registry(vec![invalid]).unwrap_err(),
                RegistryError::InvalidProfile("a".into()),
                "{key}"
            );
        }
        assert!(registry(vec![profile("a"), profile("a")]).is_err());
    }
}
