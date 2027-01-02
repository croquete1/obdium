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
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;
#[cfg(windows)]
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;

const REGISTRY_FILE: &str = "registry.json";
const MAX_FILES: usize = 256;
const MAX_FOLDER_ENTRIES: usize = MAX_FILES + 1;
const MAX_FOLDER_BYTES: u64 = 64 * 1024 * 1024;
const MAX_ROWS: usize = 1000;

#[cfg(windows)]
const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
#[cfg(windows)]
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0000_0400;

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
    let folder = fs::canonicalize(folder).map_err(|_| OemStatus::FolderUnreadable)?;
    if !folder
        .metadata()
        .map_err(|_| OemStatus::FolderUnreadable)?
        .is_dir()
    {
        return Err(OemStatus::FolderUnreadable);
    }

    let mut budget = MAX_FOLDER_BYTES;
    let path = folder.join(REGISTRY_FILE);
    let registry = match open_regular_file(&path) {
        Ok(file) => read_bounded(file, &mut budget)?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => BUILT_IN_REGISTRY.to_vec(),
        Err(_) => return Err(OemStatus::FolderUnreadable),
    };
    let mut definitions = Vec::new();
    let mut entries_seen = 0;
    for entry in fs::read_dir(&folder).map_err(|_| OemStatus::FolderUnreadable)? {
        let entry = entry.map_err(|_| OemStatus::FolderUnreadable)?;
        entries_seen += 1;
        if entries_seen > MAX_FOLDER_ENTRIES {
            return Err(OemStatus::FolderUnreadable);
        }
        let name = entry.file_name();
        let kind = entry.file_type().map_err(|_| OemStatus::FolderUnreadable)?;
        if kind.is_symlink() {
            return Err(OemStatus::FolderUnreadable);
        }
        if name == REGISTRY_FILE || !kind.is_file() {
            continue;
        }
        if definitions.len() == MAX_FILES {
            return Err(OemStatus::FolderUnreadable);
        }
        let file = open_regular_file(&entry.path()).map_err(|_| OemStatus::FolderUnreadable)?;
        definitions.push(read_bounded(file, &mut budget)?);
    }
    OemPackage::new(&registry, definitions).map_err(|_| OemStatus::RegistryInvalid)
}

pub(crate) fn open_regular_file(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC);
    #[cfg(windows)]
    options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);

    let file = options.open(path)?;
    let metadata = file.metadata()?;
    let is_reparse_point = {
        #[cfg(windows)]
        {
            metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        }
        #[cfg(not(windows))]
        {
            false
        }
    };
    if !metadata.is_file() || is_reparse_point {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "profile entries must be regular files without reparse points",
        ));
    }
    Ok(file)
}

fn read_bounded(file: File, budget: &mut u64) -> Result<Vec<u8>, OemStatus> {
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
        unit: Default::default(),
        payload: Default::default(),
    }
}

pub(crate) fn measurement_row(kind: OemRowKind, label: &str, value: &str, unit: &str) -> OemRow {
    OemRow {
        unit: unit.into(),
        ..row(kind, label, value)
    }
}

fn value_row(value: &OemValue, length_verified: bool) -> OemRow {
    match value.value {
        Some(number) => {
            let kind = if length_verified {
                OemRowKind::Value
            } else {
                OemRowKind::UnverifiedValue
            };
            measurement_row(kind, &value.name, &number.to_string(), &value.unit)
        }
        None => row(OemRowKind::NoValue, &value.name, ""),
    }
}

pub(crate) fn profile_row(source: EcuSource, profile: Result<&str, &RegistryError>) -> OemRow {
    let (kind, profile) = match profile {
        Ok(profile) => (OemRowKind::Selected, profile),
        Err(RegistryError::NotFound) => (OemRowKind::NotFound, ""),
        Err(RegistryError::IncompleteEvidence) => (OemRowKind::IncompleteEvidence, ""),
        Err(RegistryError::InvalidSoftware) => (OemRowKind::InvalidSoftware, ""),
        Err(RegistryError::ConflictingSoftware) => (OemRowKind::ConflictingSoftware, ""),
        Err(RegistryError::SoftwareNegativeResponse) => (OemRowKind::SoftwareNegativeResponse, ""),
        Err(RegistryError::Ambiguous) => (OemRowKind::Ambiguous, ""),
        Err(_) => (OemRowKind::DefinitionUnavailable, ""),
    };
    row(kind, &source_text(source), profile)
}

