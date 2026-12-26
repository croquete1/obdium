# Freeze-frame presentation safety — 26 November 2026

[Português (Portugal)](2026-11-26-freeze-frame-safety.pt-PT.md)

F04 / BUG-016 partial mitigation. The settings UI emitted use-freeze-frame, but the bridge listened to use-freeze-fram (missing final e). The UI independently displayed a banner claiming historical readings were active without backend acknowledgement. Simply fixing the typo is unsafe: the legacy library globally redirects typed Mode 01 requests to Mode 02 without an explicit snapshot index, and live/historical provenance is not tracked. Disable the native checkbox with an accessible explanation; remove the optimistic banner and setting dispatch; remove the legacy backend setting route. Preserve normal scan/export/connection. Four static Node regression guards. This intentionally disables a previously misleading UI feature, not an implementation of freeze-frame diagnosis. Low-level library query_freeze_frame and arbitrary terminal paths are unchanged; not full enforcement of read-only operation. Explicit request/frame/ECU identity, historical data presentation, negative results and physical tests remain open. No vehicle commands added. Prior integrated 2961474 CI 45875595379 passed all four jobs, 65 Rust + 29 Node tests; House Rules 45875595389 and dependency preview 45875595364 passed. No independent review of #1. New CI pending. Learning: matching event names is necessary but insufficient; never infer diagnostic state from a checkbox or from a successful dispatch; require verified outcome and data provenance.

## Isolated integration candidate — 2026-11-29

Extracted only this mitigation from historical PR #8 at `0eb25c1` onto main `50020deaf`. Preserved current connection/graph/DTC-clear fixes. Reused the four original static regressions and added a separate CI step. Agent checked equivalent assertions against baseline and candidate source: first three false before and true after, normal connection/scan/export control true in both. This is not an executed Node test suite or official Rustfmt run; exact-head CI, final review and physical snapshot validation remain pending. No changes to the lower-level API or terminal, no vehicle access.

CI follow-up: frontend job 141403303497 of run 46281126492 failed four existing disconnect tests at the same fixture boundary assertion: the source extraction ended at the now-removed freezeFrameDisclaimer function. No disconnect behavior was executed by those four tests. Move the end boundary to the immediately following surviving clearObdView function, preserving all behavioral assertions and test names. Recheck the entire frontend suite, not only the new safety guards. Lesson: search test fixtures for references to removed symbols, including unrelated source-extraction anchors; a structural fixture failure is distinct from a runtime regression. New exact-head CI pending.

## Frame 00 on a verified CAN profile, 26 December 2026

[BUG-016 and F04.03](https://github.com/croquete1/obdium/issues/436)
follow [the removal of implicit redirection](https://github.com/croquete1/obdium/pull/197).
The core now models an explicit series of historical observations.
A Mode 01 probe identifies the CAN profile and sources. A separate
Mode 02 bitmap establishes which parameters each ECU reports for frame 00.

The supported scope follows
[AUTOSAR DCM R24-11, sections 7.4.3.4.1–3](https://www.autosar.org/fileadmin/standards/R24-11/CP/AUTOSAR_CP_SWS_DiagnosticCommunicationManager.pdf#page=229)
and the [request and response layout](https://x-engineer.org/obd-diagnostic-service-mode-02-request-powertrain-freeze-frame-data/).
The frame number in the linked example differs. OBDium uses 00 throughout.

1. Check the bitmap with `02 00 00`. Only a complete, validated observation
   can lead to the next step. A missing reply, refusal or pending response
   ends the sequence. Preserve the observed bytes for each responding ECU.
2. Check `02 02 00` only for sources reporting PID 02. An explicit `00 00`
   indicates no stored code. Silence and adapter-wide `NO DATA` are distinct.
3. At most one selected measurement follows, only for sources reporting
   support and a code. The six fixed scales are shared with the recording
   decoder. No inferred MAP or MAF scaling. The ECU can replace a frame
   between requests. Present the observations separately.

In an early test, trailing or leading spaces allowed an oversized status to
avoid the ISO-TP size check. Check the 64 KiB limit before recognising a status.
Run `cargo test --locked --manifest-path backend/core/Cargo.toml --lib freeze_frame`
for boundary, addressing, multi-ECU and scaling cases. The transaction model
has no serial access. Offline probes cannot authorise a vehicle operation.

## Native session and final human check

The Slint preview consumes the current 0100 probe for a single explicit
read. The [transaction](https://github.com/croquete1/obdium/pull/439) and
[session](https://github.com/croquete1/obdium/pull/444) stop at incomplete
evidence. The interface preserves each result and its source. A completed
exchange can still contain no measurement. The elapsed time refers to the
start of the query. It cannot date a stored event.

From the repository root, run
`cargo test --locked --manifest-path experiments/slint-preview/Cargo.toml --features test-support vehicle_frame`.
The two-ECU tests cover different reply orders, cancellation, a replacement
worker, invalid selections, unit and language changes and the displayed
state after a refusal. They do not use a physical port.

Physical acceptance remains open. At the end, an authorised human must
use an approved stationary setup and a known read-only reference, record
the OS, adapter and protocol without identifiers, and compare the frame
index, source, code and one supported value per ECU. Check that selecting
a parameter sends nothing and that the next read requires another probe.
Record missing evidence as such. Never cause a fault, clear codes or
modify a vehicle to populate the frame. Stop on any ambiguous result.
