//! Bounded in-memory history for manually requested live observations.
//!
//! Each ECU and PID remains a separate series. This history is session-local,
//! is never persisted, and does not request or schedule vehicle data.

use crate::live_data::{ConfiguredLiveRead, LivePid, LiveRead};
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

#[derive(Clone, Debug, PartialEq)]
pub struct LiveHistorySeries {
    pub pid: LivePid,
    pub source: EcuSource,
    points: VecDeque<HistoryPoint>,
    last_request: Instant,
}

#[derive(Clone, Debug, PartialEq)]
struct HistoryPoint {
    sample: LiveHistorySample,
    gap_after: bool,
}

impl HistoryPoint {
    fn new(sample: LiveHistorySample) -> Self {
        Self {
            sample,
            gap_after: false,
        }
    }
}

impl LiveHistorySeries {
    pub fn samples(&self) -> impl Iterator<Item = &LiveHistorySample> {
        self.points.iter().map(|point| &point.sample)
    }

    /// Each None marks one or more requests with no measurement for this
    /// source. A break does not consume any of the bounded measurement slots.
    pub fn positions(&self) -> impl Iterator<Item = Option<&LiveHistorySample>> {
        self.points.iter().flat_map(|point| {
            std::iter::once(Some(&point.sample)).chain(point.gap_after.then_some(None))
        })
    }

    fn observe(&mut self, sample: LiveHistorySample) {
        if sample.observed_at <= self.last_request {
            return;
        }
        if self.points.len() == MAX_LIVE_HISTORY_SAMPLES_PER_SERIES {
            self.points.pop_front();
        }
        self.last_request = sample.observed_at;
        self.points.push_back(HistoryPoint::new(sample));
    }

