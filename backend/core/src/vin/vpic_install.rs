//! Offline VPIC preparation, independent of any desktop toolkit.
//! Call on an owned I/O worker, with trusted resource and app-data paths.

mod first_install;
mod reader;
pub use first_install::{install_vpic_if_missing, VpicInstallError, VPIC_DATABASE_BYTES};
pub use reader::{lookup_vehicle_profile, VpicLookupError};

use sha2::{Digest, Sha256};
use std::fs::{self, File, Metadata, OpenOptions};
use std::io::{self, Read, Seek, Write};
use std::path::{Path, PathBuf};
use xz2::{read::XzDecoder, stream::Stream};

#[derive(Clone, Copy)]
struct FileIdentity {
    bytes: u64,
    sha256: [u8; 32],
}

#[derive(Clone, Copy)]
struct VpicBundle {
    archive: FileIdentity,
    database: FileIdentity,
}

// Repository snapshot 69d2e1e4. These identities pin the shipped bytes,
// without inferring an upstream issue date from SQLite's zero user_version.
const BUNDLED_VPIC: VpicBundle = VpicBundle {
    archive: FileIdentity {
        bytes: 67_097_068,
        sha256: [
            0x50, 0xe2, 0xcb, 0xbd, 0x52, 0xd4, 0x39, 0x01, 0x84, 0x6c, 0x90, 0xf1, 0x68, 0xc5,
            0xa1, 0xbb, 0xac, 0x24, 0x46, 0xda, 0xb2, 0x57, 0x4e, 0x52, 0xd8, 0x17, 0x30, 0xd2,
            0x55, 0x37, 0x92, 0xe1,
        ],
    },
    database: FileIdentity {
        bytes: 1_453_146_112,
        sha256: [
            0x8e, 0x99, 0x14, 0x89, 0x7c, 0x88, 0x85, 0x43, 0x42, 0x60, 0x33, 0x27, 0x6f, 0xd5,
            0x60, 0x03, 0x8e, 0x71, 0xfa, 0x64, 0xdb, 0x46, 0x23, 0x50, 0x9d, 0xad, 0x57, 0x25,
            0x90, 0x7b, 0x4b, 0xae,
        ],
    },
};
/// Identifies the snapshot without guessing a release date from vehicle data.
pub const VPIC_DATABASE_SHA256: [u8; 32] = BUNDLED_VPIC.database.sha256;

const XZ_DECODER_MEMORY_LIMIT_BYTES: u64 = 128 * 1024 * 1024;
const SQLITE_HEADER: &[u8; 16] = b"SQLite format 3\0";
const MAX_QUARANTINE_NAMES: u32 = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VpicPreparation {
    AlreadyPresent,
    Installed,
}

/// Never overwrite or delete an existing file. An invalid existing database
/// (for example one truncated by the legacy non-atomic installer) and a
/// staging file left by an interrupted installation are moved aside to a
/// unique `.invalid-N` name and preserved, then installation is retried once.
/// Only the bundled, byte-identical SQLite file is accepted. Its identity
/// is checked even when it already exists. The archive is needed only for
/// installation or repair. A matching digest does not attest data coverage.
/// SQLite journals and shared memory prevent installation or reuse. Leave
/// them in place for recovery by the owner of the database.
///
/// Installations for the same destination are mutually exclusive across
/// threads and processes through an OS lock on `<destination>.lock`. A
/// concurrent call fails with `ErrorKind::WouldBlock` without touching the
/// destination or the staging file of the active installation.
pub fn prepare_vpic_database(archive: &Path, destination: &Path) -> io::Result<VpicPreparation> {
    prepare_database(archive, destination, BUNDLED_VPIC)
}

