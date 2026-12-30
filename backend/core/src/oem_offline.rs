//! Automatic OEM profile selection and decoding over recorded replies.
//! This module has no transport: it cannot contact an ECU.

use crate::isotp::{parse_elm_classic_can_reply, CanId, CanReply};
use crate::oem_registry::{OemRegistry, OemValue, RegistryError};
use crate::pid_support::EcuSource;
use crate::response::is_explicit_no_data;
use crate::sha256::sha256_hex;
use crate::vin_transaction::decode_elm_vin_transaction;
use std::collections::{BTreeMap, BTreeSet};

/// ISO 14229-1 vehicleManufacturerECUSoftwareVersionNumber.
const SOFTWARE_DID: u16 = 0xf189;

/// References to OBDb definitions. Their content is not distributed: the user
/// supplies the files. Built by `scripts/build_oem_registry.mjs`.
pub const BUILT_IN_REGISTRY: &[u8] = include_bytes!("../data/oem-registry.json");

/// A registry and its definition files, indexed by their content hash.
pub struct OemPackage {
    registry: OemRegistry,
    registry_hash: String,
    definitions: BTreeMap<String, Vec<u8>>,
}

#[derive(Debug, Clone, Copy)]
pub struct RecordedReply<'a> {
    pub request: &'a str,
    pub response: &'a str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum OfflineError {
    #[error("The recording has no valid VIN reply")]
    NoVin,
    #[error("The recording has replies with different VINs")]
    ConflictingVin,
}

#[derive(Debug, PartialEq)]
pub struct OemReading {
    pub did: u16,
    /// False when the definition only bounds the response length from below.
    pub length_verified: bool,
    pub result: Result<Vec<OemValue>, RegistryError>,
}

#[derive(Debug, PartialEq)]
pub struct EcuReport {
    pub source: EcuSource,
    /// The selected profile, or the reason why none was selected.
    pub profile: Result<String, RegistryError>,
    pub readings: Vec<OemReading>,
}

#[derive(Debug, PartialEq)]
pub struct OfflineReport {
    pub ecus: Vec<EcuReport>,
    /// Recorded replies that are not complete classic CAN messages.
    pub unreadable: usize,
}

#[derive(Default)]
struct EcuEvidence {
    /// Latest recorded payload for each data identifier.
    payloads: BTreeMap<u16, Vec<u8>>,
    software: SoftwareEvidence,
}

/// Keep one version at most. A later valid reply cannot erase a failure.
#[derive(Default)]
struct SoftwareEvidence {
    version: Option<String>,
    conflicting: bool,
    invalid: bool,
    negative_response: bool,
}

impl SoftwareEvidence {
    fn observe(&mut self, payload: &[u8]) {
        if matches!(payload, [0x7f, 0x22, _]) {
            self.negative_response = true;
        } else if let Some(version) = software_version(payload) {
            match &self.version {
                None => self.version = Some(version),
                Some(first) => self.conflicting |= first != &version,
            }
        } else {
            self.invalid = true;
        }
    }

    fn validated(&self) -> Result<Option<&str>, RegistryError> {
        if self.invalid {
            return Err(RegistryError::InvalidSoftware);
        }
        if self.conflicting {
            return Err(RegistryError::ConflictingSoftware);
        }
        if self.negative_response {
            return Err(RegistryError::SoftwareNegativeResponse);
        }
        Ok(self.version.as_deref())
    }
}

fn request_key(request: &str) -> String {
    request
        .chars()
        .filter(|character| !character.is_whitespace())
        .map(|character| character.to_ascii_uppercase())
        .collect()
}

