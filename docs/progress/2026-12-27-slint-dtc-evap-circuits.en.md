# F04.02 / F22.05–06 — EVAP circuit notes

**Status:** IN_PROGRESS · issue [#358](https://github.com/croquete1/obdium/issues/358) · branch `batch/slint-dtc-evap-2712` · base `d29a93bb0860889f3f29b5ce1998a29efded9e59`

## Change

Adds original Portuguese (Portugal) notes for P0443, P0446 and P0447 after the local lookup confirms a generic entry. The catalogue's English description remains visible; switching to English hides the supplemental note. No diagnostic result, SQLite resource, fingerprint or OBD traffic changes.

The keys were checked in the already installed catalogue. The August 2026 final report by the [Texas Commission on Environmental Quality, Appendix B, Table B-1](https://www.tceq.texas.gov/downloads/air-quality/mobile-source/2026-im-program-eval.pdf#page=139) groups these codes under evaporative, purge and vent systems. It was used to check label scope, not as translation text or proof of a vehicle-specific cause, component or repair.

## Regression and local verification

- The exhaustive P0 lookup now expects 126 reviewed notes and leaves codes without a note without supplemental explanations.
- A headless Slint test switches the three new notes between Portuguese and English while preserving the original English description.
- `cargo test --manifest-path experiments/slint-preview/Cargo.toml --locked --features test-support` — 215 passed.
- `cargo clippy --manifest-path experiments/slint-preview/Cargo.toml --locked --all-targets --features test-support -- -D warnings` — passed.
- `cargo build --manifest-path experiments/slint-preview/Cargo.toml --release --locked` — passed.
- `cargo run --manifest-path experiments/slint-preview/Cargo.toml --release --locked -- --smoke-test` — passed; the synthetic window exercised the integrated DTC lookup checks.
- Both `cargo fmt --check` runs, the structural House Rules checker and `git diff --check` passed.

## Limits

Hosted CI for the new HEAD has not run yet. The catalogue's provenance and redistribution rights, technical editorial review and vehicle-specific applicability remain open. No adapter or vehicle was used. F22.09 remains incomplete.
