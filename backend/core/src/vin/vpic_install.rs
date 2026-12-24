//! Offline VPIC preparation, independent of any desktop toolkit.
//! Call on an owned I/O worker, with trusted resource and app-data paths.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use xz2::{read::XzDecoder, stream::Stream};

const EXPECTED_BYTES: u64 = 1_453_146_112;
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
/// Size and signature checks are not a full integrity audit.
///
/// Installations for the same destination are mutually exclusive across
/// threads and processes through an OS lock on `<destination>.lock`. A
/// concurrent call fails with `ErrorKind::WouldBlock` without touching the
/// destination or the staging file of the active installation.
pub fn prepare_vpic_database(archive: &Path, destination: &Path) -> io::Result<VpicPreparation> {
    prepare_database(archive, destination, EXPECTED_BYTES)
}

fn validate(file: &mut File, expected: u64) -> io::Result<()> {
    if file.metadata()?.len() != expected {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Unexpected VPIC database size",
        ));
    }
    let mut header = [0; 16];
    file.read_exact(&mut header)?;
    if &header != SQLITE_HEADER {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Invalid SQLite file signature",
        ));
    }
    Ok(())
}

// The staging filename is reserved with create_new, never truncated. The
// destination directory must be controlled by the application/user.
struct StagingFile(PathBuf);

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
        let _ = fs::remove_file(&self.0);
    }
}

fn prepare_database(
    archive: &Path,
    destination: &Path,
    expected: u64,
) -> io::Result<VpicPreparation> {
    prepare_database_with_memory_limit(
        archive,
        destination,
        expected,
        XZ_DECODER_MEMORY_LIMIT_BYTES,
    )
}

fn prepare_database_with_memory_limit(
    archive: &Path,
    destination: &Path,
    expected: u64,
    decoder_memory_limit: u64,
) -> io::Result<VpicPreparation> {
    // Held for the whole check-quarantine-stage-publish sequence.
    let _lock = acquire_install_lock(destination)?;
    match fs::symlink_metadata(destination) {
        Ok(metadata) if metadata.is_file() => {
            match validate(&mut File::open(destination)?, expected) {
                Ok(()) => return Ok(VpicPreparation::AlreadyPresent),
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof
                    ) =>
                {
                    quarantine(destination)?;
                }
                Err(error) => return Err(error),
            }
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

    let limit = expected
        .checked_add(1)
        .ok_or_else(|| io::Error::other("Invalid VPIC size limit"))?;
    let input = File::open(archive)?;
    let staging_path = staging_path(destination);
    let open_staging = || {
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&staging_path)
    };
    let mut output = match open_staging() {
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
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
    let staging = StagingFile(staging_path);

    let stream = Stream::new_stream_decoder(decoder_memory_limit, 0).map_err(io::Error::other)?;
    let decoder = XzDecoder::new_stream(input, stream);
    let count = io::copy(&mut decoder.take(limit), &mut output)?;
    if count != expected {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Unexpected decompressed VPIC size",
        ));
    }
    output.flush()?;
    output.sync_all()?;
    drop(output);
    validate(&mut File::open(&staging.0)?, expected)?;

    // Same-directory hard link publishes the validated file without clobbering
    // a destination created by another process. Unsupported filesystems fail
    // safely; no rename-over-existing fallback.
    fs::hard_link(&staging.0, destination)?;
    Ok(VpicPreparation::Installed)
}

#[cfg(test)]
mod tests {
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

    #[test]
    fn validated_fixture_is_published_once_and_reused_without_archive() {
        let fixture = Fixture::new();
        let bytes = fixture_bytes();
        let archive = fixture.archive(&bytes);
        let destination = fixture.destination();
        assert_eq!(
            prepare_database(&archive, &destination, 32).unwrap(),
            VpicPreparation::Installed
        );
        assert_eq!(fs::read(&destination).unwrap(), bytes);
        assert!(!fixture.staging().exists());
        fs::remove_file(&archive).unwrap();
        assert_eq!(
            prepare_database(&archive, &destination, 32).unwrap(),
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
            prepare_database(&archive, &destination, 32).unwrap(),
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
        assert!(prepare_database(&archive, &destination, 32).is_ok());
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
        assert!(prepare_database(&archive, &destination, 32).is_err());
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
            assert!(prepare_database(&archive, &fixture.destination(), 32).is_err());
            assert!(!fixture.destination().exists());
            assert!(!fixture.staging().exists());
        }
    }

    #[test]
    fn invalid_archive_does_not_leave_partial_database() {
        let fixture = Fixture::new();
        let archive = fixture.0.join("broken.xz");
        fs::write(&archive, b"not an xz stream").unwrap();
        assert!(prepare_database(&archive, &fixture.destination(), 32).is_err());
        assert!(!fixture.destination().exists());
        assert!(!fixture.staging().exists());
    }

    #[test]
    fn decoder_memory_limit_rejects_archive_before_publication() {
        let fixture = Fixture::new();
        let archive = fixture.archive(&fixture_bytes());
        let destination = fixture.destination();

        assert!(prepare_database_with_memory_limit(&archive, &destination, 32, 1).is_err());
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
            prepare_database(&archive, &fixture.destination(), 32).unwrap(),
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
        assert!(prepare_database(&archive, &fixture.destination(), 32).is_err());
        assert!(fixture.staging().is_dir());
        assert!(!fixture.destination().exists());
        fs::remove_dir(fixture.staging()).unwrap();
        fs::create_dir(fixture.destination()).unwrap();
        assert!(prepare_database(&archive, &fixture.destination(), 32).is_err());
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
        let error = prepare_database(&archive, &destination, 32).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::WouldBlock);
        assert_eq!(fs::read(fixture.staging()).unwrap(), b"active");
        assert_eq!(fs::read(&destination).unwrap(), b"old");
        assert!(!fixture.0.join("vpic.sqlite.installing.invalid-1").exists());
        assert!(!fixture.0.join("vpic.sqlite.invalid-1").exists());

        drop(active);
        fs::remove_file(fixture.staging()).unwrap();
        assert_eq!(
            prepare_database(&archive, &destination, 32).unwrap(),
            VpicPreparation::Installed
        );
    }

    #[test]
    fn non_file_lock_path_is_refused() {
        let fixture = Fixture::new();
        let archive = fixture.archive(&fixture_bytes());
        fs::create_dir(fixture.0.join("vpic.sqlite.lock")).unwrap();
        assert!(prepare_database(&archive, &fixture.destination(), 32).is_err());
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

        let error = prepare_database(&archive, &destination, 32).unwrap_err();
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
            prepare_database(&archive, &destination, 32).unwrap(),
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
            prepare_database(&archive, &other, 32).unwrap(),
            VpicPreparation::Installed
        );
        assert_eq!(fs::read(&other).unwrap(), bytes);
        assert_eq!(
            prepare_database(&archive, &busy, 32).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
    }
}
