use super::super::super::{CatalogueAttribute, CatalogueProblem, CatalogueRow, CatalogueStatus};
use obdium::vin::{CatalogueValue, FieldProblem, VehicleField, VehicleProfile};

fn attribute(field: VehicleField) -> (CatalogueAttribute, i32) {
    match field {
        VehicleField::Make => (CatalogueAttribute::Make, 0),
        VehicleField::Model => (CatalogueAttribute::Model, 0),
        VehicleField::ModelYear => (CatalogueAttribute::ModelYear, 0),
        VehicleField::Manufacturer => (CatalogueAttribute::Manufacturer, 0),
        VehicleField::BodyClass => (CatalogueAttribute::BodyClass, 0),
        VehicleField::Trim => (CatalogueAttribute::Trim, 0),
        VehicleField::GrossWeightRating => (CatalogueAttribute::GrossWeightRating, 0),
        VehicleField::Seats => (CatalogueAttribute::Seats, 0),
        VehicleField::SeatRows => (CatalogueAttribute::SeatRows, 0),
        VehicleField::BasePriceDollars => (CatalogueAttribute::BasePriceDollars, 0),
        VehicleField::EngineModel => (CatalogueAttribute::EngineModel, 1),
        VehicleField::EngineManufacturer => (CatalogueAttribute::EngineManufacturer, 1),
        VehicleField::Cylinders => (CatalogueAttribute::Cylinders, 1),
        VehicleField::DisplacementLitres => (CatalogueAttribute::DisplacementLitres, 1),
        VehicleField::FuelType => (CatalogueAttribute::FuelType, 1),
        VehicleField::FuelDelivery => (CatalogueAttribute::FuelDelivery, 1),
        VehicleField::DriveType => (CatalogueAttribute::DriveType, 2),
        VehicleField::Transmission => (CatalogueAttribute::Transmission, 2),
        VehicleField::TransmissionSpeeds => (CatalogueAttribute::TransmissionSpeeds, 2),
        VehicleField::Steering => (CatalogueAttribute::Steering, 2),
        VehicleField::Axles => (CatalogueAttribute::Axles, 2),
        VehicleField::FrontWheelInches => (CatalogueAttribute::FrontWheelInches, 2),
        VehicleField::RearWheelInches => (CatalogueAttribute::RearWheelInches, 2),
        VehicleField::TopSpeedMph => (CatalogueAttribute::TopSpeedMph, 2),
        VehicleField::Brakes => (CatalogueAttribute::Brakes, 3),
        VehicleField::Abs => (CatalogueAttribute::Abs, 3),
        VehicleField::TractionControl => (CatalogueAttribute::TractionControl, 3),
        VehicleField::DynamicBrakeSupport => (CatalogueAttribute::DynamicBrakeSupport, 3),
        VehicleField::FrontAirbags => (CatalogueAttribute::FrontAirbags, 3),
        VehicleField::SideAirbags => (CatalogueAttribute::SideAirbags, 3),
        VehicleField::CurtainAirbags => (CatalogueAttribute::CurtainAirbags, 3),
        VehicleField::KneeAirbags => (CatalogueAttribute::KneeAirbags, 3),
        VehicleField::CrashNotification => (CatalogueAttribute::CrashNotification, 4),
        VehicleField::ReversingCamera => (CatalogueAttribute::ReversingCamera, 4),
        VehicleField::DaytimeLights => (CatalogueAttribute::DaytimeLights, 4),
        VehicleField::HeadlampSwitching => (CatalogueAttribute::HeadlampSwitching, 4),
        VehicleField::WindowAutoReverse => (CatalogueAttribute::WindowAutoReverse, 4),
        VehicleField::KeylessIgnition => (CatalogueAttribute::KeylessIgnition, 4),
        VehicleField::PlantCountry => (CatalogueAttribute::PlantCountry, 5),
        VehicleField::PlantState => (CatalogueAttribute::PlantState, 5),
        VehicleField::PlantCity => (CatalogueAttribute::PlantCity, 5),
    }
}

fn problem(issue: FieldProblem) -> CatalogueProblem {
    match issue {
        FieldProblem::Missing => CatalogueProblem::Missing,
        FieldProblem::Ambiguous => CatalogueProblem::Ambiguous,
        FieldProblem::Invalid => CatalogueProblem::Invalid,
        FieldProblem::Unsupported => CatalogueProblem::Unsupported,
        FieldProblem::Unavailable => CatalogueProblem::Unavailable,
    }
}

pub(super) fn project(profile: &VehicleProfile) -> (CatalogueStatus, Vec<CatalogueRow>) {
    let rows: Vec<_> = profile
        .readings
        .iter()
        .map(|(field, reading)| {
            let (attribute, section) = attribute(*field);
            let mut row = CatalogueRow {
                attribute,
                section,
                ..Default::default()
            };
            match reading {
                Ok(CatalogueValue::Text(text)) => row.raw = text.as_str().into(),
                Ok(CatalogueValue::Integer(value)) => row.raw = value.to_string().into(),
                Ok(CatalogueValue::Decimal(value)) => {
                    row.decimal = true;
                    row.raw = value.to_string().into();
                }
                Err(issue) => row.problem = problem(*issue),
            }
            row
        })
        .collect();
    let status = if rows.iter().all(|row| row.problem == CatalogueProblem::None) {
        CatalogueStatus::Ready
    } else if rows
        .iter()
        .all(|row| row.problem == CatalogueProblem::Missing)
    {
        CatalogueStatus::NoMatches
    } else {
        CatalogueStatus::Partial
    };
    (status, rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_missing_conflict_and_read_failure_stay_distinct() {
        let missing = VehicleProfile {
            readings: std::array::from_fn(|_| (VehicleField::Seats, Err(FieldProblem::Missing))),
        };
        assert_eq!(project(&missing).0, CatalogueStatus::NoMatches);
        let mut sample = missing;
        sample.readings[0] = (VehicleField::Seats, Ok(CatalogueValue::Integer(0)));
        sample.readings[1] = (
            VehicleField::DisplacementLitres,
            Ok(CatalogueValue::Decimal(1.65)),
        );
        sample.readings[2] = (VehicleField::ModelYear, Err(FieldProblem::Ambiguous));
        sample.readings[3] = (VehicleField::Axles, Err(FieldProblem::Unavailable));
        let (status, rows) = project(&sample);
        assert_eq!(status, CatalogueStatus::Partial);
        assert_eq!(rows.len(), 41);
        assert_eq!(rows[0].raw, "0");
        assert_eq!(rows[0].problem, CatalogueProblem::None);
        assert!(rows[1].decimal);
        assert_eq!(rows[1].raw, "1.65");
        assert_eq!(rows[2].attribute, CatalogueAttribute::ModelYear);
        assert_eq!(rows[2].problem, CatalogueProblem::Ambiguous);
        assert_eq!(rows[3].problem, CatalogueProblem::Unavailable);
        assert_eq!(rows[4].problem, CatalogueProblem::Missing);
        assert!(rows.iter().skip(2).all(|row| row.raw.is_empty()));
    }
}
