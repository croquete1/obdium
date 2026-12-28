use super::*;
use serde_json::{json, Value};

fn document() -> Value {
    let source = |ecu: &str| {
        json!({
            "pid": "010D",
            "ecu": ecu,
            "unit": "km/h",
            "target_period_s": 2,
            "last_read_age_ns": 10,
            "last_read_latency_ns": 17,
            "latest_status": "observed",
            "samples": [
                {"age_ns": 90, "value": 0.0, "gap_after": true},
                {"age_ns": 10, "value": 120.0, "gap_after": false}
            ]
        })
    };
    let mut primary = source("CAN 7E8");
    primary["last_read_age_ns"] = json!(5);
    primary["samples"]
        .as_array_mut()
        .unwrap()
        .push(json!({"age_ns":5,"value":121.0,"gap_after":false}));
    let mut missing = source("CAN 18DAF110");
    missing["last_read_age_ns"] = json!(5);
    missing["latest_status"] = json!("missing");
    missing["samples"][1]["gap_after"] = json!(true);
    let mut waiting = source("Legacy 10");
    waiting["pid"] = json!("0105");
    waiting["unit"] = json!("°C");
    waiting["last_read_age_ns"] = Value::Null;
    waiting["last_read_latency_ns"] = Value::Null;
    waiting["latest_status"] = json!("waiting");
    waiting["samples"] = json!([]);
    json!({
        "schema": SCHEMA, "scope":"retained", "origin":"diagnostic_session",
        "selected_utc": "2026-12-28T15:00:00.001Z", "completed_reads_in_run": 3,
        "series": [primary, missing, waiting]
    })
}

fn parse(v: &Value) -> Option<Archive> {
    Archive::parse(&serde_json::to_vec(v).unwrap())
}

#[test]
fn shared_copy_has_stable_aliases_relative_time_and_no_session_metadata() {
    let mut file = document();
    let mut fourth = file["series"][0].clone();
    fourth["pid"] = json!("010C");
    fourth["unit"] = json!("RPM");
    file["completed_reads_in_run"] = json!(6);
    file["series"].as_array_mut().unwrap().push(fourth);
    let original = parse(&file).unwrap();
    assert_eq!(original.origin, Origin::DeclaredSession);
    assert_eq!(original.instants, [0, 80, 85]);
    assert_eq!(original.sources.len(), 3);
    let bytes = original.sharing_copy().unwrap();
    let text = std::str::from_utf8(&bytes).unwrap();
    for token in [
        "7E8",
        "18DAF110",
        "Legacy",
        "selected_utc",
        "2026-",
        "completed_reads_in_run",
    ] {
        assert!(!text.contains(token), "{token}");
    }
    let copy = Archive::parse(&bytes).unwrap();
    assert!(copy.shared);
    assert_eq!(copy.oldest, 85);
    assert_eq!(copy.instants, original.instants);
    assert_eq!(copy.tracks[0].samples[0].value, 0.);
    assert!(copy.tracks[0].samples[0].gap_after);
    assert_eq!(copy.tracks[0].samples[1].value, 120.);
    assert_eq!(copy.tracks[1].last_read, Some(0));
    assert_eq!(copy.tracks[2].last_read, None);
    assert_eq!(copy.tracks[3].source, Source::Alias(1));
    assert!(copy.tracks.iter().all(|s| s.latency.is_none()));
    assert_eq!(copy.sharing_copy().unwrap(), bytes);
}

#[test]
fn reject_ambiguous_origins_identifiers_intervals_and_reading_order() {
    for (field, invalid) in [
        ("/origin", json!("verified")),
        ("/scope", json!("all")),
        ("/schema", json!(SHARED_SCHEMA)),
        ("/selected_utc", json!("2026-02-29T00:00:00Z")),
        ("/selected_utc", json!("2026-01-02T00:00:00+01:00")),
        ("/completed_reads_in_run", json!(1)),
        ("/series/1/ecu", json!("CAN 7E8")),
        ("/series/0/ecu", json!("CAN 800")),
        ("/series/0/ecu", json!("CAN 20000000")),
        ("/series/0/ecu", json!("CAN +10")),
        ("/series/0/ecu", json!("CAN 7e8")),
        ("/series/0/ecu", json!("Legacy 0A\n")),
        ("/series/1/ecu", json!("ECU 1")),
        ("/series/0/target_period_s", json!(7)),
        ("/series/0/target_period_s", json!(10)),
        ("/series/0/unit", json!("mph")),
        ("/series/0/pid", json!("010d")),
        ("/series/0/pid", json!("012F")),
        ("/series/0/latest_status", json!("waiting")),
        ("/series/0/last_read_age_ns", json!(9)),
        ("/series/1/last_read_age_ns", json!(11)),
        ("/series/1/last_read_age_ns", json!(4)),
        ("/series/1/last_read_latency_ns", json!(18)),
        ("/series/1/samples/1/gap_after", json!(false)),
        ("/series/2/last_read_latency_ns", json!(100)),
        ("/series/0/samples/0/value", json!(256.0)),
        ("/series/0/samples/0/value", json!(-1.0)),
        ("/series/0/samples/0/value", json!("42")),
        ("/series/0/samples/0/age_ns", json!(10)),
        ("/series/0/samples/0/age_ns", json!(9)),
        ("/series/0/samples/0/age_ns", json!(-1)),
    ] {
        let mut v = document();
        *v.pointer_mut(field).unwrap() = invalid.clone();
        assert!(parse(&v).is_none(), "{field}: {invalid}");
    }
}

