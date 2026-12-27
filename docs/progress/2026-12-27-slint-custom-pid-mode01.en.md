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

Rust formatting passed for `backend/Cargo.toml` and `experiments/slint-preview/Cargo.toml`; `git diff --check` passed. Local Rust tests and builds were not run. Hosted checks on draft PR #474 are pending. The documentation commit will advance the PR head, so only checks for its final exact SHA can establish validation.

## Limits and next gates

PR #474 remains draft until exact-head Windows and Linux CI, package installation, headless core, House Rules, format and all other applicable checks pass and the final diff is audited. If no qualified independent reviewer is available, the bounded single-maintainer exception in `AGENTS.md` requires an explicit record in the PR; it does not waive any other gate. F22.05, independent acceptance and production cutover F22.09 remain incomplete. No adapter or vehicle was used. Physical validation comes last.
