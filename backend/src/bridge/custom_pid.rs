use super::CustomPid;
use obdium::Command;
use std::collections::HashMap;
use std::sync::Mutex;

type Tracked = Mutex<HashMap<String, CustomPid>>;

const MAX_TRACKED: usize = 32;
const MAX_PAYLOAD_BYTES: usize = 2048;
const MAX_NAME_CHARS: usize = 55;

fn valid_text(value: &str, max_chars: usize) -> bool {
    !value.is_empty()
        && value.trim() == value
        && value.chars().count() <= max_chars
        && !value.chars().any(char::is_control)
}

fn validated_read(payload: &str) -> Option<CustomPid> {
    if payload.len() > MAX_PAYLOAD_BYTES {
        return None;
    }
    let mut pid: CustomPid = serde_json::from_str(payload).ok()?;
    // The legacy equation evaluator accepts only 41 and 62 response headers.
    let mode = pid.mode.strip_prefix('$').unwrap_or(&pid.mode);
    if !matches!(mode, "01" | "22")
        || !valid_text(&pid.name, MAX_NAME_CHARS)
        || !valid_text(&pid.unit, 32)
        || !valid_text(&pid.equation, 128)
        || !pid.equation.is_ascii()
        || !matches!(pid.pid.len(), 2 | 4)
    {
        return None;
    }
    let command = format!("{mode}{}", pid.pid.to_ascii_uppercase());
    if !Command::is_parameter_read(command.as_bytes())
        || !pid.command.eq_ignore_ascii_case(&command)
    {
        return None;
    }
    pid.command = command;
    Some(pid)
}

pub(super) fn track(tracked: &Tracked, payload: &str) -> bool {
    let Some(pid) = validated_read(payload) else {
        return false;
    };
    let Ok(mut pids) = tracked.lock() else {
        return false;
    };
    if pids.len() >= MAX_TRACKED && !pids.contains_key(&pid.name) {
        return false;
    }
    pids.insert(pid.name.clone(), pid);
    true
}

pub(super) fn remove(tracked: &Tracked, payload: &str) {
    if payload.len() > MAX_PAYLOAD_BYTES {
        return;
    }
    let Ok(name) = serde_json::from_str::<String>(payload) else {
        return;
    };
    if let Ok(mut pids) = tracked.lock() {
        pids.remove(&name);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn definition(mode: &str, pid: &str, command: &str) -> serde_json::Value {
        json!({"name":"Engine", "mode":mode, "pid":pid, "command":command,
               "unit":"RPM", "equation":"A * 1.0"})
    }

    #[test]
    fn inconsistent_custom_reads_never_replace_a_valid_tracked_request() {
        let tracked = Tracked::default();
        let valid = definition("$01", "0C", "010C");
        assert!(track(&tracked, &valid.to_string()));
        for invalid in [
            definition("$01", "0C", "04"),
            definition("$01", "0C", "010D"),
            definition("$01", "0C", "010C\r"),
            definition("$22", "0100", "0100"),
            definition("$22", "F1", "22F1"),
            definition("$04", "00", "0400"),
            definition("$01", "GG", "01GG"),
            definition("$01", "0C", "ATI"),
        ] {
            assert!(!track(&tracked, &invalid.to_string()));
        }
        assert_eq!(tracked.lock().unwrap()["Engine"].command, "010C");
        assert!(track(
            &tracked,
            &definition("$22", "f40d", "22F40D").to_string()
        ));
        assert_eq!(tracked.lock().unwrap()["Engine"].command, "22F40D");
        remove(&tracked, r#""Engine""#);
        assert!(tracked.lock().unwrap().is_empty());
    }

    #[test]
    fn bounded_registry_rejects_bad_envelopes_and_still_allows_removal_at_capacity() {
        let tracked = Tracked::default();
        let valid = definition("01", "0c", "010c");
        for (field, value) in [
            ("equation", "A".repeat(129)),
            ("unit", "rpm\n".into()),
            ("name", "a".repeat(56)),
            ("unexpected", "x".into()),
            ("pid", "1".repeat(MAX_PAYLOAD_BYTES)),
        ] {
            let mut invalid = valid.clone();
            invalid[field] = json!(value);
            assert!(!track(&tracked, &invalid.to_string()));
        }
        for index in 0..MAX_TRACKED {
            let mut item = valid.clone();
            item["name"] = json!(format!("item-{index}"));
            assert!(track(&tracked, &item.to_string()));
        }
        assert!(!track(&tracked, &valid.to_string()));
        remove(&tracked, "item-0");
        assert_eq!(tracked.lock().unwrap().len(), MAX_TRACKED);
        remove(&tracked, r#""item-0""#);
        assert!(track(&tracked, &valid.to_string()));
        assert!(track(
            &tracked,
            &definition("$22", "f40d", "22f40d").to_string()
        ));
        assert_eq!(tracked.lock().unwrap()["Engine"].command, "22F40D");
        assert_eq!(tracked.lock().unwrap().len(), MAX_TRACKED);
    }
}