#[test]
fn shared_schema_rejects_addresses_wall_time_and_transport_metadata() {
    let copy = parse(&document()).unwrap().sharing_copy().unwrap();
    let file: Value = serde_json::from_slice(&copy).unwrap();
    for (field, invalid) in [
        ("/series/0/ecu", json!("CAN 7E8")),
        ("/series/0/ecu", json!("ECU 01")),
        ("/series/2/ecu", json!("ECU 99")),
        ("/series/1/last_read_latency_ns", json!(10)),
        ("/series/1/last_read_age_ns", json!(1)),
    ] {
        let mut v = file.clone();
        *v.pointer_mut(field).unwrap() = invalid;
        assert!(parse(&v).is_none(), "{field}");
    }
    let mut v = file;
    v["selected_utc"] = json!("2026-12-28T15:00:00Z");
    assert!(parse(&v).is_none());
}

#[test]
fn input_is_bounded_and_never_rounds_a_nonzero_token_down_to_zero() {
    let mut v = document();
    let text = v.to_string();
    for bad in ["1e-500", "-1e-99", "4e+45", "null", "false"] {
        let raw = text.replacen("\"value\":0.0", &format!("\"value\":{bad}"), 1);
        assert_ne!(raw, text);
        assert!(Archive::parse(raw.as_bytes()).is_none(), "{bad}");
    }
    let duplicate = text.replacen(
        "\"schema\":",
        "\"schema\":\"obdium.monitor.v1\",\"schema\":",
        1,
    );
    assert!(Archive::parse(duplicate.as_bytes()).is_none());
    v["series"][0]["unexpected"] = json!(true);
    assert!(parse(&v).is_none());
    let mut v = document();
    v["series"][0]
        .as_object_mut()
        .unwrap()
        .remove("last_read_latency_ns");
    assert!(parse(&v).is_none());
    let raw = text + &" ".repeat(MAX_BYTES);
    assert!(Archive::parse(raw.as_bytes()).is_none());
    let mut v = document();
    v["series"][0]["samples"] = json!((0..61)
        .map(|i| json!({
            "age_ns":70-i,"gap_after":false,"value": i
        }))
        .collect::<Vec<_>>());
    v["completed_reads_in_run"] = json!(100);
    assert!(serde_json::from_str::<Document<'_>>(&v.to_string()).is_err());
    let mut v = document();
    v["series"] = json!(vec![v["series"][0].clone(); MAX_LIVE_HISTORY_SERIES + 1]);
    assert!(serde_json::from_str::<Document<'_>>(&v.to_string()).is_err());
}

#[test]
fn positional_arrays_must_not_stand_in_for_named_objects() {
    let source = document();
    let mut samples = source.clone();
    samples["series"][0]["samples"][0] = json!([90, 0, true]);
    let mut rows = source.clone();
    let row = &source["series"][0];
    rows["series"][0] = json!([
        row["pid"],
        row["ecu"],
        row["unit"],
        row["target_period_s"],
        row["last_read_age_ns"],
        row["last_read_latency_ns"],
        row["latest_status"],
        row["samples"]
    ]);
    let sequence = json!([
        source["schema"],
        source["origin"],
        source["selected_utc"],
        source["scope"],
        source["completed_reads_in_run"],
        source["series"]
    ]);
    let accepted = [samples, rows, sequence].map(|v| parse(&v).is_some());
    assert_eq!(accepted, [false; 3]);
}

#[test]
fn a_missing_point_between_two_same_pid_replies_requires_a_break() {
    let mut v = document();
    v["series"][0]["samples"].as_array_mut().unwrap().remove(1);
    assert!(parse(&v).is_some());
    v["series"][0]["samples"][0]["gap_after"] = json!(false);
    assert!(parse(&v).is_none());
}
