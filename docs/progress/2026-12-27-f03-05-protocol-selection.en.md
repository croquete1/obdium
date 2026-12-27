# F03.05.01–02 — protocol selection and confirmation

**Status:** DONE for software criteria. Physical acceptance F03.05.12 remains BLOCKED.

**Audited base:** main `37a70052468af6bf4869417f2d8451f5c23e35b4`.

## F03.05.01 — selection and initialization

- `ProtocolSelection` separates automatic and manual selection and maps 0–9 to the corresponding AT SP commands.
- The selected value is stored only after initialization and an exact `OK` acknowledgement.
- Initialization or selection failure disconnects and clears protocol, PID 00 inventory, adapter version and pending state.
- Tests cover the 0–9 mapping, exact acknowledgement, false replies, initialization failure and session cleanup.
- [PR #11](https://github.com/croquete1/obdium/pull/11) was integrated at `122af44d577ba210cbbe222c86373a715e2ceeff`. Push CI [46268765289](https://github.com/croquete1/obdium/actions/runs/46268765289) and House Rules [46268765296](https://github.com/croquete1/obdium/actions/runs/46268765296) passed on that SHA.

## F03.05.02 — reported configuration and observed ECU

- The core keeps requested selection (`ProtocolSelection`), adapter-reported configuration (`ReportedProtocol`) and correlated ECU-response evidence (`ProtocolEvidence`/PID 00 inventory) distinct.
- The probe queries AT DPN only after a validated PID 00 response. Confirmation requires the selection, DPN report, CAN width where applicable, and response source/content to agree.
- Manual mismatches, divergent automatic configuration, absent or malformed reports, and protocol changes fail without fallback. Failed refreshes invalidate earlier evidence.
- Native read paths that require session confirmation query AT DPN again before publishing validated results. [PR #336](https://github.com/croquete1/obdium/pull/336) preserved `NO DATA` from AT DPN at `35ad5fda1d0b024237d7eb36b1702bb835fbc885`; CI [51831155936](https://github.com/croquete1/obdium/actions/runs/51831155936), headless probe [51831155942](https://github.com/croquete1/obdium/actions/runs/51831155942), Slint, formatting and House Rules passed on that SHA.
- [PR #334](https://github.com/croquete1/obdium/pull/334) distinguishes the requested selection from the reported protocol in the presentation. CAN rate remains adapter-reported; it is not a physical measurement.

## Limits

This audit confirms software contracts and synthetic regressions. It does not establish universal physical compatibility, measured bus rate, real initialization timing or per-service coverage on vehicles. Those points remain under F03.05.03–12, especially F03.05.12, which requires authorised human validation on an appropriate vehicle or bench. No write commands or vehicles were used.
