//! Keeps blocking work (serial I/O, session locks, SQLite, sleeps) off the
//! async executor.
//!
//! Tauri delivers frontend events to Rust listeners on async worker threads,
//! and `async_runtime::spawn` runs tasks on the same workers. A listener or
//! task that waits on the adapter therefore stalls unrelated IPC, timers and
//! event delivery. Session work goes to the blocking pool (one-shot requests)
//! or to a dedicated named thread (long-running polling loops) instead.

use std::{
    sync::{
        atomic::{AtomicU8, Ordering},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};
use tauri::{Listener, WebviewWindow};

/// Run one blocking request on the runtime's blocking pool and return at once.
/// A panic inside `work` ends only that request.
pub(crate) fn dispatch_blocking<F>(work: F)
where
    F: FnOnce() + Send + 'static,
{
    // Detached: the request reports through its own events, so no caller waits.
    drop(tauri::async_runtime::spawn_blocking(work));
}

/// Require a bounded, owned context before scheduling blocking work. A rejected
/// event never copies an arbitrary payload or allocates a worker.
pub(crate) fn listen_blocking<C, P, F>(
    window: &Arc<WebviewWindow>,
    event: &'static str,
    prepare: P,
    handler: F,
) where
    C: Send + 'static,
    P: Fn(&str) -> Option<C> + Send + Sync + 'static,
    F: Fn(C) + Send + Sync + 'static,
{
    let handler = Arc::new(handler);
    window.listen(event, move |event| {
        if let Some(context) = prepare(event.payload()) {
            let handler = Arc::clone(&handler);
            dispatch_blocking(move || handler(context));
        }
    });
}

/// Register a listener for an idempotent read request (it carries no
/// payload that matters, such as "read DTCs again"). Repeated requests are
/// coalesced: at most one runs and at most one more is queued behind it, so
/// a user clicking ten times cannot queue ten adapter transactions.
pub(crate) fn listen_coalesced<F>(window: &Arc<WebviewWindow>, event: &'static str, handler: F)
where
    F: Fn() + Send + Sync + 'static,
{
    let coalescer = Arc::new(Coalescer::new(handler));
    window.listen(event, move |_| coalescer.request(dispatch_blocking));
}

/// Coalesce requests whose identity must be captured at event reception.
pub(crate) fn listen_coalesced_context<C, P, F>(
    window: &Arc<WebviewWindow>,
    event: &'static str,
    prepare: P,
    handler: F,
) where
    C: Send + 'static,
    P: Fn(&str) -> Option<C> + Send + Sync + 'static,
    F: Fn(C) + Send + Sync + 'static,
{
    let coalescer = Arc::new(ContextCoalescer::new(handler));
    window.listen(event, move |event| {
        coalescer.request(|| prepare(event.payload()), dispatch_blocking);
    });
}

/// One worker and one pending context. Preparation performs only bounded
/// validation and owner capture; it must never perform transport I/O.
struct ContextCoalescer<C, F> {
    state: Mutex<(bool, Option<C>)>,
    handler: F,
}

impl<C, F> ContextCoalescer<C, F>
where
    C: Send + 'static,
    F: Fn(C) + Send + Sync + 'static,
{
    fn new(handler: F) -> Self {
        Self {
            state: Mutex::new((false, None)),
            handler,
        }
    }

    fn request(
        self: &Arc<Self>,
        prepare: impl FnOnce() -> Option<C>,
        dispatch: impl FnOnce(Box<dyn FnOnce() + Send>),
    ) {
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        let Some(context) = prepare() else {
            return;
        };
        state.1 = Some(context);
        if state.0 {
            return;
        }
        state.0 = true;
        drop(state);
        let this = Arc::clone(self);
        dispatch(Box::new(move || this.drain()));
    }

    fn drain(&self) {
        loop {
            let context = {
                let Ok(mut state) = self.state.lock() else {
                    return;
                };
                match state.1.take() {
                    Some(context) => context,
                    None => {
                        state.0 = false;
                        return;
                    }
                }
            };
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                (self.handler)(context);
            }));
        }
    }
}

const IDLE: u8 = 0;
const RUNNING: u8 = 1;
const RERUN: u8 = 2;

/// At most one run in flight plus one pending rerun of the same request.
pub(crate) struct Coalescer<F> {
    state: AtomicU8,
    handler: F,
}

