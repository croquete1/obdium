# Recording import in Slint — 2026-12-02

[Português (Portugal)](2026-12-02-slint-recording-import.md)

**Status** IN_PROGRESS (F22.06 candidate)

**Draft PR** [#128](https://github.com/croquete1/obdium/pull/128)

**Claim** [issue #26](https://github.com/croquete1/obdium/issues/26#issuecomment-7344516825)

**Branch/commit** `codex/slint-recording-summary` / `57e23b45be202ec4530087ad5561c3b5fc512e93`

**Stacked base** PR #126, HEAD `0410f5b42090604f6b6cc905e178cc2b6c821943`
**Observed main** `b661da9930f1db7d139c3de1d0a53bee8aa0ff92`, outside this stack's ancestry.

## Change

The Slint preview imports an existing JSON recording on explicit user selection. The parser strictly validates the schema written by the core, accepts the five current `request_type` types, limits reads to 16 MiB and 100,000 entries and counts incrementally without keeping the record collection. The UI shows only the total and counts of empty and non-empty `response` fields in English or PT-PT.

Import leaves the file unchanged, makes no copy, persists no content, displays no requests, responses, VIN or adapter identifiers, enables no replay and opens no adapter or ECU communication. No new dependency. Tauri remains the operational app and rollback path.

## Regressions and local validation

On Windows at the code commit above

- `cargo fmt --manifest-path experiments/slint-preview/Cargo.toml --all -- --check` passed.
- `cargo clippy --manifest-path experiments/slint-preview/Cargo.toml --locked --all-targets -- -D warnings` passed.
- `cargo test --manifest-path experiments/slint-preview/Cargo.toml --locked` passed 71 tests including limits, invalid schema, command types, privacy and byte-for-byte recording preservation.
- `cargo build --manifest-path experiments/slint-preview/Cargo.toml --release --locked` passed.
- Release executable with `--smoke-test` passed window and bilingual label checks without a file picker, hardware enumeration or vehicle operations.
- `git diff --check` passed.

Local Linux validation used a Docker container, read-only snapshot and offline Cargo.

- Backend passed 285 library tests, 9 bridge tests and release build.
- Slint passed 71 tests, release build, dependency boundary and X11/Xvfb smoke.
- House Rules passed 10 tests and structural checks.
- Xvfb warned that the session D-Bus was unavailable while observing desktop settings. Window smoke succeeded.

Hosted CI for #128 awaits completion on the exact HEAD. No adapter or vehicle tests ran.

## Outstanding acceptance

This delivers part of F22.06. Parity and cutover remain open, as do independent review, exact hosted CI, keyboard/screen reader accessibility, authenticated visual inspection, packaged resource layout, SQLite/VIN history/custom PID migration, installation/upgrade and rollback testing. Coordinate the stack with current `main` before promotion. Retain Tauri and keep F22 open.

## Follow-up — hosted checks and Windows inspection (HEAD `9d93320`)

Hosted checks passed on exact HEAD `9d93320e2249377eb767ab97a84b49bcaea89acb`. CI `46880800009` covered Windows, Linux and JavaScript syntax, Slint preview `46880564974` covered Windows, Linux and formatting, and Governance contract `46880565251` and Rust format preflight `46880800182` passed. Later commits are outside these results.

In the real Windows preview window, Tab reached the language selector and synthetic demo button. Enter started and stopped synthetic data only. The native session remained disconnected. Switching between PT-PT and English worked and English was restored. No screen reader test. The missing RPM sample still displayed `Unavailable` at this HEAD.

The native recording picker opened but manual selection and import of the synthetic file could not be completed. Interactive import remains unverified. Evidence covers only parser tests and release smoke, which skips the dialog. Inspection opened no ports, sent no vehicle requests and used no physical adapter.

The PR remains a draft. Stack reconciliation with `main`, independent review, historical data migration, screen reader acceptance, packaged resources, installation/upgrade and rollback remain pending.
