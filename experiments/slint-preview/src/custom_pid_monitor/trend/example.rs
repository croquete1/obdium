//! Offline examples are decoded through the real custom PID reader.
//! All bytes and timestamps below are synthetic.
use super::{CustomPidMonitor, Selection};
use obdium::custom_pid::{decode_custom_pid_response, CustomPidDefinition, CustomPidMode};
use obdium::pid_support::EcuSource;
use std::time::{Duration, Instant};

const SOURCES: [EcuSource; 2] = [EcuSource::Can11(0x7e8), EcuSource::Can11(0x7e9)];

pub(super) fn build(now: Instant) -> Option<CustomPidMonitor> {
    let origin = now.checked_sub(Duration::from_secs(64))?;
    let mut preview = CustomPidMonitor::default();
    let temperature =
        CustomPidDefinition::new("Sensor A", "F40D", 1, "A - 40", "°C", "Synthetic").ok()?;
    let speed = CustomPidDefinition::new_for_mode(
        CustomPidMode::Mode01,
        "Sensor B",
        "0D",
        1,
        "A",
        "km/h",
        "Synthetic",
    )
    .ok()?;
    for (definition, header) in [(temperature, "04 62 F4 0D"), (speed, "03 41 0D")] {
        preview.add(definition).ok()?;
        let entry = preview.entries.last_mut()?;
        let mut at = origin;
        let values = [
            40u8, 41, 46, 54, 53, 56, 61, 58, 60, 59, 71, 78, 82, 86, 90, 90, 87, 84, 79, 74, 69,
            63, 47, 42, 42, 44, 49,
        ];
        for (i, value) in values.into_iter().enumerate() {
            if i != 0 {
                at += Duration::from_secs(if i % 4 == 0 { 4 } else { 2 });
            }
            let primary = format!("7E8 {header} {value:02X}");
            let peer = format!("7E9 {header} {:02X}", values[(i + 2) % values.len()] - 6);
            let mode = if entry.definition.mode() == CustomPidMode::Mode01 {
                "01"
            } else {
                "22"
            };
            let raw = match i {
                5 => format!("{primary}\r7E9 03 7F {mode} 31"),
                8 => peer,
                12 => "NO DATA".to_owned(),
                18 => primary,
                21 => String::new(),
                _ => format!("{primary}\r{peer}"),
            };
            let read = decode_custom_pid_response(&raw, &entry.definition, &SOURCES).ok()?;
            if !entry.history.record(at, &read) {
                return None;
            }
        }
    }
    let entry = preview.entries.first()?;
    preview.selection = Some(Selection {
        second: Some(SOURCES[1]),
        ..Selection::new(entry)
    });
    Some(preview)
}
