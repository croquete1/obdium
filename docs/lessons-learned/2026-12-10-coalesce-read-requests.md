# Coalesced idempotent read requests — 2026-12-10

[Português (Portugal)](2026-12-10-coalesce-read-requests.pt-PT.md)

BUG-010 partial, follows #202 and #203. After #202, every frontend request went to the blocking pool as its own job, with no limit. Clicking "read DTCs" ten times queued ten scans on the adapter, each one three services plus a one-second settle. The same happened with the readiness, connection-status and serial-port refreshes, and each queued job also held the polling pause.

Fix: `blocking::Coalescer`, a three-state atomic (idle → running → rerun). `listen_coalesced` registers it for requests whose payload does not matter: `get-dtcs`, `get-readiness-tests`, `get-connection-status`, `get-serial-ports`. At most one run is in flight and at most one rerun is pending, and the rerun is served by the same worker. A panicking handler returns the coalescer to idle. Requests whose payload matters (connect, terminal command, settings, units, VIN) are not coalesced: dropping or merging them would lose user input.

Tests:
- `repeated_requests_while_busy_run_at_most_once_more`: ten requests during a run give exactly one rerun and no extra workers. It is RED when the rerun transition also dispatches a worker (4 runs instead of 2), and GREEN with the change.
- `coalescer_accepts_new_requests_after_finishing_and_after_panic`.
- A structural frontend test checks that the four read events use `listen_coalesced`.

Still open:
- UI requests still coordinate with live polling through `PAUSE_OBD_COUNT` and a 50 ms sleep.
- Non-idempotent requests are bounded only by the blocking pool.
- No WebView E2E or hardware test.
