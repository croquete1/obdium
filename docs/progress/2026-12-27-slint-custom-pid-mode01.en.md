# F22.05 — Inventory-gated custom Mode 01 PIDs

**Status:** IN_PROGRESS · [issue #26](https://github.com/croquete1/obdium/issues/26) · [PR #474](https://github.com/croquete1/obdium/pull/474) (draft) · no physical validation

## Scope

The legacy UI accepts both custom Mode 01 PIDs and Mode 22 DIDs. The native preview and shared typed core previously supported only Mode 22. This slice adds Mode 01 definitions to the one-shot read and the existing temporary monitor.

A Mode 01 read is available only after a complete PID inventory in the current diagnostic session. The session selects only ECUs whose inventory explicitly reports the selected PID as supported. Reserved support-bitmap identifiers (`00`, `20`, `40`, `60`, `80`, `A0`, `C0`, `E0`) are not accepted as data PIDs. A new capability probe retires the inventory evidence, so the preview explains that Mode 01 custom reads use the completed inventory and other reads require a new probe. Mode 22 continues to require the current classic-CAN probe.

The command type fixes the service and identifier width. Response handling requires the exact `41 PID` or `62 DID` header, expected data length and source set. Negative responses retain their NRC; pending responses fail without retry. User-entered names, sources, formulas and scaling remain unverified. The monitor remains capped at 32 definitions, serializes requests and does not persist definitions or results.

## Regression coverage added

- Mode 01 identifier width, reserved support-bitmaps and formula evaluation.
- Exact PID echo, wrong-PID rejection, negative response and response-pending handling.
- Fixed command shape, current inventory gate, per-ECU support selection and current-probe separation.
- Retention of inventory through custom reads and mixed-mode monitor identity.
- Slint form validation and bilingual inventory/support status.

## Verification

On local Windows, `cargo fmt --manifest-path backend/Cargo.toml --all -- --check`, `cargo fmt --manifest-path experiments/slint-preview/Cargo.toml --all -- --check`, `git diff --check`, `cargo test --manifest-path experiments/slint-preview/Cargo.toml --locked --features test-support` (214 tests, zero failures), and `cargo build --manifest-path experiments/slint-preview/Cargo.toml --locked --features test-support` passed. The local Slint window smoke passed with a disposable synthetic upgrade profile; `UpgradeProfile.verify()` confirmed the test data stayed unchanged.

On implementation commit `59dd4985629f7bfca59b26bb7482f3c85ecd6d2c`, [Windows/Linux CI](https://github.com/croquete1/obdium/actions/runs/52093795848), [Slint preview on Windows/Linux](https://github.com/croquete1/obdium/actions/runs/52093795830), [DEB/RPM installation](https://github.com/croquete1/obdium/actions/runs/52093795786), [headless core](https://github.com/croquete1/obdium/actions/runs/52093795717), [House Rules](https://github.com/croquete1/obdium/actions/runs/52093795736), [Rust formatting](https://github.com/croquete1/obdium/actions/runs/52093795777), and [main evidence](https://github.com/croquete1/obdium/actions/runs/52093795897) passed. Slint smoke passed on both systems; Linux AT-SPI, X11 and Wayland passed, as did Windows NSIS, MSI and UI Automation.

The earlier HEAD `5f7102a541044d62c01be24159f0d2b734bc7012` exposed an outdated PT-PT expectation in the Mode 22 pending-response smoke. The displayed message was already generic for custom PIDs; the expectation was aligned in `59dd4985`. This documentation update still requires gates on the PR's final head.

## Limits and next gates

PR #474 remains draft until CI on its final head and final-diff audit. The bounded single-maintainer exception in `AGENTS.md` requires an explicit record of independent-reviewer unavailability, audit, evidence, limitations and rollback; it waives no other gate. F22.05, independent acceptance and production cutover F22.09 remain incomplete. No adapter or vehicle was used. Physical validation comes last.
