//! Keeps blocking work (serial I/O, session locks, SQLite, sleeps) off the
//! async executor.
//!
//! Tauri delivers frontend events to Rust listeners on async worker threads,
//! and `async_runtime::spawn` runs tasks on the same workers. A listener or
//! task that waits on the adapter therefore stalls unrelated IPC, timers and
//! event delivery. Session work goes to the blocking pool (one-shot requests)
//! or to a dedicated named thread (long-running polling loops) instead.

use std::{
    sync::Arc,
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

/// Register a frontend event listener whose handler may block. The payload is
/// copied so the handler can run after the event object is gone.
pub(crate) fn listen_blocking<F>(window: &Arc<WebviewWindow>, event: &'static str, handler: F)
where
    F: Fn(String) + Send + Sync + 'static,
{
    let handler = Arc::new(handler);
    window.listen(event, move |event| {
        let payload = event.payload().to_owned();
        let handler = Arc::clone(&handler);
        dispatch_blocking(move || handler(payload));
    });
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
    use super::{dispatch_blocking, next_deadline};
    use std::{
        sync::mpsc,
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
}