fn copy_while(
    input: impl Read,
    output: &mut impl Write,
    limit: u64,
    cancelled: &dyn Fn() -> bool,
) -> io::Result<u64> {
    const CHUNK_BYTES: u64 = 1024 * 1024;
    let mut reader = input.take(limit);
    let mut count = 0;
    while count < limit {
        if cancelled() {
            return Err(io::Error::from(io::ErrorKind::Interrupted));
        }
        let bytes = io::copy(&mut reader.by_ref().take(CHUNK_BYTES), output)?;
        if bytes == 0 {
            break;
        }
        count += bytes;
    }
    Ok(count)
}

// Return false only for proven content mismatches. An I/O error is not
// evidence of corruption and must never cause a preserved file to move.
fn matches_identity_while(
    file: &mut File,
    expected: FileIdentity,
    cancelled: &dyn Fn() -> bool,
) -> io::Result<bool> {
    if file.metadata()?.len() != expected.bytes {
        return Ok(false);
    }
    file.rewind()?;
    let limit = expected
        .bytes
        .checked_add(1)
        .ok_or_else(|| io::Error::other("Invalid VPIC size limit"))?;
    let mut hash = Sha256::new();
    let count = copy_while(file, &mut hash, limit, cancelled)?;
    if count != expected.bytes {
        return Err(io::Error::other("VPIC file changed during validation"));
    }
    let digest: [u8; 32] = hash.finalize().into();
    Ok(digest == expected.sha256)
}

fn matches_database(
    file: &mut File,
    expected: FileIdentity,
    cancelled: &dyn Fn() -> bool,
) -> io::Result<bool> {
    if file.metadata()?.len() != expected.bytes {
        return Ok(false);
    }
    file.rewind()?;
    let mut header = [0; 16];
    file.read_exact(&mut header)?;
    if &header != SQLITE_HEADER {
        return Ok(false);
    }
    matches_identity_while(file, expected, cancelled)
}

fn open_archive(
    path: &Path,
    expected: FileIdentity,
    cancelled: &dyn Fn() -> bool,
) -> io::Result<File> {
    if !fs::symlink_metadata(path)?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "VPIC archive is not a regular file",
        ));
    }
    let mut input = File::open(path)?;
    if !matches_identity_while(&mut input, expected, cancelled)? {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Unknown VPIC archive",
        ));
    }
    input.rewind()?;
    Ok(input)
}

// A journal can be part of the database state. Do not separate it from
// its file, or pair a fresh database with another installation's journal.
fn require_standalone_database(destination: &Path) -> io::Result<()> {
    for suffix in ["-wal", "-shm", "-journal"] {
        let mut path = destination.as_os_str().to_os_string();
        path.push(suffix);
        match fs::symlink_metadata(path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
            Ok(_) => {
                return Err(io::Error::new(
                    io::ErrorKind::WouldBlock,
                    "VPIC database has SQLite sidecars",
                ))
            }
        }
    }
    Ok(())
}

// The staging filename is reserved with create_new, never truncated. The
// destination directory must be controlled by the application/user.
struct StagingFile {
    path: PathBuf,
    created: Metadata,
}

fn catalogue_options() -> OpenOptions {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_READ: u32 = 1;
        options.share_mode(FILE_SHARE_READ);
    }
    options
}

fn same_file(original: &Metadata, current: &Metadata) -> bool {
    if !original.is_file() || !current.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        original.dev() == current.dev() && original.ino() == current.ino()
    }
    #[cfg(not(unix))]
    {
        // Windows also excludes writes and renames while our handle is open.
        matches!((original.created(), current.created()), (Ok(a), Ok(b)) if a == b)
    }
}

fn file_unchanged(path: &Path, original: &Metadata) -> io::Result<bool> {
    let current = fs::symlink_metadata(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if original.ctime() != current.ctime() || original.ctime_nsec() != current.ctime_nsec() {
            return Ok(false);
        }
    }
    Ok(same_file(original, &current)
        && original.len() == current.len()
        && original.modified()? == current.modified()?)
}

