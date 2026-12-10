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
    thread,
    time::{Duration, Instant},
};

/// While live polling is paused for another request, due jobs are checked
/// again after this delay instead of spinning.
const PAUSED_RETRY: Duration = Duration::from_millis(250);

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
    period: Option<Duration>,
    step: Step<C>,
}

impl<C> PollJob<C> {
    pub(crate) fn every(
        period: Duration,
        step: impl FnMut(&C) -> StepOutcome + Send + 'static,
    ) -> Self {
        Self {
            period: Some(period),
            step: Box::new(step),
        }
    }

    pub(crate) fn once(step: impl FnMut(&C) -> StepOutcome + Send + 'static) -> Self {
        Self {
            period: None,
            step: Box::new(step),
        }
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
    // Registration order breaks deadline ties, so the result is deterministic.
    jobs: Vec<(PollJob<C>, Instant)>,
}

impl<C> PollSchedule<C> {
    /// All jobs are first due at `start`, in registration order.
    pub(crate) fn new(jobs: Vec<PollJob<C>>, start: Instant) -> Self {
        Self {
            jobs: jobs.into_iter().map(|job| (job, start)).collect(),
        }
    }

    fn earliest(&self) -> Option<(usize, Instant)> {
        self.jobs
            .iter()
            .enumerate()
            .map(|(index, (_, due))| (index, *due))
            .min_by_key(|&(index, due)| (due, index))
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

        let (job, _) = &mut self.jobs[index];
        if !paused && (job.step)(ctx) == StepOutcome::Stop {
            self.jobs.clear();
            return Poll::Stopped;
        }

        match job.period {
            Some(period) => self.jobs[index].1 = next_deadline(due, period, now()),
            // A once job is retried after a pause instead of being lost.
            None if paused => self.jobs[index].1 = now() + PAUSED_RETRY,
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
) {
    loop {
        match schedule.poll_once(&ctx, &Instant::now, paused()) {
            Poll::IdleUntil(due) => {
                if let Some(wait) = due.checked_duration_since(Instant::now()) {
                    thread::sleep(wait);
                }
            }
            Poll::Ran => {}
            Poll::Stopped | Poll::Empty => break,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Poll, PollJob, PollSchedule, StepOutcome};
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
        PollJob::every(Duration::from_millis(period_ms), move |fake: &Arc<Fake>| {
            assert!(
                !fake.in_flight.swap(true, Ordering::SeqCst),
                "two polling steps overlapped"
            );
            fake.log.lock().unwrap().push((name, fake.elapsed_ms()));
            fake.advance(cost_ms);
            fake.in_flight.store(false, Ordering::SeqCst);
            StepOutcome::Continue
        })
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
        // Resuming runs the pending once job and periodic polling again.
        drive(&mut schedule, &fake, 3_000, false);
        assert_eq!(*runs.lock().unwrap(), 1);
        assert!(!fake.log().is_empty());
    }
}
