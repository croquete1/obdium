use super::*;
use crate::vin::{CatalogueValue, VehicleField, VIN};
use crate::RuntimePaths;
use std::cell::Cell;
use VpicLookupError::*;

const INPUT: &str = "ABC12345AW1234567";

fn approved_fixture() -> (Fixture, FileIdentity) {
    let fixture = Fixture::new();
    let path = fixture.destination();
    let con = sqlite::Connection::open(&path).unwrap();
    con.execute(include_str!("../../profile/fixture.sql"))
        .unwrap();
    drop(con);
    let expected = identity(&fs::read(path).unwrap());
    (fixture, expected)
}

fn read_profile(
    fixture: &Fixture,
    expected: FileIdentity,
) -> Result<crate::vin::VehicleProfile, VpicLookupError> {
    reader::read_verified(
        VIN::new_offline(INPUT).unwrap(),
        &fixture.destination(),
        expected,
        &|| false,
    )
}

#[test]
fn public_lookup_rejects_bad_input_and_never_installs_or_repairs() {
    let fixture = Fixture::new();
    let paths = RuntimePaths::new(fixture.0.join("resources"), fixture.0.join("profile")).unwrap();
    for invalid in ["short", "ABC12345IW1234567", &"X".repeat(8192)] {
        assert_eq!(
            lookup_vehicle_profile(&paths, invalid, &|| false),
            Err(InvalidInput)
        );
    }
    assert_eq!(
        lookup_vehicle_profile(&paths, INPUT, &|| true),
        Err(Cancelled)
    );
    assert_eq!(
        lookup_vehicle_profile(&paths, INPUT, &|| false),
        Err(NotInstalled)
    );
    assert!(!paths.app_data_dir().exists());
    paths.ensure_app_data_dir().unwrap();
    fs::write(paths.vpic_database(), b"preserve").unwrap();
    assert_eq!(
        lookup_vehicle_profile(&paths, INPUT, &|| false),
        Err(UnknownDatabase)
    );
    assert_eq!(fs::read(paths.vpic_database()).unwrap(), b"preserve");
    assert!(!paths.app_data_dir().join("vpic.sqlite.invalid-1").exists());
    assert!(!paths.app_data_dir().join("vpic.sqlite.installing").exists());
}

#[test]
fn catalogue_read_does_not_require_a_north_american_check_digit_or_modify_the_database() {
    let (fixture, expected) = approved_fixture();
    let before = fs::read(fixture.destination()).unwrap();
    assert!(VIN::new_offline(INPUT).unwrap().checksum().is_err());
    let profile = read_profile(&fixture, expected).unwrap();
    assert!(profile
        .readings
        .contains(&(VehicleField::Seats, Ok(CatalogueValue::Integer(5)))));
    assert!(!format!("{profile:?}").contains(INPUT));
    assert_eq!(fs::read(fixture.destination()).unwrap(), before);
    require_standalone_database(&fixture.destination()).unwrap();
    assert!(acquire_install_lock(&fixture.destination()).is_ok());
}

#[test]
fn repeated_reads_verify_the_pinned_bytes_once_per_on_disk_identity() {
    use std::sync::atomic::Ordering;
    let (fixture, expected) = approved_fixture();
    let destination = fixture.destination();
    reader::reset_verification_cache();

    let cached_read = || {
        reader::read_verified_cached(
            VIN::new_offline(INPUT).unwrap(),
            &destination,
            expected,
            &|| false,
        )
    };
    let hashes = || reader::VERIFICATION_HASHES.load(Ordering::Relaxed);

    // First lookup verifies the full file.
    let before = hashes();
    cached_read().unwrap();
    assert_eq!(hashes(), before + 1);

    // Repeating the lookup of the unchanged catalogue trusts the record and
    // does not re-hash it, while still returning the profile.
    assert!(cached_read()
        .unwrap()
        .readings
        .iter()
        .any(|reading| matches!(
            reading,
            (VehicleField::Seats, Ok(CatalogueValue::Integer(5)))
        )));
    assert_eq!(hashes(), before + 1);

    // Any change to the file changes its identity, so the next lookup verifies
    // again and rejects bytes that no longer match the pinned database.
    let mut bytes = fs::read(&destination).unwrap();
    let middle = bytes.len() / 2;
    bytes[middle] ^= 1;
    std::thread::sleep(std::time::Duration::from_millis(10));
    fs::write(&destination, &bytes).unwrap();
    assert_eq!(cached_read(), Err(UnknownDatabase));
    assert_eq!(hashes(), before + 2);
    assert_eq!(fs::read(&destination).unwrap(), bytes);
}

