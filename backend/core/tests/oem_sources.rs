//! Independent third-party inputs. See `fixtures/README.md` for their licences.

use obdium::odx_import::{pdx_documents, OdxDocument};
use obdium::oem_offline::{OemPackage, OfflineError, RecordedReply, BUILT_IN_REGISTRY};
use obdium::oem_registry::RegistryError;
use obdium::pid_support::EcuSource;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

/// Synthetic VIN reply. The recorded ECU replies carry no vehicle identity.
const VIN_REPLY: &str = "7E8 10 14 49 02 01 54 53 54\r\
    7E8 21 5A 5A 5A 41 42 31 43\r7E8 22 44 30 30 30 30 30 31";

fn package(model: &Value) -> OemPackage {
    let signalset = serde_json::to_vec(&model["signalset"]).unwrap();
    let hash: String = Sha256::digest(&signalset)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let registry = json!({"version": 1, "profiles": [{
        "id": "recorded", "source": model["source"], "revision": model["revision"],
        "license": "CC-BY-SA-4.0", "sha256": hash,
        "vins": [{"patterns": ["TSTZZZAB?????????"]}], "ecus": [{"request": "7E0", "software": ["*"]}]
    }]});
    OemPackage::new(&serde_json::to_vec(&registry).unwrap(), vec![signalset]).unwrap()
}

#[test]
fn built_in_registry_selects_one_profile_per_synthetic_vin() {
    let package = OemPackage::new(BUILT_IN_REGISTRY, Vec::new()).unwrap();
    for (vin, source, expected) in [
        ("1FT6F1A19R0000000", EcuSource::Can11(0x7e8), "Ford-F-150"),
        (
            "1G1F76S08P0000000",
            EcuSource::Can11(0x7e8),
            "Chevrolet-Bolt-EV",
        ),
        (
            "7YAK14A19S0000000",
            EcuSource::Can11(0x738),
            "Hyundai-IONIQ-5",
        ),
        // 29-bit CAN, physical reply address 18DAF110.
        (
            "2HKRS3H10R0000000",
            EcuSource::Can29(0x18da_f110),
            "Honda-CR-V",
        ),
        // European VINs: model code at positions 7-8, model year at position 10.
        (
            "WVWZZZAUZMW000001",
            EcuSource::Can11(0x7e8),
            "Volkswagen-Golf",
        ),
        (
            "WP0ZZZY1ZNS000001",
            EcuSource::Can11(0x7e8),
            "Porsche-Taycan",
        ),
    ] {
        assert_eq!(package.select(vin, source, None), Ok(expected), "{vin}");
    }
    // Golf and e-Golf share model code AU in 2015-2020: such a VIN selects nothing.
    let shared = package.select("WVWZZZAUZJW000001", EcuSource::Can11(0x7e8), None);
    assert_eq!(shared, Err(RegistryError::NotFound));
    // Position 10 outside every registered year range selects nothing.
    let golf_2001 = package.select("WVWZZZAUZ1W000001", EcuSource::Can11(0x7e8), None);
    assert_eq!(golf_2001, Err(RegistryError::NotFound));
}

#[test]
fn recorded_ecu_replies_decode_to_the_source_values() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/obdb_recorded.json")).unwrap();
    let mut compared = 0;
    for model in fixture["models"].as_array().unwrap() {
        let package = package(model);
        for reply in model["replies"].as_array().unwrap() {
            let request = format!("22{}", reply["did"].as_str().unwrap());
            let recording = [
                RecordedReply {
                    request: "0902",
                    response: VIN_REPLY,
                },
                RecordedReply {
                    request: &request,
                    response: reply["response"].as_str().unwrap(),
                },
            ];
            let report = package.evaluate(&recording).unwrap();
            assert_eq!(report.ecus.len(), 1, "{reply}");
            assert_eq!(report.ecus[0].readings.len(), 1, "{reply}");
            let values = report.ecus[0].readings[0].result.as_ref().unwrap();
            for expected in reply["values"].as_array().unwrap() {
                let name = expected[0].as_str().unwrap();
                let found = values.iter().find(|value| value.name == name).unwrap();
                let difference = found.value.unwrap() - expected[1].as_f64().unwrap();
                // The source publishes six significant digits.
                assert!(difference.abs() < 1e-4, "{reply}");
                compared += 1;
            }
        }
    }
    assert_eq!(compared, 16);
}

/// The demo recording shipped with the application has standard Mode 01
/// replies, no VIN and one Mode 22 request answered with NO DATA.
#[test]
fn bundled_recording_without_vin_selects_no_profile() {
    let entries: Vec<Value> =
        serde_json::from_str(include_str!("../../data/requests.json")).unwrap();
    let recording: Vec<_> = entries
        .iter()
        .map(|entry| RecordedReply {
            request: entry["request"].as_str().unwrap(),
            response: entry["response"].as_str().unwrap(),
        })
        .collect();
    assert!(recording.len() > 1000);
    let package = OemPackage::new(BUILT_IN_REGISTRY, Vec::new()).unwrap();
    assert!(matches!(
        package.evaluate(&recording),
        Err(OfflineError::NoVin)
    ));
}

#[test]
fn real_pdx_archive_is_read_without_approximating_its_services() {
    let documents = pdx_documents(include_bytes!("fixtures/somersault.pdx")).unwrap();
    let [(_, xml)] = &documents[..] else {
        panic!("expected one ODX-D document");
    };
    let document = OdxDocument::parse(xml).unwrap();
    let layer = "somersault_base_variant";
    assert!(document.layer_names().iter().any(|name| name == layer));
    // Its only service 0x22 uses a one-byte identifier, not a UDS DID.
    let selection = document.reads(layer).unwrap();
    assert!(selection.reads.is_empty());
}
