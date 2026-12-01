# Signed EVAP and narrowband oxygen readings — 2026-12-01

Part of #21 / #33, F03.08 and F05.01; AUTO-012. Baseline 4ba62051.
Sources: [J1979 PID listing](https://www.dashlogic.com/docs/technical/obdii_pids), [CSS Electronics PID table](https://www.csselectronics.com/pages/obd2-pid-table-on-board-diagnostics-j1979). Independent synthetic fixtures; no third-party code or vehicle data.

- Existing read_oxygen_sensor treated FF as a percentage, even though the narrowband sensor is not used for trim. Preserve valid voltage independently; require exact positive service, PID and data length. Do not apply this sentinel to unrelated PIDs.
- Existing evap_system_vapor_pressure treated the two-byte signed PID 32 as unsigned. Decode big-endian two's complement before scaling at 0.25 Pa/bit, then use the existing unit preferences.
- Seven new regression functions cover actual parser controls, zero, sign/limits, sentinel, malformed/truncated/excess input, wrong service/PID and all eight narrowband slots. No runtime dependencies, write commands, GUI or transport change.
- Candidate only: local Rust 1.100.0 and rustfmt unavailable; hosted format preflight, headless/desktop tests, Clippy, exact-head review and physical acceptance remain pending. No compiled RED/GREEN evidence yet. Checked payload validation does not establish session or ECU provenance; existing response parser and presentation limitations remain #21. Wideband PID 4F-dependent scaling, Mode 06, ISO-TP padding configuration, Mode 09 and reset/freshness work remain separate.
