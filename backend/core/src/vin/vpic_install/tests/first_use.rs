use super::*;
use crate::RuntimePaths;
use std::cell::Cell;
use VpicInstallError::*;

fn paths(fixture: &Fixture) -> RuntimePaths {
    RuntimePaths::new(fixture.0.join("resources"), fixture.0.join("app")).unwrap()
}

fn package(fixture: &Fixture, body: &[u8]) -> (RuntimePaths, VpicBundle) {
    let paths = paths(fixture);
    fs::create_dir(paths.resource_data_dir()).unwrap();
    fs::rename(fixture.archive(body), paths.vpic_archive()).unwrap();
    let bundle = VpicBundle {
        database: identity(body),
        archive: identity(&fs::read(paths.vpic_archive()).unwrap()),
    };
    (paths, bundle)
}

#[test]
fn first_install_checks_space_for_this_user_before_touching_the_archive() {
    let fixture = Fixture::new();
    let paths = paths(&fixture);
    assert_eq!(
        install_vpic_if_missing(&paths, &|_| Ok(u64::MAX), &|| true),
        Err(Cancelled)
    );
    assert!(!paths.app_data_dir().exists());
    // No archive exists. An attempt to open it would mask the capacity outcome.
    assert_eq!(
        install_vpic_if_missing(
            &paths,
            &|dir| {
                assert_eq!(dir, paths.app_data_dir());
                assert!(dir.is_dir());
                assert_eq!(
                    acquire_install_lock(&paths.vpic_database())
                        .err()
                        .unwrap()
                        .kind(),
                    io::ErrorKind::WouldBlock
                );
                Ok(VPIC_DATABASE_BYTES - 1)
            },
            &|| false
        ),
        Err(InsufficientSpace)
    );
    assert_eq!(
        install_vpic_if_missing(&paths, &|_| Err(io::Error::other("no capacity")), &|| false),
        Err(SpaceUnavailable)
    );
    assert!(!paths.vpic_database().exists());
    assert!(!staging_path(&paths.vpic_database()).exists());
}

#[test]
fn first_install_accepts_the_exact_size_and_never_takes_over_recovery() {
    let fixture = Fixture::new();
    let body = fixture_bytes();
    let (paths, bundle) = package(&fixture, &body);
    let install =
        || first_install::install(&paths, bundle, &|_| Ok(bundle.database.bytes), &|| false);
    install().unwrap();
    assert_eq!(fs::read(paths.vpic_database()).unwrap(), body);
    assert_eq!(install(), Err(ExistingFiles));
    fs::write(paths.vpic_database(), different_body()).unwrap();
    assert_eq!(install(), Err(ExistingFiles));
    assert_eq!(fs::read(paths.vpic_database()).unwrap(), different_body());
    assert!(!paths.app_data_dir().join("vpic.sqlite.invalid-1").exists());
    assert!(!staging_path(&paths.vpic_database()).exists());
}

#[test]
fn first_install_respects_a_busy_destination_and_interrupted_staging() {
    let fixture = Fixture::new();
    let (paths, bundle) = package(&fixture, &fixture_bytes());
    paths.ensure_app_data_dir().unwrap();
    let install = || first_install::install(&paths, bundle, &|_| Ok(u64::MAX), &|| false);
    let owner = acquire_install_lock(&paths.vpic_database()).unwrap();
    assert_eq!(install(), Err(Busy));
    drop(owner);
    for name in [
        "vpic.sqlite.installing",
        "vpic.sqlite-wal",
        "vpic.sqlite-shm",
        "vpic.sqlite-journal",
    ] {
        let path = paths.app_data_dir().join(name);
        fs::write(&path, b"preserve").unwrap();
        assert_eq!(install(), Err(ExistingFiles));
        assert_eq!(fs::read(&path).unwrap(), b"preserve");
        assert!(!paths.vpic_database().exists());
        fs::remove_file(path).unwrap();
    }
}

#[test]
fn first_install_preserves_files_created_after_preflight() {
    for name in ["vpic.sqlite", "vpic.sqlite.installing", "vpic.sqlite-wal"] {
        let fixture = Fixture::new();
        let (paths, bundle) = package(&fixture, &fixture_bytes());
        let path = paths.app_data_dir().join(name);
        let result = first_install::install(
            &paths,
            bundle,
            &|_| {
                fs::write(&path, b"new owner")?;
                Ok(u64::MAX)
            },
            &|| false,
        );
        assert_eq!(result, Err(ExistingFiles), "{name}");
        assert_eq!(fs::read(&path).unwrap(), b"new owner");
        if name != "vpic.sqlite" {
            assert!(!paths.vpic_database().exists());
        }
        if name != "vpic.sqlite.installing" {
            assert!(!staging_path(&paths.vpic_database()).exists());
        }
    }
}

