//! Opt-in local memory of the standard capabilities seen per vehicle and ECU.
//! It never authorizes a request and never replaces a probe: every session
//! probes again and this only says whether the vehicle still matches.

use crate::pid_support::EcuSource;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::Path;

const MAX_FILE_BYTES: u64 = 256 * 1024;
const MAX_ENTRIES: usize = 512;
const VERSION: u8 = 1;
/// Older observations are expired: replaced, never compared as current.
pub const MAX_AGE_SECS: u64 = 180 * 24 * 60 * 60;

#[derive(Debug, thiserror::Error)]
pub enum CacheError {
    #[error("The capability cache could not be read or written")]
    Io(#[from] io::Error),
    /// The file is kept unchanged, so its content is never silently lost.
    #[error("The capability cache is invalid and was left unchanged")]
    Invalid,
}

/// What the current probe found, compared with the remembered capabilities.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CacheComparison {
    /// Nothing was remembered for this vehicle, protocol and ECU.
    New,
    Unchanged,
    /// A saved observation is in the future. No entry was compared or updated.
    ClockRollback,
    /// The remembered entry was older than `MAX_AGE_SECS` and was replaced.
    Expired,
    /// The OEM profile registry changed since then; the entry was replaced.
    ProfilesChanged,
    /// Different support than before: the remembered entry is replaced.
    Changed,
}

/// Mode 01 support reported by one ECU in one probe.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObservedEcu {
    pub source: EcuSource,
    pub supported_pids: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    /// SHA-256 of the VIN. The VIN itself is never stored.
    vehicle: String,
    protocol: u8,
    ecu: String,
    pids: Vec<u8>,
    seen_at: u64,
    /// Hash of the OEM profile registry in use when this was seen.
    #[serde(default)]
    profiles: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct File1 {
    version: u8,
    entries: Vec<Entry>,
}

#[derive(Debug, Default)]
pub struct CapabilityCache {
    entries: Vec<Entry>,
    profiles: String,
}

