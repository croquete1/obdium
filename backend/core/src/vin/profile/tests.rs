use super::CatalogueValue::{Decimal, Integer, Text};
use super::FieldProblem::{Ambiguous, Invalid, Missing, Unavailable, Unsupported};
use super::VehicleField::*;
use super::*;
use std::collections::HashMap;

fn fixture() -> VIN {
    let con = sqlite::Connection::open(":memory:").unwrap();
    con.execute(include_str!("fixture.sql")).unwrap();
    let mut vin = VIN::new_offline("ABC123456W1234567").unwrap();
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
