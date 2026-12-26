//! Consume exactly the verified catalogue selected by RuntimePaths.
//! The application data directory must be controlled by the local user.

use super::{
    acquire_install_lock, matches_identity_while, require_standalone_database, FileIdentity,
    BUNDLED_VPIC,
};
use crate::vin::{profile::read_fields, VehicleProfile, VIN};
use crate::RuntimePaths;
use std::fs::{self, File, Metadata, OpenOptions};
use std::io;
use std::path::Path;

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
    read_verified(
        vin,
        &paths.vpic_database(),
        BUNDLED_VPIC.database,
        cancelled,
    )
}

fn check_cancelled(cancelled: &dyn Fn() -> bool) -> Result<(), VpicLookupError> {
    if cancelled() {
        return Err(VpicLookupError::Cancelled);
    }
    Ok(())
}

fn open_database_file(path: &Path) -> Result<File, VpicLookupError> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_READ: u32 = 1;
        options.share_mode(FILE_SHARE_READ);
    }
    options.open(path).map_err(|_| VpicLookupError::Unavailable)
}

fn require_same_file(path: &Path, original: &Metadata) -> Result<(), VpicLookupError> {
    let current = fs::symlink_metadata(path).map_err(|_| VpicLookupError::Unavailable)?;
    if !current.is_file()
        || original.len() != current.len()
        || original
            .modified()
            .map_err(|_| VpicLookupError::Unavailable)?
            != current
                .modified()
                .map_err(|_| VpicLookupError::Unavailable)?
    {
        return Err(VpicLookupError::UnsafeFiles);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if original.dev() != current.dev()
            || original.ino() != current.ino()
            || original.ctime() != current.ctime()
            || original.ctime_nsec() != current.ctime_nsec()
        {
            return Err(VpicLookupError::UnsafeFiles);
        }
    }
    require_standalone_database(path).map_err(|_| VpicLookupError::UnsafeFiles)
}

pub(super) fn read_verified(
    vin: VIN,
    destination: &Path,
    expected: FileIdentity,
    cancelled: &dyn Fn() -> bool,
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
    let mut source = open_database_file(destination)?;
    let original = source.metadata().map_err(|_| Unavailable)?;
    let verified = matches_identity_while(&mut source, expected, cancelled).map_err(|error| {
        if error.kind() == io::ErrorKind::Interrupted {
            Cancelled
        } else {
            Unavailable
        }
    })?;
    if !verified {
        return Err(UnknownDatabase);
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
    Ok(profile)
}
