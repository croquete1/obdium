//! Explicit synthetic data for isolated captures and the disconnected smoke test.
use super::{identify, render, rows};
use crate::{CatalogueAttribute, CatalogueStatus, PreviewWindow, UiLanguage};
use obdium::vin::{CatalogueValue, FieldProblem, VehicleField, VehicleProfile};
use slint::Model;
use std::io;

pub(super) fn sample() -> VehicleProfile {
    use VehicleField::*;
    let fields = [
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
    ];
    VehicleProfile {
        readings: fields.map(|field| {
            let value = match field {
                Make => Ok(CatalogueValue::Text("OBDium".into())),
                Model => Ok(CatalogueValue::Text("S 1.65".into())),
                ModelYear => Err(FieldProblem::Ambiguous),
                EngineModel => Ok(CatalogueValue::Text("S16".into())),
                EngineManufacturer => Err(FieldProblem::Unavailable),
                Cylinders => Ok(CatalogueValue::Integer(4)),
                DisplacementLitres => Ok(CatalogueValue::Decimal(1.65)),
                FuelType => Ok(CatalogueValue::Text("Gasoline".into())),
                Transmission => Ok(CatalogueValue::Text("Automatic".into())),
                Abs => Ok(CatalogueValue::Text("Standard".into())),
                _ => Err(FieldProblem::Missing),
            };
            (field, value)
        }),
    }
}

pub(crate) fn populate(ui: &PreviewWindow, installation: bool) {
    identify(ui);
    if installation {
        render(ui, CatalogueStatus::Missing, Vec::new());
    } else {
        let profile = sample();
        if ui.get_visual_evidence_catalogue() {
            ui.set_catalogue_match_count(super::export::matched_fields(&profile));
        }
        let (status, items) = rows::project(&profile);
        render(ui, status, items);
        ui.set_catalogue_section(1);
    }
}

fn verify_reference_names(ui: &PreviewWindow, language: UiLanguage) -> io::Result<()> {
    use CatalogueAttribute::*;
    for (attribute, source, portuguese) in [
        (PlantCountry, "GERMANY", "Alemanha"),
        (PlantCountry, "CÔTE D'IVOIRE", "Costa do Marfim"),
        (PlantCountry, "ANTIGUA AND  BARBUDA", "Antígua e Barbuda"),
        (PlantCountry, "PALESTINE", "Palestina"),
        (BodyClass, "Wagon", "Carrinha familiar"),
        (
            BodyClass,
            "Motorcycle - Three-Wheeled Motorcycle (2 Rear Wheels)",
            "Motociclo de três rodas com duas rodas traseiras",
        ),
        (
            GrossWeightRating,
            "Class 1: 6,000 lb or less (2,722 kg or less)",
            "Classe 1 · 6\u{a0}000 lb ou menos (2\u{a0}722 kg ou menos)",
        ),
        (
            GrossWeightRating,
            "Class 2H: 9,001 - 10,000 lb (4,082 - 4,536 kg)",
            "Classe 2H · 9\u{a0}001 a 10\u{a0}000 lb (4\u{a0}082 a 4\u{a0}536 kg)",
        ),
        (
            GrossWeightRating,
            "Class 8: 33,001 lb and above (14,969 kg and above)",
            "Classe 8 · 33\u{a0}001 lb ou mais (14\u{a0}969 kg ou mais)",
        ),
        (Model, "Wagon", "Wagon"),
        (Make, "GERMANY", "GERMANY"),
        (PlantCountry, "Wagon", "Wagon"),
        (BodyClass, "Unknown body S.2", "Unknown body S.2"),
        (DriveType, "6x2", "6x2"),
    ] {
        let row = crate::CatalogueRow {
            attribute,
            raw: source.into(),
            ..Default::default()
        };
        let expected = if language == UiLanguage::PortuguesePortugal && !ui.get_catalogue_original()
        {
            portuguese
        } else {
            source
        };
        if ui.invoke_catalogue_value(row) != expected {
            return Err(io::Error::other(
                "Incorrect catalogue classification or original",
            ));
        }
    }
    Ok(())
}

pub(crate) fn verify_window(ui: &PreviewWindow) -> io::Result<()> {
    ui.set_offline_vin_input("invalid".into());
    ui.invoke_lookup_catalogue();
    if ui.get_catalogue_status() != CatalogueStatus::Invalid
        || ui.get_catalogue_rows().row_count() != 0
    {
        return Err(io::Error::other("Invalid catalogue input accepted"));
    }
    populate(ui, true);
    ui.invoke_install_catalogue();
    if ui.get_catalogue_status() != CatalogueStatus::Missing
        || !ui
            .get_catalogue_message()
            .contains("1\u{a0}453\u{a0}146\u{a0}112")
        || ui.get_catalogue_identity() != "8e9914897c88"
    {
        return Err(io::Error::other(
            "Invalid catalogue confirmation or identity",
        ));
    }
    ui.invoke_cancel_catalogue();
    if ui.get_catalogue_status() != CatalogueStatus::Cancelled {
        return Err(io::Error::other("Catalogue cancellation was not shown"));
    }
    populate(ui, false);
    let entries = ui.get_catalogue_rows();
    let value = |field| {
        entries
            .iter()
            .find(|row| row.attribute == field)
            .map(|row| ui.invoke_catalogue_value(row))
    };
    use CatalogueAttribute::*;
    for (language, name, size, state, abs, fuel, transmission) in [
        (
            UiLanguage::PortuguesePortugal,
            "Cilindrada (L)",
            "1,65",
            "Vários valores possíveis",
            "De série",
            "Gasolina",
            "Caixa automática",
        ),
        (
            UiLanguage::English,
            "Displacement (L)",
            "1.65",
            "Multiple possible values",
            "Standard",
            "Gasoline",
            "Automatic transmission",
        ),
    ] {
        ui.invoke_select_language(language.index());
        verify_reference_names(ui, language)?;
        let names = entries
            .iter()
            .map(|row| ui.invoke_catalogue_field(row.attribute).to_string())
            .collect::<std::collections::BTreeSet<_>>();
        if names.len() != 41
            || names.contains("")
            || !names.contains(name)
            || value(Model).as_deref() != Some("S 1.65")
            || value(DisplacementLitres).as_deref() != Some(size)
            || value(ModelYear).as_deref() != Some(state)
            || value(Abs).as_deref() != Some(abs)
            || value(FuelType).as_deref() != Some(fuel)
            || value(Transmission).as_deref() != Some(transmission)
            || ui.get_catalogue_status() != CatalogueStatus::Partial
        {
            return Err(io::Error::other(
                "Invalid catalogue result, fields or language",
            ));
        }
        ui.set_catalogue_original(true);
        verify_reference_names(ui, language)?;
        if value(DisplacementLitres).as_deref() != Some("1.65")
            || value(Abs).as_deref() != Some("Standard")
            || value(FuelType).as_deref() != Some("Gasoline")
            || value(Transmission).as_deref() != Some("Automatic")
            || value(ModelYear).as_deref() != Some(state)
        {
            return Err(io::Error::other("Original catalogue values changed"));
        }
        ui.set_catalogue_original(false);
    }
    ui.invoke_clear_entered_vin();
    if ui.get_catalogue_status() != CatalogueStatus::Idle
        || ui.get_catalogue_rows().row_count() != 0
        || !ui.get_catalogue_message().is_empty()
    {
        return Err(io::Error::other(
            "Stale catalogue rows survived clearing the VIN",
        ));
    }
    Ok(())
}
