# Session request listeners installed once — 2026-12-09

[Português (Portugal)](2026-12-09-session-listeners-once.pt-PT.md)

F03.03, BUG-014 partial. After #68 moved `get-dtcs` to a window-level listener, six other session requests (`get-readiness-tests`, `disconnect-elm`, `settings-changed`, `set-unit-preferences`, `get-connection-status`, `terminal-command`) were still registered inside `connect-elm`. Four captured that connection's `Arc` and were never removed. Two were removed only on an explicit disconnect, not when the watchdog dropped the link. Every reconnect therefore added listeners: `get-connection-status` answered once per past session (old sessions reported "disconnected" next to the current one), setting changes were applied to dead sessions that stayed in memory, and preferences sent right after "connected" could arrive before their listener existed.

Fix: install all of them once next to `get-dtcs` and resolve the active session per request through `read_active_session`. The `EventId` slots and `unlisten_events` are no longer needed. No new vehicle request; terminal and readiness behaviour is unchanged for the current session.

Regression: `frontend/tests/session-listeners.test.mjs` (structural, same approach as `dtc-clear-safety.test.mjs`) fails on the previous `events.rs` (listeners inside `connect-elm`, listener functions taking `Arc<Mutex<OBD>>`) and passes now. It checks source structure, not Tauri dispatch; a WebView/E2E reconnect run is still pending.
