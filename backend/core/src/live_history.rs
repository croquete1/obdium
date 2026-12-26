//! Bounded in-memory history for manually requested live observations.
//!
//! Each ECU and PID remains a separate series. This history is session-local,
//! is never persisted, and does not request or schedule vehicle data.

use crate::live_data::{LivePid, LiveRead};
use crate::pid_support::EcuSource;
use crate::protocol::ObdProtocol;
use crate::scalar::Unit;
use std::collections::VecDeque;
use std::time::Instant;

pub const MAX_LIVE_HISTORY_SERIES: usize = 128;
pub const MAX_LIVE_HISTORY_SAMPLES_PER_SERIES: usize = 60;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LiveHistorySample {
    pub observed_at: Instant,
    pub value: f32,
    pub unit: Unit,
}

#[derive(Debug, PartialEq)]
pub struct LiveHistorySeries {
    pub pid: LivePid,
    pub source: EcuSource,
    samples: VecDeque<LiveHistorySample>,
}

impl LiveHistorySeries {
    pub fn samples(&self) -> impl Iterator<Item = &LiveHistorySample> {
        self.samples.iter()
    }
}

#[derive(Debug, Default, PartialEq)]
pub struct LiveHistory {
    protocol: Option<ObdProtocol>,
    series: Vec<LiveHistorySeries>,
    capacity_reached: bool,
}

impl LiveHistory {
    pub fn series_for(&self, pid: LivePid) -> impl Iterator<Item = &LiveHistorySeries> {
        self.series.iter().filter(move |series| series.pid == pid)
    }

    /// True when additional ECU/PID combinations could not be retained.
    pub fn capacity_reached(&self) -> bool {
        self.capacity_reached
    }

    /// Add only finite decoder results with the expected unit from one completed
    /// explicit read. A sample with an older timestamp cannot rewrite history.
    pub fn record(&mut self, read: &LiveRead, observed_at: Instant) {
        if read.pid.requires_verified_ecu_scale() {
            return;
        }
        let expected_unit = unit_for(read.pid);
        for reading in &read.readings {
            if !reading.value.value.is_finite() || reading.value.unit != expected_unit {
                continue;
            }

            let sample = LiveHistorySample {
                observed_at,
                value: reading.value.value,
                unit: reading.value.unit,
            };
            let index = self
                .series
                .iter()
                .position(|series| series.pid == read.pid && series.source == reading.source);
            let index = match index {
                Some(index) => index,
                None if self.series.len() < MAX_LIVE_HISTORY_SERIES => {
                    self.series.push(LiveHistorySeries {
                        pid: read.pid,
                        source: reading.source,
                        samples: VecDeque::new(),
                    });
                    self.series.len() - 1
                }
                None => {
                    self.capacity_reached = true;
                    continue;
                }
            };
            let Some(series) = self.series.get_mut(index) else {
                continue;
            };

            if series
                .samples
                .back()
                .is_some_and(|previous| sample.observed_at <= previous.observed_at)
            {
                continue;
            }
            if series.samples.len() == MAX_LIVE_HISTORY_SAMPLES_PER_SERIES {
                series.samples.pop_front();
            }
            series.samples.push_back(sample);
        }
    }

    /// Identical source addresses can belong to different vehicle networks.
    pub(crate) fn observe_protocol(&mut self, protocol: ObdProtocol) {
        if self.protocol != Some(protocol) {
            self.clear();
            self.protocol = Some(protocol);
        }
    }

    pub fn clear(&mut self) {
        self.protocol = None;
        self.series.clear();
        self.capacity_reached = false;
    }
}

