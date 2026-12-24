# Preserve diagnostic failure through cleanup

[Português (Portugal)](2026-12-05-session-primary-failure.pt-PT.md)

An ECU negative response could lose its source and NRC if the subsequent worker disconnect failed. Infrastructure failure recording now preserves an existing primary diagnostic cause; shutdown state/notice still conveys worker unavailability. Cleanup does not repeat shutdown after dispatch has already revoked the worker. Valid explicit new operations reset failure as before. Synthetic tests cover all four cleanup submit failures, poll failure and mismatched cleanup result, cleared evidence, no extra requests and no reconnection before confirmed shutdown. No new vehicle commands or dependency changes. Local Rust/formatter and RED execution unavailable; draft pending exact-head CI and review. Reconcile this behavior with #122/#126 rather than duplicating it.