/// Moves `path` to the first free `<path>.invalid-N` without clobbering:
/// a hard link to a new name, then removal of the original name.
fn quarantine(path: &Path) -> io::Result<PathBuf> {
    for index in 1..=MAX_QUARANTINE_NAMES {
        let mut name = path.as_os_str().to_os_string();
        name.push(format!(".invalid-{index}"));
        let target = PathBuf::from(name);
        match fs::hard_link(path, &target) {
            Ok(()) => {
                fs::remove_file(path)?;
                return Ok(target);
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "Too many preserved invalid VPIC files; remove old ones to retry",
    ))
}

fn lock_path(destination: &Path) -> PathBuf {
    let mut name = destination.as_os_str().to_os_string();
    name.push(".lock");
    PathBuf::from(name)
}

/// Holds the exclusive installation lock until dropped. The lock file itself
/// is never removed: deleting it would let two processes lock different inodes.
struct InstallLock {
    _file: File,
}

fn acquire_install_lock(destination: &Path) -> io::Result<InstallLock> {
    let path = lock_path(destination);
    if let Ok(metadata) = fs::symlink_metadata(&path) {
        if !metadata.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "VPIC lock path is not a regular file",
            ));
        }
    }
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)?;
    match file.try_lock() {
        Ok(()) => Ok(InstallLock { _file: file }),
        Err(fs::TryLockError::WouldBlock) => Err(io::Error::new(
            io::ErrorKind::WouldBlock,
            "Another VPIC installation is in progress",
        )),
        Err(fs::TryLockError::Error(error)) => Err(error),
    }
}

fn staging_path(destination: &Path) -> PathBuf {
    let mut name = destination.as_os_str().to_os_string();
    name.push(".installing");
    PathBuf::from(name)
}

impl Drop for StagingFile {
    fn drop(&mut self) {
        if fs::symlink_metadata(&self.path).is_ok_and(|current| same_file(&self.created, &current))
        {
            let _ = fs::remove_file(&self.path);
        }
    }
}

fn prepare_database(
    archive: &Path,
    destination: &Path,
    bundle: VpicBundle,
) -> io::Result<VpicPreparation> {
    prepare_database_with_memory_limit(archive, destination, bundle, XZ_DECODER_MEMORY_LIMIT_BYTES)
}

fn prepare_database_with_memory_limit(
    archive: &Path,
    destination: &Path,
    bundle: VpicBundle,
    decoder_memory_limit: u64,
) -> io::Result<VpicPreparation> {
    // Held for the whole check-quarantine-stage-publish sequence.
    let _lock = acquire_install_lock(destination)?;
    require_standalone_database(destination)?;
    match fs::symlink_metadata(destination) {
        Ok(metadata) if metadata.is_file() => {
            let matches =
                matches_database(&mut File::open(destination)?, bundle.database, &|| false)?;
            require_standalone_database(destination)?;
            if matches {
                return Ok(VpicPreparation::AlreadyPresent);
            }
            quarantine(destination)?;
        }
        Ok(_) => {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "VPIC destination is not a regular file",
            ));
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }

    publish_database(
        archive,
        destination,
        bundle,
        decoder_memory_limit,
        StagingPolicy::Recover,
        &|| false,
    )?;
    Ok(VpicPreparation::Installed)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StagingPolicy {
    Preserve,
    Recover,
}

