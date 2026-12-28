# Live monitoring in the native Slint preview

[Issue #509](https://github.com/croquete1/obdium/issues/509) · F03.03–04/08 · BUG-010 and BUG-014 · F08.01–03 · F22.05–06 · IN_PROGRESS

[Operating instructions](../../experiments/slint-preview/README.md#standard-live-monitor) · [Português (Portugal)](2026-12-28-slint-live-monitor.pt-PT.md)

## Data and session boundaries

The native page now runs standard Mode 01 observations over the existing single worker. On a connected session it starts with an empty selection. A fresh capability probe and explicit start are required. The monitor consumes each checkpoint once and schedules the next probe up to one transaction slot before the next due read. Dispatches are at least one second apart. The earliest due channel wins. No missed work is queued and no failed command is retried. A transaction can contain several protocol messages.

The worker completion time supplies the observation age. Latency spans read dispatch to completion, excluding any preceding probe and the next UI tick. An observation reaching the requested interval is marked stale. Missing ECU replies and deliberate pauses interrupt the trace. Consecutive gaps can coalesce. A genuine zero contributes to the statistics. The display filter never changes vehicle addressing.

A completion already in flight at pause or stop can still update the single-read view. It cannot enter this monitor, even across a rapid resume. Foreground operations take priority. A worker error ends monitoring. Session replacement, protocol changes, a different ECU set or a loss of required support retire the affected evidence. The checks cannot detect a different vehicle exposing the same addresses, capabilities and protocol.

## Regression evidence

- The live and replay plots previously lost verified MAP/MAF scale evidence during display conversion. The regression fixtures failed before the fix. Unverified readings remain unavailable.
- The initial scheduler added a full second to unloaded intervals. A deterministic test now checks the pre-probe and exact read boundary for every supported period.
- The stopped display previously retained evidence after another ECU appeared on the same protocol. The new test checks both histories and preserves the operator's fresh checkpoint.
- An invalid or non-finite value could count as a successful read. Regression cases cover invalid units, non-finite values, unexpected sources, contradictory replies and empty successes.
- A main control that was recreated on start lost keyboard focus. The Slint window test activates navigation, start, pause and stop with Tab and Space. The numeric-only sample selector exposed a Windows range pattern. Its options now include the sample unit.

The mixed-period fixture advances a virtual monotonic clock through 8,000 transactions, including 4,000 measurements. It checks fairness and bounded retention of 60 observations per series. This does not measure resident memory over two real hours, adapter performance or hardware compatibility. The demo and native fixtures use no vehicle. Integration, review, platform acceptance and authorized hardware checks remain separate.
