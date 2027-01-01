//! Consume exactly the verified catalogue selected by RuntimePaths.
//! The application data directory must be controlled by the local user.

use super::{
    acquire_install_lock, matches_identity_while, require_standalone_database, FileIdentity,
    BUNDLED_VPIC,
};
use crate::vin::{profile::read_fields, VehicleProfile, VIN};
use crate::RuntimePaths;
use std::collections::HashMap;
use std::fs::{self, Metadata};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::SystemTime;

/// Identity of an on-disk catalogue that has already been proven, in this
/// process, to be the pinned shipped bytes. These are exactly the fields that
/// [`super::file_unchanged`] and [`require_same_file`] already rely on to
/// detect a file being replaced between verification and reading: any content
/// change updates the modification and change times, and any truncation or
/// replacement changes the length or inode. Reusing them to skip a repeated
/// full-file hash therefore extends an existing trust assumption rather than
/// introducing a new one.
#[derive(Clone, PartialEq, Eq)]
struct VerifiedIdentity {
    len: u64,
    modified: SystemTime,
    #[cfg(unix)]
    dev: u64,
    #[cfg(unix)]
    ino: u64,
    #[cfg(unix)]
    ctime: i64,
    #[cfg(unix)]
    ctime_nsec: i64,
    #[cfg(not(unix))]
    created: SystemTime,
}

/// Returns `None` when a trustworthy identity cannot be formed (not a regular
/// file, or a timestamp the platform cannot report). Such a file is never
/// cached and is always re-hashed.
fn verified_identity(metadata: &Metadata) -> Option<VerifiedIdentity> {
    if !metadata.is_file() {
        return None;
    }
    let modified = metadata.modified().ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Some(VerifiedIdentity {
            len: metadata.len(),
            modified,
            dev: metadata.dev(),
            ino: metadata.ino(),
            ctime: metadata.ctime(),
            ctime_nsec: metadata.ctime_nsec(),
        })
    }
    #[cfg(not(unix))]
    {
        let created = metadata.created().ok()?;
        Some(VerifiedIdentity {
            len: metadata.len(),
            modified,
            created,
        })
    }
}

/// Process-local record of catalogues already verified against the pinned
/// bytes, keyed by resolved path. Never persisted; a fresh process verifies
/// once before it trusts a catalogue. All access happens while the per-path
/// installation lock is held, so the check, read and update are serialized.
struct VerifiedCatalogues(Mutex<HashMap<PathBuf, VerifiedIdentity>>);

static VERIFIED_CATALOGUES: LazyLock<VerifiedCatalogues> =
    LazyLock::new(|| VerifiedCatalogues(Mutex::new(HashMap::new())));

impl VerifiedCatalogues {
    fn is_verified(&self, path: &Path, metadata: &Metadata) -> bool {
        let Some(identity) = verified_identity(metadata) else {
            return false;
        };
        self.0
            .lock()
            .map(|map| map.get(path) == Some(&identity))
            .unwrap_or(false)
    }

    fn remember(&self, path: &Path, metadata: &Metadata) {
        if let Some(identity) = verified_identity(metadata) {
            if let Ok(mut map) = self.0.lock() {
                map.insert(path.to_path_buf(), identity);
            }
        }
    }

    #[cfg(test)]
    fn forget_all(&self) {
        if let Ok(mut map) = self.0.lock() {
            map.clear();
        }
    }
}

/// Counts full-file pinned-byte hashes actually performed, so tests can prove
/// a repeated lookup of an unchanged catalogue does not re-hash it.
#[cfg(test)]
pub(super) static VERIFICATION_HASHES: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(0);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VpicLookupError {
    InvalidInput,
    NotInstalled,
    Busy,
    UnsafeFiles,
    UnknownDatabase,
    Unavailable,
    Cancelled,
}

/// Lookup is explicit, synchronous and read-only. Run it on an owned I/O worker.
/// A check digit mismatch is separate from the ability to search the catalogue.
pub fn lookup_vehicle_profile(
    paths: &RuntimePaths,
    input: &str,
    cancelled: &dyn Fn() -> bool,
) -> Result<VehicleProfile, VpicLookupError> {
    if input.len() != 17 {
        return Err(VpicLookupError::InvalidInput);
    }
    let vin = VIN::new_offline(input).map_err(|_| VpicLookupError::InvalidInput)?;
    // Production reads reuse the process-local record of an already verified
    // catalogue, so a session's repeated VIN lookups do not each re-hash the
    // full database. Every other safety check still runs on every lookup.
    read_verified_core(
        vin,
        &paths.vpic_database(),
        BUNDLED_VPIC.database,
        cancelled,
        Some(&VERIFIED_CATALOGUES),
    )
}

