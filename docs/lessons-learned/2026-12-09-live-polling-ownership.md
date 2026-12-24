# Live polling tasks bound to the active session — 2026-12-09

[Português (Portugal)](2026-12-09-live-polling-ownership.pt-PT.md)

BUG-010 / F03.03 partial. `track_data` starts seven polling tasks per connection. Most stopped only when their own session reported "not connected", and only in the first step of each cycle. `custom_pid_calls` never stopped: after every disconnect it kept querying the dead session every second, holding its lock and the custom-PID lock, and each reconnect added another such task. Every task also used `lock().unwrap()`, and `update_card` unwrapped the emit result, so a poisoned lock or a closed window panicked inside the async runtime.

Fix: one helper, `bridge::lock_if_current`, locks the session for a single polling step only if it is still the active owner and alive. It uses the same OBD → active lock order as the watchdog, and returns `None` instead of panicking on a poisoned lock. Every polling step, `once_calls` and the custom-PID loop use it and end their task otherwise. Emit errors are ignored rather than unwrapped.

Tests: generic unit tests cover current/live, disconnected, replaced, retired and poisoned owners. Not covered here: synchronous serial I/O still runs on async executor threads, there is no single scheduler or backpressure (the rest of BUG-010), and a value read just before a retire can still be published once.