// Only profile rows start a source group. A measurement label may itself
// look like an ECU identifier and must never establish attribution.
pub(crate) fn starts_group(row: &OemRow) -> bool {
    matches!(
        row.kind,
        OemRowKind::Selected
            | OemRowKind::NotFound
            | OemRowKind::IncompleteEvidence
            | OemRowKind::InvalidSoftware
            | OemRowKind::ConflictingSoftware
            | OemRowKind::SoftwareNegativeResponse
            | OemRowKind::Ambiguous
            | OemRowKind::DefinitionUnavailable
    )
}

pub(crate) fn search(rows: slint::ModelRc<OemRow>, query: slint::SharedString) -> crate::OemSearch {
    use slint::Model;
    let query = query.trim();
    let mut total = 0;
    let mut matches = 0;
    // Keep headings and report diagnostics independent of the measurement filter.
    let mut visible = Vec::new();
    let needle = (query.len() <= 256).then(|| crate::search_label(query));
    for row in rows.iter() {
        if matches!(
            row.kind,
            OemRowKind::Value
                | OemRowKind::UnverifiedValue
                | OemRowKind::NoValue
                | OemRowKind::NotDecoded
        ) {
            total += 1;
            if !query.is_empty()
                && !needle.as_ref().is_some_and(|term| {
                    crate::search_label(&row.label).contains(term)
                        || crate::search_label(&row.unit).contains(term)
                })
            {
                continue;
            }
            matches += 1;
        }
        if !query.is_empty() {
            visible.push(row);
        }
    }
    crate::OemSearch {
        rows: if query.is_empty() {
            rows
        } else {
            slint::ModelRc::new(slint::VecModel::from(visible))
        },
        total,
        matches,
    }
}

pub(crate) fn review(
    rows: impl Iterator<Item = OemRow>,
    source: Option<&str>,
    attention: bool,
) -> Vec<OemRow> {
    let mut selected = true;
    rows.filter(|row| {
        if starts_group(row) {
            selected = row.label.is_empty() || source.is_none_or(|key| row.label == key);
        }
        // Unreadable records and truncation describe the entire report.
        matches!(row.kind, OemRowKind::Unreadable | OemRowKind::Truncated)
            || (selected && !(attention && row.kind == OemRowKind::Value))
    })
    .collect()
}

pub(crate) fn rows(report: &OfflineReport) -> Vec<OemRow> {
    let mut rows = Vec::new();
    let mut truncated = false;
    'report: for ecu in &report.ecus {
        if push_row(&mut rows, &mut truncated, || {
            profile_row(ecu.source, ecu.profile.as_ref().map(String::as_str))
        }) {
            break 'report;
        }
        for reading in &ecu.readings {
            match &reading.result {
                Ok(values) => {
                    for value in values {
                        if push_row(&mut rows, &mut truncated, || {
                            value_row(value, reading.length_verified)
                        }) {
                            break 'report;
                        }
                    }
                }
                Err(_) => {
                    if push_row(&mut rows, &mut truncated, || {
                        let did = format!("DID {:04X}", reading.did);
                        row(OemRowKind::NotDecoded, &did, "")
                    }) {
                        break 'report;
                    }
                }
            }
        }
    }
    if report.unreadable > 0 {
        push_row(&mut rows, &mut truncated, || {
            let count = report.unreadable.to_string();
            row(OemRowKind::Unreadable, "", &count)
        });
    }
    if truncated {
        let marker = row(OemRowKind::Truncated, "", "");
        if rows.len() == MAX_ROWS {
            rows[MAX_ROWS - 1] = marker;
        } else {
            rows.push(marker);
        }
    }
    rows
}