#[test]
fn first_install_cancels_mid_extraction_and_can_retry() {
    let fixture = Fixture::new();
    let mut body = fixture_bytes();
    body.resize(2 * 1024 * 1024, 7);
    let (paths, bundle) = package(&fixture, &body);
    let staging = staging_path(&paths.vpic_database());
    let partial = Cell::new(false);
    let result = first_install::install(&paths, bundle, &|_| Ok(u64::MAX), &|| {
        if fs::metadata(&staging)
            .is_ok_and(|meta| meta.len() > 0 && meta.len() < bundle.database.bytes)
        {
            partial.set(true);
        }
        partial.get()
    });
    assert!(partial.get());
    assert_eq!(result, Err(Cancelled));
    assert!(!paths.vpic_database().exists());
    assert!(!staging.exists());
    first_install::install(&paths, bundle, &|_| Ok(u64::MAX), &|| false).unwrap();
    assert_eq!(fs::read(paths.vpic_database()).unwrap(), body);
}

fn last_checkpoint(paths: &RuntimePaths, bundle: VpicBundle) -> usize {
    let checks = Cell::new(0);
    first_install::install(paths, bundle, &|_| Ok(u64::MAX), &|| {
        checks.set(checks.get() + 1);
        false
    })
    .unwrap();
    fs::remove_file(paths.vpic_database()).unwrap();
    checks.get()
}

#[test]
fn first_install_never_pairs_a_fresh_catalogue_with_a_late_journal() {
    let fixture = Fixture::new();
    let (paths, bundle) = package(&fixture, &fixture_bytes());
    let stop = last_checkpoint(&paths, bundle);
    let journal = paths.app_data_dir().join("vpic.sqlite-journal");
    let checks = Cell::new(0);
    let result = first_install::install(&paths, bundle, &|_| Ok(u64::MAX), &|| {
        checks.set(checks.get() + 1);
        if checks.get() == stop {
            fs::write(&journal, b"preserve").unwrap();
        }
        false
    });
    assert_eq!(result, Err(ExistingFiles));
    assert_eq!(fs::read(journal).unwrap(), b"preserve");
    assert!(!paths.vpic_database().exists());
    assert!(!staging_path(&paths.vpic_database()).exists());
}

#[test]
fn first_install_never_publishes_or_removes_an_exchanged_staging_file() {
    let fixture = Fixture::new();
    let (paths, bundle) = package(&fixture, &fixture_bytes());
    let stop = last_checkpoint(&paths, bundle);
    let staging = staging_path(&paths.vpic_database());
    let checks = Cell::new(0);
    let swapped = Cell::new(false);
    let result = first_install::install(&paths, bundle, &|_| Ok(u64::MAX), &|| {
        checks.set(checks.get() + 1);
        if checks.get() == stop && fs::rename(&staging, fixture.0.join("original")).is_ok() {
            fs::write(&staging, different_body()).unwrap();
            swapped.set(true);
        }
        false
    });
    assert_eq!(swapped.get(), cfg!(unix));
    if swapped.get() {
        assert_eq!(result, Err(ExistingFiles));
        assert_eq!(fs::read(staging).unwrap(), different_body());
        assert!(!paths.vpic_database().exists());
    } else {
        // Windows holds the staging handle without write or deletion sharing.
        assert_eq!(result, Ok(()));
        assert_eq!(fs::read(paths.vpic_database()).unwrap(), fixture_bytes());
    }
}

#[test]
fn first_install_cancellation_at_the_last_checkpoint_never_publishes() {
    let fixture = Fixture::new();
    let (paths, bundle) = package(&fixture, &fixture_bytes());
    let checks = Cell::new(0);
    let stop = last_checkpoint(&paths, bundle);
    let result = first_install::install(&paths, bundle, &|_| Ok(u64::MAX), &|| {
        checks.set(checks.get() + 1);
        checks.get() == stop
    });
    assert_eq!(result, Err(Cancelled));
    assert!(!paths.vpic_database().exists());
    assert!(!staging_path(&paths.vpic_database()).exists());
}

#[test]
fn first_install_does_not_publish_divergent_bytes() {
    let fixture = Fixture::new();
    let (paths, mut bundle) = package(&fixture, &fixture_bytes());
    bundle.database.sha256[0] ^= 1;
    let install = || first_install::install(&paths, bundle, &|_| Ok(u64::MAX), &|| false);
    assert_eq!(install(), Err(InvalidArchive));
    fs::write(paths.vpic_archive(), b"different").unwrap();
    assert_eq!(install(), Err(InvalidArchive));
    assert!(!paths.vpic_database().exists());
    assert!(!staging_path(&paths.vpic_database()).exists());
}
