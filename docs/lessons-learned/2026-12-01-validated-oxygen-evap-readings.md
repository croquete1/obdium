# Narrowband oxygen readings — 2026-12-19

[Português (Portugal)](2026-12-01-validated-oxygen-evap-readings.pt-PT.md)

Part of #21 / #33, AUTO-012. The correction is ported into the canonical `backend/core` PID module while synchronizing PR #95 with current `main`.

Sources: [J1979 PID listing](https://www.dashlogic.com/docs/technical/obdii_pids), [CSS Electronics PID table](https://www.csselectronics.com/pages/obd2-pid-table-on-board-diagnostics-j1979). Synthetic regression fixtures only; no third-party code or vehicle data.

- Mode 01 PIDs 14–1B return narrowband oxygen voltage and short-term fuel trim. When trim is `FF`, preserve the valid voltage and report trim as unavailable. Require the exact positive service, PID and data length; do not apply this sentinel to unrelated PIDs.
- Four regressions cover the actual parser, trim sentinel, valid zero and boundaries, malformed/partial input, and all eight PID slots.
- PID 32 EVAP signedness is excluded from this correction. Keep it open until normative evidence or a verified fixture establishes the decoder. Do not mark F03.08 complete from this change.
- No runtime dependencies, vehicle commands, transport, UI or persistence changes. Exact payload validation does not establish ECU/session provenance; broader response-parser and presentation limits remain under #21.
- Wideband PID 4F scaling, Mode 06/09, ISO-TP padding, and reset/freshness work remain separate.
- The oxygen correction was validated on code SHA `3729abecaa7be5ba98c76c3e0a8f845f66828bfc` against `main` `6da4000c417db8290e77d095f80a881548b79fd3`: Windows `cargo test --locked --manifest-path backend/Cargo.toml --quiet` passed (566 core, 41 application); strict Clippy, Rust format, House Rules and `git diff --check` passed. The synchronized source candidate `6ecc0aa848f2f11149a63f7d98d7e3568165d852` then passed exact-head [CI](https://github.com/croquete1/obdium/actions/runs/50455922964), [Headless core](https://github.com/croquete1/obdium/actions/runs/50455922972), [House Rules, attempt 2](https://github.com/croquete1/obdium/actions/runs/50455922968/attempts/2), [Rust format](https://github.com/croquete1/obdium/actions/runs/50455922975), [Slint preview](https://github.com/croquete1/obdium/actions/runs/50455922970) and [Linux package installation](https://github.com/croquete1/obdium/actions/runs/50455923142). [Main push evidence](https://github.com/croquete1/obdium/actions/runs/50455923148) confirmed the current base's push runs. This records the source candidate; any later documentation-only commit requires its own exact-head checks before merge.