fn requested_did(key: &str) -> Option<u16> {
    let did = key.strip_prefix("22")?;
    (did.len() == 4 && did.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .then(|| u16::from_str_radix(did, 16).ok())?
}

fn source(reply: &CanReply) -> EcuSource {
    match reply.ecu {
        CanId::Standard(id) => EcuSource::Can11(id),
        CanId::Extended(id) => EcuSource::Can29(id),
    }
}

fn response_id(source: EcuSource) -> Result<CanId, RegistryError> {
    match source {
        EcuSource::Can11(id) => Ok(CanId::Standard(id)),
        EcuSource::Can29(id) => Ok(CanId::Extended(id)),
        EcuSource::Legacy(_) => Err(RegistryError::NotFound),
    }
}

fn software_version(payload: &[u8]) -> Option<String> {
    let text = payload.strip_prefix(&[0x62, 0xf1, 0x89])?;
    let text = std::str::from_utf8(text).ok()?;
    let text = text.trim_matches(|character| matches!(character, ' ' | '\0'));
    (!text.is_empty() && !text.chars().any(char::is_control)).then(|| text.to_owned())
}

/// Check digit of position 9. Exported vehicles may use another value there.
fn check_digit_matches(vin: &[u8]) -> bool {
    const WEIGHTS: [u32; 17] = [8, 7, 6, 5, 4, 3, 2, 10, 0, 9, 8, 7, 6, 5, 4, 3, 2];
    let value = |byte: u8| match byte {
        b'0'..=b'9' => u32::from(byte - b'0'),
        b'A'..=b'H' => u32::from(byte - b'A') + 1,
        b'J'..=b'R' => u32::from(byte - b'J') + 1,
        _ => u32::from(byte.saturating_sub(b'S')) + 2,
    };
    let sum: u32 = vin
        .iter()
        .zip(WEIGHTS)
        .map(|(byte, w)| value(*byte) * w)
        .sum();
    let expected = match sum % 11 {
        10 => u32::from(b'X'),
        digit => u32::from(b'0') + digit,
    };
    vin.len() == 17 && u32::from(vin[8]) == expected
}

/// Position 10 is a regulated model year only for North American VINs, where
/// position 7 separates the two 30-year cycles of light vehicles. The check
/// digit shows that the VIN follows those rules.
fn model_year(vin: &str) -> Option<u16> {
    const CODES: &[u8] = b"ABCDEFGHJKLMNPRSTVWXY123456789";
    let bytes = vin.as_bytes();
    let north_american = match bytes {
        [b'1'..=b'5', ..] => true,
        // 7A to 7E belong to New Zealand, the rest to the United States.
        [b'7', second, ..] => !matches!(second, b'A'..=b'E'),
        _ => false,
    };
    if !north_american || !check_digit_matches(bytes) {
        return None;
    }
    let code = bytes.get(9)?;
    let offset = CODES.iter().position(|candidate| candidate == code)?;
    let cycle = if bytes[6].is_ascii_alphabetic() {
        2010
    } else {
        1980
    };
    Some(cycle + u16::try_from(offset).ok()?)
}

impl OemPackage {
    pub fn new(registry: &[u8], definitions: Vec<Vec<u8>>) -> Result<Self, RegistryError> {
        Ok(Self {
            registry: OemRegistry::from_json(registry)?,
            registry_hash: sha256_hex(registry),
            definitions: definitions
                .into_iter()
                .map(|bytes| (sha256_hex(&bytes), bytes))
                .collect(),
        })
    }

    /// SHA-256 of the registry this package was built from.
    pub fn registry_hash(&self) -> &str {
        &self.registry_hash
    }

    /// Select the profile of one ECU from session evidence. Selecting a profile
    /// is never permission to send its requests.
    pub fn select(
        &self,
        vin: &str,
        source: EcuSource,
        software: Option<&str>,
    ) -> Result<&str, RegistryError> {
        let response = response_id(source)?;
        let (profile, _) =
            self.registry
                .find_responder(vin, model_year(vin), response, software)?;
        Ok(&profile.id)
    }

    /// Identify the vehicle and each ECU from the recording, select one exact
    /// profile per ECU and decode the replies that this profile defines.
    pub fn evaluate(&self, recording: &[RecordedReply<'_>]) -> Result<OfflineReport, OfflineError> {
        let mut vins = BTreeSet::new();
        let mut ecus: BTreeMap<EcuSource, EcuEvidence> = BTreeMap::new();
        let mut unreadable = 0;
        for entry in recording {
            let key = request_key(entry.request);
            let did = requested_did(&key);
            if (did.is_none() && key != "0902")
                || entry.response.trim().is_empty()
                || is_explicit_no_data(entry.response)
            {
                continue;
            }
            let Ok(replies) = parse_elm_classic_can_reply(entry.response) else {
                unreadable += 1;
                continue;
            };
            let Some(did) = did else {
                let sources: Vec<_> = replies.iter().map(source).collect();
                match decode_elm_vin_transaction(entry.response, &sources) {
                    Ok(read) => vins.extend(
                        read.replies()
                            .iter()
                            .map(|reply| reply.vin().as_str().to_owned()),
                    ),
                    Err(_) => unreadable += 1,
                }
                continue;
            };
            for reply in replies {
                let ecu = ecus.entry(source(&reply)).or_default();
                if did == SOFTWARE_DID {
                    ecu.software.observe(&reply.payload);
                } else {
                    ecu.payloads.insert(did, reply.payload);
                }
            }
        }
        let vin = match vins.len() {
            0 => return Err(OfflineError::NoVin),
            1 => vins.pop_first().ok_or(OfflineError::NoVin)?,
            _ => return Err(OfflineError::ConflictingVin),
        };
        let ecus = ecus
            .iter()
            .map(|(source, evidence)| self.report(&vin, *source, evidence))
            .collect();
        Ok(OfflineReport { ecus, unreadable })
    }

    fn report(&self, vin: &str, source: EcuSource, evidence: &EcuEvidence) -> EcuReport {
        match self.readings(vin, source, evidence) {
            Ok((profile, readings)) => EcuReport {
                source,
                profile: Ok(profile),
                readings,
            },
            Err(error) => EcuReport {
                source,
                profile: Err(error),
                readings: Vec::new(),
            },
        }
    }

    fn readings(
        &self,
        vin: &str,
        source: EcuSource,
        evidence: &EcuEvidence,
    ) -> Result<(String, Vec<OemReading>), RegistryError> {
        let response = response_id(source)?;
        let software = evidence.software.validated()?;
        let (profile, found) =
            self.registry
                .find_responder(vin, model_year(vin), response, software)?;
        let definition = self
            .definitions
            .get(profile.definition_hash())
            .ok_or(RegistryError::DefinitionMissing)?;
        let reads = profile.definitions(definition, &found)?;
        let readings = evidence
            .payloads
            .iter()
            .filter_map(|(did, payload)| {
                let result = reads.decode(*did, response, payload)?;
                Some(OemReading {
                    did: *did,
                    length_verified: reads.length_verified(*did),
                    result,
                })
            })
            .collect();
        Ok((profile.id.clone(), readings))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::obdb_import::ObdbError;
    use serde_json::{json, Value};

    /// "TSTZZZAB1CD000001", split as ISO-TP frames from one ECU.
    const VIN_REPLY: &str = "7E8 10 14 49 02 01 54 53 54\r\
        7E8 21 5A 5A 5A 41 42 31 43\r7E8 22 44 30 30 30 30 30 31";

    fn signalset() -> Vec<u8> {
        let catalog = json!({"commands": [{
            "hdr": "7E0", "rax": "7E8", "cmd": {"22": "1234"}, "freq": 1,
            "signals": [{"id": "SYNTHETIC", "name": "Synthetic",
                "fmt": {"len": 8, "max": 255, "unit": "scalar"}}]
        }]});
        serde_json::to_vec(&catalog).unwrap()
    }

    fn profile(id: &str, software: &str) -> Value {
        json!({
            "id": id, "source": "synthetic", "revision": "1", "license": "GPL-3.0",
            "sha256": sha256_hex(&signalset()), "vins": [{"patterns": ["TSTZZZAB?????????"]}],
            "ecus": [{"request": "7E0", "software": [software]}]
        })
    }

    fn package(definitions: Vec<Vec<u8>>) -> OemPackage {
        let profiles = [profile("old", "0100"), profile("new", "0200")];
        let registry = json!({"version": 1, "profiles": profiles});
        OemPackage::new(&serde_json::to_vec(&registry).unwrap(), definitions).unwrap()
    }

    fn evaluate(
        package: &OemPackage,
        entries: &[(&str, &str)],
    ) -> Result<OfflineReport, OfflineError> {
        let recording: Vec<_> = entries
            .iter()
            .map(|(request, response)| RecordedReply { request, response })
            .collect();
        package.evaluate(&recording)
    }

    const NEW_SOFTWARE: (&str, &str) = ("22F189", "7E8 07 62 F1 89 30 32 30 30");

    #[test]
    fn recording_selects_the_software_profile_and_decodes_zero() {
        let report = evaluate(
            &package(vec![signalset()]),
            &[
                ("0902", VIN_REPLY),
                NEW_SOFTWARE,
                ("22 1234", "7E8 04 62 12 34 00"),
                ("229999", "7E8 04 62 99 99 01"),
                ("221234", "NO DATA"),
            ],
        )
        .unwrap();
        assert_eq!(report.unreadable, 0);
        let source = EcuSource::Can11(0x7e8);
        let package = package(Vec::new());
        let select = |software| package.select("TSTZZZAB1CD000001", source, software);
        assert_eq!(select(Some("0100")), Ok("old"));
        assert_eq!(select(None), Err(RegistryError::IncompleteEvidence));
        let [ecu] = &report.ecus[..] else {
            panic!("expected one ECU");
        };
        assert_eq!(ecu.source, EcuSource::Can11(0x7e8));
        assert_eq!(ecu.profile, Ok("new".to_owned()));
        assert_eq!(ecu.readings.len(), 1);
        assert_eq!(ecu.readings[0].did, 0x1234);
        let values = ecu.readings[0].result.as_ref().unwrap();
        assert_eq!(values[0].name, "Synthetic");
        assert_eq!(values[0].value, Some(0.0));
    }

    #[test]
    fn missing_or_conflicting_software_selects_nothing() {
        let package = package(vec![signalset()]);
        let reading = ("221234", "7E8 04 62 12 34 05");
        let old = ("22F189", "7E8 07 62 F1 89 30 31 30 30");
        for (entries, reason) in [
            (
                vec![("0902", VIN_REPLY), reading],
                RegistryError::IncompleteEvidence,
            ),
            (
                vec![("0902", VIN_REPLY), old, NEW_SOFTWARE, reading],
                RegistryError::ConflictingSoftware,
            ),
            (
                vec![
                    ("0902", VIN_REPLY),
                    NEW_SOFTWARE,
                    ("22F189", "7E8 03 7F 22 31"),
                    reading,
                ],
                RegistryError::SoftwareNegativeResponse,
            ),
            (
                vec![("0902", VIN_REPLY), ("22F189", "7E8 03 7F 22 78"), reading],
                RegistryError::SoftwareNegativeResponse,
            ),
        ] {
            let report = evaluate(&package, &entries).unwrap();
            assert_eq!(report.ecus[0].profile, Err(reason));
            assert!(report.ecus[0].readings.is_empty());
        }
    }

    #[test]
    fn malformed_version_cannot_be_hidden_by_a_matching_version() {
        let package = package(vec![signalset()]);
        let bad = ("22F189", "7E8 04 62 F1 89 FF");
        let reading = ("221234", "7E8 04 62 12 34 00");
        for pair in [[NEW_SOFTWARE, bad], [bad, NEW_SOFTWARE]] {
            let report =
                evaluate(&package, &[("0902", VIN_REPLY), pair[0], pair[1], reading]).unwrap();
            assert_eq!(report.ecus[0].profile, Err(RegistryError::InvalidSoftware));
            assert!(report.ecus[0].readings.is_empty());
        }
    }

    #[test]
    fn invalid_software_evidence_blocks_only_its_own_ecu_in_any_order() {
        let package = package(vec![signalset()]);
        let reading = ("221234", "7E8 04 62 12 34 00");
        for bad in [
            "7E9 04 62 F1 89 FF",
            "7E9 03 62 F1 89",
            "7E9 04 62 F1 88 30",
            "7E9 04 62 F1 89 01",
        ] {
            let valid = ("22F189", "7E9 07 62 F1 89 30 32 30 30");
            let invalid = ("22F189", bad);
            for pair in [[valid, invalid], [invalid, valid]] {
                let report = evaluate(
                    &package,
                    &[("0902", VIN_REPLY), NEW_SOFTWARE, reading, pair[0], pair[1]],
                )
                .unwrap();
                assert_eq!(report.ecus.len(), 2);
                assert_eq!(report.ecus[0].profile.as_deref(), Ok("new"));
                assert_eq!(report.ecus[0].readings.len(), 1);
                assert_eq!(report.ecus[1].source, EcuSource::Can11(0x7e9));
                assert_eq!(report.ecus[1].profile, Err(RegistryError::InvalidSoftware));
                assert!(report.ecus[1].readings.is_empty());
            }
        }
    }

    #[test]
    fn wildcard_profile_accepts_missing_but_not_conflicting_software_evidence() {
        let registry = json!({
            "version": 1,
            "profiles": [profile("any-version", "*")]
        });
        let package =
            OemPackage::new(&serde_json::to_vec(&registry).unwrap(), vec![signalset()]).unwrap();
        let reading = ("221234", "7E8 04 62 12 34 05");

        let duplicate = evaluate(
            &package,
            &[("0902", VIN_REPLY), NEW_SOFTWARE, NEW_SOFTWARE, reading],
        )
        .unwrap();
        assert_eq!(duplicate.ecus[0].profile.as_deref(), Ok("any-version"));
        let invalid = evaluate(
            &package,
            &[("0902", VIN_REPLY), ("22F189", "7E8 03 62 F1 89"), reading],
        )
        .unwrap();
        assert_eq!(invalid.ecus[0].profile, Err(RegistryError::InvalidSoftware));
        assert!(invalid.ecus[0].readings.is_empty());

        let without_version = evaluate(&package, &[("0902", VIN_REPLY), reading]).unwrap();
        assert_eq!(
            without_version.ecus[0].profile,
            Ok("any-version".to_owned())
        );

        let conflicting = evaluate(
            &package,
            &[
                ("0902", VIN_REPLY),
                ("22F189", "7E8 07 62 F1 89 30 31 30 30"),
                NEW_SOFTWARE,
                reading,
            ],
        )
        .unwrap();
        assert_eq!(
            conflicting.ecus[0].profile,
            Err(RegistryError::ConflictingSoftware)
        );
        assert!(conflicting.ecus[0].readings.is_empty());
    }

    #[test]
    fn unknown_ecu_and_absent_definition_are_reported_separately() {
        let entries = [
            ("0902", VIN_REPLY),
            NEW_SOFTWARE,
            ("221234", "7E8 04 62 12 34 05\r7E9 04 62 12 34 06"),
        ];
        let report = evaluate(&package(Vec::new()), &entries).unwrap();
        assert_eq!(
            report.ecus[0].profile,
            Err(RegistryError::DefinitionMissing)
        );
        assert_eq!(report.ecus[1].profile, Err(RegistryError::NotFound));
    }

    #[test]
    fn negative_reply_is_an_error_not_a_value() {
        let report = evaluate(
            &package(vec![signalset()]),
            &[
                ("0902", VIN_REPLY),
                NEW_SOFTWARE,
                ("221234", "7E8 03 7F 22 31"),
            ],
        )
        .unwrap();
        assert!(matches!(
            report.ecus[0].readings[0].result,
            Err(RegistryError::Definition(ObdbError::Profile(_)))
        ));
    }

    #[test]
    fn vehicle_identity_must_be_present_and_unique() {
        let package = package(vec![signalset()]);
        let other = VIN_REPLY.replace("30 31", "30 32");
        assert_eq!(
            evaluate(&package, &[("0902", "7E8 10 14 49")]),
            Err(OfflineError::NoVin)
        );
        assert_eq!(
            evaluate(&package, &[("0902", VIN_REPLY), ("0902", other.as_str())]),
            Err(OfflineError::ConflictingVin)
        );
    }

    #[test]
    fn model_year_is_only_read_from_north_american_vins() {
        assert_eq!(model_year("TSTZZZAB1CD000001"), None);
        assert_eq!(model_year("7YAK14A19S0000000"), Some(2025));
        assert_eq!(model_year("1TSTST1B3YD000001"), Some(2000));
        assert_eq!(model_year("1TSTSTAB2CD000001"), Some(2012));
        assert_eq!(model_year("1TSTSTAB0CD000001"), None);
    }
}
