# F22.03 — Core extraction synchronisation

[Português (Portugal)](2026-12-04-slint-core-extraction.md)

## Changes

- A regular local merge synchronised PR #73 with head `eb71ec1836297938779a12a8139b52a17cc3ec28` of PR #15, based on `main` `d3101f6bca525b651eb9c08b0084a3d9f9995f93`.
- The 33 portable Rust modules in `backend/core/src` match the blobs in `backend/src` on current `main`. The six root-level module copies introduced by the parent matched the core copies and were removed from the root.
- The core manifest excludes `once_cell`, `regex`, `tokio` and `xz2`. The desktop package retains dependencies still used by `bridge`, `stats` and `main`. The desktop manifest also dropped `regex` because no Rust code used it. Cargo updated the lockfile.
- The local `spin_on` fork replaced deprecated API `spin_loop_hint` with `core::hint::spin_loop`. Repeat preview tests and Clippy emitted no warnings after the fix.

## Local validation

- `cargo +1.100.0 fmt --manifest-path backend/Cargo.toml --all -- --check` and its equivalents for `backend/core/Cargo.toml` and `experiments/slint-preview/Cargo.toml` passed.
- `cargo metadata --locked --format-version 1` passed with 486 backend packages, 81 core packages and 555 preview packages.
- Core passed 280 unit tests, 2 headless tests and Clippy with `-D warnings`.
- Backend/Tauri passed 280 core tests, 9 Tauri tests and Clippy with `-D warnings`.
- Slint preview passed 42 tests. Clippy with `-D warnings` passed after fixing `spin_loop_hint`.
- All 11 House Rules tests, `scripts/check_house_rules.py` and `git diff --check` passed.
- The Windows environment lacked working Bash/JQ, preventing local execution of the source guard shell fixture. Windows/Linux CI still needs to validate that fixture on the exact #73 head.

## CI on the exact revision and pending acceptance

All runs succeeded on #73 code revision `4d4c32a81af2c8f405a64ba3af20b96a7f2cb760`.

