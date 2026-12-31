//! One scheduler per session for live polling.
//!
//! Every polling group used to run on its own thread and compete for the
//! session lock, so up to seven groups could queue behind a slow adapter
//! and fire back to back as soon as it answered. A single schedule runs the
//! groups one at a time, in deadline order, on one thread. A group that
//! overruns pushes later groups back instead of piling requests up, and
//! missed periods are skipped (see [`crate::blocking`]'s `Ticker`).

use crate::blocking::next_deadline;
use std::{
    cmp::Reverse,
    thread,
    time::{Duration, Instant},
};

/// While live polling is paused for another request, due jobs are checked
/// again after this delay instead of spinning.
const PAUSED_RETRY: Duration = Duration::from_millis(250);
const METRICS_INTERVAL: Duration = Duration::from_secs(5);
const LATENCY_SAMPLE_WINDOW: usize = 64;

/// Priority only breaks exact deadline ties. Older due work always runs first,
/// so priority cannot starve a polling group.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PollPriority {
    Background,
    Normal,
    High,
    Critical,
}

/// Bounded, session-local summary for one static polling group.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PollJobMetrics {
    pub(crate) name: &'static str,
    pub(crate) priority: PollPriority,
    pub(crate) period_ms: Option<u64>,
    pub(crate) runs: u64,
    pub(crate) late_runs: u64,
    pub(crate) missed_periods: u64,
    pub(crate) min_interval_ms: Option<u64>,
    pub(crate) max_interval_ms: Option<u64>,
    /// Nearest-rank percentiles over the most recent bounded sample window.
    pub(crate) p50_execution_ms: Option<u64>,
    pub(crate) p95_execution_ms: Option<u64>,
    pub(crate) max_schedule_lag_ms: u64,
    pub(crate) max_execution_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PollScheduleSnapshot {
    pub(crate) jobs: Vec<PollJobMetrics>,
}

struct JobMetrics {
    snapshot: PollJobMetrics,
    last_started: Option<Instant>,
    execution_samples: [u64; LATENCY_SAMPLE_WINDOW],
    sample_count: usize,
    next_sample: usize,
}

impl JobMetrics {
    fn new(name: &'static str, priority: PollPriority, period: Option<Duration>) -> Self {
        Self {
            snapshot: PollJobMetrics {
                name,
                priority,
                period_ms: period.map(duration_ms),
                runs: 0,
                late_runs: 0,
                missed_periods: 0,
                min_interval_ms: None,
                max_interval_ms: None,
                p50_execution_ms: None,
                p95_execution_ms: None,
                max_schedule_lag_ms: 0,
                max_execution_ms: 0,
            },
            last_started: None,
            execution_samples: [0; LATENCY_SAMPLE_WINDOW],
            sample_count: 0,
            next_sample: 0,
        }
    }

    fn record(
        &mut self,
        started: Instant,
        finished: Instant,
        due: Instant,
        period: Option<Duration>,
    ) {
        let lag = started.checked_duration_since(due).unwrap_or_default();
        let execution = finished.checked_duration_since(started).unwrap_or_default();
        let execution_ms = duration_ms(execution);
        self.snapshot.runs = self.snapshot.runs.saturating_add(1);
        if !lag.is_zero() {
            self.snapshot.late_runs = self.snapshot.late_runs.saturating_add(1);
        }
        self.snapshot.max_schedule_lag_ms = self.snapshot.max_schedule_lag_ms.max(duration_ms(lag));
        self.snapshot.max_execution_ms = self.snapshot.max_execution_ms.max(execution_ms);
        self.execution_samples[self.next_sample] = execution_ms;
        self.next_sample = (self.next_sample + 1) % LATENCY_SAMPLE_WINDOW;
        self.sample_count = (self.sample_count + 1).min(LATENCY_SAMPLE_WINDOW);
        self.snapshot.p50_execution_ms = percentile(&self.execution_samples, self.sample_count, 50);
        self.snapshot.p95_execution_ms = percentile(&self.execution_samples, self.sample_count, 95);

        if let Some(last_started) = self.last_started {
            let interval = duration_ms(
                started
                    .checked_duration_since(last_started)
                    .unwrap_or_default(),
            );
            self.snapshot.min_interval_ms = Some(
                self.snapshot
                    .min_interval_ms
                    .map_or(interval, |current| current.min(interval)),
            );
            self.snapshot.max_interval_ms = Some(
                self.snapshot
                    .max_interval_ms
                    .map_or(interval, |current| current.max(interval)),
            );
        }
        self.last_started = Some(started);

        if let Some(period) = period.filter(|period| !period.is_zero()) {
            if let Some(first_missed) = due.checked_add(period) {
                if finished >= first_missed {
                    let missed = 1u128.saturating_add(
                        finished.duration_since(first_missed).as_nanos() / period.as_nanos(),
                    );
                    self.snapshot.missed_periods = self
                        .snapshot
                        .missed_periods
                        .saturating_add(u64::try_from(missed).unwrap_or(u64::MAX));
                }
            }
        }
    }
}