impl<F> Coalescer<F>
where
    F: Fn() + Send + Sync + 'static,
{
    pub(crate) fn new(handler: F) -> Self {
        Self {
            state: AtomicU8::new(IDLE),
            handler,
        }
    }

    /// Ask for a run. Starts a worker through `dispatch` only when idle;
    /// otherwise records a single rerun and returns at once.
    pub(crate) fn request(self: &Arc<Self>, dispatch: impl FnOnce(Box<dyn FnOnce() + Send>)) {
        let mut current = self.state.load(Ordering::Acquire);
        loop {
            let next = match current {
                IDLE => RUNNING,
                RUNNING => RERUN,
                _ => return,
            };
            match self
                .state
                .compare_exchange(current, next, Ordering::AcqRel, Ordering::Acquire)
            {
                Ok(_) if current == IDLE => break,
                Ok(_) => return,
                Err(actual) => current = actual,
            }
        }
        let this = Arc::clone(self);
        dispatch(Box::new(move || this.drain()));
    }

    fn drain(&self) {
        loop {
            // A panicking handler must not leave the request stuck as running.
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (self.handler)()));
            if self
                .state
                .compare_exchange(RUNNING, IDLE, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
            {
                return;
            }
            // The only other state is RERUN, and only this worker leaves it:
            // serve the rerun here instead of dispatching another worker.
            self.state.store(RUNNING, Ordering::Release);
        }
    }
}

/// Run a long-lived polling loop on its own named OS thread. Failing to
/// create the thread is reported and leaves the session without that loop;
/// it never panics.
pub(crate) fn spawn_polling_thread<F>(name: &str, body: F)
where
    F: FnOnce() + Send + 'static,
{
    if let Err(error) = thread::Builder::new().name(name.to_owned()).spawn(body) {
        eprintln!("[POLLING] could not start {name}: {error}");
    }
}

/// Fixed-period ticker for blocking polling loops, on the monotonic clock.
///
/// The first tick returns immediately. A step that overruns its period does
/// not cause a burst of catch-up requests to the adapter: missed ticks are
/// skipped and the next one is a full period after the late tick.
pub(crate) struct Ticker {
    period: Duration,
    next: Instant,
}

impl Ticker {
    pub(crate) fn new(period: Duration) -> Self {
        Self {
            period,
            next: Instant::now(),
        }
    }

    pub(crate) fn tick(&mut self) {
        let now = Instant::now();
        if let Some(wait) = self.next.checked_duration_since(now) {
            thread::sleep(wait);
        }
        self.next = next_deadline(self.next, self.period, Instant::now());
    }
}

pub(crate) fn next_deadline(scheduled: Instant, period: Duration, now: Instant) -> Instant {
    let on_schedule = scheduled + period;
    if on_schedule > now {
        on_schedule
    } else {
        now + period
    }
}

#[cfg(test)]
mod tests {
    use super::{dispatch_blocking, next_deadline, Coalescer, ContextCoalescer};
    use std::{
        sync::{
            atomic::{AtomicUsize, Ordering},
            mpsc, Arc, Mutex,
        },
        thread,
        time::{Duration, Instant},
    };
    use tokio::runtime::Builder;

    #[test]
    fn blocking_request_does_not_stall_single_thread_executor() {
        let runtime = Builder::new_current_thread()
            .enable_time()
            .build()
            .expect("test runtime");
        let (release_tx, release_rx) = mpsc::channel::<()>();
        let (started_tx, started_rx) = mpsc::channel::<()>();
        let (done_tx, done_rx) = mpsc::channel::<bool>();

        // Bounded watchdog: an inline (blocking) dispatch would park the only
        // executor thread, so the observer below could never run.
        let watchdog = thread::spawn(move || {
            let progressed = done_rx
                .recv_timeout(Duration::from_secs(5))
                .unwrap_or(false);
            let _ = release_tx.send(());
            progressed
        });

        runtime.block_on(async move {
            dispatch_blocking(move || {
                let _ = started_tx.send(());
                // Simulates waiting on the adapter for a whole request.
                let _ = release_rx.recv_timeout(Duration::from_secs(10));
            });
            let observer = tokio::spawn(async {
                tokio::time::sleep(Duration::from_millis(10)).await;
                true
            });
            let progressed = observer.await.unwrap_or(false);
            let _ = done_tx.send(progressed);
        });

        assert!(
            watchdog.join().expect("watchdog thread"),
            "blocking request prevented the async executor from progressing"
        );
        assert!(
            started_rx.recv_timeout(Duration::from_secs(5)).is_ok(),
            "dispatched request never ran"
        );
    }

    #[test]
    fn ticker_keeps_schedule_when_step_is_on_time() {
        let start = Instant::now();
        let period = Duration::from_millis(500);
        let now = start + Duration::from_millis(120);
        assert_eq!(next_deadline(start, period, now), start + period);
    }