// Call only while holding the installation lock for this destination.
fn publish_database(
    archive: &Path,
    destination: &Path,
    bundle: VpicBundle,
    decoder_memory_limit: u64,
    policy: StagingPolicy,
    cancelled: &dyn Fn() -> bool,
) -> io::Result<()> {
    if cancelled() {
        return Err(io::Error::from(io::ErrorKind::Interrupted));
    }
    let limit = bundle
        .database
        .bytes
        .checked_add(1)
        .ok_or_else(|| io::Error::other("Invalid VPIC size limit"))?;
    let input = open_archive(archive, bundle.archive, cancelled)?;
    let staging_path = staging_path(destination);
    let open_staging = || {
        catalogue_options()
            .write(true)
            .create_new(true)
            .open(&staging_path)
    };
    let output = match open_staging() {
        Err(error)
            if policy == StagingPolicy::Recover && error.kind() == io::ErrorKind::AlreadyExists =>
        {
            // Left by an interrupted installation (the lock proves no other
            // installation is active): preserve it and retry once.
            if !fs::symlink_metadata(&staging_path)?.is_file() {
                return Err(error);
            }
            quarantine(&staging_path)?;
            open_staging()?
        }
        result => result?,
    };
    let staging = StagingFile {
        path: staging_path,
        created: output.metadata()?,
    };
    // Close the handle before the staging guard runs, including cancellation paths.
    let mut output = output;

    let stream = Stream::new_stream_decoder(decoder_memory_limit, 0).map_err(io::Error::other)?;
    let decoder = XzDecoder::new_stream(input.take(bundle.archive.bytes), stream);
    let count = copy_while(decoder, &mut output, limit, cancelled)?;
    if count != bundle.database.bytes {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Unexpected decompressed VPIC size",
        ));
    }
    output.flush()?;
    output.sync_all()?;
    let written = output.metadata()?;
    if !matches_database(&mut output, bundle.database, cancelled)? {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Unknown VPIC database",
        ));
    }

    // Same-directory hard link publishes the validated file without clobbering
    // a destination created by another process. Unsupported filesystems fail
    // safely; no rename-over-existing fallback.
    if cancelled() {
        return Err(io::Error::from(io::ErrorKind::Interrupted));
    }
    if !file_unchanged(&staging.path, &written)? {
        return Err(io::Error::from(io::ErrorKind::AlreadyExists));
    }
    require_standalone_database(destination)?;
    drop(output);
    fs::hard_link(&staging.path, destination)
}

#[cfg(test)]
mod tests {
    mod first_use;
    mod lookup;

    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    use xz2::write::XzEncoder;

    static NEXT: AtomicU64 = AtomicU64::new(0);

    /// Serializes this module's tests. A spawned child inherits every open
    /// descriptor between fork and exec, so a lock another test has just
    /// released can briefly appear held. Production callers see this as a
    /// transient `WouldBlock`, never as a second writer.
    static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

    struct Fixture(
        PathBuf,
        #[expect(dead_code, reason = "held only to serialize tests until drop")]
        std::sync::MutexGuard<'static, ()>,
    );

    impl Fixture {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "obdium-vpic-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            let guard = SERIAL
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            fs::create_dir(&path).unwrap();
            Self(path, guard)
        }

        fn archive(&self, bytes: &[u8]) -> PathBuf {
            let path = self.0.join("fixture.xz");
            let mut encoder = XzEncoder::new(File::create(&path).unwrap(), 1);
            encoder.write_all(bytes).unwrap();
            encoder.finish().unwrap();
            path
        }

        fn destination(&self) -> PathBuf {
            self.0.join("vpic.sqlite")
        }

