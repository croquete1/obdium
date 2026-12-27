# F22.05 — Temporary custom PID monitoring

**Status:** MERGED · [issue #26](https://github.com/croquete1/obdium/issues/26) · [PR #473](https://github.com/croquete1/obdium/pull/473) · no physical validation

## Scope

At base `8c3468ced53b09e718032ebcbdf45652ba196cf5`, Slint offered one Mode 22 read per click. Draft `#473` (`9fbabb8c`) adds a temporary list capped at 32 validated definitions, rejects duplicate names and visits the list in order. The operator must start monitoring. The app allows at most one request in flight and separates request starts by at least one second. With 32 definitions, each is revisited only after the others and the current response; this does not claim Tauri’s one-second interval per definition.

The monitor session path clears only the previous custom result and preserves the rest of the session evidence. Each entry shows state, data and age; a failed read marks earlier results as stale. Stop prevents new requests and allows an already-started request to finish. Disconnect stops monitoring and clears observed results. Definitions remain in memory only. The code uses `CustomPidDefinition` and `DiagnosticSession`; it creates no arbitrary commands and assumes no OEM support.

## Regression coverage prepared

- Capacity of 32, duplicate names and removal blocked while that definition is in flight.
- Single-flight behavior, connected-session gate and minimum interval between starts, including stop and restart.
- Stop, disconnect and suppression of late results after cancellation.
- Reply timeout closes the session without automatic retry.
- Monitored reads preserve adapter identity evidence.

Rust tests were not run locally. House Rules on HEAD `b81e8b9083f116f1cb4ad161c272da336d9bfdcc` ran 417 tests: 416 passed and one failed because `test_slint_result_presentation.py` still expected 26 cards. The new monitor card raises the total to 27; the regression now also checks the `for entry in root.custom-pid-monitor-entries` pattern. House Rules passed on HEAD `0ec9d79f67a39cc7a3688b5d54c25a0ab162dc67`. On that same HEAD, five Slint tests failed because the fixture used `rpm`, which the real validator rejects; commit [80626c2b](https://github.com/croquete1/obdium/commit/80626c2bc52829a36e72bab27e9c361ebe83461c) corrected it to `RPM`. On exact HEAD `80626c2bc52829a36e72bab27e9c361ebe83461c`, [Rust CI](https://github.com/croquete1/obdium/actions/runs/52081540704), [Slint CI](https://github.com/croquete1/obdium/actions/runs/52081540737), [DEB/RPM build and install](https://github.com/croquete1/obdium/actions/runs/52081540696), [headless probe](https://github.com/croquete1/obdium/actions/runs/52081540782), [House Rules](https://github.com/croquete1/obdium/actions/runs/52081540722), [formatting](https://github.com/croquete1/obdium/actions/runs/52081540758) and [base evidence](https://github.com/croquete1/obdium/actions/runs/52081540716) passed. The Slint job exercised window smoke tests, the accessibility tree and package recovery on both systems. The new documentation HEAD still needs CI. `git diff --check` passed locally on commit `80626c2b`; official formatting gates passed in CI.

## Limits and next gates

PR #473 merged normally at `cfee9c9d3469ccfc94482992a7e34db47c6adf82`. Post-merge CI on that exact `main` SHA passed: [House Rules](https://github.com/croquete1/obdium/actions/runs/52084157805), [Rust format preflight](https://github.com/croquete1/obdium/actions/runs/52084157866), [headless core probe](https://github.com/croquete1/obdium/actions/runs/52084157823), [Linux package installation](https://github.com/croquete1/obdium/actions/runs/52084157787), [CI](https://github.com/croquete1/obdium/actions/runs/52084157842) and [Slint preview](https://github.com/croquete1/obdium/actions/runs/52084157797). This slice covered Mode 22. The Mode 01 parity follow-up is [documented here](2026-12-27-slint-custom-pid-mode01.en.md) in draft [PR #474](https://github.com/croquete1/obdium/pull/474). F22.05 remains incomplete. Independent acceptance and production cutover F22.09 remain open. No adapter or vehicle was used; physical validation comes last.
