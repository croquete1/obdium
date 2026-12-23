# Accessible Slint landmarks — started 2026-12-02, updated 2026-12-03

[Português (Portugal)](2026-12-02-slint-accessibility-landmarks.md)

- **Status** IN_PROGRESS (F22.06 candidate)
- **Claim** [issue #26](https://github.com/croquete1/obdium/issues/26#issuecomment-7360554043)
- **Branch** `codex/slint-accessibility-landmarks`
- **Draft PR** [#141](https://github.com/croquete1/obdium/pull/141)
- **Functional commit** `af21f1d8654374c7f8f9115f1b0005a072de882e`
- **Stacked base** PR #131, HEAD `e5b9c36ea24d518e5dae11b419f2ccf4ccc8dcfc`
- **Observed main** `b661da9930f1db7d139c3de1d0a53bee8aa0ff92`, ancestor of the base

## Change

The Slint workbench exposes named navigation and main content landmarks with stable IDs. Session status uses a `polite` live region. New names use the PT-PT catalogue with English fallback. Callbacks, session logic, transport, protocol, persistence, vehicle commands, dependencies and lockfile remain unchanged.

## Local Windows validation

- `cargo fmt --manifest-path experiments/slint-preview/Cargo.toml --all -- --check` passed.
- `cargo test --manifest-path experiments/slint-preview/Cargo.toml --locked` passed 75 tests.
- `cargo clippy --manifest-path experiments/slint-preview/Cargo.toml --all-targets --locked -- -D warnings` passed.
- `cargo run --manifest-path experiments/slint-preview/Cargo.toml --release --locked -- --smoke-test` passed startup, repetition, cancellation, restart, staleness and shutdown.
- `python3 -m unittest discover -s scripts/tests -p 'test_*.py' -v` passed 15 tests including landmark and live region regressions.
- `python3 scripts/check_house_rules.py` and `git diff --check` passed.
- Native inspection exposed `Navegação principal` (`navigation`), `Conteúdo principal` (`main`) and ID `native-session-status` in UIA. Tab/Enter opened Diagnostics while disconnected.

## Windows revalidation — 2026-12-03

- Rustfmt, 75 Slint tests, strict Clippy, 15 Python tests, House Rules, `git diff --check`, release build and `--smoke-test` passed on this tree.
- UIA confirmed PT-PT landmarks and session status. Tab reached navigation and Tab/Enter opened Diagnostics without an adapter.
- UIA alone cannot prove spoken announcements. Screen reader, Linux and hosted CI checks remain pending.

## Limitations and rollback

Windows inspection used neither Narrator nor another screen reader. Spoken announcements, Linux, hosted CI, independent review and full F22.06 acceptance remain unverified. No adapter connected or user data changed. Revert presentation, catalogue, regression and progress record changes to roll back. Tauri remains operational.

## Workbench synchronisation — 2026-12-03

Reconciled presentation with #131 `9446666c31c3fcc9acfef98ff4685f8bbc62cab6`, retaining collapsible navigation, focus, shortcuts, scales, captures and controls. Kept both localised landmarks, the `polite` live region and both original regressions. Adapted the toolbar separation test for multiline structure. Full-source JavaScript checks confirmed all three new IDs, live region, complete static key coverage and unchanged conditions and callbacks. Local Python and native compilation for this merge, exact CI, screen reader and new tree acceptance remain pending. No main merge.
