use super::CatalogueValue::{Decimal, Integer, Text};
use super::FieldProblem::{Ambiguous, Invalid, Missing, Unavailable, Unsupported};
use super::VehicleField::*;
use super::*;
use std::collections::HashMap;

const FIXTURE_VIN: &str = "ABC123456W1234567";

fn fixture() -> VIN {
    let con = sqlite::Connection::open(":memory:").unwrap();
    con.execute(include_str!("fixture.sql")).unwrap();
    let mut vin = VIN::new_offline(FIXTURE_VIN).unwrap();
    vin.vpic_db_con = Some(con);
    vin
}

fn readings(vin: &VIN) -> HashMap<VehicleField, Reading> {
    let fields = read_fields(vin)
        .readings
        .into_iter()
        .collect::<HashMap<_, _>>();
    assert_eq!(fields.len(), 41);
    fields
}

#[test]
fn profile_matches_all_vehicle_fields_without_positional_assumptions() {
    let vin = fixture();
    let expected = [
        (Make, Text("Maker".into())),
        (Manufacturer, Text("Factory".into())),
        (Model, Text("Small".into())),
        (ModelYear, Integer(1998)),
        (EngineModel, Text("E5".into())),
        (Cylinders, Integer(4)),
        (Axles, Integer(3)),
        (TractionControl, Text("Traction".into())),
        (PlantCountry, Text("Country".into())),
        (PlantCity, Text("City".into())),
        (PlantState, Text("Region".into())),
        (HeadlampSwitching, Text("Lights".into())),
        (DynamicBrakeSupport, Text("DBS".into())),
        (KneeAirbags, Text("Both".into())),
        (SideAirbags, Text("Row one".into())),
        (BodyClass, Text("Estate".into())),
        (FuelType, Text("Petrol".into())),
        (FuelDelivery, Text("Injection".into())),
        (EngineManufacturer, Text("Motors".into())),
        (Abs, Text("ABS".into())),
        (Transmission, Text("Manual".into())),
        (Steering, Text("Left".into())),
        (KeylessIgnition, Text("Keyless".into())),
        (TopSpeedMph, Integer(91)),
        (DaytimeLights, Text("DRL".into())),
        (WindowAutoReverse, Text("Windows".into())),
        (FrontAirbags, Text("Driver".into())),
        (FrontWheelInches, Integer(15)),
        (RearWheelInches, Integer(16)),
        (CrashNotification, Text("ACN".into())),
        (Trim, Text("Edition".into())),
        (TransmissionSpeeds, Integer(6)),
        (BasePriceDollars, Decimal(12000.50)),
        (SeatRows, Integer(2)),
        (Seats, Integer(5)),
        (Brakes, Text("Hydraulic".into())),
        (DisplacementLitres, Decimal(1.6)),
        (GrossWeightRating, Text("Light".into())),
        (CurtainAirbags, Text("Row two".into())),
        (ReversingCamera, Text("Camera".into())),
        (DriveType, Text("Front".into())),
    ];
    let expected = expected
        .into_iter()
        .map(|(key, value)| (key, Ok(value)))
        .collect();
    assert_eq!(readings(&vin), expected);
    vin.vpic_connection()
        .unwrap()
        .execute("PRAGMA reverse_unordered_selects=ON")
        .unwrap();
    assert_eq!(readings(&vin), expected);
}

#[test]
fn missing_or_conflicting_plant_evidence_is_not_an_applicability_claim() {
    let vin = fixture();
    let con = vin.vpic_connection().unwrap();
    con.execute("DELETE FROM Pattern WHERE ElementId=77")
        .unwrap();
    assert_eq!(readings(&vin)[&PlantState], Err(Missing));
    con.execute(
        "INSERT INTO Pattern (VinSchemaId,Keys,ElementId,AttributeId) VALUES
        (10,'12345',77,'East'), (10,'12345',77,'West');",
    )
    .unwrap();
    assert_eq!(readings(&vin)[&PlantState], Err(Ambiguous));
}

#[test]
fn partial_failures_do_not_become_defaults_or_erase_other_evidence() {
    let vin = fixture();
    vin.vpic_connection()
        .unwrap()
        .execute(
            "DELETE FROM Element WHERE Id=104;
         DROP TABLE FuelType;
         UPDATE Pattern SET AttributeId='-1' WHERE ElementId=9;
         UPDATE Pattern SET AttributeId='0' WHERE ElementId=13;
         UPDATE VehicleSpecPattern SET AttributeId='NaN' WHERE ElementId=136;
         UPDATE VehicleSpecPattern SET AttributeId='0' WHERE ElementId=119;
         UPDATE Pattern SET AttributeId='invalid'||char(10)||'line' WHERE ElementId=31;
         UPDATE Pattern SET AttributeId=hex(zeroblob(257)) WHERE ElementId=18;
         UPDATE Pattern SET AttributeId=char(8238)||'name' WHERE ElementId=146;
         INSERT INTO Make VALUES (9,'Other');",
        )
        .unwrap();
    let data = readings(&vin);
    assert_eq!(data[&ReversingCamera], Err(Unsupported));
    assert_eq!(data[&FuelType], Err(Unavailable));
    assert_eq!(data[&Make], Err(Ambiguous));
    for field in [
        Cylinders,
        BasePriceDollars,
        PlantCity,
        EngineModel,
        EngineManufacturer,
    ] {
        assert_eq!(data[&field], Err(Invalid), "{field:?}");
    }
    assert_eq!(data[&DisplacementLitres], Ok(Decimal(0.0)));
    assert_eq!(data[&FrontWheelInches], Ok(Integer(0)));
    assert_eq!(data[&ModelYear], Ok(Integer(1998)));
    assert_eq!(data[&PlantState], Ok(Text("Region".into())));
}

