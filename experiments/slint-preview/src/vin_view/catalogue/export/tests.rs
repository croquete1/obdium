use super::super::synthetic::sample;
use super::*;
use obdium::vin::{CatalogueValue, FieldProblem, VehicleField};
use serde_json::Value;
use std::{fs, sync::mpsc::sync_channel};

fn synthetic_id() -> String {
    "0".repeat(17)
}

fn output(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("obdium-vehicle-{label}-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    dir.join("profile.json")
}

fn file(path: &std::path::Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

fn command(state: &mut State, exports: &mut Export, action: ProfileCommand) {
    state.command(action, &synthetic_id(), exports, |_| {
        panic!("this action must not open a file dialog")
    });
    assert!(state.pending.is_none());
}

#[test]
fn report_keeps_all_statuses_units_and_zero_but_never_needs_an_identifier() {
    let mut profile = sample();
    for (field, value) in &mut profile.readings {
        match field {
            VehicleField::TopSpeedMph => *value = Ok(CatalogueValue::Integer(0)),
            VehicleField::BasePriceDollars => *value = Err(FieldProblem::Invalid),
            VehicleField::FrontWheelInches => *value = Err(FieldProblem::Unsupported),
            _ => {}
        }
    }
    let mut state = State::default();
    let mut exports = Export::default();
    let path = output("private");
    let target = path.clone();
    state.observe(synthetic_id(), profile);
    command(&mut state, &mut exports, ProfileCommand::Review);
    assert_eq!(state.review, ProfileReview::WithoutVin);
    state.command(
        ProfileCommand::Save,
        &synthetic_id(),
        &mut exports,
        move |identified| {
            assert!(!identified);
            Some(target)
        },
    );
    assert!(exports.busy());
    state.finish();
    assert_eq!(state.status, ReportStatus::Saved);
    assert!(!exports.busy());
    let json = file(&path);
    assert_eq!(json["schema"], "obdium.vehicle-catalogue.v1");
    assert_eq!(json["source"], "NHTSA vPIC");
    assert_eq!(json["databaseSha256"].as_str().unwrap().len(), 64);
    assert_eq!(json["partial"], true);
    assert!(json.get("vin").is_none());
    assert!(!json.to_string().contains(&synthetic_id()));
    let fields = &json["fields"];
    assert_eq!(fields.as_object().unwrap().len(), 41);
    assert_eq!(fields["engine_displacement"]["value"], 1.65);
    assert_eq!(fields["engine_displacement"]["unit"], "L");
    assert_eq!(fields["top_speed"]["value"], 0);
    assert_eq!(fields["top_speed"]["unit"], "mph");
    assert_eq!(fields["make"]["value"], "OBDium");
    for (key, status) in [
        ("vehicle_base_price", "invalid"),
        ("model_year", "ambiguous"),
        ("engine_manufacturer", "unavailable"),
        ("front_wheel_size", "unsupported"),
        ("number_of_seats", "missing"),
    ] {
        assert_eq!(fields[key]["status"], status);
        assert!(fields[key].get("value").is_none());
    }
    fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[test]
fn legacy_export_requires_a_new_identified_choice_and_preserves_the_tauri_contract() {
    use ProfileCommand::*;
    let mut profile = sample();
    for (field, value) in &mut profile.readings {
        if *field == VehicleField::Axles {
            *value = Ok(CatalogueValue::Integer(0));
        }
    }
    let mut state = State::default();
    let mut exports = Export::default();
    command(&mut state, &mut exports, Review);
    assert_eq!(state.review, ProfileReview::Closed);
    state.observe(synthetic_id(), profile);
    for action in [
        SaveWithVin,
        Review,
        SaveWithVin,
        IncludeVin,
        Back,
        SaveWithVin,
        IncludeVin,
        Cancel,
        SaveWithVin,
        Review,
        IncludeVin,
        Save,
    ] {
        command(&mut state, &mut exports, action);
    }
    assert_eq!(state.review, ProfileReview::Identified);
    let path = output("legacy");
    let target = path.clone();
    state.command(
        SaveWithVin,
        &synthetic_id(),
        &mut exports,
        move |identified| {
            assert!(identified);
            Some(target)
        },
    );
    state.finish();
    assert_eq!(state.status, ReportStatus::Saved);
    let json = file(&path);
    assert!(json["vin"].as_str().is_some_and(|id| id == synthetic_id()));
    assert_eq!(json["make"], "OBDIUM");
    assert_eq!(json["axel_count"], "0");
    assert_eq!(json["engine_displacement"], "1.65");
    assert_eq!(json["fuel_type"], "GASOLINE");
    assert!(json.get("model_year").is_none());
    assert!(json.get("axle_count").is_none());
    assert!(json.as_object().unwrap().values().all(Value::is_string));
    command(&mut state, &mut exports, Review);
    assert_eq!(state.review, ProfileReview::WithoutVin);
    let target = path.clone();
    state.command(Save, &synthetic_id(), &mut exports, move |_| Some(target));
    state.finish();
    assert_eq!(state.status, ReportStatus::Occupied);
    assert!(file(&path) == json);
    fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[test]
fn retyping_the_same_vin_cannot_revive_a_picker_or_overlap_another_export() {
    let mut state = State::default();
    let mut exports = Export::default();
    let path = output("cancel");
    let target = path.clone();
    let (release, wait) = sync_channel(0);
    let (opened, entered) = sync_channel(0);
    state.observe(synthetic_id(), sample());
    command(&mut state, &mut exports, ProfileCommand::Review);
    let other = exports.reserve_picker().unwrap();
    command(&mut state, &mut exports, ProfileCommand::Save);
    drop(other);
    state.command(
        ProfileCommand::Save,
        &synthetic_id(),
        &mut exports,
        move |_| {
            opened.send(()).unwrap();
            wait.recv_timeout(Duration::from_secs(8)).unwrap();
            Some(target)
        },
    );
    entered.recv_timeout(Duration::from_secs(8)).unwrap();
    assert!(exports.reserve_picker().is_none());
    state.invalidate();
    state.observe(synthetic_id(), sample());
    state.command(
        ProfileCommand::Review,
        &synthetic_id(),
        &mut exports,
        |_| panic!("duplicate"),
    );
    assert_eq!(state.review, ProfileReview::Closed);
    release.send(()).unwrap();
    state.finish();
    assert_eq!(state.status, ReportStatus::Expired);
    assert!(!path.exists());
    assert!(!exports.busy());
    command(&mut state, &mut exports, ProfileCommand::Review);
    state.command(ProfileCommand::Save, &synthetic_id(), &mut exports, |_| {
        None
    });
    state.finish();
    assert_eq!(state.status, ReportStatus::Cancelled);
    fs::remove_dir(path.parent().unwrap()).unwrap();
}

#[test]
fn completion_before_retyping_never_confirms_the_next_profile() {
    let mut state = State::default();
    let mut exports = Export::default();
    let path = output("completed");
    let target = path.clone();
    state.observe(synthetic_id(), sample());
    command(&mut state, &mut exports, ProfileCommand::Review);
    state.command(
        ProfileCommand::Save,
        &synthetic_id(),
        &mut exports,
        move |_| Some(target),
    );
    let started = Instant::now();
    while !state.pending.as_ref().unwrap().worker.is_finished() {
        assert!(started.elapsed() < Duration::from_secs(8));
        thread::yield_now();
    }
    assert_eq!(file(&path)["schema"], "obdium.vehicle-catalogue.v1");
    state.observe(synthetic_id(), sample());
    state.finish();
    assert_eq!(state.status, ReportStatus::Idle);
    assert!(!exports.busy());
    fs::remove_file(&path).unwrap();
    fs::remove_dir(path.parent().unwrap()).unwrap();
}

#[test]
fn expired_missing_or_changed_sources_cannot_produce_a_file() {
    let marker = Arc::new(());
    let now = Instant::now();
    let job = Selection {
        marker: Arc::downgrade(&marker),
        profile: Arc::new(sample()),
        legacy_vin: None,
        started: now,
    };
    assert!(job.current(now));
    assert!(!job.current(now + SELECTION_LIMIT));
    drop(marker);
    assert!(!job.current(now));
    let mut no_values = sample();
    for (_, value) in &mut no_values.readings {
        *value = Err(FieldProblem::Missing);
    }
    let mut state = State::default();
    state.observe(synthetic_id(), no_values);
    assert!(state.current.is_none());
    state.observe(synthetic_id(), sample());
    let mut exports = Export::default();
    command(&mut state, &mut exports, ProfileCommand::Review);
    state.command(ProfileCommand::Save, &"1".repeat(17), &mut exports, |_| {
        panic!("stale")
    });
    assert!(state.current.is_none());
    assert!(!exports.busy());
}
