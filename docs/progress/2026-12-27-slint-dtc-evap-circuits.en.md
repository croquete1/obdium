# F04.02 / F22.05–06 — EVAP circuit notes

**Slice status:** Integrated by [#475](https://github.com/croquete1/obdium/pull/475) at `8b74f15b1e9e0b27fce59f0dda945ebb54e63140` · issue [#358](https://github.com/croquete1/obdium/issues/358) remains IN_PROGRESS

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

Hosted CI passed on the exact PR head: CI `52098670133`, Slint Windows/Linux `52098670093`, Governance `52098670096` and Rust format preflight `52098670092`. On the exact post-merge `main` SHA, CI `52099845915`, Slint preview `52099845815`, House Rules `52099845812` and Rust format preflight `52099845821` passed. The core probe and Linux package install were not triggered by path filters because this slice changed only Slint preview and documentation. The catalogue's provenance and redistribution rights, independent technical editorial review and vehicle-specific applicability remain open. No adapter or vehicle was used. F22.09 remains incomplete.