#[test]
fn catalogue_read_requires_the_pinned_bytes_a_free_lock_and_no_sidecars() {
    let (fixture, expected) = approved_fixture();
    let destination = fixture.destination();
    let owner = acquire_install_lock(&destination).unwrap();
    assert_eq!(read_profile(&fixture, expected), Err(Busy));
    drop(owner);
    for suffix in ["-wal", "-shm", "-journal"] {
        let sidecar = fixture.0.join(format!("vpic.sqlite{suffix}"));
        fs::write(&sidecar, b"preserve").unwrap();
        assert_eq!(read_profile(&fixture, expected), Err(UnsafeFiles));
        assert_eq!(fs::read(&sidecar).unwrap(), b"preserve");
        fs::remove_file(sidecar).unwrap();
    }
    let mut bytes = fs::read(&destination).unwrap();
    bytes[50] ^= 1;
    fs::write(&destination, &bytes).unwrap();
    assert_eq!(read_profile(&fixture, expected), Err(UnknownDatabase));
    assert_eq!(fs::read(&destination).unwrap(), bytes);
}

#[test]
fn cancellation_during_verification_releases_the_lock_and_publishes_nothing() {
    let (fixture, _) = approved_fixture();
    let destination = fixture.destination();
    let con = sqlite::Connection::open(&destination).unwrap();
    con.execute("CREATE TABLE Padding AS SELECT zeroblob(2097152) AS data;")
        .unwrap();
    drop(con);
    let expected = identity(&fs::read(&destination).unwrap());
    let checks = Cell::new(0);
    let result = reader::read_verified(
        VIN::new_offline(INPUT).unwrap(),
        &destination,
        expected,
        &|| {
            checks.set(checks.get() + 1);
            checks.get() >= 3
        },
    );
    assert_eq!(result, Err(Cancelled));
    assert!(read_profile(&fixture, expected).is_ok());
}

#[test]
fn sidecar_appearing_during_verified_read_refuses_publication() {
    let (fixture, expected) = approved_fixture();
    let destination = fixture.destination();
    let sidecar = fixture.0.join("vpic.sqlite-wal");
    let checks = Cell::new(0);
    // Replay the same read, adding the journal at the last cancellation checkpoint.
    reader::read_verified(
        VIN::new_offline(INPUT).unwrap(),
        &destination,
        expected,
        &|| {
            checks.set(checks.get() + 1);
            false
        },
    )
    .unwrap();
    let final_check = checks.replace(0);
    let result = reader::read_verified(
        VIN::new_offline(INPUT).unwrap(),
        &destination,
        expected,
        &|| {
            checks.set(checks.get() + 1);
            if checks.get() == final_check {
                fs::write(&sidecar, b"preserve").unwrap();
            }
            false
        },
    );
    assert_eq!(result, Err(UnsafeFiles));
    assert_eq!(fs::read(&sidecar).unwrap(), b"preserve");
}

#[test]
fn catalogue_read_rejects_non_files_before_creating_a_lock() {
    let fixture = Fixture::new();
    let path = fixture.destination();
    fs::create_dir(&path).unwrap();
    assert_eq!(
        read_profile(&fixture, fixture_bundle().database),
        Err(UnsafeFiles)
    );
    assert!(!lock_path(&path).exists());
}

#[cfg(unix)]
#[test]
fn catalogue_read_rejects_a_link_to_an_approved_database() {
    let (fixture, expected) = approved_fixture();
    let destination = fixture.destination();
    let target = fixture.0.join("other.sqlite");
    fs::rename(&destination, &target).unwrap();
    std::os::unix::fs::symlink(&target, &destination).unwrap();
    assert_eq!(read_profile(&fixture, expected), Err(UnsafeFiles));
    assert!(target.is_file());
    assert!(!lock_path(&destination).exists());
}