        fn staging(&self) -> PathBuf {
            self.0.join("vpic.sqlite.installing")
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn fixture_bytes() -> Vec<u8> {
        let mut bytes = SQLITE_HEADER.to_vec();
        bytes.extend([0; 16]);
        bytes
    }

    fn identity(bytes: &[u8]) -> FileIdentity {
        FileIdentity {
            bytes: bytes.len() as u64,
            sha256: Sha256::digest(bytes).into(),
        }
    }

    fn fixture_bundle_for(payload: &[u8]) -> VpicBundle {
        let mut encoder = XzEncoder::new(Vec::new(), 1);
        encoder.write_all(payload).unwrap();
        VpicBundle {
            archive: identity(&encoder.finish().unwrap()),
            database: identity(&fixture_bytes()),
        }
    }

    fn fixture_bundle() -> VpicBundle {
        fixture_bundle_for(&fixture_bytes())
    }

    fn different_body() -> Vec<u8> {
        let mut bytes = fixture_bytes();
        bytes[31] ^= 1;
        bytes
    }

    #[test]
    fn sqlite_sidecars_block_reuse_repair_and_installation_without_moving_data() {
        for suffix in ["-wal", "-shm", "-journal"] {
            for body in [Some(fixture_bytes()), Some(different_body()), None] {
                let fixture = Fixture::new();
                let destination = fixture.destination();
                let archive = fixture.archive(&fixture_bytes());
                let sidecar = fixture.0.join(format!("vpic.sqlite{suffix}"));
                fs::write(&sidecar, b"preserve").unwrap();
                if let Some(bytes) = &body {
                    fs::write(&destination, bytes).unwrap();
                }
                let err = prepare_database(&archive, &destination, fixture_bundle()).unwrap_err();
                assert_eq!(err.kind(), io::ErrorKind::WouldBlock);
                assert_eq!(fs::read(&sidecar).unwrap(), b"preserve");
                assert_eq!(fs::read(&destination).ok(), body);
                assert!(!fixture.0.join("vpic.sqlite.invalid-1").exists());
                assert!(!fixture.staging().exists());
            }
        }
    }

    #[test]
    fn bundled_archive_has_the_pinned_identity() {
        // This lib also builds as a module of the desktop package.
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join(file!());
        let archive = source
            .ancestors()
            .nth(4)
            .unwrap()
            .join("data/vpic.sqlite.xz");
        let mut file = open_archive(&archive, BUNDLED_VPIC.archive, &|| false).unwrap();
        assert_eq!(file.stream_position().unwrap(), 0);
    }

    #[test]
    fn non_file_archive_is_refused_without_staging() {
        let fixture = Fixture::new();
        let err =
            prepare_database(&fixture.0, &fixture.destination(), fixture_bundle()).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
        assert!(!fixture.staging().exists());
        assert!(!fixture.destination().exists());
    }

    #[test]
    fn matching_digest_does_not_replace_sqlite_header_check() {
        let fixture = Fixture::new();
        let invalid = vec![1; 32];
        let archive = fixture.archive(&invalid);
        let bundle = VpicBundle {
            database: identity(&invalid),
            ..fixture_bundle_for(&invalid)
        };
        let err = prepare_database(&archive, &fixture.destination(), bundle).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        assert!(!fixture.staging().exists());
        assert!(!fixture.destination().exists());
    }

    #[test]
    fn identity_mismatch_in_existing_database_preserves_original_and_recovers() {
        let fixture = Fixture::new();
        let destination = fixture.destination();
        fs::write(&destination, different_body()).unwrap();
        let archive = fixture.archive(&fixture_bytes());

        assert_eq!(
            prepare_database(&archive, &destination, fixture_bundle()).unwrap(),
            VpicPreparation::Installed
        );
        assert_eq!(fs::read(&destination).unwrap(), fixture_bytes());
        assert_eq!(
            fs::read(fixture.0.join("vpic.sqlite.invalid-1")).unwrap(),
            different_body()
        );
        assert!(!fixture.staging().exists());
    }

    #[test]
    fn identity_mismatch_in_staged_body_never_publishes() {
        let fixture = Fixture::new();
        let archive = fixture.archive(&different_body());
        let destination = fixture.destination();

        let error = prepare_database(
            &archive,
            &destination,
            fixture_bundle_for(&different_body()),
        )
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(!destination.exists());
        assert!(!fixture.staging().exists());
    }

    #[test]
    fn identity_mismatch_in_recompressed_archive_is_rejected_before_staging() {
        let fixture = Fixture::new();
        let archive = fixture.archive(&fixture_bytes());
        let original = fs::read(&archive).unwrap();
        let mut encoder = XzEncoder::new(Vec::new(), 4);
        encoder.write_all(&fixture_bytes()).unwrap();
        let other = encoder.finish().unwrap();
        assert_eq!(other.len(), original.len());
        assert_ne!(other, original);
        fs::write(&archive, other).unwrap();
        fs::write(fixture.staging(), b"preserve").unwrap();

        let error =
            prepare_database(&archive, &fixture.destination(), fixture_bundle()).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(!fixture.destination().exists());
        assert_eq!(fs::read(fixture.staging()).unwrap(), b"preserve");
    }

    #[test]
    fn identity_mismatch_in_archive_with_valid_payload_never_publishes() {
        let fixture = Fixture::new();
        let archive = fixture.archive(&fixture_bytes());
        let destination = fixture.destination();
        OpenOptions::new()
            .append(true)
            .open(&archive)
            .unwrap()
            .write_all(&[0; 4])
            .unwrap();

        let error = prepare_database(&archive, &destination, fixture_bundle()).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(!destination.exists());
        assert!(!fixture.staging().exists());
    }

    #[test]
    fn validated_fixture_is_published_once_and_reused_without_archive() {
        let fixture = Fixture::new();
        let bytes = fixture_bytes();
        let archive = fixture.archive(&bytes);
        let destination = fixture.destination();
        assert_eq!(
            prepare_database(&archive, &destination, fixture_bundle()).unwrap(),
            VpicPreparation::Installed
        );
        assert_eq!(fs::read(&destination).unwrap(), bytes);
        assert!(!fixture.staging().exists());
        fs::remove_file(&archive).unwrap();
        assert_eq!(
            prepare_database(&archive, &destination, fixture_bundle()).unwrap(),
            VpicPreparation::AlreadyPresent
        );
    }

    #[test]
    fn invalid_existing_database_is_preserved_aside_and_reinstalled() {
        let fixture = Fixture::new();
        let bytes = fixture_bytes();
        let archive = fixture.archive(&bytes);
        let destination = fixture.destination();
        // e.g. truncated by the legacy non-atomic installer
        fs::write(&destination, b"existing data").unwrap();
        assert_eq!(
            prepare_database(&archive, &destination, fixture_bundle()).unwrap(),
            VpicPreparation::Installed
        );
        assert_eq!(fs::read(&destination).unwrap(), bytes);
        assert_eq!(
            fs::read(fixture.0.join("vpic.sqlite.invalid-1")).unwrap(),
            b"existing data"
        );
        assert!(!fixture.staging().exists());
    }

    #[test]
    fn quarantine_never_overwrites_previous_preserved_files() {
        let fixture = Fixture::new();
        let bytes = fixture_bytes();
        let archive = fixture.archive(&bytes);
        let destination = fixture.destination();
        fs::write(fixture.0.join("vpic.sqlite.invalid-1"), b"older").unwrap();
        fs::write(&destination, b"newer").unwrap();
        assert!(prepare_database(&archive, &destination, fixture_bundle()).is_ok());
        assert_eq!(
            fs::read(fixture.0.join("vpic.sqlite.invalid-1")).unwrap(),
            b"older"
        );
        assert_eq!(
            fs::read(fixture.0.join("vpic.sqlite.invalid-2")).unwrap(),
            b"newer"
        );
        assert_eq!(fs::read(&destination).unwrap(), bytes);
    }

    #[test]
    fn invalid_archive_never_removes_existing_database_without_preserving_it() {
        let fixture = Fixture::new();
        let archive = fixture.0.join("broken.xz");
        fs::write(&archive, b"not an xz stream").unwrap();
        let destination = fixture.destination();
        fs::write(&destination, b"existing data").unwrap();
        assert!(prepare_database(&archive, &destination, fixture_bundle()).is_err());
        assert!(!destination.exists());
        assert_eq!(
            fs::read(fixture.0.join("vpic.sqlite.invalid-1")).unwrap(),
            b"existing data"
        );
        assert!(!fixture.staging().exists());
    }

    #[test]
    fn wrong_size_or_header_never_publishes() {
        for bytes in [vec![0; 32], fixture_bytes()[..20].to_vec(), vec![0; 64]] {
            let fixture = Fixture::new();
            let archive = fixture.archive(&bytes);
            assert!(
                prepare_database(&archive, &fixture.destination(), fixture_bundle_for(&bytes))
                    .is_err()
            );
            assert!(!fixture.destination().exists());
            assert!(!fixture.staging().exists());
        }
    }

    #[test]
    fn invalid_archive_does_not_leave_partial_database() {
        let fixture = Fixture::new();
        let archive = fixture.0.join("broken.xz");
        fs::write(&archive, b"not an xz stream").unwrap();
        assert!(prepare_database(
            &archive,
            &fixture.destination(),
            VpicBundle {
                archive: identity(b"not an xz stream"),
                ..fixture_bundle()
            }
        )
        .is_err());
        assert!(!fixture.destination().exists());
        assert!(!fixture.staging().exists());
    }

    #[test]
    fn decoder_memory_limit_rejects_archive_before_publication() {
        let fixture = Fixture::new();
        let archive = fixture.archive(&fixture_bytes());
        let destination = fixture.destination();

        assert!(
            prepare_database_with_memory_limit(&archive, &destination, fixture_bundle(), 1)
                .is_err()
        );
        assert!(!destination.exists());
        assert!(!fixture.staging().exists());
    }

    #[test]
    fn interrupted_staging_file_is_preserved_aside_and_installation_recovers() {
        let fixture = Fixture::new();
        let bytes = fixture_bytes();
        let archive = fixture.archive(&bytes);
        fs::write(fixture.staging(), b"interrupted").unwrap();
        assert_eq!(
            prepare_database(&archive, &fixture.destination(), fixture_bundle()).unwrap(),
            VpicPreparation::Installed
        );
        assert_eq!(fs::read(fixture.destination()).unwrap(), bytes);
        assert_eq!(
            fs::read(fixture.0.join("vpic.sqlite.installing.invalid-1")).unwrap(),
            b"interrupted"
        );
        assert!(!fixture.staging().exists());
    }

    #[test]
    fn non_file_staging_or_destination_is_refused() {
        let fixture = Fixture::new();
        let archive = fixture.archive(&fixture_bytes());
        fs::create_dir(fixture.staging()).unwrap();
        assert!(prepare_database(&archive, &fixture.destination(), fixture_bundle()).is_err());
        assert!(fixture.staging().is_dir());
        assert!(!fixture.destination().exists());
        fs::remove_dir(fixture.staging()).unwrap();
        fs::create_dir(fixture.destination()).unwrap();
        assert!(prepare_database(&archive, &fixture.destination(), fixture_bundle()).is_err());
        assert!(fixture.destination().is_dir());
    }

    #[test]
    fn concurrent_installation_never_touches_active_staging_or_destination() {
        let fixture = Fixture::new();
        let archive = fixture.archive(&fixture_bytes());
        let destination = fixture.destination();
        fs::write(fixture.staging(), b"active").unwrap();
        fs::write(&destination, b"old").unwrap();

        let active = acquire_install_lock(&destination).unwrap();
        let error = prepare_database(&archive, &destination, fixture_bundle()).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::WouldBlock);
        assert_eq!(fs::read(fixture.staging()).unwrap(), b"active");
        assert_eq!(fs::read(&destination).unwrap(), b"old");
        assert!(!fixture.0.join("vpic.sqlite.installing.invalid-1").exists());
        assert!(!fixture.0.join("vpic.sqlite.invalid-1").exists());

        drop(active);
        fs::remove_file(fixture.staging()).unwrap();
        assert_eq!(
            prepare_database(&archive, &destination, fixture_bundle()).unwrap(),
            VpicPreparation::Installed
        );
    }