fn push_row(rows: &mut Vec<OemRow>, truncated: &mut bool, build: impl FnOnce() -> OemRow) -> bool {
    if rows.len() < MAX_ROWS {
        rows.push(build());
        false
    } else {
        *truncated = true;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use obdium::oem_offline::{EcuReport, OemReading};
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_TEMPORARY_FOLDER: AtomicU64 = AtomicU64::new(0);

    struct TemporaryFolder(PathBuf);

    impl TemporaryFolder {
        fn new() -> Self {
            let id = NEXT_TEMPORARY_FOLDER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir()
                .join(format!("obdium-oem-profiles-{}-{id}", std::process::id()));
            fs::create_dir(&path).expect("create isolated profile test directory");
            Self(path)
        }
    }

    impl Drop for TemporaryFolder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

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
        assert_eq!(rows[1].value.as_str(), "0");
        assert_eq!(rows[1].unit.as_str(), "V");
    }

    #[test]
    fn folder_without_a_registry_is_unreadable() {
        let temporary = TemporaryFolder::new();
        let missing = temporary.0.join("missing");
        assert_eq!(load(&missing).err(), Some(OemStatus::FolderUnreadable));
    }

    #[test]
    fn folder_rejects_registry_and_definition_symlinks() {
        let temporary = TemporaryFolder::new();
        let selected = temporary.0.join("selected");
        let external = temporary.0.join("outside.json");
        fs::create_dir(&selected).unwrap();
        fs::write(&external, BUILT_IN_REGISTRY).unwrap();

        let registry_link = selected.join(REGISTRY_FILE);
        if let Err(error) = create_file_symlink(&external, &registry_link) {
            if symlink_creation_is_unsupported(&error) {
                eprintln!("skipped symlink fixture: Windows symlink privilege unavailable");
                return;
            }
            panic!("create registry symlink fixture: {error}");
        }
        assert_eq!(load(&selected).err(), Some(OemStatus::FolderUnreadable));

        fs::remove_file(&registry_link).unwrap();
        fs::write(&registry_link, BUILT_IN_REGISTRY).unwrap();
        let definition_link = selected.join("definition.odx-d");
        create_file_symlink(&external, &definition_link).unwrap();
        assert_eq!(load(&selected).err(), Some(OemStatus::FolderUnreadable));
    }

    #[test]
    fn folder_entry_limit_counts_ignored_directories() {
        let temporary = TemporaryFolder::new();
        let selected = temporary.0.join("selected");
        fs::create_dir(&selected).unwrap();
        for index in 0..=MAX_FOLDER_ENTRIES {
            fs::create_dir(selected.join(format!("ignored-{index}"))).unwrap();
        }

        assert_eq!(load(&selected).err(), Some(OemStatus::FolderUnreadable));
    }

    #[cfg(unix)]
    fn create_file_symlink(target: &Path, link: &Path) -> io::Result<()> {
        std::os::unix::fs::symlink(target, link)
    }

    #[cfg(windows)]
    fn create_file_symlink(target: &Path, link: &Path) -> io::Result<()> {
        std::os::windows::fs::symlink_file(target, link)
    }

    #[cfg(windows)]
    fn symlink_creation_is_unsupported(error: &io::Error) -> bool {
        error.raw_os_error() == Some(1314)
    }

    #[cfg(not(windows))]
    fn symlink_creation_is_unsupported(_: &io::Error) -> bool {
        false
    }

    #[test]
    fn rows_stop_building_at_the_limit_and_signal_truncation() {
        let mut built = 0;
        let mut limited_rows = Vec::new();
        let mut truncated = false;
        for _ in 0..MAX_ROWS + 100 {
            let _ = push_row(&mut limited_rows, &mut truncated, || {
                built += 1;
                row(OemRowKind::Value, "Synthetic", "0 V")
            });
        }
        assert_eq!(built, MAX_ROWS);
        assert!(truncated);

        let report = OfflineReport {
            ecus: vec![EcuReport {
                source: EcuSource::Can11(0x7e8),
                profile: Ok("synthetic".to_owned()),
                readings: vec![OemReading {
                    did: 0x1234,
                    length_verified: true,
                    result: Ok((0..MAX_ROWS + 100)
                        .map(|index| OemValue {
                            name: format!("Value {index}"),
                            unit: "V".to_owned(),
                            value: Some(index as f64),
                        })
                        .collect()),
                }],
            }],
            unreadable: 1,
        };

        let rows = rows(&report);
        assert_eq!(rows.len(), MAX_ROWS);
        assert_eq!(rows.last().map(|row| row.kind), Some(OemRowKind::Truncated));
    }
}
