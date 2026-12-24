# AUTO-031 — Native fuel decoder carry-forward

[Português (Portugal)](2026-12-03-auto-031-native-fuel.pt-PT.md)

2026-12-03. IN_PROGRESS (PR draft #147). F22.03/F22.05, #26/#33.
Branch `codex/slint-fuel-integrity`; base #143 HEAD
`661b7d12a90de1a3baea60d7e81c6a683b0edbe1`.
Functional commit `81ff40ecd082dfb0c469bfef17037df735409abb`.
Draft PR: https://github.com/croquete1/obdium/pull/147. It was opened at
`20af87750818f792c99ae6dd687296e807e4b5a9`; the documentation-only link
update passed hosted validation on exact HEAD
`2d6ed52ed2574e49d19d0e1aeb7da1d2ac514933`.

Carries the bounded decoding contract from legacy candidate #145 into
`backend/core/src/pid/fuel.rs`: PIDs 06–09 accept the historical one- or
two-data-byte layouts, validate every byte, and expose only the primary
trim without inferring bank 3/4. PIDs 51, 52, 5D, 2E and A2 now have public
typed core decoders with exact positive response, PID and payload length
checks. PID 52 is named alcohol content; PID 5D is injection start relative
to TDC; PID 2E is commanded purge; PID A2 is per-cylinder mass per stroke.
Legacy OBD methods preserve their request and API; malformed or unavailable
payloads map to `NoData` at that compatibility boundary. Unknown fuel codes
remain distinct from malformed replies. No new dispatch, polling, dependency,
bank inference or UI activation.

Six regression tests cover supported trim layouts and banks, signed trim
endpoints including `FF`, malformed optional bytes, unknown/unavailable fuel
type, alcohol/purge endpoints, injection timing signs, cylinder mass
resolution, wrong headers and exact-length failures. The source set recorded
for AUTO-031 is secondary/historical profile evidence; this change does not
claim universal normative or vehicle acceptance.

Windows local validation on this branch:
- `cargo test --manifest-path backend/core/Cargo.toml --locked`: 330 unit and
  2 headless tests passed.
- `cargo clippy --manifest-path backend/core/Cargo.toml --all-targets --locked -- -D warnings`: passed; existing unused-dependency warnings for `once_cell`, `regex` and `tokio` remain visible.
- `cargo fmt --manifest-path backend/core/Cargo.toml --all -- --check`: passed.
- `git diff --check`: passed.
- `python -B -m unittest discover -s scripts/tests -p 'test_*.py' -v`: 13 passed; `python -B scripts/check_house_rules.py`: passed.

Hosted checks passed on exact HEAD `2d6ed52ed2574e49d19d0e1aeb7da1d2ac514933`:
CI `47099317501` (Rust Windows/Linux and frontend), Slint preview `47099317180`
(Windows/Linux), headless core probe `47099317435` (Windows/Linux), Rust format
preflight `47099317579`, and House Rules `47099317346`. Independent review,
Slint UI dispatch, screen-reader validation, physical adapter testing, data
migration and final cutover remain pending. Tauri stays operational. No merge
or hardware test.

## Replay on 24 December 2026

The nine fuel PIDs in this slice now require one source during replay. Fuel trims accept one or two data bytes. Other fields keep their decoder lengths. Both replay tests failed before the change and passed afterwards. The optional second byte is not attributed to another bank. Vehicle requests remain unchanged.
