# F22.08 — Linux validation with Docker

[Português (Portugal)](2026-12-02-linux-docker-validation.md)

2 December 2026 · IN_PROGRESS · Partial evidence.

## Scope

Ubuntu 24.04 and Rust 1.100.0 validate Cargo manifests from Windows worktrees. PowerShell mounts only a temporary filtered snapshot read-only. Only the Dockerfile and entrypoint reach the build context. Cargo first fetches locked dependencies. Compilation, tests and smoke run offline. The validator covers the backend, core probe, Slint preview, source and dependency boundaries and House Rules when present.

## Evidence

- [Draft #127](https://github.com/croquete1/obdium/pull/127) introduced this tooling in 7c2db1c268f1ec1e9a6cdc720051656dc0d71790 on main b661da9930f1db7d139c3de1d0a53bee8aa0ff92. Docker Desktop in Linux mode left the source worktree unchanged on codex/docker-linux-dev-env.
- Slint #120 at f880c863f55fa246f81d4b8e933244b234e48d58 passed locked metadata, Rustfmt, Clippy, tests and release builds for backend and preview. Totals were 277 backend library, 9 bridge, 62 Slint and 10 House Rules tests. Dependency and canonical source checks passed. The X11/Xvfb smoke exercised disconnected guards, repetition, cancellation, restart, stale data and shutdown.
- On the tooling branch synchronised with b661da99, backend, core probe, manifest, source and House Rules checks passed locally. The filtered snapshot rerun passed the PowerShell fixture and confirmed unchanged Git status. Totals were 166 backend, 7 bridge, 166 core probe, 2 headless and 11 House Rules tests. The #120 rerun confirmed the counts above, boundary checks and X11/Xvfb smoke.

## Limits

Local Linux X11/Xvfb evidence does not establish hosted CI, functional parity, Wayland, accessibility, human interaction, installation, upgrade, rollback, macOS, physical adapter support or comprehensive dependency security and licensing. Xvfb reported missing D-Bus settings but the smoke succeeded. The core probe reported unused once_cell, regex, tokio and xz2 dependencies. The warnings remain visible. Tauri stays operational while Slint remains a draft. [#26](https://github.com/croquete1/obdium/issues/26), F22.08 and cutover remain open.

## Native cache follow-up

Reusing a volume across branches exposed stale native outputs on #122 at 2ff549ee61ea2bbdc40234729ae734a4620c327d. Commit 47e7c54cbe09f9a128dbff56cdfa1ddd32ff3f00 cleans debug and release outputs of obdium-core-probe before Slint validation. The registry and Git caches remain. Cleanup removed 891 debug files (261.0 MiB) and 20 release files (32.3 MiB).

The local rerun with locked fetch and offline validation passed 305 backend, 9 bridge, 76 Slint and 13 House Rules tests, the structural checker, Rustfmt, strict Clippy, release builds, boundaries and X11/Xvfb smoke. The missing D-Bus session warning remained. The absent experiments/core-probe manifest was skipped. The read-only snapshot included 196 files and excluded 3 entries. Git status stayed unchanged. No timing comparison was made. Hosted checks, installation, upgrade, Wayland, accessibility, rollback and cutover remained pending.

## Maintenance follow-up

Main 4489f69c9051211abc8ff0541d4acbbe14d1cdc3 added dev-maintenance to House Rules. Offline validation runs equivalent discovery, rejects an incomplete suite without test_maintenance.py and reports SKIP on old branches without the directory. Five fake Cargo cases cover success, failure, incomplete and missing suites, and fetch isolation. No host cleanup, dependency, volume or network change. Docker, PowerShell and hosted checks were pending at the time.
