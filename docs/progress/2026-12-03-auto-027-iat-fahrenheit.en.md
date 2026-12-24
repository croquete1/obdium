# AUTO-027 — Fahrenheit preference in the Slint IAT row

[Português (Portugal)](2026-12-03-auto-027-iat-fahrenheit.md)

## Scope and status

F22.05 remains **IN_PROGRESS**. Draft PR [#146](https://github.com/croquete1/obdium/pull/146), code `d4adddd613a34cbd3275b1989a831f54f1f5376d`, is stacked on #143 at exact HEAD `661b7d12a90de1a3baea60d7e81c6a683b0edbe1`. Claim [#26](https://github.com/croquete1/obdium/issues/26#issuecomment-7376483713). Work is limited to `experiments/slint-preview/src/diagnostic_view.rs`.

## Defect and fix

`preferred_live_unit` applied the Fahrenheit preference to `CoolantTemperature` but always returned canonical Celsius for `IntakeAirTemperature`. Conversion by `Scalar::new` produced the correct Fahrenheit value, which the row rejected because it expected Celsius. The chart already showed Fahrenheit.

Coolant and IAT now use the temperature preference. Regressions confirm 20 °C → 68 °F and 0 °C → 32 °F in the row without changing canonical Celsius samples. The chart keeps Celsius history and shows limits and latest value in Fahrenheit. Missing ECU response remains visible. IAT input already labelled Fahrenheit is still rejected for incorrect canonical unit.

No change to the miles factor, other conversions, PIDs, commands, queries, transport or hardware. Conversion factor fixes remain separate.

## Local verification

- RED before the change — `diagnostic_view::tests::intake_air_temperature_honors_fahrenheit_rows_and_chart` failed with `InvalidMeasurement` instead of `Value` for 20 °C with Fahrenheit selected.
- GREEN — `cargo test --manifest-path experiments/slint-preview/Cargo.toml --locked` passed 77 tests.
- `cargo clippy --manifest-path experiments/slint-preview/Cargo.toml --all-targets --locked -- -D warnings` passed.
- `cargo fmt --manifest-path experiments/slint-preview/Cargo.toml --all -- --check` and `git diff --check` passed.

The first full build in this worktree ran out of disk space (`error 112`) before tests, leaving zero free space. Only that build's partial target (1.7 GiB) was cleaned. The RED regression and subsequent GREEN tests reused another worktree's Slint cache. Code and tests were compiled from AUTO-027.

At code commit `d4adddd`, frontend, format, governance and preflight passed. Rust CI and Slint preview on Windows/Linux were pending at first inspection. This documentation commit changes the PR HEAD and requires fresh checks. Independent review remains pending. No physical or hardware testing.

## Remaining work

This fixes only IAT/coolant row parity with temperature preferences. Remaining data and preference migration, screen reader, native parity, installation/upgrade/rollback and overall Slint acceptance remain open. Tauri stays operational without cutover.

## Additional verification on 24 December 2026

The Windows release window smoke test checked intake air temperature in replay and freeze frames. Switching from −1 °C displayed 30.2 °F in English and 30,2 °F in Portuguese. Restoring Celsius retained the original value. Synthetic inputs only, without a vehicle connection.
