# AUTO-032 — EGT decoder in the Slint core

[Português (Portugal)](2026-12-03-auto-032-slint-core.pt-PT.md)

2026-12-03. IN_PROGRESS (PR draft #150). F22.03/F22.05, #26/#33.

Branch `codex/slint-egt-core`; base PR #147 at
`90e7863a801407747ba13e4d1eedc512976df9bb`. Functional commit
`27d32e12742d814690bc8447ad2dff31d3574174`. Draft PR:
https://github.com/croquete1/obdium/pull/150.

Adds the public `exhaust_temperature` core module for a single collected Mode
01 PID 78 or 79 transaction. It reuses the bounded ISO-TP parser, preserves
each 11-bit/29-bit `CanId`, PID and nine raw data bytes, and reports supported
sensors as signed tenths Celsius. Exact service/PID/length checks distinguish
`NO DATA`, no frames, negative replies, malformed responses, unsupported PID,
reserved support bits and transport failures. A malformed ECU reply fails the
whole batch. No adapter command, UI dispatch, automatic acquisition or
transport change was added; the legacy no-data accessor remains untouched.

The source set recorded in [#33](https://github.com/croquete1/obdium/issues/33#issuecomment-7377529041)
contains public secondary profile references for PID 78/79, including
[PID 78](https://obd2pid.com/pids/01-78),
[PID 79](https://obd2pid.com/pids/01-79) and the
[preOBD PID reference](https://github.com/preobd/preOBD/blob/main/docs/reference/OBD2_PID_REFERENCE.md).
No source code or data table was imported. These references are not an
authorized SAE document or universal vehicle acceptance evidence; the decoder
is not activated in a vehicle-facing UI.

Windows local validation:
- `cargo test --manifest-path backend/core/Cargo.toml --locked`: 334 unit,
  1 public API integration and 2 headless tests passed.
- `cargo clippy --manifest-path backend/core/Cargo.toml --all-targets --locked -- -D warnings`: passed; existing unused-dependency warnings for `once_cell`, `regex` and `tokio` remain visible.
- `cargo fmt --manifest-path backend/core/Cargo.toml --all -- --check` and
  `cargo fmt --manifest-path backend/Cargo.toml --all -- --check`: passed.
- `git diff --cached --check`: passed.

Hosted checks, independent review, UI/session/capability integration,
screen-reader validation, physical adapter testing, data migration and final
cutover remain pending. Tauri stays operational. No merge or hardware test.