fn percentile(
    samples: &[u64; LATENCY_SAMPLE_WINDOW],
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

fn duration_ms(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

/// What a polling step reports back to the schedule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StepOutcome {
    /// Keep polling.
    Continue,
    /// The session is gone or no longer current: end the whole schedule.
    Stop,
}

type Step<C> = Box<dyn FnMut(&C) -> StepOutcome + Send>;

/// One polling group: either periodic or run once.
pub(crate) struct PollJob<C> {
    name: &'static str,
    priority: PollPriority,
    period: Option<Duration>,
    step: Step<C>,
}

impl<C> PollJob<C> {
    pub(crate) fn every(
        period: Duration,
        step: impl FnMut(&C) -> StepOutcome + Send + 'static,
    ) -> Self {
        Self::named_every("unnamed", PollPriority::Normal, period, step)
    }

    pub(crate) fn named_every(
        name: &'static str,
        priority: PollPriority,
        period: Duration,
        step: impl FnMut(&C) -> StepOutcome + Send + 'static,
    ) -> Self {
        Self {
            name,
            priority,
            period: Some(period),
            step: Box::new(step),
        }
    }

    pub(crate) fn once(step: impl FnMut(&C) -> StepOutcome + Send + 'static) -> Self {
        Self::named_once("unnamed", PollPriority::Normal, step)
    }

    pub(crate) fn named_once(
        name: &'static str,
        priority: PollPriority,
        step: impl FnMut(&C) -> StepOutcome + Send + 'static,
    ) -> Self {
        Self {
            name,
            priority,
            period: None,
            step: Box::new(step),
        }
    }

    pub(crate) fn with_priority(mut self, name: &'static str, priority: PollPriority) -> Self {
        self.name = name;
        self.priority = priority;
        self
    }
}

/// Result of one scheduling decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Poll {
    /// Nothing is due before this instant.
    IdleUntil(Instant),
    /// One job ran, or was skipped while polling is paused.
    Ran,
    /// A job reported that the session ended.
    Stopped,
    /// No jobs remain.
    Empty,
}

pub(crate) struct PollSchedule<C> {
    jobs: Vec<ScheduledJob<C>>,
    metrics: Vec<JobMetrics>,
}

struct ScheduledJob<C> {
    job: PollJob<C>,
    due: Instant,
    metrics_index: usize,
}

impl<C> PollSchedule<C> {
    /// All jobs are first due at `start`, in registration order.
    pub(crate) fn new(jobs: Vec<PollJob<C>>, start: Instant) -> Self {
        let metrics = jobs
            .iter()
            .map(|job| JobMetrics::new(job.name, job.priority, job.period))
            .collect();
        Self {
            jobs: jobs
                .into_iter()
                .enumerate()
                .map(|(metrics_index, job)| ScheduledJob {
                    job,
                    due: start,
                    metrics_index,
                })
                .collect(),
            metrics,
        }
    }