fn vehicle_key(vin: &str) -> String {
    Sha256::digest(vin.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn ecu_key(source: EcuSource) -> String {
    match source {
        EcuSource::Can11(id) => format!("can11:{id:03X}"),
        EcuSource::Can29(id) => format!("can29:{id:08X}"),
        EcuSource::Legacy(id) => format!("legacy:{id:02X}"),
    }
}

impl Entry {
    fn is_valid(&self) -> bool {
        self.vehicle.len() == 64
            && self.vehicle.bytes().all(|byte| byte.is_ascii_hexdigit())
            && (1..=9).contains(&self.protocol)
            && (5..=14).contains(&self.ecu.len())
            && self.pids.len() <= 256
            && self.profiles.len() <= 64
            && self.profiles.bytes().all(|byte| byte.is_ascii_hexdigit())
    }
}

impl CapabilityCache {
    pub fn parse(bytes: &[u8]) -> Result<Self, CacheError> {
        if bytes.len() as u64 > MAX_FILE_BYTES {
            return Err(CacheError::Invalid);
        }
        let file: File1 = serde_json::from_slice(bytes).map_err(|_| CacheError::Invalid)?;
        if file.version != VERSION
            || file.entries.len() > MAX_ENTRIES
            || !file.entries.iter().all(Entry::is_valid)
        {
            return Err(CacheError::Invalid);
        }
        Ok(Self {
            entries: file.entries,
            profiles: String::new(),
        })
    }

    pub fn to_bytes(&self) -> Result<Vec<u8>, CacheError> {
        let file = File1 {
            version: VERSION,
            entries: self.entries.clone(),
        };
        serde_json::to_vec(&file).map_err(|_| CacheError::Invalid)
    }

    /// An absent file is an empty cache. Any other failure is an error.
    pub fn load(path: &Path) -> Result<Self, CacheError> {
        // A dangling link is not an absent cache. Avoid opening special files
        // such as FIFOs before checking the selected path.
        match fs::symlink_metadata(path) {
            Ok(metadata) if !metadata.is_file() => return Err(CacheError::Invalid),
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(error.into()),
        }
        let file = File::open(path)?;
        if !file.metadata()?.is_file() {
            return Err(CacheError::Invalid);
        }
        let mut bytes = Vec::new();
        file.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes)?;
        Self::parse(&bytes)
    }

    /// Write a unique temporary file, then replace the cache in one step.
    pub fn save(&self, path: &Path) -> Result<(), CacheError> {
        let bytes = self.to_bytes()?;
        let mut temporary = path.as_os_str().to_owned();
        temporary.push(format!(".{}.tmp", std::process::id()));
        let temporary = Path::new(&temporary);
        // A failed exclusive create gives us no ownership of the existing path.
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(temporary)?;
        let written = file.write_all(&bytes).and_then(|()| file.sync_all());
        drop(file);
        let result = written.and_then(|()| fs::rename(temporary, path));
        if result.is_err() {
            let _ = fs::remove_file(temporary);
        }
        Ok(result?)
    }

    /// Name the OEM profile registry in use, as a SHA-256 hex digest.
    pub fn set_profiles(&mut self, registry_hash: &str) {
        self.profiles = registry_hash.to_owned();
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Compare one probe with what was remembered and remember the probe.
    pub fn compare_and_store(
        &mut self,
        vin: &str,
        protocol: u8,
        observed: &[ObservedEcu],
        now: u64,
    ) -> Vec<(EcuSource, CacheComparison)> {
        // Check before mutation: eviction also depends on the order of all timestamps.
        if self.entries.iter().any(|entry| entry.seen_at > now) {
            return observed
                .iter()
                .map(|ecu| (ecu.source, CacheComparison::ClockRollback))
                .collect();
        }
        let vehicle = vehicle_key(vin);
        let mut results = Vec::with_capacity(observed.len());
        for ecu in observed {
            let key = ecu_key(ecu.source);
            let mut pids = ecu.supported_pids.clone();
            pids.sort_unstable();
            pids.dedup();
            let found = self.entries.iter_mut().find(|entry| {
                entry.vehicle == vehicle && entry.protocol == protocol && entry.ecu == key
            });
            let comparison = match found {
                Some(entry) if now.saturating_sub(entry.seen_at) > MAX_AGE_SECS => {
                    entry.pids = pids;
                    entry.seen_at = now;
                    entry.profiles = self.profiles.clone();
                    CacheComparison::Expired
                }
                Some(entry) if entry.profiles != self.profiles => {
                    entry.pids = pids;
                    entry.seen_at = now;
                    entry.profiles = self.profiles.clone();
                    CacheComparison::ProfilesChanged
                }
                Some(entry) if entry.pids == pids => {
                    entry.seen_at = now;
                    CacheComparison::Unchanged
                }
                Some(entry) => {
                    entry.pids = pids;
                    entry.seen_at = now;
                    CacheComparison::Changed
                }
                None => {
                    self.entries.push(Entry {
                        vehicle: vehicle.clone(),
                        protocol,
                        ecu: key,
                        pids,
                        seen_at: now,
                        profiles: self.profiles.clone(),
                    });
                    CacheComparison::New
                }
            };
            results.push((ecu.source, comparison));
        }
        // Keep the most recently seen entries within the bound.
        if self.entries.len() > MAX_ENTRIES {
            self.entries
                .sort_by_key(|entry| std::cmp::Reverse(entry.seen_at));
            self.entries.truncate(MAX_ENTRIES);
        }
        results
    }

    pub fn forget_all(&mut self) {
        self.entries.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIN: &str = "TSTZZZAB1CD000001";

    fn ecu(pids: &[u8]) -> ObservedEcu {
        ObservedEcu {
            source: EcuSource::Can11(0x7e8),
            supported_pids: pids.to_vec(),
        }
    }

    #[test]
    fn second_session_reports_unchanged_or_changed_support() {
        let mut cache = CapabilityCache::default();
        let source = EcuSource::Can11(0x7e8);
        let first = cache.compare_and_store(VIN, 6, &[ecu(&[0x0c, 0x0d])], 1);
        assert_eq!(first, [(source, CacheComparison::New)]);
        let same = cache.compare_and_store(VIN, 6, &[ecu(&[0x0d, 0x0c])], 2);
        assert_eq!(same, [(source, CacheComparison::Unchanged)]);
        let changed = cache.compare_and_store(VIN, 6, &[ecu(&[0x0c])], 3);
        assert_eq!(changed, [(source, CacheComparison::Changed)]);
        // Another protocol or vehicle is never compared with this entry.
        let other = cache.compare_and_store("TSTZZZAB1CD000002", 6, &[ecu(&[0x0c])], 4);
        assert_eq!(other, [(source, CacheComparison::New)]);
        assert_eq!(
            cache.compare_and_store(VIN, 7, &[ecu(&[0x0c])], 5),
            [(source, CacheComparison::New)]
        );
    }

    #[test]
    fn clock_rollback_preserves_all_entries_and_never_confirms_support() {
        let mut cache = CapabilityCache::default();
        let observed = ecu(&[0x0c]);
        cache.compare_and_store(VIN, 6, std::slice::from_ref(&observed), 100);
        let before = cache.to_bytes().unwrap();
        let result = cache.compare_and_store(VIN, 6, std::slice::from_ref(&observed), 99);
        assert_eq!(result, [(observed.source, CacheComparison::ClockRollback)]);
        let other = ObservedEcu {
            source: EcuSource::Can11(0x7e9),
            supported_pids: vec![0x05],
        };
        assert_eq!(
            cache.compare_and_store(VIN, 6, &[other.clone(), observed.clone()], 99),
            [
                (other.source, CacheComparison::ClockRollback),
                (observed.source, CacheComparison::ClockRollback)
            ]
        );
        assert_eq!(cache.to_bytes().unwrap(), before);
        assert_eq!(
            cache.compare_and_store(VIN, 6, &[observed], 100)[0].1,
            CacheComparison::Unchanged
        );
    }

    #[test]
    fn old_observations_expire_instead_of_matching() {
        let mut cache = CapabilityCache::default();
        let source = EcuSource::Can11(0x7e8);
        cache.compare_and_store(VIN, 6, &[ecu(&[0x0c])], 10);
        let later = 10 + MAX_AGE_SECS + 1;
        let expired = cache.compare_and_store(VIN, 6, &[ecu(&[0x0c])], later);
        assert_eq!(expired, [(source, CacheComparison::Expired)]);
        let next = cache.compare_and_store(VIN, 6, &[ecu(&[0x0c])], later + 1);
        assert_eq!(next, [(source, CacheComparison::Unchanged)]);
    }

    #[test]
    fn a_new_profile_registry_replaces_remembered_entries() {
        let mut cache = CapabilityCache::default();
        let source = EcuSource::Can11(0x7e8);
        cache.set_profiles(&"a".repeat(64));
        cache.compare_and_store(VIN, 6, &[ecu(&[0x0c])], 1);
        cache.set_profiles(&"b".repeat(64));
        let changed = cache.compare_and_store(VIN, 6, &[ecu(&[0x0c])], 2);
        assert_eq!(changed, [(source, CacheComparison::ProfilesChanged)]);
        let next = cache.compare_and_store(VIN, 6, &[ecu(&[0x0c])], 3);
        assert_eq!(next, [(source, CacheComparison::Unchanged)]);
    }

    #[test]
    fn stored_file_holds_no_vin_and_round_trips() {
        let mut cache = CapabilityCache::default();
        cache.compare_and_store(VIN, 6, &[ecu(&[0x0c])], 1);
        let bytes = cache.to_bytes().unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains(VIN));
        let mut reloaded = CapabilityCache::parse(&bytes).unwrap();
        let again = reloaded.compare_and_store(VIN, 6, &[ecu(&[0x0c])], 2);
        assert_eq!(again[0].1, CacheComparison::Unchanged);
    }

    #[test]
    fn invalid_files_are_errors_not_empty_caches() {
        for bytes in [
            &b"{"[..],
            br#"{"version":2,"entries":[]}"#,
            br#"{"version":1,"entries":[{"vehicle":"x","protocol":6,"ecu":"can11:7E8","pids":[],"seen_at":1}]}"#,
            br#"{"version":1,"entries":[],"extra":1}"#,
        ] {
            assert!(matches!(CapabilityCache::parse(bytes), Err(CacheError::Invalid)));
        }
        let oversized = vec![b' '; MAX_FILE_BYTES as usize + 1];
        assert!(CapabilityCache::parse(&oversized).is_err());
    }

    #[test]
    fn failed_save_preserves_the_cache_and_an_existing_temporary_file() {
        let pid = std::process::id();
        let folder = std::env::temp_dir().join(format!("obdium-cache-collision-{pid}"));
        fs::create_dir(&folder).unwrap();
        let path = folder.join("capabilities.json");
        let temporary = folder.join(format!("capabilities.json.{pid}.tmp"));
        let mut original = CapabilityCache::default();
        original.compare_and_store(VIN, 6, &[ecu(&[0x0c])], 1);
        original.save(&path).unwrap();
        fs::write(&temporary, b"other writer").unwrap();

        let result = CapabilityCache::default().save(&path);
        let retained = fs::read(&path);
        let pending = fs::read(&temporary);
        fs::remove_dir_all(&folder).unwrap();

        assert!(result.is_err());
        assert_eq!(retained.unwrap(), original.to_bytes().unwrap());
        assert_eq!(pending.unwrap(), b"other writer");
    }

    #[test]
    fn rejects_non_regular_cache_paths() {
        let folder = std::env::temp_dir().join(format!("obdium-cache-kind-{}", std::process::id()));
        fs::create_dir(&folder).unwrap();
        let result = CapabilityCache::load(&folder);
        fs::remove_dir(&folder).unwrap();
        assert!(matches!(result, Err(CacheError::Invalid)));
    }

    #[cfg(unix)]
    #[test]
    fn a_dangling_cache_link_is_not_an_absent_cache() {
        let path = std::env::temp_dir().join(format!("obdium-cache-link-{}", std::process::id()));
        std::os::unix::fs::symlink(path.with_extension("missing"), &path).unwrap();
        let result = CapabilityCache::load(&path);
        fs::remove_file(&path).unwrap();
        assert!(matches!(result, Err(CacheError::Invalid)));
    }

    #[test]
    fn file_round_trip_and_corrupt_file_is_left_unchanged() {
        let folder = std::env::temp_dir().join(format!("obdium-cache-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("capabilities.json");
        assert!(CapabilityCache::load(&path).unwrap().is_empty());
        let mut cache = CapabilityCache::default();
        cache.compare_and_store(VIN, 6, &[ecu(&[0x0c])], 1);
        cache.save(&path).unwrap();
        assert!(!CapabilityCache::load(&path).unwrap().is_empty());
        fs::write(&path, b"corrupt").unwrap();
        assert!(matches!(
            CapabilityCache::load(&path),
            Err(CacheError::Invalid)
        ));
        assert_eq!(fs::read(&path).unwrap(), b"corrupt");
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn entries_stay_within_the_bound() {
        let mut cache = CapabilityCache::default();
        for index in 0..=MAX_ENTRIES as u32 {
            let source = EcuSource::Can29(0x18da_f100 + index);
            let observed = ObservedEcu {
                source,
                supported_pids: vec![0x0c],
            };
            cache.compare_and_store(VIN, 7, &[observed], u64::from(index));
        }
        assert_eq!(cache.entries.len(), MAX_ENTRIES);
        assert!(cache.entries.iter().all(|entry| entry.seen_at > 0));
    }
}