    fn miss(&mut self, at: Instant) {
        if at > self.last_request {
            if let Some(point) = self.points.back_mut() {
                point.gap_after = true;
                self.last_request = at;
            }
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LiveHistory {
    protocol: Option<ObdProtocol>,
    sources: Vec<EcuSource>,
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
    /// explicit read. Missing or invalid values can break an existing series,
    /// but an older timestamp cannot rewrite or interrupt it.
    pub fn record(&mut self, read: &LiveRead, observed_at: Instant) {
        if read.pid.requires_verified_ecu_scale() {
            return;
        }
        self.record_validated(read, observed_at);
    }

    pub fn record_configured(&mut self, configured: &ConfiguredLiveRead, observed_at: Instant) {
        let read = configured.read();
        if !read.pid.requires_verified_ecu_scale() {
            return;
        }
        let configuration_pid = match read.pid {
            LivePid::ManifoldAbsolutePressure => 0x4F,
            LivePid::MassAirFlow => 0x50,
            _ => return,
        };
        let evidence = configured.evidence();
        if evidence.len() != read.readings.len()
            || read.readings.iter().any(|reading| {
                evidence
                    .iter()
                    .filter(|item| item.source == reading.source)
                    .count()
                    != 1
            })
            || evidence.iter().any(|item| {
                item.configuration_pid != configuration_pid
                    || !read
                        .readings
                        .iter()
                        .any(|reading| reading.source == item.source)
            })
        {
            return;
        }
        self.record_validated(read, observed_at);
    }

    fn record_validated(&mut self, read: &LiveRead, observed_at: Instant) {
        let expected_unit = read.pid.canonical_unit();
        for &source in &read.missing_sources {
            if let Some(series) = self.series_mut(read.pid, source) {
                series.miss(observed_at);
            }
        }
        for reading in &read.readings {
            let source = reading.source;
            if read.missing_sources.contains(&source) {
                continue;
            }
            if !reading.value.value.is_finite() || reading.value.unit != expected_unit {
                if let Some(series) = self.series_mut(read.pid, source) {
                    series.miss(observed_at);
                }
                continue;
            }
            let sample = LiveHistorySample {
                observed_at,
                value: reading.value.value,
                unit: reading.value.unit,
            };
            if let Some(series) = self.series_mut(read.pid, source) {
                series.observe(sample);
            } else if self.series.len() < MAX_LIVE_HISTORY_SERIES {
                self.series.push(LiveHistorySeries {
                    pid: read.pid,
                    source,
                    points: VecDeque::from([HistoryPoint::new(sample)]),
                    last_request: observed_at,
                });
            } else {
                self.capacity_reached = true;
            }
        }
    }

    fn series_mut(&mut self, pid: LivePid, source: EcuSource) -> Option<&mut LiveHistorySeries> {
        self.series
            .iter_mut()
            .find(|series| series.pid == pid && series.source == source)
    }

    pub(crate) fn same_network(&self, protocol: ObdProtocol, sources: &[EcuSource]) -> bool {
        self.protocol == Some(protocol) && self.sources == sources
    }

    /// Probe order is immaterial. A changed set of responders or protocol
    /// makes continuity ambiguous, even for an ECU address present in both.
    pub(crate) fn observe_network(
        &mut self,
        protocol: ObdProtocol,
        sources: impl Iterator<Item = EcuSource>,
    ) {
        let mut sources = sources.collect::<Vec<_>>();
        sources.sort_unstable();
        if !self.same_network(protocol, &sources) {
            self.clear();
            self.protocol = Some(protocol);
            self.sources = sources;
        }
    }

    /// Mark a deliberate interruption without fabricating a sensor failure
    /// or spending a measurement slot.
    pub fn break_trends(&mut self) {
        for series in &mut self.series {
            if let Some(point) = series.points.back_mut() {
                point.gap_after = true;
            }
        }
    }

    pub fn clear(&mut self) {
        self.protocol = None;
        self.sources.clear();
        self.series.clear();
        self.capacity_reached = false;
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

    fn missing(source: EcuSource) -> LiveRead {
        LiveRead {
            pid: LivePid::EngineSpeed,
            readings: Vec::new(),
            missing_sources: vec![source],
        }
    }

    fn values(history: &LiveHistory) -> Vec<Option<f32>> {
        history
            .series_for(LivePid::EngineSpeed)
            .next()
            .unwrap()
            .positions()
            .map(|position| position.map(|sample| sample.value))
            .collect()
    }

    #[test]
    fn missing_requests_are_scoped_ordered_and_do_not_create_series() {
        let start = Instant::now();
        let at = |second| start + Duration::from_secs(second);
        let source = EcuSource::Can11(0x7e8);
        let mut history = LiveHistory::default();
        history.record(&missing(source), at(0));
        assert!(history.series_for(LivePid::EngineSpeed).next().is_none());
        history.record(&read(source, 0.0), at(1));
        history.record(&missing(source), at(1));
        history.record(&missing(EcuSource::Can29(0x18DAF110)), at(2));
        let mut other = missing(source);
        other.pid = LivePid::VehicleSpeed;
        history.record(&other, at(3));
        assert_eq!(values(&history), [Some(0.0)]);

        history.record(&missing(source), at(4));
        history.record(&missing(source), at(6));
        history.record(&read(source, 500.0), at(5));
        assert_eq!(values(&history), [Some(0.0), None]);
        history.record(&read(source, 1000.0), at(7));
        history.record(&missing(source), at(6));
        assert_eq!(values(&history), [Some(0.0), None, Some(1000.0)]);
        let mut inconsistent = read(source, 2000.0);
        inconsistent.missing_sources.push(source);
        history.record(&inconsistent, at(8));
        assert_eq!(values(&history), [Some(0.0), None, Some(1000.0), None]);
        history.clear();
        assert!(history.series_for(LivePid::EngineSpeed).next().is_none());
    }

    #[test]
    fn breaks_are_bounded_without_evicting_valid_measurements() {
        let source = EcuSource::Can11(0x7e8);
        let mut history = LiveHistory::default();
        let start = Instant::now();
        for n in 0..=MAX_LIVE_HISTORY_SAMPLES_PER_SERIES {
            let at = start + Duration::from_secs(3 * n as u64);
            history.record(&read(source, n as f32), at);
            history.record(&missing(source), at + Duration::from_secs(1));
            history.record(&missing(source), at + Duration::from_secs(2));
        }
        let positions = values(&history);
        assert_eq!(positions.len(), 2 * MAX_LIVE_HISTORY_SAMPLES_PER_SERIES);
        let (pairs, remainder) = positions.as_chunks::<2>();
        assert!(remainder.is_empty());
        for (index, pair) in pairs.iter().enumerate() {
            assert_eq!(*pair, [Some((index + 1) as f32), None]);
        }
        let measured = history.series_for(LivePid::EngineSpeed).next().unwrap();
        assert_eq!(
            measured.samples().count(),
            MAX_LIVE_HISTORY_SAMPLES_PER_SERIES
        );
        assert_eq!(
            measured.samples().last().unwrap().observed_at,
            start + Duration::from_secs(3 * MAX_LIVE_HISTORY_SAMPLES_PER_SERIES as u64)
        );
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
