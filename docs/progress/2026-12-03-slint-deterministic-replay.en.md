# Deterministic chronological replay — F22.04 (03/12/2026)

[Português (Portugal)](2026-12-03-slint-deterministic-replay.md)

## 2026-12-24 · F22.04 / F08 · #133

Per-request replay retains the original entry number and each CAN reply. Measurements, negative replies, empty records and explicit no-data observations remain distinct. A single headerless payload has an unknown source. MAP and MAF retain their bytes without inferring a scale. A torn final entry still triggers the existing warning.

An invalid response consumes only its own entry. The next matching read remains available. The single-response compatibility path rejects multi-source transactions. Slint adopts the full list in #154. There is no global timeline, device access or recording mutation.

- **Status** IN_PROGRESS (draft PR [#133](https://github.com/croquete1/obdium/pull/133))
- **Branch** codex/slint-deterministic-replay
- **Base** c26724803bc8d517cc03ed9ac46956fe0597eac2. Observed origin/main at b661da9930f1db7d139c3de1d0a53bee8aa0ff92, ancestor of the stack.
- **Claim** [issue #26](https://github.com/croquete1/obdium/issues/26#issuecomment-7362478700), deterministic replay subtask.
- **Publication** Code commit `b1c45092dcb82300a2e6fe4eb332e014e262cb6e` pushed normally to the dedicated branch and draft PR #133 stacked on #122. No merge.

## Change

`get_recorded_response` randomly selected responses to repeated requests. `replay_requests_per_request_in_recorded_order` adds opt-in recorded order per payload/type with independent cursors. This represents neither global chronology nor vehicle time. `replay_requests` and “DEMO MODE” retain random selection. The bounded format (16 MiB) and `rand` dependency remain.

## Fixes following review of 345f496

At code commit `c2dddeed48accd1fce644c99616bdc937d41f669` the core reads and validates a snapshot of at most 16 MiB once per replay generation. Replacing the file leaves the loaded sequence intact. Enabling or disabling replay or reconnecting resets the snapshot. A per-request index reduces unrelated entry scans. No benchmark or timing claim.

Reading distinguishes I/O, invalid JSON, invalid schema, unrecorded payload, incompatible type, sequence exhaustion and a genuine `NO DATA` reply. Legacy entries without `request_type` use the validated request type to select the PID parser. Explicit incompatible types remain rejected. Recording is forbidden during replay including DEMO to protect the active record. Ported legacy AUTO-023 decoding to the native core in coordination with main-side fix [#138](https://github.com/croquete1/obdium/pull/138), leaving that branch untouched and avoiding duplication in the Tauri backend.

Twenty-one synthetic regressions cover snapshot/replacement, interleaved requests, distinct end/type/payload outcomes, `NO DATA`, file and JSON errors, legacy PID via `OBD::rpm()` (1726 rpm), recording state and DEMO mode. No vehicle data or physical commands.

## Local verification — code commit `c2dddeed48accd1fce644c99616bdc937d41f669`

- `cargo test --manifest-path backend/core/Cargo.toml --locked` passed 321 library + 2 headless tests.
- `cargo test --manifest-path experiments/slint-preview/Cargo.toml --locked` passed 76 tests.
- `cargo clippy --manifest-path backend/core/Cargo.toml --all-targets --locked -- -D warnings` passed with existing unused dependency warnings (`once_cell`, `regex`, `tokio`) visible.
- `cargo fmt --manifest-path backend/Cargo.toml --all -- --check` and `git diff --check` passed.
- `cargo test --manifest-path backend/Cargo.toml --locked` was not repeated. C: had 1.88 GiB free and the previous Tauri rebuild in this worktree failed with error 112. The full check awaits hosted CI on the final HEAD.
- Hosted CI on this new HEAD and independent reassessment remain pending. PR #133 remains a draft. We left previous review comments unresolved.

## Windows verification — initial candidate

- cargo test --manifest-path backend/core/Cargo.toml --locked — 309 library + 2 headless tests passed.
- cargo test --manifest-path backend/Cargo.toml --locked — 309 core + 9 bridge tests passed.
- cargo test --manifest-path experiments/slint-preview/Cargo.toml --offline — 76 tests passed. Updated the preview lockfile to reflect the removed dependency.
- Strict backend and preview Clippy (--all-targets --locked -- -D warnings) passed.
- Backend and preview Rustfmt --check passed.
- python -m unittest discover -s scripts/tests -p 'test_*.py' -v — 13 tests, House Rules and git diff --check passed before this note.
- cargo build --manifest-path backend/Cargo.toml --release --locked passed after cleaning only this worktree's three target directories. The first build ran out of disk space.

## Linux verification — previous attempt

Ran scripts/docker/validate-linux.ps1 from tooling worktree codex/docker-linux-dev-env (HEAD f27cf66cc7f15d3c55c7ee283a4e2be53bc6f9fb) against this worktree. The filtered snapshot contained 200 files with a read-only bind mount and offline validation. Backend Clippy and 310 core + 9 bridge tests passed. SIGBUS interrupted the release build. Docker Desktop stopped starting, preventing Slint preview, dependency boundary and Xvfb smoke checks. C: was full at the time. The daemon remained unavailable after freeing 6.47 GiB from this worktree's targets. Full Linux acceptance remains open.

## Additional verification — candidate before DEMO separation

Windows — `cargo test --manifest-path backend/Cargo.toml --locked` passed 309 core + 9 bridge tests and preview passed 76 tests. Strict backend Clippy passed. Preview Clippy encountered `LNK1318` twice while linking the Slint build script PDB. With no `mspdbsrv.exe` process active, `cargo clean --manifest-path experiments/slint-preview/Cargo.toml -p obdium-slint-preview` removed only package artefacts and serial Clippy passed. Rustfmt on both manifests, 13 Python tests, House Rules and `git diff --check` passed.

Linux — `scripts/docker/validate-linux.ps1 -WorkspacePath C:\Users\andre\Documents\GitHub\obdium-slnt-replay` using #127 tooling at `06cbd743d62689b7368ddfa36fd8293644cfc79f`. The snapshot included 201 files and excluded 3 entries with SHA-256 `4f3fa5782acae8772bc7395ab0950699df5b4fba46365452a5fc589397f5c1cf`. Clippy, 310 core + 9 bridge tests, 76 Slint tests, release build, dependency boundaries, X11/Xvfb smoke and 13 Python tests/House Rules passed inside the container. `experiments/core-probe/Cargo.toml` was absent and marked `SKIP`. Incremental dep-graph and D-Bus warnings left internal commands successful. The wrapper exited 1 when Docker Desktop failed to wait for the container. `containerd` could not write `meta.db` on the read-only filesystem. Overall Linux status is **NOT PASS**. These results exclude the final opt-in version. Subsequent manual verification confirmed HEAD, Git status and fingerprint matched pre-Docker values.

## Final verification — opt-in chronological API

Windows after retaining random DEMO mode — `cargo test --manifest-path backend/core/Cargo.toml --locked` passed 311 library + 2 headless tests and `cargo test --manifest-path experiments/slint-preview/Cargo.toml --locked` passed 76 tests. Strict core and preview Clippy, Rustfmt on both manifests, 13 Python tests, House Rules and `git diff --check` passed. Core Clippy kept existing unused dependency warnings (`once_cell`, `regex`, `tokio`) visible.

`cargo test --manifest-path backend/Cargo.toml --locked` did not finish locally on this version. C: ran out of space rebuilding Tauri (`error 112`, no space). Cleaning only this worktree's targets freed 5.6 GiB. The core/preview tests and Clippy above passed afterwards. The Windows/Linux matrix passed for functional commit `b1c45092dcb82300a2e6fe4eb332e014e262cb6e` as recorded below. This documentation commit requires fresh checks.

## Hosted verification — code commit

At exact functional SHA `b1c45092dcb82300a2e6fe4eb332e014e262cb6e` all PR workflows passed, including Windows/Linux and frontend CI [47071522604](https://github.com/croquete1/obdium/actions/runs/47071522604), Slint preview formatting and Windows/Linux builds [47071522595](https://github.com/croquete1/obdium/actions/runs/47071522595), core probe formatting and Windows/Linux builds [47071522672](https://github.com/croquete1/obdium/actions/runs/47071522672), Rust preflight [47071522708](https://github.com/croquete1/obdium/actions/runs/47071522708) and House Rules [47071522837](https://github.com/croquete1/obdium/actions/runs/47071522837). The documentation commit recording these results needs its own checks. Keep the draft pending HEAD validation and independent review.

## Limits

Opt-in per-request replay omits global chronology. Seed and virtual clock remain unavailable so BUG-020 is partial. Replay still lacks Slint UI integration. F22.04/F22.05 remain incomplete. Stale callbacks require separate coverage and parity/cutover criteria remain unchanged. Hosted checks on final HEAD and independent reassessment remain pending. Tauri stays operational. Mode 02 awaits authorised SAE/ISO fixtures.
