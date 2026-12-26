//! Platform contract for the manual catalogue installation preflight.

use std::{io, path::Path};

pub(super) fn available_bytes(directory: &Path) -> io::Result<u64> {
    let stats = fs4::statvfs(directory)?;
    checked_capacity(
        stats.available_space(),
        stats.free_space(),
        stats.allocation_granularity(),
    )
}

fn checked_capacity(available: u64, free: u64, granularity: u64) -> io::Result<u64> {
    if granularity == 0 || available > free || available == u64::MAX {
        return Err(io::Error::other("Invalid catalogue volume statistics"));
    }
    Ok(available)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{env, fs};

    #[test]
    fn preflight_uses_the_user_quota_and_rejects_unknown_capacity() {
        assert_eq!(checked_capacity(4096, 32768, 4096).unwrap(), 4096);
        assert_eq!(checked_capacity(0, 32768, 4096).unwrap(), 0);
        assert!(checked_capacity(8192, 4096, 4096).is_err());
        assert!(checked_capacity(4096, 32768, 0).is_err());
        assert!(checked_capacity(u64::MAX, u64::MAX, 4096).is_err());
    }

    #[test]
    fn catalogue_capacity_is_available_to_the_current_user_without_writing_a_probe(
    ) -> io::Result<()> {
        let dir = env::temp_dir().join(format!("obdium-vpic-espaço-{}", std::process::id()));
        fs::create_dir(&dir)?;
        let stats = fs4::statvfs(&dir);
        let usable = available_bytes(&dir);
        // Fails if the preflight leaves any files behind.
        fs::remove_dir(&dir)?;
        let stats = stats?;
        assert!(stats.allocation_granularity() > 0);
        assert!(stats.available_space() <= stats.free_space());
        // Capacity can change between calls, so compare only the same snapshot.
        usable?;
        Ok(())
    }
}