    #[test]
    fn ticker_skips_missed_ticks_instead_of_bursting() {
        let start = Instant::now();
        let period = Duration::from_millis(500);
        // A slow adapter step overran three periods.
        let late = start + Duration::from_millis(1_700);
        assert_eq!(next_deadline(start, period, late), late + period);
        // Exactly on the boundary is already late: wait a full period.
        let boundary = start + period;
        assert_eq!(next_deadline(start, period, boundary), boundary + period);
    }

    type Job = Box<dyn FnOnce() + Send>;

    /// Worker dispatch that queues jobs for the test to run explicitly, so
    /// interleavings are deterministic.
    #[derive(Clone, Default)]
    struct ManualPool(Arc<Mutex<Vec<Job>>>);

    impl ManualPool {
        fn dispatch(&self) -> impl FnOnce(Job) + '_ {
            move |job| self.0.lock().unwrap().push(job)
        }
        fn run_all(&self) {
            loop {
                let Some(job) = self.0.lock().unwrap().pop() else {
                    return;
                };
                job();
            }
        }
        fn queued(&self) -> usize {
            self.0.lock().unwrap().len()
        }
    }

    #[test]
    fn repeated_requests_while_busy_run_at_most_once_more() {
        let runs = Arc::new(AtomicUsize::new(0));
        let pool = ManualPool::default();
        let pool_inside = pool.clone();
        let counter = Arc::clone(&runs);
        // The first run receives ten more clicks while it talks to the adapter.
        let coalescer: Arc<Coalescer<Box<dyn Fn() + Send + Sync>>> = Arc::new_cyclic(|weak| {
            let weak = weak.clone();
            let handler: Box<dyn Fn() + Send + Sync> = Box::new(move || {
                if counter.fetch_add(1, Ordering::SeqCst) == 0 {
                    let this: Arc<Coalescer<_>> = weak.upgrade().expect("coalescer alive");
                    for _ in 0..10 {
                        this.request(pool_inside.dispatch());
                    }
                }
            });
            Coalescer::new(handler)
        });

        coalescer.request(pool.dispatch());
        assert_eq!(pool.queued(), 1, "first request starts one worker");
        pool.run_all();

        assert_eq!(
            runs.load(Ordering::SeqCst),
            2,
            "one run plus one coalesced rerun"
        );
        assert_eq!(pool.queued(), 0, "no extra workers were dispatched");
    }

    #[test]
    fn context_coalescer_preserves_latest_valid_context_and_recovers() {
        let pool = ManualPool::default();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let received = Arc::clone(&seen);
        let coalescer = Arc::new(ContextCoalescer::new(move |value| {
            received.lock().unwrap().push(value);
        }));
        coalescer.request(|| Some(1), pool.dispatch());
        coalescer.request(|| Some(2), pool.dispatch());
        coalescer.request(|| None, pool.dispatch());
        assert_eq!(pool.queued(), 1);
        pool.run_all();
        assert_eq!(*seen.lock().unwrap(), vec![2]);
        coalescer.request(|| Some(3), pool.dispatch());
        pool.run_all();
        assert_eq!(*seen.lock().unwrap(), vec![2, 3]);
    }

    #[test]
    fn context_coalescer_keeps_one_pending_context_during_work() {
        let pool = ManualPool::default();
        let pool_inside = pool.clone();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let received = Arc::clone(&seen);
        type Handler = Box<dyn Fn(i32) + Send + Sync>;
        type TestCoalescer = ContextCoalescer<i32, Handler>;
        let coalescer = Arc::<TestCoalescer>::new_cyclic(|weak| {
            let weak = weak.clone();
            let handler: Handler = Box::new(move |value| {
                received.lock().unwrap().push(value);
                if value == 1 {
                    let this = weak.upgrade().expect("coalescer alive");
                    for next in 2..=10 {
                        this.request(|| Some(next), pool_inside.dispatch());
                    }
                    panic!("simulated handler failure");
                }
            });
            ContextCoalescer::new(handler)
        });
        coalescer.request(|| Some(1), pool.dispatch());
        pool.run_all();
        assert_eq!(*seen.lock().unwrap(), vec![1, 10]);
        assert_eq!(pool.queued(), 0);
    }

    #[test]
    fn coalescer_accepts_new_requests_after_finishing_and_after_panic() {
        let runs = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&runs);
        let pool = ManualPool::default();
        let coalescer = Arc::new(Coalescer::new(move || {
            if counter.fetch_add(1, Ordering::SeqCst) == 0 {
                panic!("simulated failure inside a request");
            }
        }));
        coalescer.request(pool.dispatch());
        pool.run_all();
        coalescer.request(pool.dispatch());
        pool.run_all();
        coalescer.request(pool.dispatch());
        pool.run_all();
        assert_eq!(runs.load(Ordering::SeqCst), 3);
    }
}