    #[test]
    fn non_file_lock_path_is_refused() {
        let fixture = Fixture::new();
        let archive = fixture.archive(&fixture_bytes());
        fs::create_dir(fixture.0.join("vpic.sqlite.lock")).unwrap();
        assert!(prepare_database(&archive, &fixture.destination(), fixture_bundle()).is_err());
        assert!(!fixture.destination().exists());
    }

    const LOCK_CHILD_ENV: &str = "OBDIUM_VPIC_LOCK_CHILD_DESTINATION";

    /// Helper run only as a child process: holds the lock on the given
    /// destination until stdin closes or the process is killed.
    #[test]
    fn lock_holder_child() {
        let Some(destination) = std::env::var_os(LOCK_CHILD_ENV) else {
            return;
        };
        let _lock = acquire_install_lock(Path::new(&destination)).unwrap();
        println!("LOCKED");
        io::stdout().flush().unwrap();
        let _ = io::stdin().read_to_end(&mut Vec::new());
    }

    /// Returns the child and its stdout reader, which must outlive the child
    /// so the test harness can still write its summary.
    fn spawn_lock_holder(
        destination: &Path,
    ) -> (
        std::process::Child,
        io::BufReader<std::process::ChildStdout>,
    ) {
        use std::io::BufRead;
        use std::process::{Command, Stdio};
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "vin::vpic_install::tests::lock_holder_child",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(LOCK_CHILD_ENV, destination)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let stdout = child.stdout.take().unwrap();
        // Blocks until the child reports the lock; no sleeps.
        let mut reader = io::BufReader::new(stdout);
        let locked = (&mut reader)
            .lines()
            .map_while(Result::ok)
            .any(|line| line.contains("LOCKED"));
        assert!(locked, "child process did not acquire the lock");
        (child, reader)
    }

