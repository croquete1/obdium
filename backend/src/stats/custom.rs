//! Poll custom definitions only while their original registration is current.
use super::{LiveSession, StepOutcome};
use crate::bridge::{
    custom_pid::Registry, lock_if_current, publish_if_current, CustomPid, ACTIVE_OBD,
    CUSTOM_PIDS_TRACKED,
};
use obdium::{scalar::Unit, Command, Error, ReplayError, OBD};
use serde::Serialize;
use std::sync::{Arc, Mutex};
use tauri::Emitter;

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
enum Sample {
    Measurement { value: f32, unit: String },
    NoData,
    Timeout,
    InvalidResponse,
    FormulaError,
    Rejected,
    ReplayMissing,
    ReplayEnded,
    ReadFailed,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Reading<'a> {
    session_id: &'a str,
    source_generation: u32,
    row_id: &'a str,
    request_id: &'a str,
    sequence: u32,
    #[serde(flatten)]
    sample: Sample,
}

fn read(obd: &mut OBD, pid: &CustomPid) -> Sample {
    let response = obd.query(Command::new_arb(&pid.command));
    if let Some(error) = response.query_error() {
        return match error {
            Error::NoData => Sample::NoData,
            Error::SerialSetupTimeout
            | Error::CommandWriteTimeout
            | Error::ReplyIdleTimeout
            | Error::ReplyDeadlineExceeded => Sample::Timeout,
            Error::InvalidResponse | Error::Replay(ReplayError::InvalidResponse) => {
                Sample::InvalidResponse
            }
            Error::Replay(ReplayError::RequestNotRecorded) => Sample::ReplayMissing,
            Error::Replay(ReplayError::EndOfRequestStream) => Sample::ReplayEnded,
            _ => Sample::ReadFailed,
        };
    }
    match obd.calculate_dynamic_equation(&pid.equation, &pid.unit, &response) {
        Ok(value) if value.unit == Unit::NoData => {
            if response
                .full_response()
                .is_some_and(|s| s.trim_ascii().eq_ignore_ascii_case("NO DATA"))
            {
                Sample::NoData
            } else {
                Sample::InvalidResponse
            }
        }
        Ok(value) if value.value.is_finite() => Sample::Measurement {
            value: value.value,
            unit: value.unit.as_str().to_uppercase(),
        },
        _ if response.get_payload().is_some_and(|s| s.starts_with("7F ")) => Sample::Rejected,
        _ => Sample::FormulaError,
    }
}

pub(super) fn poll(session: &LiveSession) -> StepOutcome {
    poll_registered(
        &ACTIVE_OBD,
        &session.owner,
        &CUSTOM_PIDS_TRACKED,
        &session.session_id,
        |obd| obd.is_connected().then(|| obd.source_generation()),
        read,
        |reading| {
            let _ = session.window.emit("custom-pid-reading", reading);
        },
    )
}

