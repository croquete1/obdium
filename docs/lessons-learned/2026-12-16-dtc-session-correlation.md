# DTC request and session correlation — 2026-12-16

[Português (Portugal)](2026-12-16-dtc-session-correlation.pt-PT.md)

Part of #21 (F03.03 / BUG-010/014). Previously an idempotent queued scan captured its transport only when the worker executed and the event carried no identity. A replacement connection could receive a queued scan or the UI could accept a delayed result from the previous connection.

Allocate a monotonic backend session identity under the active-slot lock and attach it to connection events. Validate and capture the requested owner before placing a scan in a bounded context coalescer. The worker checks that owner before transport I/O and publication. Correlate responses with the UI's latest explicit opaque request identity; ignore older connection notifications, stale results and duplicate deliveries. The 500 ms UI delay and 1 s worker delay were removed; no additional diagnostic commands, privileges or dependencies were introduced. Identifiers are correlation, not authorization. Tests cover invalid identity, replacement, cancellation of a dispatch, coalescence and typed envelope serialization. An in-flight operating-system read is not interruptible here; request acknowledgement/deadline, other event consumers and physical validation remain separate. Existing #48/#70 export/presentation safeguards need reconciliation before integration. Revert the PR to roll back.

## Base reconciliation — 2026-12-18

Main advanced from `6d54ef5c4732372b9d5dbd1eb4573fab34d999fb` to `ebc473d5fcd9fd96c5512ef9c7aeb37e45a39850` (27 commits). Its 11 changed paths are under `backend/core` and `dev-maintenance`; all 14 session-PR paths are disjoint. Merge commit `6aad2003e8b2779401f001a0c2495333f8c59491` keeps current main as first parent and the previous PR head as second parent. The main-to-merge comparison contains exactly the 14 PR paths; the previous-head-to-merge comparison contains exactly the 11 main paths.

The PR base was refreshed to the current main SHA. Rust format preflight and House Rules passed on the merge commit. The first Main push evidence run `50281950949` failed because its event captured the previous base SHA; it is stale evidence and is not accepted. The CI, core probe, Slint preview and Linux installation were still running at this checkpoint. A fresh exact-HEAD run is required after the documentation update; no merge is authorized by this record.
