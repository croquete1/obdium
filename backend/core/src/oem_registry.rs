//! Offline registry that matches verified vehicle and ECU identity to one
//! read definition file. A match is never permission to contact an ECU.

use crate::isotp::CanId;
use crate::ddt_field::Measurement;
use crate::obdb_import::{
    select_reads, EcuAddress, ObdbError, ObdbMeasurement, ObdbRead, ObdbSelection, YearFilter,
};
use crate::odx_import::{pdx_documents, OdxDocument, OdxError, OdxSelection};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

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
    #[error("Invalid registry profile: {0}")]
    InvalidProfile(String),
    #[error("No profile matches this vehicle and ECU")]
    NotFound,
    #[error("Model year or ECU software version is missing for an exact match")]
    IncompleteEvidence,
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
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRegistry {
    version: u8,
    profiles: Vec<RawProfile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawProfile {
    id: String,
    source: String,
    revision: String,
    license: String,
    sha256: String,
    vins: Vec<String>,
    #[serde(default)]
    model_years: Option<YearFilter>,
    /// Diagnostic layer name. Present only for ODX and PDX files.
    #[serde(default)]
    odx_layer: Option<String>,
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
    /// Empty means every software version of this ECU.
    #[serde(default)]
    software: Vec<String>,
}

#[derive(Debug)]
struct EcuRule {
    request: EcuAddress,
    response: Option<CanId>,
    software: Vec<String>,
}

#[derive(Debug)]
pub struct OemProfile {
    pub id: String,
    pub source: String,
    pub revision: String,
    pub license: String,
    sha256: String,
    vins: Vec<String>,
    model_years: Option<YearFilter>,
    odx_layer: Option<String>,
    ecus: Vec<EcuRule>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OemValue {
    pub name: String,
    pub unit: String,
    /// `None` when the source defines the reported value as "no value".
    pub value: Option<f64>,
}

/// Reads for one ECU from any supported definition format.
#[derive(Debug)]
pub enum OemReads {
    Obdb(ObdbSelection),
    Odx(OdxSelection),
}

impl OemReads {
    /// `None` means the definition has no read for this data identifier.
    pub fn decode(
        &self,
        did: u16,
        response: CanId,
        payload: &[u8],
    ) -> Option<Result<Vec<OemValue>, RegistryError>> {
        match self {
            Self::Obdb(selection) => {
                if let Some(read) = selection.reads.iter().find(|read| read.did == did) {
                    return Some(decode_obdb(read, response, payload));
                }
                selection.rejected.iter().find(|(id, _)| *id == did)?;
                Some(Err(RegistryError::Definition(ObdbError::Unsupported)))
            }
            Self::Odx(selection) => {
                let mut reads = selection.reads.iter().filter(|read| read.did == did);
                let read = reads.next()?;
                if reads.next().is_some() {
                    return Some(Err(RegistryError::Ambiguous));
                }
                let values = read.decode(payload).map(|values| {
                    let value = |value: Measurement<'_>| OemValue {
                        name: value.name.to_owned(),
                        unit: value.unit.to_owned(),
                        value: Some(value.value),
                    };
                    values.into_iter().map(value).collect()
                });
                Some(values.map_err(RegistryError::Odx))
            }
        }
    }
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
            || !self.vins.iter().all(|pattern| valid_vin_pattern(pattern))
            || !(1..=MAX_ITEMS).contains(&self.ecus.len())
            || !self.odx_layer.as_deref().is_none_or(valid_text)
        {
            return None;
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
                || ecu.software.len() > MAX_ITEMS
                || !ecu.software.iter().all(|version| valid_text(version))
            {
                return None;
            }
            ecus.push(EcuRule {
                request,
                response,
                software: ecu.software,
            });
        }
        Some(OemProfile {
            id: self.id,
            source: self.source,
            revision: self.revision,
            license: self.license,
            sha256: hash,
            vins: self.vins,
            model_years: self.model_years,
            odx_layer: self.odx_layer,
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
        if !self.vins.iter().any(|vin| vin_matches(vin, evidence.vin)) {
            return Some(false);
        }
        let year = match &self.model_years {
            None => Some(true),
            Some(years) => evidence.model_year.map(|year| years.contains(year)),
        };
        let software = if rule.software.is_empty() {
            Some(true)
        } else {
            evidence
                .software
                .map(|found| rule.software.iter().any(|version| version == found))
        };
        match (year, software) {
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
        if self.matches(evidence) != Some(true) {
            return Err(RegistryError::NotFound);
        }
        if sha256_hex(file) != self.sha256 {
            return Err(RegistryError::IntegrityMismatch);
        }
        let Some(layer) = &self.odx_layer else {
            let selection = select_reads(file, evidence.ecu, evidence.model_year)?;
            return Ok(OemReads::Obdb(selection));
        };
        let documents = if file.starts_with(b"PK") {
            pdx_documents(file)?
        } else {
            let xml = std::str::from_utf8(file).map_err(|_| OdxError::InvalidXml)?;
            vec![(String::new(), xml.to_owned())]
        };
        let mut found = None;
        for (_, xml) in &documents {
            let document = OdxDocument::parse(xml)?;
            if document.layer_names().contains(layer)
                && found.replace(document.reads(layer)?).is_some()
            {
                return Err(RegistryError::Ambiguous);
            }
        }
        found
            .map(OemReads::Odx)
            .ok_or(RegistryError::Odx(OdxError::LayerNotFound))
    }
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
        if evidence.vin.len() != 17 || !evidence.vin.bytes().all(is_vin_byte) {
            return Err(RegistryError::IncompleteEvidence);
        }
        let mut found = None;
        let mut undecided = false;
        for profile in &self.profiles {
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
            let profile = match self.find(&evidence) {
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
            "sha256": sha256_hex(&signalset()), "vins": ["TSTZZZAB?????????"], "ecus": [{"request": "700"}]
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
        let reads = profile.definitions(&signalset(), &evidence()).unwrap();
        let OemReads::Obdb(selection) = reads else {
            panic!("expected OBDb reads");
        };
        assert_eq!(selection.reads.len(), 1);
        assert_eq!(selection.reads[0].did, 0x1234);
        let mut changed = signalset();
        changed.push(b' ');
        assert_eq!(
            profile.definitions(&changed, &evidence()).unwrap_err(),
            RegistryError::IntegrityMismatch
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
        restricted["model_years"] = json!({"from": 2018, "to": 2020});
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
    fn response_identifier_selects_the_ecu() {
        let mut explicit = profile("a");
        explicit["ecus"][0]["response"] = json!("77A");
        let mut legislated = profile("b");
        legislated["ecus"] = json!([{"request": "18DA10F1"}]);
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
        let document = crate::odx_import::SYNTHETIC_DOCUMENT;
        let mut odx = profile("odx");
        odx["sha256"] = json!(sha256_hex(document.as_bytes()));
        odx["odx_layer"] = json!("Synthetic");
        let registry = registry(vec![odx]).unwrap();
        let profile = registry.find(&evidence()).unwrap();
        let reads = profile
            .definitions(document.as_bytes(), &evidence())
            .unwrap();
        let response = CanId::Standard(0x708);
        let payload = [0x62, 0x12, 0x34, 0x02, 0x58];
        let values = reads.decode(0x1234, response, &payload).unwrap().unwrap();
        assert_eq!(values[0].value, Some(20.0));
        assert!(reads.decode(0x9999, response, &payload).is_none());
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
            ("vins", json!(["TST??????????????"])),
            ("vins", json!(["TSTZZZ???????????"])),
            ("vins", json!([])),
            ("ecus", json!([{"request": "7000"}])),
            ("ecus", json!([{"request": "700"}, {"request": "700"}])),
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
