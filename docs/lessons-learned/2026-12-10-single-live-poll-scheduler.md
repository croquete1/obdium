# One live polling scheduler per session — 2026-12-10

[Português (Portugal)](2026-12-10-single-live-poll-scheduler.pt-PT.md)

BUG-010 partial, follows #202. Each connection started seven polling groups on seven threads. All of them competed for the session lock. Behind a slow adapter they queued up and then fired back to back, so the adapter got bursts of requests exactly when it was already struggling. A UI request also had to wait for whichever groups got the lock first. The custom-PID group held the tracked-PID list lock across its adapter queries, so adding or removing a custom PID waited on serial I/O.

Fix: `backend/src/poll_schedule.rs`. Each group becomes a `PollJob` (periodic or once). One `PollSchedule` runs them on a single `obd-live-poll` thread per session, one at a time, in deadline order, with registration order breaking ties. Missed periods are skipped using the same rule as the `Ticker`. While polling is paused, nothing is sent: periodic jobs are rescheduled and once jobs are retried after 250 ms. A job that finds the session retired or disconnected ends the whole schedule. The custom-PID group copies the tracked list before querying, and a poisoned list only skips custom PIDs.

Tests: five deterministic scheduler tests on a fake clock, with no sleeps.
- Deadline order with no overlapping steps.
- A slow step causes one catch-up request, not a burst. This test is RED when rescheduling uses `due + period` and GREEN with the skip rule.
- A once job runs exactly once.
- Stop ends every group.
- Pause sends nothing and keeps the once job.

A structural frontend test checks one polling thread per session; it is RED on the previous `stats.rs`.

Still open:
- UI requests (DTC, readiness, terminal) still coordinate with polling through `PAUSE_OBD_COUNT` and a 50 ms sleep, not through a shared bounded queue.
- No WebView E2E or hardware test of real polling rates.
