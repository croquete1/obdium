# AUTO-029 — Torque decoding in the shared core

[Português (Portugal)](2026-12-03-auto-029-native-torque.md)

## Scope and status

F22.03/F22.05 remain **IN_PROGRESS**. This branch carries existing AUTO-029 torque decoders into the shared Rust core during Slint extraction. It adds no UI dispatch, polling, automatic retries, commands, dependencies or transport changes. It computes no derived torque and claims no wheel torque measurement. Tauri remains the running application.

Branch `codex/slint-engine-torque-read` at code commit `1365b91136c3df2f3595b4041b8ae6426eff96d1` is in draft PR [#143](https://github.com/croquete1/obdium/pull/143) stacked on draft PR [#133](https://github.com/croquete1/obdium/pull/133) at exact base `e33eb55d4386abf57ce485c70feeb7e8f1809c67`. Implementation is limited to `backend/core/src/pid/engine.rs`.

## Decoder contract

- Mode 01 PIDs 61/62 require exactly `41 61/62 A`. The percentage is the signed arithmetic result `A - 125`, including zero and negative values.
- PID 63 requires exactly `41 63 A B`. Reference torque is the unsigned big-endian word in newton metres.
- PID 64 requires exactly `41 64 A B C D E`. Decode all five engine points in received order or reject them together.
- Typed helpers preserve missing response, invalid hex, unexpected service/PID and incorrect length errors. Existing `OBD` facade methods retain their return type and map invalid payloads to `Scalar::no_data()` for compatibility. The Slint service does not yet consume these helpers.

Synthetic examples come from the AUTO-029 discussion in [issue #33](https://github.com/croquete1/obdium/issues/33#issuecomment-7375039098). No current licensed SAE J1979-DA/ISO 15031-5 edition was available. Tests cover only documented byte arithmetic and rejection rules. Reserved values and universal vehicle support remain unverified. Never combine percentage and reference torque into Nm without checking applicability and correlation within the same ECU and session.

## Local verification

- `cargo test --manifest-path backend/core/Cargo.toml --locked pid::engine::torque_decoding_tests` passed 3 focused regressions.
- `cargo test --manifest-path backend/core/Cargo.toml --locked` passed 324 library and 2 headless tests.
- `cargo clippy --manifest-path backend/core/Cargo.toml --all-targets --locked -- -D warnings` passed with existing unused dependency warnings visible.
- `cargo fmt --manifest-path backend/Cargo.toml --all -- --check` passed.
- `python3 -m unittest discover -s scripts/tests -p 'test_*.py' -v` passed 13 tests. `python3 scripts/check_house_rules.py` and `git diff --check` passed.

Full Tauri package testing/build and Linux execution did not run locally on this branch. No adapter or physical vehicle was used. At HEAD `d8b99a6910c227f8f386e1d5eda75ff6cd3cb5f1`, hosted Rust/frontend CI [47088830232](https://github.com/croquete1/obdium/actions/runs/47088830232), Slint preview [47088700077](https://github.com/croquete1/obdium/actions/runs/47088700077), core probe [47088700106](https://github.com/croquete1/obdium/actions/runs/47088700106), Rust preflight [47088829835](https://github.com/croquete1/obdium/actions/runs/47088829835) and governance [47088700253](https://github.com/croquete1/obdium/actions/runs/47088700253) passed, including Linux and Windows where applicable. This documentation commit changes HEAD and requires fresh checks. Independent review remains pending. Base #133 also passed at HEAD `e33eb55d4386abf57ce485c70feeb7e8f1809c67` but this branch requires separate validation.

## Remaining work

Before exposing torque values, native service and UI still need explicit safe dispatch, ECU/session ownership, freshness checks, localised accessible presentation and regressions. Reference torque correlation remains unimplemented. Mode 02 remains blocked pending authorised specifications or verified fixtures. No cutover, Tauri removal, physical acceptance or migration completion.

## Replay on 24 December 2026

Validation for PIDs 61–64 starts before conversion. The single-response reader rejects mixed ECU fragments, length errors and mismatched identifiers. A refusal retains its source and NRC. The torque_replay regressions use synthetic data and exercise the next read. No new vehicle requests. The original scaling and compatibility limits still apply.
