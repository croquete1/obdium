# F23.08 — Partial vehicle identification

[Português (Portugal)](f23-08-partial-identification.pt-PT.md)

IN_PROGRESS · [#161](https://github.com/croquete1/obdium/issues/161) · [#168](https://github.com/croquete1/obdium/pull/168)

A completed scan can lack a planned readiness read after a capability recheck.
The simulator removed that evidence before readiness and still delivered two
live readings. The previous classification reported a complete result.

ScanReport now records skipped or unavailable reads and combines them with
missing ECU replies. Slint uses this classification only when the scan finishes.
The request order, timeout and interruption paths are unchanged.

The regression skipped_readiness_after_reprobe_keeps_later_measurements_partial
failed before the fix and passed afterwards. The Linux offline core suite,
core Clippy with warnings denied, 88 Slint tests and the Xvfb window smoke
passed. The container lacked the XDG settings bus. Hosted Windows and Linux
evidence belongs on the PR. Physical validation remains open under #28.