    fn earliest(&self) -> Option<(usize, Instant)> {
        self.jobs
            .iter()
            .enumerate()
            .map(|(index, scheduled)| (index, scheduled.due))
            .min_by_key(|&(index, due)| (due, Reverse(self.jobs[index].job.priority), index))
    }

    pub(crate) fn metrics_snapshot(&self) -> PollScheduleSnapshot {
        PollScheduleSnapshot {
            jobs: self
                .metrics
                .iter()
                .map(|metrics| metrics.snapshot.clone())
                .collect(),
        }
    }

    /// Run at most one due job. `now` is read before choosing and again
    /// after the step, because a step lasts as long as its adapter requests.
    pub(crate) fn poll_once(&mut self, ctx: &C, now: &dyn Fn() -> Instant, paused: bool) -> Poll {
        let Some((index, due)) = self.earliest() else {
            return Poll::Empty;
        };
        let started = now();
        if due > started {
            return Poll::IdleUntil(due);
        }

        if paused {
            match self.jobs[index].job.period {
                Some(period) => {
                    self.jobs[index].due = next_deadline(due, period, now());
                }
                None => self.jobs[index].due = now() + PAUSED_RETRY,
            }
            return Poll::Ran;
        }

        let (outcome, period, metrics_index) = {
            let scheduled = &mut self.jobs[index];
            (
                (scheduled.job.step)(ctx),
                scheduled.job.period,
                scheduled.metrics_index,
            )
        };
        let finished = now();
        self.metrics[metrics_index].record(started, finished, due, period);
        if outcome == StepOutcome::Stop {
            self.jobs.clear();
            return Poll::Stopped;
        }

        match period {
            Some(period) => self.jobs[index].due = next_deadline(due, period, finished),
            None => {
                self.jobs.remove(index);
            }
        }
        Poll::Ran
    }
}

