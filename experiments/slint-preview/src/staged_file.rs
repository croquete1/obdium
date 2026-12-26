//! Private, same-directory staging shared by preferences and manual exports.
use std::fs::{self, OpenOptions};
use std::io::{self, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

#[cfg(unix)]
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
#[cfg(windows)]
use std::os::windows::fs::OpenOptionsExt;

static SEQUENCE: AtomicU64 = AtomicU64::new(0);

pub(super) struct TemporaryFile {
    path: PathBuf,
    held: Option<fs::File>,
}

impl TemporaryFile {
    pub(super) fn write(directory: &Path, bytes: &[u8]) -> io::Result<Self> {
        let stage = Self::write_for_link(directory, bytes)?;
        // Preference commits use rename, which needs delete access on Windows.
        #[cfg(windows)]
        let stage = {
            let mut stage = stage;
            drop(stage.held.take());
            stage
        };
        Ok(stage)
    }

    pub(super) fn write_for_link(directory: &Path, bytes: &[u8]) -> io::Result<Self> {
        for _ in 0..32 {
            let sequence = SEQUENCE.fetch_add(1, Ordering::Relaxed);
            let path = directory.join(format!(".obdium-{}-{sequence}.tmp", std::process::id()));
            let mut options = OpenOptions::new();
            options.read(true).write(true).create_new(true);
            // Keep the original file open until its hard link has been checked.
            #[cfg(windows)]
            options.share_mode(0);
            #[cfg(unix)]
            options.mode(0o600);
            let file = match options.open(&path) {
                Ok(file) => file,
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            };
            let temporary = Self {
                path,
                held: Some(file),
            };
            let mut file = temporary.handle()?;
            file.write_all(bytes)?;
            file.sync_all()?;
            return Ok(temporary);
        }
        Err(io::ErrorKind::AlreadyExists.into())
    }

    pub(super) fn path(&self) -> &Path {
        &self.path
    }

    fn handle(&self) -> io::Result<&fs::File> {
        self.held
            .as_ref()
            .ok_or_else(|| io::ErrorKind::NotFound.into())
    }

    fn names_original_file(&self, path: &Path) -> bool {
        let Ok(found) = fs::symlink_metadata(path) else {
            return false;
        };
        #[cfg(unix)]
        {
            let Ok(expected) = self.handle().and_then(fs::File::metadata) else {
                return false;
            };
            if (found.dev(), found.ino()) != (expected.dev(), expected.ino()) {
                return false;
            }
        }
        found.is_file()
    }

    pub(super) fn verifies(&self, path: &Path, bytes: &[u8]) -> bool {
        let Ok(mut file) = self.handle() else {
            return false;
        };
        if !self.names_original_file(path)
            || !file
                .metadata()
                .is_ok_and(|info| info.len() == bytes.len() as u64)
        {
            return false;
        }
        // Never open a potentially substituted path for read-back.
        // A recording may occupy 16 MiB. Verify it without duplicating it.
        let mut block = [0_u8; 8192];
        file.rewind().is_ok()
            && bytes.chunks(block.len()).all(|expected| {
                let read = &mut block[..expected.len()];
                file.read_exact(read).is_ok() && read == expected
            })
            && file
                .metadata()
                .is_ok_and(|info| info.len() == bytes.len() as u64)
    }
}

impl Drop for TemporaryFile {
    fn drop(&mut self) {
        if self.names_original_file(&self.path) {
            drop(self.held.take());
            let _ = fs::remove_file(&self.path);
        }
    }
}
