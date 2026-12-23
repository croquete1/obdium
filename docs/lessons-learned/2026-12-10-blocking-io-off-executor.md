# Blocking session work moved off the async executor — 2026-12-10

[Português (Portugal)](2026-12-10-blocking-io-off-executor.pt-PT.md)

BUG-010 partial. Tauri runs frontend `emit` as an async command, so Rust `window.listen` handlers run on async worker threads. Ten handlers (connect, disconnect, DTC scan, readiness, terminal, settings, unit preferences, connection status, serial ports, VIN decode) did serial I/O, took the session lock, queried SQLite or called `thread::sleep` directly in that context. The seven live polling loops, the disconnect watcher and the vehicle-details request were `async_runtime::spawn` tasks doing the same between `.await` points. While any of them waited on the adapter, the worker could not deliver other events, IPC or timers. Waiting on the session lock counts too, because a polling step holds that lock for a whole adapter request.

Fix: new module `backend/src/blocking.rs`. `listen_blocking` copies the payload and runs the handler on the blocking pool (`dispatch_blocking`). Long-lived loops run on named OS threads (`spawn_polling_thread`) with a monotonic `Ticker`. The `Ticker` skips missed ticks instead of bursting catch-up requests at a slow adapter. Vehicle details no longer panic on a poisoned lock or closed window, and they always release the polling pause.

Tests:
- `blocking_request_does_not_stall_single_thread_executor`: RED with an inline dispatch (watchdog fires after 5 s), GREEN with the change.
- Pure deadline tests for the `Ticker`.
- Structural frontend tests: session handlers use `listen_blocking`, and no polling loop is an async task. RED on the previous source, GREEN now.

Still open:
- Requests are now dispatched independently, so two quick events of the same kind can complete in a different order than they were sent. That was already possible across async workers.
- There is no single per-session scheduler with a bounded queue (backpressure). The `PAUSE_OBD_COUNT` + sleep coordination remains.
- No WebView E2E or hardware test.