    #[test]
    fn another_process_holding_the_lock_blocks_installation_without_side_effects() {
        let fixture = Fixture::new();
        let archive = fixture.archive(&fixture_bytes());
        let destination = fixture.destination();
        fs::write(fixture.staging(), b"active in other process").unwrap();
        let (mut child, mut output) = spawn_lock_holder(&destination);

        let error = prepare_database(&archive, &destination, fixture_bundle()).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::WouldBlock);
        assert_eq!(
            fs::read(fixture.staging()).unwrap(),
            b"active in other process"
        );
        assert!(!destination.exists());
        assert!(!fixture.0.join("vpic.sqlite.installing.invalid-1").exists());

        drop(child.stdin.take());
        let _ = output.read_to_end(&mut Vec::new());
        assert!(child.wait().unwrap().success());
    }

    #[test]
    fn killed_owner_releases_the_lock_and_its_staging_file_is_recovered() {
        let fixture = Fixture::new();
        let bytes = fixture_bytes();
        let archive = fixture.archive(&bytes);
        let destination = fixture.destination();
        let (mut child, _output) = spawn_lock_holder(&destination);
        // The owner dies mid-installation, leaving its staging file behind.
        fs::write(fixture.staging(), b"interrupted owner").unwrap();
        child.kill().unwrap();
        child.wait().unwrap();

        assert_eq!(
            prepare_database(&archive, &destination, fixture_bundle()).unwrap(),
            VpicPreparation::Installed
        );
        assert_eq!(fs::read(&destination).unwrap(), bytes);
        assert_eq!(
            fs::read(fixture.0.join("vpic.sqlite.installing.invalid-1")).unwrap(),
            b"interrupted owner"
        );
    }

    #[test]
    fn a_held_lock_does_not_block_a_different_destination() {
        let fixture = Fixture::new();
        let bytes = fixture_bytes();
        let archive = fixture.archive(&bytes);
        let busy = fixture.destination();
        let other = fixture.0.join("other.sqlite");
        let _held = acquire_install_lock(&busy).unwrap();

        assert_eq!(
            prepare_database(&archive, &other, fixture_bundle()).unwrap(),
            VpicPreparation::Installed
        );
        assert_eq!(fs::read(&other).unwrap(), bytes);
        assert_eq!(
            prepare_database(&archive, &busy, fixture_bundle())
                .unwrap_err()
                .kind(),
            io::ErrorKind::WouldBlock
        );
    }
}