fn poll_registered<T>(
    active: &Mutex<Option<Arc<Mutex<T>>>>,
    owner: &Arc<Mutex<T>>,
    registry: &Mutex<Registry>,
    session_id: &str,
    source: impl Fn(&T) -> Option<u32>,
    mut read: impl FnMut(&mut T, &CustomPid) -> Sample,
    mut emit: impl FnMut(Reading<'_>),
) -> StepOutcome {
    let candidates = match registry.lock() {
        Ok(tracked) => tracked.snapshot(session_id),
        Err(_) => return StepOutcome::Continue,
    };
    for entry in candidates {
        let sample = {
            let Some(mut transport) = lock_if_current(active, owner, |t| source(t).is_some())
            else {
                return StepOutcome::Stop;
            };
            // Do not block edits on adapter I/O. Only a read already in flight
            // may finish after removal, and it may no longer publish.
            if source(&transport) != Some(entry.source_generation)
                || !registry
                    .lock()
                    .is_ok_and(|tracked| tracked.contains(&entry))
            {
                continue;
            }
            read(&mut transport, &entry.pid)
        };
        let mut changed_source = false;
        let sent = publish_if_current(
            active,
            owner,
            |transport| {
                let Some(current) = source(transport) else {
                    return false;
                };
                changed_source = current != entry.source_generation;
                !changed_source
            },
            |_| {
                // Transport -> active session -> registry. Serialize publication
                // with replacement, including an identical re-registration.
                let Ok(mut tracked) = registry.lock() else {
                    return;
                };
                let Some(sequence) = tracked.next_sample(&entry) else {
                    return;
                };
                emit(Reading {
                    session_id,
                    source_generation: entry.source_generation,
                    row_id: &entry.row_id,
                    request_id: &entry.request_id,
                    sequence,
                    sample,
                });
            },
        );
        if !sent {
            return if changed_source {
                StepOutcome::Continue
            } else {
                StepOutcome::Stop
            };
        }
    }
    StepOutcome::Continue
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::custom_pid::tests::{registry, remove, track};
    use serde_json::json;

    fn definition(name: &str) -> serde_json::Value {
        json!({"name":name,"mode":"01","pid":"0C","command":"010C","unit":"RPM","equation":"A * 1.0"})
    }

    #[test]
    fn removal_and_identical_replacement_during_io_cancel_the_whole_old_snapshot() {
        let owner = Arc::new(Mutex::new(Some(0)));
        let active = Mutex::new(Some(Arc::clone(&owner)));
        let tracked = registry();
        assert!(track(&tracked, 1, 1, definition("RPM")));
        assert!(track(&tracked, 2, 2, definition("Other")));
        let mut reads = Vec::new();
        let mut emissions = Vec::new();
        let outcome = poll_registered(
            &active,
            &owner,
            &tracked,
            "1",
            |source| *source,
            |_, pid| {
                assert!(tracked.try_lock().is_ok());
                assert!(active.try_lock().is_ok());
                reads.push(pid.name.clone());
                assert!(track(&tracked, 1, 3, definition("RPM")));
                remove(&tracked, 2, 4);
                Sample::Measurement {
                    value: 123.0,
                    unit: "RPM".into(),
                }
            },
            |event| emissions.push(serde_json::to_value(event).unwrap()),
        );
        assert_eq!(outcome, StepOutcome::Continue);
        assert_eq!(reads, ["RPM"]);
        assert!(emissions.is_empty());
        for sample in [
            Sample::Measurement {
                value: 0.0,
                unit: "RPM".into(),
            },
            Sample::FormulaError,
            Sample::NoData,
            Sample::Timeout,
        ] {
            let outcome = poll_registered(
                &active,
                &owner,
                &tracked,
                "1",
                |source| *source,
                |_, _| sample.clone(),
                |event| {
                    assert!(active.try_lock().is_err());
                    assert!(tracked.try_lock().is_err());
                    emissions.push(serde_json::to_value(event).unwrap());
                },
            );
            assert_eq!(outcome, StepOutcome::Continue);
        }
        assert_eq!(emissions.len(), 4);
        for (i, status) in ["measurement", "formulaError", "noData", "timeout"]
            .into_iter()
            .enumerate()
        {
            let event = &emissions[i];
            assert_eq!(event["status"], status);
            assert_eq!(event["sessionId"], "1");
            assert_eq!(event["sourceGeneration"], 0);
            assert_eq!(event["rowId"], format!("{:032x}", 1));
            assert_eq!(event["requestId"], format!("{:032x}", 3));
            assert_eq!(event["sequence"], i + 1);
            if i == 0 {
                assert_eq!(event["value"], 0.0);
                assert_eq!(event["unit"], "RPM");
            } else {
                assert!(event.get("value").is_none());
                assert!(event.get("unit").is_none());
            }
        }
    }

    #[test]
    fn lost_session_or_changed_source_never_publishes_to_the_next_view() {
        for step in ["disconnect", "replace", "replay", "remove"] {
            let owner = Arc::new(Mutex::new(Some(0)));
            let active = Mutex::new(Some(Arc::clone(&owner)));
            let tracked = registry();
            assert!(track(&tracked, 1, 1, definition("RPM")));
            let mut reads = 0;
            let mut emitted = 0;
            let outcome = poll_registered(
                &active,
                &owner,
                &tracked,
                "1",
                |source| *source,
                |source, _| {
                    reads += 1;
                    match step {
                        "disconnect" => *source = None,
                        "replace" => *active.lock().unwrap() = Some(Arc::new(Mutex::new(Some(0)))),
                        "replay" => *source = Some(1),
                        _ => remove(&tracked, 1, 2),
                    }
                    Sample::ReadFailed
                },
                |_| emitted += 1,
            );
            assert_eq!(
                outcome,
                if matches!(step, "disconnect" | "replace") {
                    StepOutcome::Stop
                } else {
                    StepOutcome::Continue
                }
            );
            let _ = poll_registered(
                &active,
                &owner,
                &tracked,
                "1",
                |source| *source,
                |_, _| {
                    reads += 1;
                    Sample::NoData
                },
                |_| emitted += 1,
            );
            assert_eq!((reads, emitted), (1, 0), "{step}");
        }
    }

    #[test]
    fn offline_recording_reports_no_data_and_exhaustion_separately() {
        use std::io::{Seek, Write};
        let path = std::env::temp_dir().join(format!(
            "obdium-custom-{}-{}.json",
            std::process::id(),
            rand::random::<u64>()
        ));
        let mut file = std::fs::OpenOptions::new()
            .create_new(true)
            .read(true)
            .write(true)
            .open(&path)
            .unwrap();
        file.write_all(br#"[{"request":"010C","request_type":"Arbitrary","response":"NO DATA"}]"#)
            .unwrap();
        file.rewind().unwrap();
        let mut obd = OBD::new();
        let replay = obd.start_ordered_replay_file(file);
        std::fs::remove_file(path).unwrap();
        replay.unwrap();
        let mut pid: CustomPid = serde_json::from_value(definition("RPM")).unwrap();
        assert!(matches!(read(&mut obd, &pid), Sample::NoData));
        assert!(matches!(read(&mut obd, &pid), Sample::ReplayEnded));
        pid.command = "010D".into();
        assert!(matches!(read(&mut obd, &pid), Sample::ReplayMissing));
    }
}
