//! Native first installation is an explicit request to create a missing catalogue.
//! It must not be reinterpreted as permission to repair or replace existing files.

use super::{
    acquire_install_lock, publish_database, require_standalone_database, staging_path,
    StagingPolicy, VpicBundle, BUNDLED_VPIC, XZ_DECODER_MEMORY_LIMIT_BYTES,
};
use crate::RuntimePaths;
use std::fs;
use std::io;
use std::path::Path;

pub const VPIC_DATABASE_BYTES: u64 = BUNDLED_VPIC.database.bytes;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VpicInstallError {
    ExistingFiles,
    Busy,
    InsufficientSpace,
    SpaceUnavailable,
    InvalidArchive,
    Cancelled,
    Unavailable,
}

impl From<io::Error> for VpicInstallError {
    fn from(error: io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => Self::InsufficientSpace,
            io::ErrorKind::AlreadyExists | io::ErrorKind::WouldBlock => Self::ExistingFiles,
            io::ErrorKind::Interrupted => Self::Cancelled,
            io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof => Self::InvalidArchive,
            _ => Self::Unavailable,
        }
    }
}

/// Run on an I/O worker after confirmation. The caller must pass the usable free
/// space of the local user's volume, rather than total free space before quotas.
/// Cancellation is observed until the atomic publication, never after success.
pub fn install_vpic_if_missing(
    paths: &RuntimePaths,
    available_bytes: &dyn Fn(&Path) -> io::Result<u64>,
    cancelled: &dyn Fn() -> bool,
) -> Result<(), VpicInstallError> {
    install(paths, BUNDLED_VPIC, available_bytes, cancelled)
}

fn require_absent(path: &Path) -> Result<(), VpicInstallError> {
    match fs::symlink_metadata(path) {
        Ok(_) => Err(VpicInstallError::ExistingFiles),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

pub(super) fn install(
    paths: &RuntimePaths,
    bundle: VpicBundle,
    available_bytes: &dyn Fn(&Path) -> io::Result<u64>,
    cancelled: &dyn Fn() -> bool,
) -> Result<(), VpicInstallError> {
    use VpicInstallError::*;

    if cancelled() {
        return Err(Cancelled);
    }
    paths.ensure_app_data_dir()?;
    let directory = paths.app_data_dir();
    if !fs::symlink_metadata(directory)?.is_dir() {
        return Err(ExistingFiles);
    }
    let destination = paths.vpic_database();
    let _lock = acquire_install_lock(&destination).map_err(|error| {
        if error.kind() == io::ErrorKind::WouldBlock {
            Busy
        } else {
            error.into()
        }
    })?;
    require_absent(&destination)?;
    require_absent(&staging_path(&destination))?;
    require_standalone_database(&destination)?;
    if available_bytes(directory).map_err(|_| SpaceUnavailable)? < bundle.database.bytes {
        return Err(InsufficientSpace);
    }
    publish_database(
        &paths.vpic_archive(),
        &destination,
        bundle,
        XZ_DECODER_MEMORY_LIMIT_BYTES,
        StagingPolicy::Preserve,
        cancelled,
    )?;
    Ok(())
}