#[test]
fn ambiguous_year_blocks_dependent_values_but_not_wmi_evidence() {
    let vin = fixture();
    vin.vpic_connection()
        .unwrap()
        .execute("INSERT INTO Wmi_VinSchema VALUES (1,10,1,2028,2028)")
        .unwrap();
    let data = readings(&vin);
    assert_eq!(data[&Manufacturer], Ok(Text("Factory".into())));
    assert_eq!(data[&Make], Ok(Text("Maker".into())));
    for field in [ModelYear, Model, Seats, EngineModel, PlantState, Abs] {
        assert_eq!(data[&field], Err(Ambiguous), "{field:?}");
    }
}

struct Catalogue(std::path::PathBuf);

impl Catalogue {
    fn new() -> (Self, sqlite::Connection) {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let directory = std::env::temp_dir().join(format!(
            "obdium-vpic-snapshot-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&directory).unwrap();
        let fixture = Self(directory);
        let writer = sqlite::Connection::open(fixture.path()).unwrap();
        writer
            .execute(concat!("BEGIN;", include_str!("fixture.sql"), "COMMIT;"))
            .unwrap();
        (fixture, writer)
    }

    fn path(&self) -> std::path::PathBuf {
        self.0.join("catalogue.sqlite")
    }

    fn vin(&self) -> VIN {
        VIN::new_with_database_path(FIXTURE_VIN, self.path()).unwrap()
    }
}

impl Drop for Catalogue {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn legacy_snapshot_pins_one_revision_before_the_first_field_and_refreshes_next_time() {
    let (catalogue, writer) = Catalogue::new();
    writer
        .execute("PRAGMA journal_mode=WAL; UPDATE Make SET Name='First'")
        .unwrap();
    let snapshot = catalogue.vin().into_read_snapshot().unwrap();
    writer
        .execute("BEGIN; UPDATE Make SET Name='Second'; UPDATE Model SET Name='Revised'; COMMIT;")
        .unwrap();
    assert_eq!(snapshot.get_vehicle_make().unwrap(), "First");
    assert_eq!(snapshot.get_vehicle_model().unwrap(), "Small");
    let newer = catalogue.vin().into_legacy_readings().unwrap();
    assert!(newer.contains(&(Make, Ok(Text("Second".into())))));
    assert!(newer.contains(&(Model, Ok(Text("Revised".into())))));
}

#[test]
fn early_exit_and_failed_reads_release_the_reader_and_allow_recovery() {
    const SQLITE_BUSY: isize = 5;
    let (catalogue, writer) = Catalogue::new();
    writer.execute("PRAGMA journal_mode=DELETE").unwrap();
    let snapshot = catalogue.vin().into_read_snapshot().unwrap();
    assert_eq!(
        writer.execute("BEGIN EXCLUSIVE").unwrap_err().code,
        Some(SQLITE_BUSY)
    );
    // Abandon an in-flight read before collecting the fields.
    drop(snapshot);
    writer.execute("BEGIN EXCLUSIVE").unwrap();
    assert_eq!(catalogue.vin().into_legacy_readings(), Err(Unavailable));
    writer.execute("ROLLBACK; DROP TABLE FuelType").unwrap();
    let partial = catalogue.vin().into_legacy_readings().unwrap();
    assert!(partial.contains(&(Make, Ok(Text("Maker".into())))));
    assert!(partial.contains(&(FuelType, Err(Unavailable))));
    writer.execute("BEGIN EXCLUSIVE; ROLLBACK").unwrap();
}

#[test]
fn legacy_snapshot_discards_cached_ids_and_keeps_raw_values_out_of_native_validation() {
    let (catalogue, writer) = Catalogue::new();
    let vin = catalogue.vin();
    assert_eq!(vin.get_wmi_id().unwrap(), 1);
    writer
        .execute(
            "BEGIN;
             UPDATE Wmi SET Id=7;
             UPDATE Wmi_Make SET WmiId=7;
             UPDATE Wmi_VinSchema SET WmiId=7;
             UPDATE Make SET Name='  Revised  ';
             UPDATE Pattern SET AttributeId='-2' WHERE ElementId=9;
             COMMIT;",
        )
        .unwrap();
    let legacy = vin.into_legacy_readings().unwrap();
    assert!(legacy.contains(&(Make, Ok(Text("  Revised  ".into())))));
    assert!(legacy.contains(&(Cylinders, Ok(Integer(-2)))));
    let native = readings(&catalogue.vin());
    assert_eq!(native[&Make], Ok(Text("Revised".into())));
    assert_eq!(native[&Cylinders], Err(Invalid));
}