fn unit_for(pid: LivePid) -> Unit {
    match pid {
        LivePid::EngineLoad => Unit::Percent,
        LivePid::CoolantTemperature => Unit::Celsius,
        LivePid::ManifoldAbsolutePressure => Unit::KiloPascal,
        LivePid::EngineSpeed => Unit::RPM,
        LivePid::VehicleSpeed => Unit::KilometersPerHour,
        LivePid::IntakeAirTemperature => Unit::Celsius,
        LivePid::MassAirFlow => Unit::GramsPerSecond,
        LivePid::ThrottlePosition => Unit::Percent,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::live_data::EcuLiveReading;
    use crate::scalar::Scalar;
    use std::time::Duration;

    fn read(source: EcuSource, value: f32) -> LiveRead {
        LiveRead {
            pid: LivePid::EngineSpeed,
            readings: vec![EcuLiveReading {
                source,
                value: Scalar::new(value, Unit::RPM, None),
                payload: Vec::new(),
            }],
            missing_sources: Vec::new(),
        }
    }

    #[test]
    fn records_zero_and_keeps_each_ecu_in_a_distinct_series() {
        let mut history = LiveHistory::default();
        let start = Instant::now();
        history.record(&read(EcuSource::Can11(0x7E8), 0.0), start);
        history.record(
            &read(EcuSource::Can11(0x7E9), 1200.0),
            start + Duration::from_secs(1),
        );

        let series: Vec<_> = history.series_for(LivePid::EngineSpeed).collect();
        assert_eq!(series.len(), 2);
        assert_eq!(series[0].source, EcuSource::Can11(0x7E8));
        assert_eq!(
            series[0].samples().next().map(|sample| sample.value),
            Some(0.0)
        );
        assert_eq!(series[1].source, EcuSource::Can11(0x7E9));
        assert_eq!(
            series[1].samples().next().map(|sample| sample.value),
            Some(1200.0)
        );
    }

    #[test]
    fn scale_verified_added_measurements_keep_units_in_bounded_chart_history() {
        let source = EcuSource::Can11(0x7E8);
        let observed_at = Instant::now();
        let mut history = LiveHistory::default();

        for (pid, value, unit) in [
            (LivePid::IntakeAirTemperature, 24.0, Unit::Celsius),
            (LivePid::ThrottlePosition, 50.0, Unit::Percent),
        ] {
            let read = LiveRead {
                pid,
                readings: vec![EcuLiveReading {
                    source,
                    value: Scalar::new(value, unit, None),
                    payload: Vec::new(),
                }],
                missing_sources: Vec::new(),
            };
            history.record(&read, observed_at);

            let series = history.series_for(pid).next().expect("matching series");
            let sample = series.samples().next().expect("matching sample");
            assert_eq!(sample.value, value);
            assert_eq!(sample.unit, unit);

            let mut wrong_unit = read;
            wrong_unit.readings[0].value.unit = Unit::RPM;
            history.record(&wrong_unit, observed_at + Duration::from_secs(1));
            assert_eq!(
                history
                    .series_for(pid)
                    .next()
                    .expect("matching series")
                    .samples()
                    .count(),
                1
            );
        }
    }

    #[test]
    fn does_not_record_measurements_without_verified_ecu_scale() {
        let source = EcuSource::Can11(0x7E8);
        let observed_at = Instant::now();
        let mut history = LiveHistory::default();

        for (pid, value, unit) in [
            (LivePid::ManifoldAbsolutePressure, 100.0, Unit::KiloPascal),
            (LivePid::MassAirFlow, 50.0, Unit::GramsPerSecond),
        ] {
            let read = LiveRead {
                pid,
                readings: vec![EcuLiveReading {
                    source,
                    value: Scalar::new(value, unit, None),
                    payload: Vec::new(),
                }],
                missing_sources: Vec::new(),
            };
            history.record(&read, observed_at);
            assert_eq!(history.series_for(pid).count(), 0);
        }
    }

    #[test]
    fn retains_only_the_most_recent_samples_per_series() {
        let mut history = LiveHistory::default();
        let start = Instant::now();
        for sample in 0..=MAX_LIVE_HISTORY_SAMPLES_PER_SERIES {
            history.record(
                &read(EcuSource::Can11(0x7E8), sample as f32),
                start + Duration::from_secs(sample as u64),
            );
        }

        let samples: Vec<_> = history
            .series_for(LivePid::EngineSpeed)
            .next()
            .expect("one series")
            .samples()
            .collect();
        assert_eq!(samples.len(), MAX_LIVE_HISTORY_SAMPLES_PER_SERIES);
        assert_eq!(samples[0].value, 1.0);
        assert_eq!(samples.last().map(|sample| sample.value), Some(60.0));
    }

    #[test]
    fn ignores_non_finite_wrong_unit_and_out_of_order_samples() {
        let source = EcuSource::Can11(0x7E8);
        let mut history = LiveHistory::default();
        let start = Instant::now();
        history.record(&read(source, 1200.0), start);
        history.record(&read(source, 1800.0), start);
        history.record(&read(source, f32::NAN), start + Duration::from_secs(1));

        let mut wrong_unit = read(source, 0.0);
        wrong_unit.readings[0].value.unit = Unit::KilometersPerHour;
        history.record(&wrong_unit, start + Duration::from_secs(2));

        let samples: Vec<_> = history
            .series_for(LivePid::EngineSpeed)
            .next()
            .expect("one series")
            .samples()
            .collect();
        assert_eq!(samples.len(), 1);
        assert_eq!(samples[0].value, 1200.0);
    }

    #[test]
    fn reports_when_the_series_limit_is_reached() {
        let mut history = LiveHistory::default();
        let observed_at = Instant::now();
        for id in 0..=MAX_LIVE_HISTORY_SERIES {
            history.record(&read(EcuSource::Can11(id as u16), id as f32), observed_at);
        }

        assert_eq!(history.series.len(), MAX_LIVE_HISTORY_SERIES);
        assert!(history.capacity_reached());
        history.clear();
        assert!(!history.capacity_reached());
        assert_eq!(history.series_for(LivePid::EngineSpeed).count(), 0);
    }
}
