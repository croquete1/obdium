# F04.02 / F22.05–06 — Secondary-air injection notes

**Status:** IN_PROGRESS · [PR #476](https://github.com/croquete1/obdium/pull/476) draft · issue [#358](https://github.com/croquete1/obdium/issues/358) · branch `batch/slint-dtc-secondary-air-2712` · base `8b74f15b1e9e0b27fce59f0dda945ebb54e63140`

## Change

Adds original PT-PT notes for 34 generic entries in the secondary-air injection group: P0410–P0419, P0491–P0492, P2257–P2260 and P2430–P2447. All 34 keys exist in the installed catalogue and pass local lookup as generic references. The original English description remains available. The notes do not conclude that a component has failed or assign a cause or repair.

Table B-5 in the August 2026 final report by the [Texas Commission on Environmental Quality](https://www.tceq.texas.gov/downloads/air-quality/mobile-source/2026-im-program-eval.pdf#page=143) was used only to verify generic group membership. It was not used as translation text or as a claim of vehicle-specific applicability.

## Regression and local verification

- A regression switches all 34 entries between both languages and confirms the original catalogue description remains intact.
- Exhaustive P0 coverage increased from 126 to 138 notes; 22 additional P2 notes are covered by the dedicated regression.
- `cargo test --manifest-path experiments/slint-preview/Cargo.toml --locked --features test-support` — 216 passed.
- `cargo clippy --manifest-path experiments/slint-preview/Cargo.toml --locked --all-targets --features test-support -- -D warnings` — passed.
- `cargo build --manifest-path experiments/slint-preview/Cargo.toml --release --locked` — passed.
- `cargo run --manifest-path experiments/slint-preview/Cargo.toml --release --locked -- --smoke-test` — passed with a synthetic window.
- Slint and core format checks, 13 PT-PT translation tests, structural House Rules and `git diff --check` — passed.

## Limits

Hosted checks for this revision have not run yet. Catalogue provenance and redistribution rights, independent technical editorial review and manufacturer/vehicle applicability remain open. No adapter, vehicle or OBD command was used. F22.09 remains incomplete.
