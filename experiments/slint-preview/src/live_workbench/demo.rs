//! Explicit offline fixture. No worker, adapter, session recorder or catalogue.
use super::{Choice, Lane};
use obdium::diagnostic_session::live_monitor::{MonitorState, Period};
use obdium::live_data::{EcuLiveReading, LivePid, LiveRead};
use obdium::live_history::LiveHistory;
use obdium::pid_support::EcuSource;
use obdium::scalar::{Scalar, Unit};
use std::time::Instant;

const PRIMARY: EcuSource = EcuSource::Can11(0x7E8);
const SECONDARY: EcuSource = EcuSource::Can11(0x7E9);

pub(super) fn choices() -> Vec<Choice> {
    [
        LivePid::EngineSpeed,
        LivePid::VehicleSpeed,
        LivePid::CoolantTemperature,
        LivePid::EngineLoad,
        LivePid::ThrottlePosition,
        LivePid::IntakeAirTemperature,
    ]
    .into_iter()
    .enumerate()
    .map(|(index, pid)| Choice {
        pid,
        selected: index < 4,
        period: Period::Two,
        sources: if pid == LivePid::VehicleSpeed {
            vec![PRIMARY, SECONDARY]
        } else {
            vec![PRIMARY]
        },
    })
    .collect()
}

fn sample(pid: LivePid, step: usize) -> Option<LiveRead> {
    // Includes standstill, fractional RPM, a second ECU and one omitted reply.
    const CYCLE: [u8; 16] = [0, 0, 7, 19, 28, 41, 54, 60, 53, 44, 37, 39, 31, 25, 16, 5];
    const LOAD: [u8; 16] = [8, 24, 55, 74, 58, 84, 62, 46, 22, 18, 30, 52, 33, 18, 11, 9];
    // Give throttle its own synthetic shape. Offsetting speed by a
    // constant would draw an identical line on independent chart scales.
    const THROTTLE: [u8; 16] = [3, 10, 29, 42, 30, 55, 33, 12, 4, 6, 18, 27, 8, 6, 4, 3];
    const RPM: [u16; 16] = [
        810, 920, 1340, 2210, 1970, 2600, 2320, 2770, 2130, 1840, 1660, 2100, 1790, 1430, 1120, 910,
    ];
    let index = step % CYCLE.len();
    let speed = f32::from(CYCLE[index]);
    let (value, unit) = match pid {
        LivePid::EngineSpeed => (f32::from(RPM[index]) + 0.25, Unit::RPM),
        LivePid::VehicleSpeed => (speed, Unit::KilometersPerHour),
        LivePid::EngineLoad => (f32::from(LOAD[index]), Unit::Percent),
        LivePid::CoolantTemperature => (82.0 + ((step % 64) / 5) as f32, Unit::Celsius),
        LivePid::IntakeAirTemperature => (24.0 - (speed / 15.0).floor(), Unit::Celsius),
        LivePid::ThrottlePosition => (f32::from(THROTTLE[index]), Unit::Percent),
        LivePid::ManifoldAbsolutePressure | LivePid::MassAirFlow => return None,
    };
    let reading = |source, value| EcuLiveReading {
        source,
        value: Scalar::new(value, unit, None),
        payload: Vec::new(),
    };
    let mut result = LiveRead {
        pid,
        readings: vec![reading(PRIMARY, value)],
        missing_sources: Vec::new(),
    };
    if pid == LivePid::VehicleSpeed {
        if step % CYCLE.len() == 6 {
            result.missing_sources.push(SECONDARY);
        } else {
            result
                .readings
                .push(reading(SECONDARY, (speed - 2.0).max(0.0)));
        }
    }
    Some(result)
}

struct Signal {
    choice: Choice,
    due: Instant,
    observed: Option<Instant>,
    step: usize,
}

pub(super) struct Demo {
    pub state: MonitorState,
    pub history: LiveHistory,
    pub completed: u64,
    signals: Vec<Signal>,
}

impl Demo {
    pub fn new(choices: &[Choice], now: Instant) -> Self {
        Self {
            state: MonitorState::Running,
            history: LiveHistory::default(),
            completed: 0,
            signals: choices
                .iter()
                .filter(|c| c.selected)
                .cloned()
                .map(|choice| Signal {
                    choice,
                    due: now,
                    observed: None,
                    step: 0,
                })
                .collect(),
        }
    }

    pub fn example(choices: &[Choice], start: Instant) -> Option<(Self, Instant)> {
        let mut demo = Self::new(choices, start);
        let mut at = start;
        for _ in 0..29 {
            if !demo.advance(at) {
                return None;
            }
            at = at.checked_add(std::time::Duration::from_secs(2))?;
        }
        Some((demo, at.checked_sub(std::time::Duration::from_secs(1))?))
    }

    pub fn lanes(&self) -> Vec<Lane> {
        self.signals
            .iter()
            .flat_map(|s| {
                s.choice.sources.iter().map(|&source| Lane {
                    pid: s.choice.pid,
                    period: s.choice.period,
                    source,
                    at: s.observed,
                    latency: None,
                })
            })
            .collect()
    }

    pub fn advance(&mut self, now: Instant) -> bool {
        if self.state != MonitorState::Running {
            return false;
        }
        let mut changed = false;
        for signal in &mut self.signals {
            if now < signal.due {
                continue;
            }
            let (Some(next), Some(read)) = (
                now.checked_add(signal.choice.period.duration()),
                sample(signal.choice.pid, signal.step),
            ) else {
                self.state = MonitorState::Failed;
                return true;
            };
            self.history.record(&read, now);
            self.completed = self.completed.saturating_add(1);
            signal.observed = Some(now);
            signal.due = next;
            signal.step = signal.step.wrapping_add(1);
            changed = true;
        }
        changed
    }
}
