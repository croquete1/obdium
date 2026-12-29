# Inspecting a reading and comparing ECUs in Slint

F07.03 · F08.01–02/05–06 · F22.06 · IN_PROGRESS

[#514](https://github.com/croquete1/obdium/issues/514) · [PR #529](https://github.com/croquete1/obdium/pull/529) · [2f7654b5](https://github.com/croquete1/obdium/commit/2f7654b592715e8bc95fa89397393cd90849cd34)

## Reproduce with the built-in example

1. Open the synthetic monitor, pause it and select **010D by ECU** in **Chart layout**. Compare 41 and 39 km/h at 42 s. At 12 s the second reading is missing. Both traces share a scale when their PID and unit match.
2. Select a position on the plot or use the cursor buttons. Expand a series and return to the grid. A position in a panel is an observation in read order. The time comparison uses the measurement instant. During playback, inspection holds the displayed frame even between clock updates.
3. Expand a histogram. Verify each interval, count and percentage. Missing observations break the line and stay out of statistics. A measured zero stays on the chart.
4. Save the current chart and compare the result with a full export. An isolated series uses the full height of the PNG. The ECU filter, page and selection determine the requested scope.

## Observed regressions

- `comparison_keeps_equal_speeds_level_and_uses_only_visible_peers` found equal speeds drawn at different heights. `chart_rulers_put_the_numeric_limits_on_the_actual_extrema` and `histogram_edges_do_not_collapse_to_identical_labels_for_close_readings` exposed misaligned endpoints and seven identically labelled edges. All three passed after the fixes.
- `expanded_playback_panel_uses_the_same_recorded_slots_and_never_resumes_on_close` reproduced a lost selection and a jump from 14 to 16 s. `the_expanded_panel_inspects_a_gap_and_a_real_zero_at_the_rendered_positions` dispatches pointer events to the component. `expanded_panel_and_distribution_export_only_the_requested_ecu` checks export scope.
- On Linux, the time unit wrapped onto its own line. Values, sources and intervals now divide space independently on each row. Antialiasing at a grid crossing also confused the capture check. `test_connected_playback_requires_a_cursor_across_the_antialiased_grid` accepts the exact grid blend and rejects the same fixture with a broken cursor. Height and single-column requirements are unchanged.

## Local verification

Code `2f7654b592715e8bc95fa89397393cd90849cd34`, Rust 1.100.0. Run Cargo commands in `experiments/slint-preview`, other commands from the root with each platform's binary.

- `cargo +1.100.0 fmt --all -- --check`
- `cargo clippy --locked --offline --all-targets -- -D warnings`
- `cargo clippy --locked --offline --all-targets --features test-support -- -D warnings`
- `cargo test --locked --offline --features test-support`
- `cargo build --locked --offline --release`
- `python -B -m unittest discover -s scripts/tests -p "test_slint*.py" -q`
- `python -B scripts/capture_slint_visual_evidence.py <binary> <empty-directory>`
- `python -B scripts/ci/slint_package.py`
- `git diff --check`

- Windows x64, 301 Rust tests, 159 Slint script tests, `--smoke-test`, UI Automation via `pwsh -NoProfile -File scripts/tests/slint_windows_choices.ps1 -Executable <binary>` and the portable package.
- Isolated Linux x64, 306 Rust tests, AT-SPI via `scripts/tests/slint_atspi_smoke.py`, X11, Wayland with Weston and a private DEB install, invalid update, upgrade, recovery and removal.
- 389 verified screenshots per platform including 136 monitor and 120 playback cases. The examples on the PR use synthetic data. Sizes range from 960 × 540 to 1440 × 880. Selected cases cover additional scale factors.

## Boundaries and rollback

This work continues [#528](https://github.com/croquete1/obdium/pull/528). The temporary combination with [#500](https://github.com/croquete1/obdium/pull/500) merges cleanly. Integration with the dependency update in [#518](https://github.com/croquete1/obdium/pull/518) still requires reconciling the lockfile inherited from [#512](https://github.com/croquete1/obdium/pull/512).

Transport, protocol, user files and read authorization are unchanged. Reverting the two functional commits restores the previous presentation. Independent review, CI, Windows installers, human accessibility evaluation and validation with physical equipment remain open.
