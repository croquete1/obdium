# #514 · Reading Slint plots with the navigation from #498

F07.03 and F08 · In progress in #531. Live and playback plots share symbols for the cursor, last valid reading and gaps. Ordered plots pin the slot number to the axis. ECU comparisons pin the observation time in seconds. Only tick labels overlapping the pin yield space.

Hollow circles mark actual samples on sparse plots. The marker model is capped at 60 slots and circles require at least 14 px between positions. Dense histories retain the path, cursor and breaks. A gap keeps its position without receiving a value.

## Reproduced regressions

- At 960 × 540 the playback clock and session controls clipped the legend. The readings pane adapts spacing to its remaining height, preserving timing, all four sources and cancellation. The snapshot tests in `panel_guide.rs` failed before the correction.
- At 1440 × 880 the wider menu from #530 and the open readings pane crowded out the second column. The grid uses available width and reserves space for a two-line title before growing plots.
- Selected navigation used the same ink as histogram bounds. Validation looks for both bounds in the table column, retaining negative controls for missing edges and wrapped numbers.

## Verification

Run the following from the branch root using Rust 1.100.0. Fixtures are synthetic. Revert this batch in #531 to restore the previous presentation. No data migration, transport changes or new vehicle commands.

```powershell
$m = "experiments/slint-preview/Cargo.toml"
cargo fmt --manifest-path $m --all -- --check
cargo clippy --manifest-path $m --locked --all-targets --features test-support -- -D warnings
cargo test --manifest-path $m --locked --features test-support
cargo build --manifest-path $m --locked --features test-support
python -m unittest discover -s scripts/tests -p "test_slint*.py"
python scripts/capture_slint_visual_evidence.py experiments/slint-preview/target/debug/obdium-slint-preview.exe new-visual-output
python scripts/check_house_rules.py
git diff --check
```

Local Windows, Rust 1.100.0, development profile without debug symbols, offline Cargo. Formatting, Clippy, 335 test-support tests, 177 Slint script tests, the build, 549 captures and structural checks passed. A temporary composition with #530 at 121be154 passed 179 Slint script tests and 793 captures across both themes and languages. The matrix ran in four groups using the same validators. Automated checks do not establish human review of every image. Linux, distribution, CI and independent review remain pending for this revision.