fn check_cancelled(cancelled: &dyn Fn() -> bool) -> Result<(), VpicLookupError> {
    if cancelled() {
        return Err(VpicLookupError::Cancelled);
    }
    Ok(())
}

fn require_same_file(path: &Path, original: &Metadata) -> Result<(), VpicLookupError> {
    if !super::file_unchanged(path, original).map_err(|_| VpicLookupError::Unavailable)? {
        return Err(VpicLookupError::UnsafeFiles);
    }
    require_standalone_database(path).map_err(|_| VpicLookupError::UnsafeFiles)
}

/// Always verifies the pinned bytes before reading. Keeps no cache; used by
/// the verification tests, which exercise the full hash on every call.
#[cfg(test)]
pub(super) fn read_verified(
    vin: VIN,
    destination: &Path,
    expected: FileIdentity,
    cancelled: &dyn Fn() -> bool,
) -> Result<VehicleProfile, VpicLookupError> {
    read_verified_core(vin, destination, expected, cancelled, None)
}

/// When `cache` is `Some`, a catalogue whose on-disk identity matches a record
/// of an earlier successful verification is trusted without re-hashing the
/// whole file. The installation lock, the standalone-sidecar check and the
/// pre/post-read `require_same_file` guards still run on every call, so a file
/// replaced or tampered with between or during reads is refused exactly as
/// before; only the redundant repeated hash of an unchanged file is skipped.
fn read_verified_core(
    vin: VIN,
    destination: &Path,
    expected: FileIdentity,
    cancelled: &dyn Fn() -> bool,
    cache: Option<&VerifiedCatalogues>,
) -> Result<VehicleProfile, VpicLookupError> {
    use VpicLookupError::*;

    check_cancelled(cancelled)?;
    let parent = destination.parent().ok_or(UnsafeFiles)?;
    for (path, directory) in [(parent, true), (destination, false)] {
        let metadata = fs::symlink_metadata(path).map_err(|error| {
            if error.kind() == io::ErrorKind::NotFound {
                NotInstalled
            } else {
                Unavailable
            }
        })?;
        if (directory && !metadata.is_dir()) || (!directory && !metadata.is_file()) {
            return Err(UnsafeFiles);
        }
    }
    let _lock = acquire_install_lock(destination).map_err(|error| match error.kind() {
        io::ErrorKind::WouldBlock => Busy,
        io::ErrorKind::AlreadyExists => UnsafeFiles,
        _ => Unavailable,
    })?;
    require_standalone_database(destination).map_err(|_| UnsafeFiles)?;
    let mut source = super::catalogue_options()
        .open(destination)
        .map_err(|_| Unavailable)?;
    let original = source.metadata().map_err(|_| Unavailable)?;
    let cached = cache.is_some_and(|cache| cache.is_verified(destination, &original));
    if !cached {
        #[cfg(test)]
        VERIFICATION_HASHES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let verified =
            matches_identity_while(&mut source, expected, cancelled).map_err(|error| {
                if error.kind() == io::ErrorKind::Interrupted {
                    Cancelled
                } else {
                    Unavailable
                }
            })?;
        if !verified {
            return Err(UnknownDatabase);
        }
    }

    check_cancelled(cancelled)?;
    require_same_file(destination, &original)?;
    let mut vin = vin;
    vin.connect_to_vpic_db_at(destination)
        .map_err(|_| Unavailable)?
        .execute("PRAGMA trusted_schema=OFF; PRAGMA query_only=ON; PRAGMA temp_store=MEMORY; PRAGMA cache_size=-8192; BEGIN DEFERRED;")
        .map_err(|_| Unavailable)?;
    require_same_file(destination, &original)?;
    let profile = read_fields(&vin);
    // Close the read transaction before releasing either file or installation lock.
    drop(vin);
    check_cancelled(cancelled)?;
    require_same_file(destination, &original)?;
    // The pinned bytes were proven present and unchanged across the whole read.
    // Record the identity so a later lookup of the same file can skip the hash.
    if !cached {
        if let Some(cache) = cache {
            cache.remember(destination, &original);
        }
    }
    Ok(profile)
}

/// Test-only access to the process-local verification cache and hash counter.
#[cfg(test)]
pub(super) fn reset_verification_cache() {
    VERIFIED_CATALOGUES.forget_all();
}

/// Reads an already installed catalogue through the production verification
/// cache, exactly as [`lookup_vehicle_profile`] does, but with a caller-chosen
/// pinned identity so tests can use a small fixture instead of the shipped
/// database.
#[cfg(test)]
pub(super) fn read_verified_cached(
    vin: VIN,
    destination: &Path,
    expected: FileIdentity,
    cancelled: &dyn Fn() -> bool,
) -> Result<VehicleProfile, VpicLookupError> {
    read_verified_core(
        vin,
        destination,
        expected,
        cancelled,
        Some(&VERIFIED_CATALOGUES),
    )
}
