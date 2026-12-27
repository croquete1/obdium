# F22.05 — Temporary custom PID monitoring

**Status:** IN_PROGRESS · [issue #26](https://github.com/croquete1/obdium/issues/26) · [PR #473](https://github.com/croquete1/obdium/pull/473) (draft) · no physical validation

## Scope

At base `8c3468ced53b09e718032ebcbdf45652ba196cf5`, Slint offered one Mode 22 read per click. Draft `#473` (`9fbabb8c`) adds a temporary list capped at 32 validated definitions, rejects duplicate names and visits the list in order. The operator must start monitoring. The app allows at most one request in flight and separates request starts by at least one second. With 32 definitions, each is revisited only after the others and the current response; this does not claim Tauri’s one-second interval per definition.

The monitor session path clears only the previous custom result and preserves the rest of the session evidence. Each entry shows state, data and age; a failed read marks earlier results as stale. Stop prevents new requests and allows an already-started request to finish. Disconnect stops monitoring and clears observed results. Definitions remain in memory only. The code uses `CustomPidDefinition` and `DiagnosticSession`; it creates no arbitrary commands and assumes no OEM support.

## Regression coverage prepared

- Capacity of 32, duplicate names and removal blocked while that definition is in flight.
- Single-flight behavior, connected-session gate and minimum interval between starts, including stop and restart.
- Stop, disconnect and suppression of late results after cancellation.
- Reply timeout closes the session without automatic retry.
- Monitored reads preserve adapter identity evidence.

Rust tests were not run locally. The first hosted House Rules run on HEAD `b81e8b9083f116f1cb4ad161c272da336d9bfdcc` ran 417 tests: 416 passed and one failed because `test_slint_result_presentation.py` still expected 26 cards. The new monitor card raises the total to 27; the test now also checks the specific `for entry in root.custom-pid-monitor-entries` pattern, and House Rules passed on HEAD `0ec9d79f67a39cc7a3688b5d54c25a0ab162dc67`. On that HEAD, Slint tests failed in five cases because the fixture used the invalid unit `rpm`; the real definition accepts `RPM`. The fixture now uses `RPM`; CI on the new HEAD must confirm the fix. `cargo fmt --manifest-path backend/Cargo.toml --all -- --check`, `cargo fmt --manifest-path experiments/slint-preview/Cargo.toml --all -- --check` and `git diff --check` passed locally before this fixture correction.

## Limits and next gates

PR #473 CI for the corrected fixture is pending. The implementation commit is `9fbabb8c`. This slice does not implement Mode 01 custom PID monitoring and does not close F22.05. Final review, applicable install and rollback matrix, independent acceptance and production cutover F22.09 remain open. No adapter or vehicle was used; physical validation comes last.