- [CI 47379917678](https://github.com/croquete1/obdium/actions/runs/47379917678) covered formatting, JavaScript syntax, tests, Clippy and release builds on Windows/Linux.
- [Core probe 47379917664](https://github.com/croquete1/obdium/actions/runs/47379917664) covered formatting, tests, Clippy and release builds on Windows/Linux.
- [Slint preview 47379917874](https://github.com/croquete1/obdium/actions/runs/47379917874) covered formatting, tests, Clippy, release builds, Linux AT-SPI/keyboard and X11 smoke tests and a native Windows window smoke test.
- [House Rules 47379917679](https://github.com/croquete1/obdium/actions/runs/47379917679), [Rust format 47379917657](https://github.com/croquete1/obdium/actions/runs/47379917657) and [dependency refresh 47379917902](https://github.com/croquete1/obdium/actions/runs/47379917902) also passed.

On parent #15 `eb71ec1`, CI 47373806719, Slint preview 47373806142, House Rules 47373806152, Rust format 47373806189 and main push evidence 47373806070 passed. The last recorded strict audit of the #15 lockfile identified five RustSec `unmaintained` warnings. None were suppressed. The strict audit was not repeated after synchronising #73.

PR #73 remains a draft without formal review. Full accessibility, Wayland, visual and functional parity, real sessions, SQLite and history migration, upgrade, rollback and packaging await validation. F22.03 remains partial. No merge into `main` or cutover took place. Tauri remains operational.

## Native Windows smoke test after head `daece133`

- Run [Slint preview 47382893612](https://github.com/croquete1/obdium/actions/runs/47382893612) passed on Linux and failed on Windows in job 145215630288 during `AwaitStale`. The log spans 17:12:41.808 to 17:13:00.688 (about 18.9 s of smoke testing). The previous internal limit was 15 s. Logging only the phase made it impossible to distinguish timeout from failure to reach the stale state. Insufficient margin on the internal deadline is the leading hypothesis. The log alone cannot establish the cause.
- The smoke test now retains its phase while an intermediate state is pending, times out after 25 s and logs the reason, phase, timings and synthetic UI state. The Windows workflow watchdog remains at 30 s, allowing 5 s to terminate the process after timeout. The 5 s sample staleness policy and diagnostic session logic remain unchanged.
- Local Windows validation using Rust 1.100.0 and reusing `backend/target` passed `cargo +1.100.0 test --manifest-path experiments/slint-preview/Cargo.toml --target-dir backend/target --locked` (42 tests), `cargo +1.100.0 clippy --manifest-path experiments/slint-preview/Cargo.toml --all-targets --target-dir backend/target --locked -- -D warnings`, a release build and three native window smoke tests (5.604 s, 5.552 s, 5.572 s). All three `cargo fmt -- --check` checks for backend, core and preview and `git diff --check` passed. CI on the new head remains pending.
- F22.03 remains incomplete pending independent review and acceptance, application parity, full accessibility, SQLite migration and preservation, installation, rollback and resolution of #15 blockers. No merge into `main` occurred. Tauri remains operational.

## Synchronisation with current `main` (`9e20002`)

- After merge #138, `origin/main` advanced from `d3101f6` to `9e20002c89b44ddd2ebe488913fdbd269803f7b2`. Only `replay.rs` differed among the 33 relocated modules. Both `obd.rs` and `pid/engine.rs`, including the OEM oil regressions identified by the maintainer, already matched the current blobs.
- Updating `backend/core/src/replay.rs` to the current `backend/src/replay.rs` blob (`b77415adc108d8bd5cad95e2eca2f49711b1b25f`) brought all 33/33 modules into agreement. The #138 update keeps replay read-only, limits reads to 16 MiB and adds five regressions. All manifests and lockfiles remained unchanged.
- Windows with Rust 1.100.0 passed core (280 tests plus 2 headless), desktop/Tauri (280 core plus 9 Tauri), 42 Slint preview tests, Clippy `-D warnings` on all three manifests and desktop and preview release builds. The native smoke test passed three times after synchronisation (5.585 s, 5.553 s and 5.556 s). Three formatting checks, House Rules 11/11, structural checks, `git diff --check` and locked metadata for all three manifests passed.
- #73 still targets #15 (`eb71ec1`). At the last check, #15 remained a draft with base `main` `d3101f6` although `origin/main` had reached `9e20002`. GitHub reported `mergeable=true`. Acceptance, formal review and strict audit requirements remain outstanding. #73 lacks formal review and awaits CI on its exact head. Parent synchronisation and acceptance block integration. No merge into `main` occurred. Tauri remains operational.

## Storage

Tests used shared `backend/target` without creating `experiments/slint-preview/target`. The active target grew from 9,237,029,835 to 9,743,664,298 bytes and `backend/core/target` from 745,691,071 to 781,880,283 bytes. C: had 93,932,945,408 bytes free after testing. Both targets were retained as active caches. Existing `scripts/__pycache__` was preserved. No destructive cleanup occurred.

During the smoke test fix, `backend/target` grew from 9,743,664,298 to 9,744,031,097 bytes (+366,799). `backend/core/target` remained at 781,880,283 bytes. Free space on C: fell from 93,881,729,024 to 93,777,592,320 bytes (−104,136,704). Other activity may have contributed. Active caches and existing `__pycache__` were preserved. During final validation, `backend/target` grew from 9,744,031,097 to 9,744,046,651 bytes (+15,554) and `backend/core/target` remained stable. Free space on C: rose from 93,777,592,320 to 93,854,257,152 bytes (+76,664,832). This increase cannot be attributed to cleanup of this worktree.

During synchronisation with `main` `9e20002` and subsequent validation, `backend/target` grew from 9,744,046,651 to 9,790,995,237 bytes (+46,948,586) and `backend/core/target` from 781,880,283 to 786,576,970 bytes (+4,696,687). Free space on C: fell from 93,854,257,152 to 93,789,675,520 bytes (−64,581,632). Other activity may have contributed. Both targets remained active caches and were retained. No `experiments/slint-preview/target` was created and no global cleanup ran.

## Local validation after parent #15 945f5da — 04/12/2026

- PR #15 now points to 945f5daa5844f669f2ce590f52191c7480a1fff8 on main 9e20002c89b44ddd2ebe488913fdbd269803f7b2. The exact head passed [CI 47418330523](https://github.com/croquete1/obdium/actions/runs/47418330523) on Windows/Linux, [Slint preview 47418330493](https://github.com/croquete1/obdium/actions/runs/47418330493), [House Rules 47418330483](https://github.com/croquete1/obdium/actions/runs/47418330483), [Rust format 47418330576](https://github.com/croquete1/obdium/actions/runs/47418330576) and [main evidence 47418330500](https://github.com/croquete1/obdium/actions/runs/47418330500).
- The updated local audit (cargo audit --file experiments/slint-preview/Cargo.lock --deny warnings) checked 562 dependencies, finding zero known vulnerabilities and four unmaintained warnings without patched updates (chrono, zbus_names, zvariant, zvariant_derive). It exited with code 1. ttf-parser no longer appeared in this audit. No warnings were suppressed.
- The regular local merge of #15 into #73 is at 75d0d7c2986f5d3e90d2eafe3bb5e08763241c26. #73 remains based on #15 and contains the 33 shared modules. Windows passed fmt and locked metadata on all three manifests, 280 core tests plus 2 headless, 280 core tests plus 9 Tauri and 42 Slint tests, Clippy -D warnings on all three, Tauri and Slint release builds, native window smoke testing, House Rules 11/11, the structural checker and git diff --check. The Bash/JQ source guard fixture did not run locally and requires Windows/Linux CI on the new head.
- F22.03 remains incomplete and integration unauthorised pending CI on the precise #73 head, a warning-free RustSec audit, formal review, application parity, accessibility and screen reader acceptance, Wayland coverage, a session connected to core, SQLite migration and recovery, installation, upgrade and rollback. #15 and #73 remain drafts. Tauri remains operational.

### Storage for this batch

Initially backend/target contained 12,316,037,243 bytes and C: had 104,345,120,768 bytes free. Afterwards backend/target contained 12,364,976,798 bytes, backend/core/target 786,846,013 bytes and experiments/slint-preview/target 4,975,070,577 bytes. C: had 99,079,688,192 bytes free. Other activity may have contributed to the observed change of −5,265,432,576 bytes. The targets were retained as active Slint chain caches. Three Tauri-generated JSON files were restored to HEAD after confirming the build had modified them. Existing Python caches were preserved and no global cleanup ran.
