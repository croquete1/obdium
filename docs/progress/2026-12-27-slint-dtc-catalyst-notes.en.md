# F04.02 / F22.05–06 — Generic catalyst DTC notes

**Status:** IN_PROGRESS · issue [#358](https://github.com/croquete1/obdium/issues/358) · draft [PR #472](https://github.com/croquete1/obdium/pull/472) · base 8b53d15016c89b698528bf074b5ce4e7a386235d · implementation a74fc40fca760bf1165ac5a8edc4b2a03cdb69b2

## Change

The local verified catalogue contains generic entries for P0421, P0422, P0431 and P0432. Slint now shows an independently written Portuguese (Portugal) note after a successful local lookup. P0421/P0431 share the warm-up catalyst note; P0422/P0432 share the main catalyst note. The English catalogue text, language label and resource revision remain visible. No database or fingerprint changed.

The labels were checked against the Texas Commission on Environmental Quality (TCEQ), *Evaluation of the Texas Vehicle Emissions Inspection and Maintenance Program*, final June 2024, Table B-2 ([report, page 152](https://www.tceq.texas.gov/downloads/air-quality/mobile-source/2024-im-program-eval.pdf#page=152)). The table supplies generic warm-up and main-catalyst categories. It does not establish a vehicle-specific bank, cause, failed component or repair; the note makes none of those claims.

## Regression and local verification

- The exhaustive P0 lookup now expects 123 reviewed notes and checks each new Portuguese summary against its preserved English entry.
- A headless Slint regression switches each of the four verified entries between Portuguese (Portugal) and English.
- cargo fmt --manifest-path experiments/slint-preview/Cargo.toml --all -- --check — passed.
- cargo test --manifest-path experiments/slint-preview/Cargo.toml --locked --features test-support — 207 passed.
- cargo clippy --manifest-path experiments/slint-preview/Cargo.toml --locked --all-targets --features test-support -- -D warnings — passed.
- cargo build --manifest-path experiments/slint-preview/Cargo.toml --release --locked — passed.
- git diff --check — passed.
- python3 scripts/check_house_rules.py — passed.
- python3 -m unittest discover -s scripts/tests -p test_*.py -v — attempted 416 tests: 178 failures, 62 errors and 5 skipped. WSL reports that /bin/bash is missing on this Windows host; this repository-wide script suite could not complete here. The changed Slint paths and structural House Rules checker passed.

## Limits

Hosted Windows/Linux checks for the final PR revision are pending. The catalogue's full provenance and redistribution rights, technical translation review and vehicle-specific applicability remain open under #358. No adapter or vehicle was used. This is not a production cutover; Tauri remains operational and F22.09 remains incomplete.

## Update — P0420/P0430 (2026-12-27)

After #472 merged, `main` also received the 34 secondary-air notes from #476 at `64de87f9f9fcb2d46d563da157b19a28df9f03e0`. This revision keeps the existing coverage and clarifies only the P0420/P0430 note: catalyst-system efficiency is below threshold for the indicated bank, without assigning a cause or confirming a failed catalyst. The generic English catalogue description remains visible. Table IV-5 in the [June 2024 TCEQ report](https://www.tceq.texas.gov/downloads/air-quality/mobile-source/2024-im-program-eval.pdf#page=50) identifies P0420/P0430 by bank and distributes repairs across several categories; it does not support a vehicle-specific conclusion.

- `cargo test --manifest-path experiments/slint-preview/Cargo.toml --locked --features test-support` — 216 tests passed.
- `cargo clippy --manifest-path experiments/slint-preview/Cargo.toml --all-targets --locked --features test-support -- -D warnings` — passed.
- `cargo fmt --manifest-path experiments/slint-preview/Cargo.toml --all -- --check` — passed.
- `cargo build --manifest-path experiments/slint-preview/Cargo.toml --release --locked` — passed.
- `python -B -m unittest discover -s scripts/tests -p test_slint_package.py` — 24 passed.
- `obdium-slint-preview.exe --smoke-test` — passed with synthetic transport and no physical connection.
- `python -B scripts/check_house_rules.py` and `git diff --check` — passed.

Independent technical editorial review, full catalogue provenance/licensing, and vehicle applicability remain open under #358. No adapter, vehicle, or OBD commands were used; F22.09 remains incomplete.