/// Drive a schedule on the current (dedicated) thread until a job stops it
/// or no jobs remain.
pub(crate) fn run_poll_schedule<C>(
    ctx: C,
    mut schedule: PollSchedule<C>,
    paused: impl Fn() -> bool,
    mut publish_metrics: impl FnMut(PollScheduleSnapshot),
) {
    let mut next_metrics_at = Instant::now() + METRICS_INTERVAL;
    loop {
        let result = schedule.poll_once(&ctx, &Instant::now, paused());
        match result {
            Poll::IdleUntil(due) => {
                if let Some(wait) = due.checked_duration_since(Instant::now()) {
                    thread::sleep(wait);
                }
            }
            Poll::Ran => {}
            Poll::Stopped | Poll::Empty => {
                publish_metrics(schedule.metrics_snapshot());
                break;
            }
        }
        let now = Instant::now();
        if now >= next_metrics_at {
            publish_metrics(schedule.metrics_snapshot());
            next_metrics_at = now + METRICS_INTERVAL;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{run_poll_schedule, Poll, PollJob, PollPriority, PollSchedule, StepOutcome};
    use std::{
        cell::Cell,
        sync::{
            atomic::{AtomicBool, Ordering},
            Arc, Mutex,
        },
        time::{Duration, Instant},
    };

    /// Simulated session: a fake clock that steps advance, and a log of runs.
    struct Fake {
        clock: Mutex<Instant>,
        log: Mutex<Vec<(&'static str, u128)>>,
        start: Instant,
        in_flight: AtomicBool,
    }

    impl Fake {
        fn new() -> Arc<Self> {
            let start = Instant::now();
            Arc::new(Self {
                clock: Mutex::new(start),
                log: Mutex::new(Vec::new()),
                start,
                in_flight: AtomicBool::new(false),
            })
        }
        fn now(&self) -> Instant {
            *self.clock.lock().unwrap()
        }
        fn set(&self, at: Instant) {
            *self.clock.lock().unwrap() = at;
        }
        fn elapsed_ms(&self) -> u128 {
            (self.now() - self.start).as_millis()
        }
        fn advance(&self, ms: u64) {
            self.set(self.now() + Duration::from_millis(ms));
        }
        fn log(&self) -> Vec<(&'static str, u128)> {
            self.log.lock().unwrap().clone()
        }
    }

    fn job(name: &'static str, period_ms: u64, cost_ms: u64) -> PollJob<Arc<Fake>> {
        PollJob::named_every(
            name,
            PollPriority::Normal,
            Duration::from_millis(period_ms),
            move |fake: &Arc<Fake>| {
                assert!(
                    !fake.in_flight.swap(true, Ordering::SeqCst),
                    "two polling steps overlapped"
                );
                fake.log.lock().unwrap().push((name, fake.elapsed_ms()));
                fake.advance(cost_ms);
                fake.in_flight.store(false, Ordering::SeqCst);
                StepOutcome::Continue
            },
        )
    }

    /// Run the schedule against the fake clock until `until_ms`, jumping the
    /// clock forward instead of sleeping.
    fn drive(
        schedule: &mut PollSchedule<Arc<Fake>>,
        fake: &Arc<Fake>,
        until_ms: u128,
        paused: bool,
    ) -> Poll {
        let clock = Arc::clone(fake);
        let now = move || clock.now();
        loop {
            match schedule.poll_once(fake, &now, paused) {
                Poll::IdleUntil(due) => {
                    if (due - fake.start).as_millis() > until_ms {
                        return Poll::IdleUntil(due);
                    }
                    fake.set(due);
                }
                Poll::Ran => {}
                other => return other,
            }
        }
    }

    #[test]
    fn groups_run_one_at_a_time_in_deadline_order() {
        let fake = Fake::new();
        let mut schedule = PollSchedule::new(
            vec![job("fast", 500, 100), job("slow", 1_000, 100)],
            fake.start,
        );
        drive(&mut schedule, &fake, 2_000, false);
        assert_eq!(
            fake.log(),
            vec![
                ("fast", 0),
                ("slow", 100),
                ("fast", 500),
                ("fast", 1_000),
                ("slow", 1_100),
                ("fast", 1_500),
                ("fast", 2_000),
                ("slow", 2_100),
            ]
        );
    }

    #[test]
    fn slow_adapter_step_does_not_cause_a_burst_of_requests() {
        let fake = Fake::new();
        // The first step of "stuck" takes 2.2 s, several periods of "fast".
        let stuck_cost = Cell::new(2_200);
        let stuck = PollJob::every(Duration::from_millis(4_000), {
            let fake = Arc::clone(&fake);
            move |_: &Arc<Fake>| {
                fake.log.lock().unwrap().push(("stuck", fake.elapsed_ms()));
                fake.advance(stuck_cost.replace(10));
                StepOutcome::Continue
            }
        });
        let mut schedule = PollSchedule::new(vec![stuck, job("fast", 500, 10)], fake.start);
        drive(&mut schedule, &fake, 3_000, false);
        let fast: Vec<u128> = fake
            .log()
            .iter()
            .filter(|(n, _)| *n == "fast")
            .map(|(_, t)| *t)
            .collect();
        // One catch-up request, then back on a full period: no burst of four.
        assert_eq!(fast, vec![2_200, 2_710]);
    }

    #[test]
    fn once_job_runs_exactly_once() {
        let fake = Fake::new();
        let runs = Arc::new(Mutex::new(0));
        let counter = Arc::clone(&runs);
        let once = PollJob::once(move |_: &Arc<Fake>| {
            *counter.lock().unwrap() += 1;
            StepOutcome::Continue
        });
        let mut schedule = PollSchedule::new(vec![once, job("fast", 500, 10)], fake.start);
        drive(&mut schedule, &fake, 3_000, false);
        assert_eq!(*runs.lock().unwrap(), 1);
        assert_eq!(schedule.metrics_snapshot().jobs[0].runs, 1);
    }

    #[test]
    fn stop_ends_every_group_of_the_session() {
        let fake = Fake::new();
        let ending = PollJob::every(Duration::from_millis(500), |_: &Arc<Fake>| {
            StepOutcome::Stop
        });
        let mut schedule = PollSchedule::new(vec![ending, job("fast", 500, 10)], fake.start);
        assert_eq!(drive(&mut schedule, &fake, 5_000, false), Poll::Stopped);
        assert!(
            fake.log().is_empty(),
            "no group may poll after the session ended"
        );
        assert_eq!(drive(&mut schedule, &fake, 5_000, false), Poll::Empty);
    }

    #[test]
    fn paused_polling_sends_nothing_and_keeps_once_jobs() {
        let fake = Fake::new();
        let runs = Arc::new(Mutex::new(0));
        let counter = Arc::clone(&runs);
        let once = PollJob::once(move |_: &Arc<Fake>| {
            *counter.lock().unwrap() += 1;
            StepOutcome::Continue
        });
        let mut schedule = PollSchedule::new(vec![once, job("fast", 500, 10)], fake.start);
        drive(&mut schedule, &fake, 2_000, true);
        assert!(fake.log().is_empty());
        assert_eq!(*runs.lock().unwrap(), 0);
        assert!(schedule
            .metrics_snapshot()
            .jobs
            .iter()
            .all(|metrics| metrics.runs == 0));
        // Resuming runs the pending once job and periodic polling again.
        drive(&mut schedule, &fake, 3_000, false);
        assert_eq!(*runs.lock().unwrap(), 1);
        assert!(!fake.log().is_empty());
        assert!(schedule
            .metrics_snapshot()
            .jobs
            .iter()
            .any(|metrics| metrics.runs > 0));
    }

    #[test]
    fn priority_breaks_equal_deadlines_but_older_work_runs_next() {
        let fake = Fake::new();
        let background = PollJob::named_every(
            "background",
            PollPriority::Background,
            Duration::from_secs(1),
            |fake: &Arc<Fake>| {
                fake.log
                    .lock()
                    .unwrap()
                    .push(("background", fake.elapsed_ms()));
                StepOutcome::Continue
            },
        );
        let critical = PollJob::named_every(
            "critical",
            PollPriority::Critical,
            Duration::from_secs(1),
            |fake: &Arc<Fake>| {
                fake.log
                    .lock()
                    .unwrap()
                    .push(("critical", fake.elapsed_ms()));
                StepOutcome::Continue
            },
        );
        let mut schedule = PollSchedule::new(vec![background, critical], fake.start);
        let clock = Arc::clone(&fake);
        let now = move || clock.now();

        assert_eq!(schedule.poll_once(&fake, &now, false), Poll::Ran);
        assert_eq!(fake.log(), vec![("critical", 0)]);
        assert_eq!(schedule.poll_once(&fake, &now, false), Poll::Ran);
        assert_eq!(fake.log(), vec![("critical", 0), ("background", 0)]);
    }

    #[test]
    fn slow_high_priority_step_does_not_starve_older_background_work() {
        let fake = Fake::new();
        let slow_critical = PollJob::named_every(
            "critical",
            PollPriority::Critical,
            Duration::from_millis(500),
            |fake: &Arc<Fake>| {
                fake.log
                    .lock()
                    .unwrap()
                    .push(("critical", fake.elapsed_ms()));
                fake.advance(2_000);
                StepOutcome::Continue
            },
        );
        let background = PollJob::named_every(
            "background",
            PollPriority::Background,
            Duration::from_secs(10),
            |fake: &Arc<Fake>| {
                fake.log
                    .lock()
                    .unwrap()
                    .push(("background", fake.elapsed_ms()));
                StepOutcome::Continue
            },
        );
        let mut schedule = PollSchedule::new(vec![background, slow_critical], fake.start);
        let clock = Arc::clone(&fake);
        let now = move || clock.now();

        assert_eq!(schedule.poll_once(&fake, &now, false), Poll::Ran);
        assert_eq!(fake.log(), vec![("critical", 0)]);
        assert_eq!(schedule.poll_once(&fake, &now, false), Poll::Ran);
        assert_eq!(fake.log(), vec![("critical", 0), ("background", 2_000)]);
    }

    #[test]
    fn metrics_keep_cadence_lag_runtime_and_missed_periods_bounded() {
        let fake = Fake::new();
        let mut schedule = PollSchedule::new(vec![job("slow", 100, 120)], fake.start);
        let clock = Arc::clone(&fake);
        let now = move || clock.now();

        assert_eq!(schedule.poll_once(&fake, &now, false), Poll::Ran);
        let next_due = schedule.earliest().expect("periodic job remains").1;
        fake.set(next_due + Duration::from_millis(25));
        assert_eq!(schedule.poll_once(&fake, &now, false), Poll::Ran);

        let snapshot = schedule.metrics_snapshot();
        assert_eq!(snapshot.jobs.len(), 1);
        assert_eq!(snapshot.jobs[0].name, "slow");
        assert_eq!(snapshot.jobs[0].runs, 2);
        assert_eq!(snapshot.jobs[0].late_runs, 1);
        assert_eq!(snapshot.jobs[0].missed_periods, 2);
        assert_eq!(snapshot.jobs[0].min_interval_ms, Some(245));
        assert_eq!(snapshot.jobs[0].max_interval_ms, Some(245));
        assert_eq!(snapshot.jobs[0].max_schedule_lag_ms, 25);
        assert_eq!(snapshot.jobs[0].max_execution_ms, 120);
        assert_eq!(snapshot.jobs[0].p50_execution_ms, Some(120));
        assert_eq!(snapshot.jobs[0].p95_execution_ms, Some(120));

        for _ in 0..100 {
            let due = schedule.earliest().expect("periodic job remains").1;
            fake.set(due);
            assert_eq!(schedule.poll_once(&fake, &now, false), Poll::Ran);
        }
        assert_eq!(schedule.metrics_snapshot().jobs.len(), 1);
        assert_eq!(schedule.metrics_snapshot().jobs[0].runs, 102);
    }

    #[test]
    fn execution_percentiles_use_only_the_most_recent_bounded_window() {
        let fake = Fake::new();
        let next_cost = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let cost = Arc::clone(&next_cost);
        let job = PollJob::named_every(
            "variable",
            PollPriority::Normal,
            Duration::from_millis(1),
            move |fake: &Arc<Fake>| {
                let millis = cost.fetch_add(1, Ordering::SeqCst) as u64;
                fake.advance(millis);
                StepOutcome::Continue
            },
        );
        let mut schedule = PollSchedule::new(vec![job], fake.start);
        let clock = Arc::clone(&fake);
        let now = move || clock.now();

        for _ in 0..100 {
            let due = schedule.earliest().expect("periodic job remains").1;
            fake.set(due);
            assert_eq!(schedule.poll_once(&fake, &now, false), Poll::Ran);
        }

        let snapshot = schedule.metrics_snapshot();
        let metrics = &snapshot.jobs[0];
        assert_eq!(metrics.runs, 100);
        assert_eq!(metrics.p50_execution_ms, Some(67));
        assert_eq!(metrics.p95_execution_ms, Some(96));
        assert_eq!(metrics.max_execution_ms, 99);
    }

    #[test]
    fn schedule_shutdown_publishes_its_final_metrics_snapshot() {
        let snapshots = Arc::new(Mutex::new(Vec::new()));
        let published = Arc::clone(&snapshots);
        let schedule = PollSchedule::new(
            vec![PollJob::once(|_: &()| StepOutcome::Continue)],
            Instant::now(),
        );

        run_poll_schedule(
            (),
            schedule,
            || false,
            move |snapshot| {
                published.lock().unwrap().push(snapshot);
            },
        );

        let snapshots = snapshots.lock().unwrap();
        assert_eq!(snapshots.len(), 1);
        assert_eq!(snapshots[0].jobs.len(), 1);
        assert_eq!(snapshots[0].jobs[0].runs, 1);
    }
}
