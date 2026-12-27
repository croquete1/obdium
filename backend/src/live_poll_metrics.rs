use obdium::{PollCommandId, PollQueryBatch, PollQueryObservation, PollQueryOutcome};
use serde::Serialize;
use std::{collections::BTreeMap, time::Instant};

const MAX_PIDS_PER_SESSION: usize = 128;
const METRIC_SAMPLE_WINDOW: usize = 64;

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LivePidMetricsSnapshot {
    pub(crate) pids: Vec<LivePidMetric>,
    pub(crate) dropped_observations: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LivePidMetric {
    pub(crate) command: String,
    pub(crate) requested: u64,
    pub(crate) observed: u64,
    /// Complete replies, including protocol-level negative responses.
    pub(crate) completed_replies: u64,
    pub(crate) no_data: u64,
    pub(crate) transaction_errors: u64,
    pub(crate) min_interval_ms: Option<u64>,
    pub(crate) max_interval_ms: Option<u64>,
    pub(crate) p50_interval_ms: Option<u64>,
    pub(crate) p95_interval_ms: Option<u64>,
    pub(crate) p50_latency_ms: Option<u64>,
    pub(crate) p95_latency_ms: Option<u64>,
    pub(crate) max_latency_ms: u64,
}

struct PidState {
    snapshot: LivePidMetric,
    last_started_at: Option<Instant>,
    interval_samples: [u64; METRIC_SAMPLE_WINDOW],
    interval_sample_count: usize,
    next_interval_sample: usize,
    latency_samples: [u64; METRIC_SAMPLE_WINDOW],
    sample_count: usize,
    next_sample: usize,
}

impl PidState {
    fn new(command: PollCommandId) -> Self {
        Self {
            snapshot: LivePidMetric {
                command: command.command(),
                requested: 0,
                observed: 0,
                completed_replies: 0,
                no_data: 0,
                transaction_errors: 0,
                min_interval_ms: None,
                max_interval_ms: None,
                p50_interval_ms: None,
                p95_interval_ms: None,
                p50_latency_ms: None,
                p95_latency_ms: None,
                max_latency_ms: 0,
            },
            last_started_at: None,
            interval_samples: [0; METRIC_SAMPLE_WINDOW],
            interval_sample_count: 0,
            next_interval_sample: 0,
            latency_samples: [0; METRIC_SAMPLE_WINDOW],
            sample_count: 0,
            next_sample: 0,
        }
    }

    fn record(&mut self, observation: PollQueryObservation) {
        self.snapshot.requested = self.snapshot.requested.saturating_add(1);
        match observation.outcome {
            PollQueryOutcome::Reply => {
                self.snapshot.observed = self.snapshot.observed.saturating_add(1);
                self.snapshot.completed_replies = self.snapshot.completed_replies.saturating_add(1)
            }
            PollQueryOutcome::NoData => {
                self.snapshot.observed = self.snapshot.observed.saturating_add(1);
                self.snapshot.no_data = self.snapshot.no_data.saturating_add(1)
            }
            PollQueryOutcome::TransactionError => {
                self.snapshot.transaction_errors =
                    self.snapshot.transaction_errors.saturating_add(1)
            }
        }

        if let Some(previous) = self.last_started_at {
            let interval_ms =
                duration_ms(observation.started_at.saturating_duration_since(previous));
            self.snapshot.min_interval_ms = Some(
                self.snapshot
                    .min_interval_ms
                    .map_or(interval_ms, |current| current.min(interval_ms)),
            );
            self.snapshot.max_interval_ms = Some(
                self.snapshot
                    .max_interval_ms
                    .map_or(interval_ms, |current| current.max(interval_ms)),
            );
            self.interval_samples[self.next_interval_sample] = interval_ms;
            self.next_interval_sample = (self.next_interval_sample + 1) % METRIC_SAMPLE_WINDOW;
            self.interval_sample_count = (self.interval_sample_count + 1).min(METRIC_SAMPLE_WINDOW);
        }
        self.last_started_at = Some(observation.started_at);

        let latency_ms = duration_ms(observation.elapsed);
        self.snapshot.max_latency_ms = self.snapshot.max_latency_ms.max(latency_ms);
        self.latency_samples[self.next_sample] = latency_ms;
        self.next_sample = (self.next_sample + 1) % METRIC_SAMPLE_WINDOW;
        self.sample_count = (self.sample_count + 1).min(METRIC_SAMPLE_WINDOW);
    }

    fn snapshot(&self) -> LivePidMetric {
        let mut snapshot = self.snapshot.clone();
        snapshot.p50_interval_ms =
            percentile(&self.interval_samples, self.interval_sample_count, 50);
        snapshot.p95_interval_ms =
            percentile(&self.interval_samples, self.interval_sample_count, 95);
        snapshot.p50_latency_ms = percentile(&self.latency_samples, self.sample_count, 50);
        snapshot.p95_latency_ms = percentile(&self.latency_samples, self.sample_count, 95);
        snapshot
    }
}

#[derive(Default)]
pub(crate) struct LivePidMetricStore {
    pids: BTreeMap<PollCommandId, PidState>,
    dropped_observations: u64,
}

impl LivePidMetricStore {
    pub(crate) fn record(&mut self, batch: PollQueryBatch) {
        self.dropped_observations = self.dropped_observations.saturating_add(batch.dropped);
        for observation in batch.observations {
            if self.pids.len() >= MAX_PIDS_PER_SESSION
                && !self.pids.contains_key(&observation.command)
            {
                self.dropped_observations = self.dropped_observations.saturating_add(1);
                continue;
            }
            let metrics = self
                .pids
                .entry(observation.command)
                .or_insert_with(|| PidState::new(observation.command));
            metrics.record(observation);
        }
    }

    pub(crate) fn snapshot(&self) -> LivePidMetricsSnapshot {
        LivePidMetricsSnapshot {
            pids: self.pids.values().map(PidState::snapshot).collect(),
            dropped_observations: self.dropped_observations,
        }
    }
}

fn duration_ms(duration: std::time::Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

fn percentile(
    samples: &[u64; METRIC_SAMPLE_WINDOW],
    count: usize,
    percentile: usize,
) -> Option<u64> {
    if count == 0 {
        return None;
    }
    let mut sorted = *samples;
    sorted[..count].sort_unstable();
    let rank = (count * percentile).div_ceil(100);
    Some(sorted[rank.max(1) - 1])
}

#[cfg(test)]
mod tests {
    use super::{LivePidMetricStore, MAX_PIDS_PER_SESSION};
    use obdium::{Command, PollCommandId, PollQueryBatch, PollQueryObservation, PollQueryOutcome};
    use std::time::{Duration, Instant};

    fn observation(
        command: &str,
        started_at: Instant,
        latency_ms: u64,
        outcome: PollQueryOutcome,
    ) -> PollQueryObservation {
        let command = match command {
            "010C" => Command::new_pid(b"010C"),
            "010D" => Command::new_pid(b"010D"),
            _ => panic!("test command is not defined"),
        };
        PollQueryObservation {
            command: PollCommandId::from_command(&command).expect("command is validated"),
            started_at,
            elapsed: Duration::from_millis(latency_ms),
            outcome,
        }
    }

    #[test]
    fn per_pid_metrics_keep_outcomes_cadence_and_latency_separate() {
        let start = Instant::now();
        let mut store = LivePidMetricStore::default();
        store.record(PollQueryBatch {
            observations: vec![
                observation("010C", start, 10, PollQueryOutcome::Reply),
                observation(
                    "010C",
                    start + Duration::from_millis(500),
                    30,
                    PollQueryOutcome::NoData,
                ),
                observation(
                    "010C",
                    start + Duration::from_millis(1_000),
                    20,
                    PollQueryOutcome::TransactionError,
                ),
            ],
            dropped: 0,
        });

        let snapshot = store.snapshot();
        let pid = &snapshot.pids[0];
        assert_eq!(pid.command, "010C");
        assert_eq!(pid.requested, 3);
        assert_eq!(pid.observed, 2);
        assert_eq!(pid.completed_replies, 1);
        assert_eq!(pid.no_data, 1);
        assert_eq!(pid.transaction_errors, 1);
        assert_eq!(pid.min_interval_ms, Some(500));
        assert_eq!(pid.max_interval_ms, Some(500));
        assert_eq!(pid.p50_interval_ms, Some(500));
        assert_eq!(pid.p95_interval_ms, Some(500));
        assert_eq!(pid.p50_latency_ms, Some(20));
        assert_eq!(pid.p95_latency_ms, Some(30));
        assert_eq!(pid.max_latency_ms, 30);
    }

    #[test]
    fn cadence_percentiles_use_a_bounded_recent_window() {
        let start = Instant::now();
        let mut observations = vec![observation("010C", start, 1, PollQueryOutcome::Reply)];
        observations.push(observation(
            "010C",
            start + Duration::from_millis(1_000),
            1,
            PollQueryOutcome::Reply,
        ));
        for index in 1..=64 {
            observations.push(observation(
                "010C",
                start + Duration::from_millis(1_000 + index * 20),
                1,
                PollQueryOutcome::Reply,
            ));
        }

        let mut store = LivePidMetricStore::default();
        store.record(PollQueryBatch {
            observations,
            dropped: 0,
        });

        let pid = &store.snapshot().pids[0];
        assert_eq!(pid.requested, 66);
        assert_eq!(pid.min_interval_ms, Some(20));
        assert_eq!(pid.max_interval_ms, Some(1_000));
        assert_eq!(pid.p50_interval_ms, Some(20));
        assert_eq!(pid.p95_interval_ms, Some(20));
    }

    #[test]
    fn per_pid_store_is_bounded_and_reports_dropped_observations() {
        let start = Instant::now();
        let mut store = LivePidMetricStore::default();
        let observations = (0..=MAX_PIDS_PER_SESSION)
            .map(|pid| {
                let hex = |nibble: usize| {
                    let nibble = u8::try_from(nibble).unwrap_or(0);
                    if nibble < 10 {
                        b'0' + nibble
                    } else {
                        b'A' + nibble - 10
                    }
                };
                let command = Command::new_pid(&[b'0', b'1', hex(pid / 16), hex(pid % 16)]);
                PollQueryObservation {
                    command: PollCommandId::from_command(&command).expect("valid Mode 01 PID"),
                    started_at: start,
                    elapsed: Duration::from_millis(1),
                    outcome: PollQueryOutcome::Reply,
                }
            })
            .collect();
        store.record(PollQueryBatch {
            observations,
            dropped: 0,
        });
        let snapshot = store.snapshot();
        assert_eq!(snapshot.pids.len(), MAX_PIDS_PER_SESSION);
        assert_eq!(snapshot.dropped_observations, 1);

        let existing =
            PollCommandId::from_command(&Command::new_pid(b"0100")).expect("standard PID is valid");
        store.record(PollQueryBatch {
            observations: vec![PollQueryObservation {
                command: existing,
                started_at: start + Duration::from_millis(1),
                elapsed: Duration::from_millis(1),
                outcome: PollQueryOutcome::Reply,
            }],
            dropped: 0,
        });
        let snapshot = store.snapshot();
        let first = snapshot
            .pids
            .iter()
            .find(|pid| pid.command == "0100")
            .expect("the first PID remains tracked");
        assert_eq!(first.requested, 2);
        assert_eq!(snapshot.dropped_observations, 1);
    }
}
