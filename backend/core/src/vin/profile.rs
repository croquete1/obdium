//! Bounded, presentation-independent observations from a local vPIC catalogue.

use super::{Error, VIN};

const MAX_TEXT_BYTES: usize = 512;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum VehicleField {
    Make,
    Model,
    ModelYear,
    Manufacturer,
    BodyClass,
    Trim,
    GrossWeightRating,
    Seats,
    SeatRows,
    BasePriceDollars,
    EngineModel,
    EngineManufacturer,
    Cylinders,
    DisplacementLitres,
    FuelType,
    FuelDelivery,
    DriveType,
    Transmission,
    TransmissionSpeeds,
    Steering,
    Axles,
    FrontWheelInches,
    RearWheelInches,
    TopSpeedMph,
    Brakes,
    Abs,
    TractionControl,
    DynamicBrakeSupport,
    FrontAirbags,
    SideAirbags,
    CurtainAirbags,
    KneeAirbags,
    CrashNotification,
    ReversingCamera,
    DaytimeLights,
    HeadlampSwitching,
    WindowAutoReverse,
    KeylessIgnition,
    PlantCountry,
    PlantState,
    PlantCity,
}

#[derive(Clone, Debug, PartialEq)]
pub enum CatalogueValue {
    Text(String),
    Integer(i64),
    Decimal(f64),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FieldProblem {
    Missing,
    Ambiguous,
    Invalid,
    Unsupported,
    Unavailable,
}

impl From<Error> for FieldProblem {
    fn from(error: Error) -> Self {
        match error {
            Error::AmbiguousVehicleDefinition | Error::AmbiguousModelYear => Self::Ambiguous,
            Error::NoResultsFound(_)
            | Error::InvalidModelYear
            | Error::InvalidVinSchemaId
            | Error::InvalidVSpecSchemaId => Self::Missing,
            Error::VPICNoLookupTable(_) | Error::InvalidVSpecPatternId => Self::Unsupported,
            Error::InvalidCharacter { .. }
            | Error::InvalidCheckDigit { .. }
            | Error::InvalidVinLength
            | Error::ParseError
            | Error::ModelYearError
            | Error::WMIError => Self::Invalid,
            Error::VPICQueryError(_) | Error::VPICConnectFailed | Error::VPICNoConnection => {
                Self::Unavailable
            }
        }
    }
}

type Reading = Result<CatalogueValue, FieldProblem>;
type Readings = [(VehicleField, Reading); 41];

/// The field fixes the unit. This profile contains neither the VIN nor any database handles.
#[derive(Clone, Debug, PartialEq)]
pub struct VehicleProfile {
    pub readings: Readings,
}

fn text(result: Result<String, Error>) -> Reading {
    let value = result?;
    if value.len() > MAX_TEXT_BYTES
        || value.chars().any(|ch| {
            ch.is_control() || matches!(ch, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
    {
        return Err(FieldProblem::Invalid);
    }
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(FieldProblem::Missing);
    }
    Ok(CatalogueValue::Text(trimmed.to_owned()))
}

fn integer(result: Result<i64, Error>) -> Reading {
    let value = result?;
    if value < 0 {
        return Err(FieldProblem::Invalid);
    }
    Ok(CatalogueValue::Integer(value))
}

fn decimal(result: Result<f64, Error>) -> Reading {
    let value = result?;
    if !value.is_finite() || value < 0.0 {
        return Err(FieldProblem::Invalid);
    }
    Ok(CatalogueValue::Decimal(value))
}

pub(super) fn read_fields(vin: &VIN) -> VehicleProfile {
    VehicleProfile {
        readings: collect_readings(vin, text, integer, decimal),
    }
}

impl VIN {
    /// Read the legacy bridge's raw catalogue values, including its original
    /// whitespace and numeric ranges. This does not verify the installed file.
    /// Native clients should use `lookup_vehicle_profile` instead.
    pub fn into_legacy_readings(self) -> Result<Readings, FieldProblem> {
        let snapshot = self.into_read_snapshot()?;
        let readings = collect_readings(
            &snapshot,
            |value| Ok(CatalogueValue::Text(value?)),
            |value| Ok(CatalogueValue::Integer(value?)),
            |value| Ok(CatalogueValue::Decimal(value?)),
        );
        // Closing this single-use reader rolls back the read transaction
        // before any presentation work or event dispatch.
        drop(snapshot);
        Ok(readings)
    }

    fn into_read_snapshot(self) -> Result<Self, FieldProblem> {
        if self.vin.get().is_none() {
            return Err(FieldProblem::Invalid);
        }
        // BEGIN DEFERRED alone does not pin a snapshot. Fail the whole
        // catalogue read if a writer blocks the first access.
        self.vpic_connection()?
            .execute("BEGIN DEFERRED; SELECT 1 FROM sqlite_master LIMIT 1;")
            .map_err(|_| FieldProblem::Unavailable)?;
        // Earlier getters may have cached IDs from another revision.
        Ok(Self {
            vin: self.vin,
            vpic_db_con: self.vpic_db_con,
            ..Self::default()
        })
    }
}

fn collect_readings(
    vin: &VIN,
    text: fn(Result<String, Error>) -> Reading,
    integer: fn(Result<i64, Error>) -> Reading,
    decimal: fn(Result<f64, Error>) -> Reading,
) -> Readings {
    use VehicleField::*;

    // Cache a failed specification resolution only for this read transaction.
    // Repeating the same incomplete key search cannot establish new evidence.
    let spec = vin.get_vspec_pattern_id().map_err(FieldProblem::from);
    let spec_text = |read: fn(&VIN) -> Result<String, Error>| spec.and_then(|_| text(read(vin)));
    let spec_integer = |read: fn(&VIN) -> Result<i64, Error>| spec.and_then(|_| integer(read(vin)));
    [
        (Make, text(vin.get_vehicle_make())),
        (Model, text(vin.get_vehicle_model())),
        (ModelYear, integer(vin.get_model_year().map(i64::from))),
        (Manufacturer, text(vin.get_vehicle_manufacturer())),
        (BodyClass, text(vin.get_body_class())),
        (Trim, text(vin.vehicle_trim())),
        (GrossWeightRating, text(vin.get_vehicle_weight_rating())),
        (Seats, spec_integer(VIN::number_of_seats)),
        (SeatRows, spec_integer(VIN::number_of_rows)),
        (
            BasePriceDollars,
            spec.and_then(|_| decimal(vin.get_vehicle_base_price())),
        ),
        (EngineModel, text(vin.get_engine_model())),
        (EngineManufacturer, text(vin.get_engine_manufacturer())),
        (Cylinders, integer(vin.get_cylinder_count())),
        (DisplacementLitres, decimal(vin.get_engine_displacement())),
        (FuelType, text(vin.get_fuel_type())),
        (FuelDelivery, text(vin.get_fuel_delivery_type())),
        (DriveType, text(vin.get_drive_type())),
        (Transmission, spec_text(VIN::get_transmission_style)),
        (
            TransmissionSpeeds,
            spec_integer(VIN::get_transmission_speeds),
        ),
        (Steering, spec_text(VIN::get_steering_location)),
        (Axles, spec_integer(VIN::get_axle_count)),
        (FrontWheelInches, spec_integer(VIN::get_front_wheel_size)),
        (RearWheelInches, spec_integer(VIN::get_rear_wheel_size)),
        (TopSpeedMph, spec_integer(VIN::get_vehicle_top_speed)),
        (Brakes, text(vin.get_brake_system())),
        (Abs, spec_text(VIN::abs_availablility)),
        (TractionControl, spec_text(VIN::traction_control)),
        (DynamicBrakeSupport, spec_text(VIN::dynamic_brake_support)),
        (FrontAirbags, text(vin.airbag_locations_front())),
        (SideAirbags, text(vin.airbag_locations_side())),
        (CurtainAirbags, text(vin.airbag_locations_curtain())),
        (KneeAirbags, text(vin.airbag_locations_knee())),
        (
            CrashNotification,
            spec_text(VIN::automatic_crash_notification),
        ),
        (ReversingCamera, spec_text(VIN::backup_camera)),
        (DaytimeLights, spec_text(VIN::daytime_running_light)),
        (
            HeadlampSwitching,
            spec_text(VIN::semiauto_headlamp_beam_switching),
        ),
        (WindowAutoReverse, spec_text(VIN::windows_auto_reverse)),
        (
            KeylessIgnition,
            spec_text(VIN::keyless_ignition_availability),
        ),
        (PlantCountry, text(vin.get_plant_country())),
        (
            PlantState,
            text(vin.get_attribute_id_from_pattern(super::ElementId::PlantState)),
        ),
        (PlantCity, text(vin.get_plant_city())),
    ]
}

#[cfg(test)]
mod tests;
