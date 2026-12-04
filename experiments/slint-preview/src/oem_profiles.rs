//! Applies a user-selected folder of OEM profiles to an imported recording.
//! Offline only: nothing here can reach the native session or an adapter.

use crate::diagnostic_view::source_text;
use crate::recording::RecordingEntry;
use crate::{OemRow, OemRowKind, OemStatus};
use obdium::oem_offline::{
    OemPackage, OfflineError, OfflineReport, RecordedReply, BUILT_IN_REGISTRY,
};
use obdium::oem_registry::{OemValue, RegistryError};
use obdium::pid_support::EcuSource;
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

const REGISTRY_FILE: &str = "registry.json";
const MAX_FILES: usize = 256;
const MAX_FOLDER_BYTES: u64 = 64 * 1024 * 1024;
const MAX_ROWS: usize = 1000;

pub(crate) fn evaluate(
    package: &OemPackage,
    recording: &[RecordingEntry],
) -> Result<OfflineReport, OemStatus> {
    let replies: Vec<_> = recording
        .iter()
        .map(|entry| RecordedReply {
            request: &entry.request,
            response: &entry.response,
        })
        .collect();
    package.evaluate(&replies).map_err(|error| match error {
        OfflineError::NoVin => OemStatus::NoVin,
        OfflineError::ConflictingVin => OemStatus::ConflictingVin,
    })
}

pub(crate) fn load(folder: &Path) -> Result<OemPackage, OemStatus> {
    let mut budget = MAX_FOLDER_BYTES;
    let path = folder.join(REGISTRY_FILE);
    let registry = match path.try_exists() {
        Ok(true) => read_bounded(&path, &mut budget)?,
        Ok(false) => BUILT_IN_REGISTRY.to_vec(),
        Err(_) => return Err(OemStatus::FolderUnreadable),
    };
    let mut definitions = Vec::new();
    for entry in fs::read_dir(folder).map_err(|_| OemStatus::FolderUnreadable)? {
        let entry = entry.map_err(|_| OemStatus::FolderUnreadable)?;
        let is_file = entry.file_type().is_ok_and(|kind| kind.is_file());
        if !is_file || entry.file_name() == REGISTRY_FILE {
            continue;
        }
        if definitions.len() == MAX_FILES {
            return Err(OemStatus::FolderUnreadable);
        }
        definitions.push(read_bounded(&entry.path(), &mut budget)?);
    }
    OemPackage::new(&registry, definitions).map_err(|_| OemStatus::RegistryInvalid)
}

fn read_bounded(path: &Path, budget: &mut u64) -> Result<Vec<u8>, OemStatus> {
    let file = File::open(path).map_err(|_| OemStatus::FolderUnreadable)?;
    let mut contents = Vec::new();
    file.take(*budget + 1)
        .read_to_end(&mut contents)
        .map_err(|_| OemStatus::FolderUnreadable)?;
    *budget = budget
        .checked_sub(contents.len() as u64)
        .ok_or(OemStatus::FolderUnreadable)?;
    Ok(contents)
}

pub(crate) fn row(kind: OemRowKind, label: &str, value: &str) -> OemRow {
    OemRow {
        kind,
        label: label.into(),
        value: value.into(),
    }
}

fn value_row(value: &OemValue, length_verified: bool) -> OemRow {
    match value.value {
        Some(number) => {
            let text = format!("{number} {}", value.unit);
            let kind = if length_verified {
                OemRowKind::Value
            } else {
                OemRowKind::UnverifiedValue
            };
            row(kind, &value.name, &text)
        }
        None => row(OemRowKind::NoValue, &value.name, ""),
    }
}

pub(crate) fn profile_row(source: EcuSource, profile: Result<&str, &RegistryError>) -> OemRow {
    let (kind, profile) = match profile {
        Ok(profile) => (OemRowKind::Selected, profile),
        Err(RegistryError::NotFound) => (OemRowKind::NotFound, ""),
        Err(RegistryError::IncompleteEvidence) => (OemRowKind::IncompleteEvidence, ""),
        Err(RegistryError::Ambiguous) => (OemRowKind::Ambiguous, ""),
        Err(_) => (OemRowKind::DefinitionUnavailable, ""),
    };
    row(kind, &source_text(source), profile)
}

pub(crate) fn rows(report: &OfflineReport) -> Vec<OemRow> {
    let mut rows = Vec::new();
    for ecu in &report.ecus {
        let profile = ecu.profile.as_ref().map(String::as_str);
        rows.push(profile_row(ecu.source, profile));
        for reading in &ecu.readings {
            match &reading.result {
                Ok(values) => rows.extend(
                    values
                        .iter()
                        .map(|value| value_row(value, reading.length_verified)),
                ),
                Err(_) => {
                    let did = format!("DID {:04X}", reading.did);
                    rows.push(row(OemRowKind::NotDecoded, &did, ""));
                }
            }
        }
    }
    if report.unreadable > 0 {
        let count = report.unreadable.to_string();
        rows.push(row(OemRowKind::Unreadable, "", &count));
    }
    if rows.len() > MAX_ROWS {
        rows.truncate(MAX_ROWS);
        rows.push(row(OemRowKind::Truncated, "", ""));
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use obdium::oem_offline::{EcuReport, OemReading};

    #[test]
    fn rows_keep_zero_missing_and_failed_values_distinct() {
        let value = |name: &str, value| OemValue {
            name: name.to_owned(),
            unit: "V".to_owned(),
            value,
        };
        let report = OfflineReport {
            ecus: vec![
                EcuReport {
                    source: EcuSource::Can11(0x7e8),
                    profile: Ok("synthetic".to_owned()),
                    readings: vec![
                        OemReading {
                            did: 0x1234,
                            length_verified: true,
                            result: Ok(vec![value("Zero", Some(0.0)), value("Empty", None)]),
                        },
                        OemReading {
                            did: 0x5678,
                            length_verified: false,
                            result: Err(RegistryError::NotFound),
                        },
                    ],
                },
                EcuReport {
                    source: EcuSource::Can11(0x7e9),
                    profile: Err(RegistryError::IncompleteEvidence),
                    readings: Vec::new(),
                },
            ],
            unreadable: 0,
        };
        let rows = rows(&report);
        let kinds: Vec<_> = rows.iter().map(|row| row.kind).collect();
        assert_eq!(
            kinds,
            [
                OemRowKind::Selected,
                OemRowKind::Value,
                OemRowKind::NoValue,
                OemRowKind::NotDecoded,
                OemRowKind::IncompleteEvidence,
            ]
        );
        assert_eq!(rows[1].value.as_str(), "0 V");
    }

    #[test]
    fn folder_without_a_registry_is_unreadable() {
        let missing = Path::new("synthetic-missing-profile-folder");
        assert_eq!(load(missing).err(), Some(OemStatus::FolderUnreadable));
    }
}
