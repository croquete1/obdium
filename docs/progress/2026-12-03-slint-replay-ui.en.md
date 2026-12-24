# Offline replay in the Slint UI — F22.05 (03/12/2026)

[Português (Portugal)](2026-12-03-slint-replay-ui.md)

- **Status** IN_PROGRESS (draft PR #154).
- **Claim** [issue #26](https://github.com/croquete1/obdium/issues/26#issuecomment-7379658749).
- **Branch** `codex/slint-replay-ui`.
- **Base** PR #133, branch `codex/slint-deterministic-replay`, HEAD `e33eb55d4386abf57ce485c70feeb7e8f1809c67`. `origin/main` checked at `b661da9930f1db7d139c3de1d0a53bee8aa0ff92` is an ancestor of the stack.
- **Code commit** `28a940c184fd80d5983d34c73d6f7443980b0b77`.
- **PR** [#154](https://github.com/croquete1/obdium/pull/154), draft on a dedicated branch stacked on #133 with CI pending.
- **Scope** Offline per-request replay in the Slint recordings page with Tauri UI unchanged.

## Implementation

The core exposes `OBD::start_ordered_replay_from` to read a user-selected regular file through the existing parser limited to 16 MiB and 100,000 entries. The operation rejects active physical sessions, DEMO, recording or replay, opens no transport and leaves recordings intact. `OBD::next_ordered_live_response` serves only existing typed `LivePid` with independent per-PID cursors.

The Slint page offers six existing PIDs with known scales. A local worker has capacity-one channels and at most one pending read. It shows only plain hex responses limited to 512 bytes or `NO DATA`, with generic errors. Text explains independent PID ordering without global chronology. Removing the old preview parser eliminates duplicate reading and parsing. Malformed non-ASCII responses that could collapse below two bytes now return an invalid-response error covered by replay regression.

No new vehicle requests, raw commands, transport dispatch, automatic polling, write service, dependencies or lockfile changes. No vehicle fixtures.

## Local verification — Windows

- `cargo test --manifest-path backend/core/Cargo.toml --locked` passed 327 library and 2 headless tests.
- `cargo test --manifest-path experiments/slint-preview/Cargo.toml --locked` passed 70 tests.
- Strict Clippy (`--all-targets --locked -- -D warnings`) passed on core and preview. Existing unused dependency warnings for `once_cell`, `regex` and `tokio` remained visible in core.
- Rustfmt `--check` passed for `backend/Cargo.toml` and `experiments/slint-preview/Cargo.toml`.
- `python -m unittest discover -s scripts/tests -p 'test_*.py' -v` passed 13 tests and `python scripts/check_house_rules.py` passed.
- `git diff --check` passed. Git warned of LF to CRLF conversion on Windows checkout.

## Hosted CI — functional revision

All PR #154 checks passed at exact functional HEAD `0199d6858edf22b0036d2be3d1c487f21b1548f5`.

- [Headless core probe, run 47123647508](https://github.com/croquete1/obdium/actions/runs/47123647508) covered formatting, Linux and Windows.
- [CI, run 47123647512](https://github.com/croquete1/obdium/actions/runs/47123647512) covered formatting, JavaScript syntax and Linux/Windows Rust.
- [Slint preview, run 47123647525](https://github.com/croquete1/obdium/actions/runs/47123647525) covered formatting, Linux and Windows including Linux X11 window smoke.
- [Rust format preflight, run 47123647531](https://github.com/croquete1/obdium/actions/runs/47123647531) and [House Rules, run 47123647819](https://github.com/croquete1/obdium/actions/runs/47123647819).

The first run at HEAD `fd98c788837352d9000f765881558f10dfcf4c46` ([run 47120652442](https://github.com/croquete1/obdium/actions/runs/47120652442)) failed X11 smoke because the English expectation still described the old summary UI without replay. Commit `0199d68` updated smoke for replay states and relocalises the displayed PID on language change. The next run passed on Linux and Windows.

## Outstanding work and limits

PR #154 remains a draft awaiting independent review. No visual/manual smoke, keyboard or accessibility tree inspection, screen reader validation or local Linux run. Hosted Linux and Windows CI passed. Overall parity, data migration, installation/rollback and final F22 acceptance still require evidence.

Per-PID replay has no global chronology, virtual timestamp or seed. BUG-020 and F22.04/F22.05 remain partial. Mode 02 awaits authorised SAE/ISO fixtures. No adapter connected or vehicle used. Tauri stays operational without cutover or legacy removal.

## Update on 24 December 2026

PR #154 uses the typed reads from #133 to show the file position, CAN source, value and bytes for each reply. A negative response retains its NRC. The view distinguishes empty entries from NO DATA and labels missing sources. Changing units or language does not reread the file. Selection remains limited to six PIDs with known scales. Windows smoke coverage includes switching languages with two ECUs and clearing results when closing a recording. Physical validation remains pending.
