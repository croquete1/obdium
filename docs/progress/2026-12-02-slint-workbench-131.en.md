# Native Slint workbench (#131) — 2026-12-02

[Português (Portugal)](2026-12-02-slint-workbench-131.md)

- **Status** IN_PROGRESS (F22.06 candidate)
- **Draft PR** [#131](https://github.com/croquete1/obdium/pull/131)
- **Claim** [issue #26](https://github.com/croquete1/obdium/issues/26#issuecomment-7344516825)
- **Stacked base** PR #128, HEAD `196f8d5d03c86ff8b6be8708e31338df1b0a512d`
- **Validated code commit** `541579b8a2a0048ae6a6d8e04e9a4264c230b3d9`
- **PR push** Fast-forward to remote branch `feat/slint-professional-workbench` with confirmed base `196f8d5d03c86ff8b6be8708e31338df1b0a512d`.
- **Observed main** `b661da9930f1db7d139c3de1d0a53bee8aa0ff92`, ancestor of the stack.

## Change

PR #131 organises native Slint presentation into six pages, keeping a collapsible connection panel and visible session status and safety controls. Synchronisation removes duplicate `min-width` and `max-width` in the connection panel while retaining dynamic width. The Slint compiler rejected the combination with `width`. The translation checker now guards this layout rule too.

## Windows verification

Ran on the candidate worktree at the code commit above.

- `cargo test --manifest-path backend/Cargo.toml --locked` passed 301 core + 9 bridge tests.
- `cargo test --manifest-path experiments/slint-preview/Cargo.toml --locked` passed 75 tests.
- Strict backend and preview Clippy passed.
- Backend and preview Rustfmt `--check` passed.
- `python3 -m unittest discover -s scripts/tests -p 'test_*.py' -v` passed 13 tests.
- `python3 scripts/check_house_rules.py` and `git diff --check` passed.
- `cargo run --manifest-path experiments/slint-preview/Cargo.toml --release --locked -- --smoke-test` passed disconnection, read guards, startup, repetition, cancellation, restart, stale data and shutdown.

## Linux verification

Used PR #127 Docker tooling, checkout `codex/docker-linux-dev-env` at HEAD `94e166285f495c9251e98a59ed7eca2fb73862c5`.

`.\scripts\docker\validate-linux.ps1 -WorkspacePath C:\Users\andre\Documents\GitHub\obdium-slnt-workbench-sync2`

The filtered snapshot contained 195 files with 3 exclusions and was mounted read-only. Offline validation confirmed an unchanged host worktree. Backend passed 302 core + 9 bridge tests and preview passed 75 tests. Clippy, Rustfmt, release builds, dependency boundaries, X11/Xvfb smoke and 13 Python tests/House Rules passed. `experiments/core-probe` was `SKIP` because this stack lacks the manifest. Xvfb reported a missing session D-Bus but native smoke succeeded.

## Windows window inspection

Used a temporary `APPDATA` directory and removed the generated preference file. The session stayed disconnected. Native captures at 1440×880 and 1120×600 showed navigation, connection panel, disabled controls and safety bar. Tab showed visible focus. Switching from English to Portuguese (Portugal) updated labels and messages. No port listing, demo/replay, file import or vehicle commands.

Screen readers, theme variants, import/restore selection, DPI, Wayland and real data flows remain unverified. Accessibility inspection is partial.

## Outstanding work

- `gh pr checks 131 --repo croquete1/obdium` reports no branch checks. Keep the PR in draft without claiming hosted CI success.
- Obtain independent review of functional changes.
- Continue diagnostic parity and existing data migration including SQLite/VIN history and custom PIDs.
- Validate keyboard/screen reader, installed resources, clean install, upgrade and rollback on Windows and Linux.
- Retain operational Tauri until F22.05–F22.09 criteria are met. No physical tests, cutover or legacy removal.
