//! Stable field keys for public catalogue data. Never serialize the VIN object or a UI model.
use obdium::vin::{
    CatalogueValue, FieldProblem, VehicleField, VehicleProfile, VPIC_DATABASE_SHA256,
};
use serde::Serialize;
use std::collections::BTreeMap;

fn key(field: VehicleField) -> &'static str {
    use VehicleField::*;
    match field {
        Make => "make",
        Model => "model",
        ModelYear => "model_year",
        Manufacturer => "vehicle_manufacturer",
        BodyClass => "body_style",
        Trim => "trim",
        GrossWeightRating => "gross_vehicle_weight_rating",
        Seats => "number_of_seats",
        SeatRows => "number_of_rows",
        BasePriceDollars => "vehicle_base_price",
        EngineModel => "engine_model",
        EngineManufacturer => "engine_manufacturer",
        Cylinders => "cylinder_count",
        DisplacementLitres => "engine_displacement",
        FuelType => "fuel_type",
        FuelDelivery => "fuel_delivery_type",
        DriveType => "drive_type",
        Transmission => "transmission_style",
        TransmissionSpeeds => "transmission_speeds",
        Steering => "steering_location",
        Axles => "axle_count",
        FrontWheelInches => "front_wheel_size",
        RearWheelInches => "rear_wheel_size",
        TopSpeedMph => "top_speed",
        Brakes => "brake_system",
        Abs => "anti_lock_braking_system",
        TractionControl => "traction_control",
        DynamicBrakeSupport => "dynamic_brake_support",
        FrontAirbags => "airbag_locations_front",
        SideAirbags => "airbag_locations_side",
        CurtainAirbags => "airbag_locations_curtain",
        KneeAirbags => "airbag_locations_knee",
        CrashNotification => "automatic_crash_notification",
        ReversingCamera => "backup_camera",
        DaytimeLights => "daytime_running_light",
        HeadlampSwitching => "semi_auto_headlamp_beam_switching",
        WindowAutoReverse => "window_auto_reverse",
        KeylessIgnition => "keyless_ignition",
        PlantCountry => "plant_country",
        PlantState => "plant_state",
        PlantCity => "plant_city",
    }
}

fn unit(field: VehicleField) -> Option<&'static str> {
    use VehicleField::*;
    match field {
        DisplacementLitres => Some("L"),
        FrontWheelInches | RearWheelInches => Some("in"),
        TopSpeedMph => Some("mph"),
        BasePriceDollars => Some("USD"),
        _ => None,
    }
}

#[derive(Serialize)]
#[serde(untagged)]
enum Value<'a> {
    Text(&'a str),
    Integer(i64),
    Decimal(f64),
}

#[derive(Serialize)]
struct Field<'a> {
    status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    value: Option<Value<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    unit: Option<&'static str>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Report<'a> {
    schema: &'static str,
    source: &'static str,
    database_sha256: String,
    partial: bool,
    fields: BTreeMap<&'static str, Field<'a>>,
}

pub(super) fn catalogue(profile: &VehicleProfile) -> Option<Vec<u8>> {
    let mut fields = BTreeMap::new();
    let mut observed = 0;
    for (field, reading) in &profile.readings {
        let (status, value) = match reading {
            Ok(CatalogueValue::Text(text)) => ("value", Some(Value::Text(text))),
            Ok(CatalogueValue::Integer(value)) => ("value", Some(Value::Integer(*value))),
            Ok(CatalogueValue::Decimal(value)) if value.is_finite() => {
                ("value", Some(Value::Decimal(*value)))
            }
            Ok(CatalogueValue::Decimal(_)) => return None,
            Err(FieldProblem::Invalid) => ("invalid", None),
            Err(FieldProblem::Missing) => ("missing", None),
            Err(FieldProblem::Unsupported) => ("unsupported", None),
            Err(FieldProblem::Ambiguous) => ("ambiguous", None),
            Err(FieldProblem::Unavailable) => ("unavailable", None),
        };
        observed += usize::from(value.is_some());
        if fields
            .insert(
                key(*field),
                Field {
                    status,
                    value,
                    unit: unit(*field),
                },
            )
            .is_some()
        {
            return None;
        }
    }
    if observed == 0 {
        return None;
    }
    use std::fmt::Write;
    let mut digest = String::with_capacity(64);
    for byte in VPIC_DATABASE_SHA256 {
        write!(digest, "{byte:02x}").ok()?;
    }
    serde_json::to_vec_pretty(&Report {
        schema: "obdium.vehicle-catalogue.v1",
        source: "NHTSA vPIC",
        database_sha256: digest,
        partial: observed != fields.len(),
        fields,
    })
    .ok()
}

// Preserve the flat, uppercase string contract of vin_details.json, including
// the historical spelling of axel_count. Missing values were omitted there.
pub(super) fn legacy(profile: &VehicleProfile, vin: &str) -> Option<Vec<u8>> {
    let mut fields = BTreeMap::new();
    for (field, reading) in &profile.readings {
        let value = match reading {
            Ok(CatalogueValue::Text(text)) => text.trim().to_uppercase(),
            Ok(CatalogueValue::Integer(value)) => value.to_string(),
            Ok(CatalogueValue::Decimal(value)) if value.is_finite() => value.to_string(),
            Ok(CatalogueValue::Decimal(_)) => return None,
            Err(_) => continue,
        };
        if value.is_empty() || matches!(value.as_str(), "N/A" | "-1") {
            continue;
        }
        let name = if *field == VehicleField::Axles {
            "axel_count"
        } else {
            key(*field)
        };
        if fields.insert(name, value).is_some() {
            return None;
        }
    }
    if fields.is_empty() {
        return None;
    }
    fields.insert("vin", vin.to_owned());
    serde_json::to_vec_pretty(&fields).ok()
}
