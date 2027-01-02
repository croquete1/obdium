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

## Comparison inspection · #514 · #531

Select a legend row to isolate one ECU. The sidebar reports window statistics and both axes mark the observed point. Switching series resets the cursor because available instants can change. Dragging or pressing arrows visits distinct times, including gaps, without moving the playback clock. Home and End reach the endpoints. The difference plot shares these actions and keeps focus inside its frame.

Legend selection and keyboard stepping failed before the change. The local composition with #530 passed 352 Rust tests and Windows UI Automation. The dragging_the_recorded_cursor_keeps_the_playhead_paused regression verifies that playback stays paused at 42 s. Linux, CI and independent review remain pending.

## Extremes and distribution · #514 · #531

On an isolated curve under inspection, shortcuts use unrounded values and the distinct time index. Ties prefer the latest instant. An ambiguous observation at that time disables the jump. Flat signals do not expose two identical destinations. The isolated_recording_jumps_to_the_extreme_values_without_seeking test exercises both buttons and playback position.

On expanded histograms with enough height, ticks below the bars show observed values. Equal observations coincide. Bars count repetitions, table shares use valid samples and the interval position starts with the latest reading. The histogram_visits_count_only_observations_in_the_selected_bin regression covers gaps and ties.

Synchronising with main at 757f6fd9 retained powerfmt for time and dropped unused ppv-lite86. Cargo verified offline resolution with --locked. The Windows composition with #530 passed 356 Rust tests. PR integration, Linux and independent review remain pending.

## Trend reference · #514 · #531

Select a valid point on a manual or recorded trend and use Pin A or the A key. Drag or use arrows to compare another reading. A square marks the reference and a circle marks the current point. The caption shows both positions and values. Horizontal spacing represents response order. Missing readings leave gaps in the curve. Each recorded ECU computes its own difference before rounding. Switching manual source, closing the cursor or replacing data clears the reference.

dragging_the_recorded_curve_visits_a_gap_and_a_real_zero failed before the change and passed afterwards. Tests cover zero, missing responses, source changes and two values that round to the same display text. The recorded-chart-reference capture checks the second position against the fifth. A dotted guide keeps the grid legible when the reading falls near a horizontal rule. Local Windows validation without a vehicle. Linux and independent review remain pending.

## Interval inspection · #514 · #531

On manual and recorded traces, pin A and move the cursor in either direction. The selected range includes both positions. The arithmetic mean uses that ECU’s observed samples, including zero, without interpolation or time weighting. Ties use the first occurrence in response order. The summary retains the positions of both extremes when there is too little space for labels beside the markers. Page Up and Page Down visit gaps without issuing requests.

The interval_follows_the_cursor_in_both_directions_and_keeps_real_zero regression uses 0, 42, gap, 31 and 50 km/h, averaging 30.75 km/h. Reference captures also require the interior minimum at response four between A at response two and the cursor at response five. The negative control failed without the marker check. Local synthetic Windows evidence only. Linux and independent review remain pending.

### 30 December · ECU differences · #514 / #531

Closely overlapping lines obscured the largest deviation. For the same PID and unit, signed bars, equality rings and missing-pair crosses distinguish three cases. Peak selects the earliest nonzero absolute maximum before rounding. Page Up and Page Down visit unequal valid pairs. Playback stays in place.

Windows UI Automation confirmed selection at 4 s without seeking the recording. The test_recorded_peak_marks_the_first_tie_at_four_seconds_instead_of_the_cursor regression checks the dashed guide separately from the cursor at 12 s. All 453 Linux script tests passed. F08/F22 remains in progress pending Linux GUI checks and independent review.

### 30 December · Histogram percentiles · #514 / #531

Binned counts did not identify the observation at each percentile. In an expanded histogram with at least four samples, P25, P50 and P75 select actual readings. The box spans P25 to P75 on the bar axis. The central line marks P50. When vertical space is limited the controls remain available even if the box cannot fit.

Only valid samples in the window are sorted. The one-based rank is the ceiling of n × p. Ties select the newest observation of the same value. The observed_percentiles_skip_gaps_keep_the_newest_tie_and_reject_other_offsets regression covers ties, gaps, constant values and invalid targets. Windows automation checks P50 at 18 s with playback still paused at 28 s. F08/F22 remains in progress pending Linux GUI checks and independent review.

### 30 December · Changes between replies · #514 / #531

Series extrema did not locate the largest step between consecutive measurements. With the cursor active and no reference, ↑ and ↓ select the endpoints of the largest rise or drop in each manual or recorded series. First ties win. No interpolation or rates are inferred. Clear A to choose another segment. The structural check failed when the overlay was added and now distinguishes the bounded highlight from both full paths. The largest_steps_pin_only_consecutive_observations_and_keep_existing_references test checks both directions and reference retention. F08/F22 remains in progress.

### 30 December · Window mean · #514 / #531

The vertical midpoint does not necessarily represent the sample mean. An expanded panel now draws a dashed guide at the arithmetic mean of observed values. Above, equal and below counts exclude gaps. Largest Δ selects the largest absolute deviation and shows its signed difference. Ties prefer the newest reading. Constant traces omit the guide and jump button.

The panel_deviation_selects_an_observation_without_seeking_the_file test selects the reading at 0 s with playback still at 14 s. The panel_deviation_uses_observed_values_and_can_select_the_newest_extreme test checks projected height, selection at the newest slot and rejection of invalid targets. F08/F22 remains in progress.

### 30 December · Runs by ECU · #514 / #531

Counts above and below the mean did not show whether readings were consecutive. Expanded panels highlight the longest runs and label the start and end positions. Selecting a run moves the cursor to its first observation. Comparisons precede rounding. Gaps and readings equal to the mean break a run. Ties favour the newest run. Width represents observations without inferring elapsed time.

The panel_runs_stop_at_equal_values_and_gaps_and_prefer_recent_ties regression checks selection and rejects offsets other than the start of a run. F08/F22 remains in progress.

### F08/F22 · #514 · #531 · IN_PROGRESS

The expanded panel uses an accessible draggable cursor with visible focus. Arrows step through observations, Home and End select the endpoints, PgUp and PgDn seek gaps and Esc leaves inspection without resuming acquisition. The newest slot can be inspected explicitly.

the_expanded_panel_inspects_a_gap_and_a_real_zero_at_the_rendered_positions covers pointer and keyboard input and verifies no adapter requests. Local checks passed 373 Windows Rust tests combined with #530 and 453 Linux script tests on this branch. Linux GUI validation remains open.

### Selection mean and extrema · F08/F22 · #514 · #531 · IN_PROGRESS

Manual and recorded trends show the selection mean between A and the cursor and the distribution below, at and above it. Calculations use unrounded observations. Gaps interrupt the curve and do not enter the mean. Shift+↑ and Shift+↓ move to the maximum and minimum within the selection. Buttons identify their positions.

The previous capture failed the 41 km/h guide check between positions 2 and 5. The compact layout passed the 805 capture matrix. largest_steps_pin_only_consecutive_observations_and_keep_existing_references caught a conflict with unmodified arrows. After correction all 374 Windows Rust tests with #530 and 453 Linux script tests on this branch passed. Linux GUI validation remains open.

### ECU differences · F08/F22 · #514 · #531 · IN_PROGRESS

The live and recorded difference plots show a dashed signed mean and a band extending one mean absolute difference either side of zero. Every unique observation pair has equal weight regardless of time spacing. Equal values count as zero. Instants without a unique pair are excluded.

the_difference_plot_tracks_signed_pairs_zeros_and_unpaired_instants_without_inventing_gap_times checks 0, +2 and −4, giving a mean of −0.667 and a mean absolute difference of 2. The previous screenshot failed the dashed line check. The height regression test caught a layout issue fixed by retaining the 100 px side plot. Local checks passed 375 Windows Rust tests with #530 and 453 Linux script tests. Linux GUI validation remains open.

### Cumulative distribution · #514 · #531 · F08/F22 · IN_PROGRESS

Expanded histograms with at least four samples and multiple bins can switch between counts and cumulative percentages. In compact mode Σ % opens the cumulative distribution and n restores counts. Steps use the table boundaries. Empty intervals preserve the previous share and missing samples stay out of the denominator. The table and export retain interval counts.

compact_cumulative_step_ends_at_full_share_without_changing_the_cursor checks the steps, cursor and absence of requests. Windows automation switches views in a recording. Local checks passed 377 Rust tests together with #530, 453 Linux script tests and 805 automated captures. Linux GUI validation remains open.

### Contiguous reading selection · F08/F22 · #514 · #531 · IN_PROGRESS

With the cursor active, S selects a segment bounded by the adjacent gaps and Shift+S selects the first through last readings including gaps. A bracket above the curve marks the available segment. Endpoints must be observed readings. The summary includes Δt only for ordered observed timestamps. File entry numbers do not represent seconds.

segment_selection_stops_at_gaps_and_only_live_offsets_supply_elapsed_time and recorded_segment_selection_keeps_file_entries_separate_from_elapsed_time cover both flows. Local checks passed 380 Windows Rust tests with #530, 453 Linux script tests and 805 automated captures. Linux GUI validation remains open.

### ECU difference runs · F08/F22 · #514 · #531 · IN_PROGRESS

In the difference chart, ↑ and ↓ move to the start of the previous or next run. The band marks consecutive pairs with the same sign before rounding. Equalities form separate runs and gaps break the count. Duration uses observed instants. The accessible heading stays separate from the duration.

runs_split_on_gaps_equality_and_unrounded_reversals, keyboard navigation and playback passed in 382 joint Rust tests with #530. Windows UI Automation, 805 automated captures and 453 Linux script tests passed. Linux UI validation remains open.

### Distribution within a selection · F08/F22 · #514 · #531 · IN_PROGRESS

With at least four readings the solid line marks the median and the violet band spans the first and third quartiles. The mean stays dashed. Rank selection interpolates at (n − 1) × p. There is no time interpolation or zero substitution for gaps. The text summary sits alongside the history totals.

interval_follows_the_cursor_in_both_directions_and_keeps_real_zero verifies reversed selection, quartiles, gaps and localization. The recorded-chart-distribution fixture detected a card exceeding the 960 × 540 viewport before the summary moved. 817 captures passed after repositioning and 453 Linux script tests passed. Linux GUI validation remains open.

### Gap inspection · F08/F22 · #514 · #531 · IN_PROGRESS

In manual and recorded history, G visits the first longest gap. Shift+Page Up and Shift+Page Down navigate groups of missing positions. The top marker spans the group. B compares both observed boundaries or selects the only neighbouring reading at an edge. A missing position never becomes a reference.

gap_runs_keep_edge_absences_and_never_promote_missing_values_to_endpoints and trend_inspection_visits_a_live_gap_without_converting_it_to_zero passed on Windows. 355 standalone Rust tests, 384 with #530, 817 captures and 453 Linux script tests passed. Linux startup smoke does not establish accessibility or performance acceptance.

### Deviations around the mean · F08/F22 · #514 · #531 · IN_PROGRESS

With one trace visible, a dashed line marks the sample mean and the legend includes the unit. Shading switches at crossings and stops at gaps. Multiple traces keep an unobstructed background.

`isolated_deviation_areas_split_at_the_mean_and_stop_at_missing_responses` passed in Windows Rust tests (356 standalone, 386 with #530). Linux passed 453 script tests. Upgrade, rollback and a second upgrade between two Slint development executables preserved the synthetic Windows profile. Installers, parity with Tauri and independent review remain open.

### Trace interruptions and ECU comparison · F08/F22 · #514 · #531 · IN_PROGRESS

The band between readings reports elapsed time between confirmed observations. Consecutive losses may share one marker. The chart never infers a count of lost requests. `gap_bands_require_two_observed_boundaries_and_keep_flat_zeroes` covers zeroes, consecutive gaps and unbounded edges.

Linux clipped the expanded chart at 960 × 540 and playback at 1024 × 768 when titles and keys wrapped. The Portuguese ECU summary also pushed controls down. Viewport checks failed before and passed after compacting labels and reserving room for the title. Accessible names retain the meaning of symbols. 456 script tests passed with #530. Distribution acceptance remains pending.

### Private Debian installation · F22.08 · #530 and #531 · IN_PROGRESS

`slint_package.check_debian` passed on unprivileged Linux with distinct Slint development executables (previous SHA-256 `bbb55ab225bf3b9fb0bd46e98a342f797e62437204dfb63add755dce83487afd`, current `05af3a55738870982eb31614bdeb8b4707de3b67a4da2897cdc237ce47026dcc`). It verified startup, synthetic profile, rejection of an invalid upgrade, upgrade, recovery by reinstall and removal while preserving unmanaged files. Release builds and the Windows installer still need separate validation.

### Identifying two traces · F08/F22 · #514 · #531 · IN_PROGRESS

Legend shapes recur along both traces and at the cursor. Each trace uses up to six real observations in alternating time slots. No marker is interpolated. Isolated views retain the mean and gaps.

`coincident_pair_symbols_stagger_real_samples_without_annotating_gaps` verifies the positions of two coincident traces including zero and a gap. With #530, 395 Rust tests, 457 script tests and 817 Linux captures passed. Private Debian upgrade between development executables, invalid update rejection and recovery by reinstall passed. Release packaging, Windows validation and independent acceptance remain open.

### Difference on the time axis · F08/F22 · #514 · #531 · IN_PROGRESS

The time label shows the difference in legend order. Δ × means there is no unique pair. Vertical stems connect distinct readings only at the same instant. At 212 px or taller with a shared ruler, a selectable strip shares the time axis and symbols of the difference view. Minimum grid contrast is 3.18:1.

`paired_difference_requires_unambiguous_contemporaneous_peers_in_display_units` checks geometry, equality, duplicates and different timestamps. With #530, Linux passed 396 Rust and 457 script tests. Windows passed 178 script tests. Native Windows acceptance and independent review remain open.

### Percentiles on an expanded trace · F08/F22 · #514 · #531 · IN_PROGRESS

With four or more readings and sufficient space the line chart shows a P25–P75 band and the median. Buttons select the most recent occurrence of each observed value. Missing samples remain gaps. Compact layouts retain their plot height.

`enlarged_panel_quartiles_follow_the_trace_and_skip_gaps` covers the padded plot coordinates, ties and selection. The width check failed at 1024 × 768 in both languages and themes. The button width cap now applies only when the caption takes up the remaining space.

### Directional peaks · F08/F22 · #514 · #531 · IN_PROGRESS

A square marks the largest positive difference and a circle marks the most negative one. Shift+↑ and Shift+↓ select their instants on the traces or the difference plot. With enough space the difference view shows the values, unit and cursor time. ECU order determines the sign.

`the_difference_plot_visits_real_unpaired_instants_and_equal_values` exercises the keyboard with a paused simulation and checks that no adapter request is submitted. Projection regressions cover both signs, equal readings and missing pairs. Native Windows acceptance and independent review remain open.

### Reading order in histograms · F08/F22 · #514 · #531 · IN_PROGRESS

The expanded histogram strip shows each reading's bin from oldest to newest. A cross marks a gap. Height identifies the bin and an outline locates the sample. Ties and zeros retain their positions. The strip reuses history and stays hidden in print or when height is limited.

The initial implementation accepted an action from another chart and paused acquisition. The regression `selecting_a_slot_pauses_the_live_plot_without_turning_gaps_into_readings` exposed this. A separate action validates series and position before pausing. Migration acceptance remains open.

### Runs in histograms · F08/F22 · #514 · #531 · IN_PROGRESS

The expanded histogram underlines the longest run of consecutive readings in one bin. Its button alternates between the first and last sample. Gaps end a run and ties favour the latest run. The count measures observations, not duration. Tests cover gaps, zeros, ties, isolated readings and playback position during inspection.

### Changes between ECU pairs · F08/F22 · #514 · #531 · IN_PROGRESS

The readings pane hid the Differences button in wide view. With enough width both can stay open. The plot marks the largest absolute change in signed difference between consecutive pairs. The command alternates between the two instants. Elapsed time uses observed timestamps and missing observations break adjacency. Tests cover sign reversals, ties, irregular timing and missing pairs.

### File timeline distribution · F08/F22 · #514 · #531 · IN_PROGRESS

Where space permits, playback shows distinct file instants across up to 36 equal intervals. The cursor has contrasting edges over bars and empty regions. A button pauses and alternates between the endpoints of the longest interval using original timestamps. Missing observations cannot establish an ECU failure. Tests cover boundaries, ties, unloading and navigation independent of slider rounding.

### Joint native validation · F22 · #530 · #531 · IN_PROGRESS

Code tree `1061347760fd5f94d06a0e4c8015950b9f3dd0fd`, Rust 1.100.0. In the preview directory, `cargo test --locked --offline --features test-support` passed 400 Windows and 405 Linux tests. Local evidence used isolated profiles and no vehicle.

- Windows MSVC, `cargo build --offline --locked`, SHA-256 `1ff961ed245a68a9b94ee7bc15c1d133e771c00bcd706f690e149a20c367f3f5`. Both `--smoke-test` and `scripts/tests/slint_windows_choices.ps1` passed, including histograms, cursors, playback and copy confirmation.
- Linux development with test-support, SHA-256 `0a4866360aabc2b7aecce56126dd9ca25e53ff1dafe13adf2500b2573f3c2f12`. X11, Wayland, AT-SPI, five dialogs and the private DEB cycle passed. Navigation to Settings after cancelling the OEM folder exposed duplicate buttons on an earlier run and on the baseline. Cause unconfirmed.

Release builds, disposable Windows installer validation, comparative performance, review and remaining ADR-001 acceptance criteria are pending.

### Reading order in compact histograms · F08/F22 · #514 · #531 · IN_PROGRESS

The expanded histogram switches to a chronological view of interval membership. Each slot has equal width regardless of elapsed time. Crosses mark gaps. A cap identifies readings in the selected interval. At 960 × 540 the first layout shifted the plot and native button padding then clipped the last action on Linux. The compact footer keeps native hit areas and centres percentile labels independently. The regression selects the middle of 29 slots and checks cursor continuity without new requests.

Local combined validation (tree `03c3428457c539609a28c5e802dab08cb09b07c0` before notes). In the preview, `cargo test --locked --offline --features test-support` passed 402 tests on Windows and 407 on Linux. All 457 Python tests passed on Linux, as did five private portal dialogs. The intermittent AT-SPI duplication did not reproduce here. Simulated evidence only. Release, installer, comparative performance, independent review and vehicle acceptance remain pending.

### Finding interruptions · F08/F22 · #514 · #531 · IN_PROGRESS

The histogram reading order jumps to the next older interruption and wraps. The selected span is outlined separately from the cursor. Only two actual observations can bound elapsed seconds. The first regression assumed every missed request produced a slot. Live history actually coalesces consecutive missing requests into one marker. The chart counts interruptions and markers, never inferred requests. The test `histogram_gap_navigation_visits_runs_without_counting_a_real_zero_as_missing` checks coalesced live data, adjacent empty slots, a trailing gap, real zero and exact two and three second intervals.

Local combined tree `bb6b6ae8d21437c554a353bb02c85c0baaa83d9d` before notes. In the preview, `cargo test --locked --offline --features test-support` passed 403 tests on Windows and 408 on Linux. All 457 Python tests passed on Linux. Synthetic data only. Production builds, installers, comparative performance, review and vehicle acceptance remain pending.

### Reading availability at shared instants · F08/F22 · #514 · #531 · IN_PROGRESS

The ECU switch shows two rows on the same time axis, with distinct symbols for one, missing or multiple readings. Only unique simultaneous readings contribute to the difference. A compact switch moved vertically at an unpaired instant during inspection. The summary now reserves that row and the availability chart supports the same run and peak shortcuts. The test `the_difference_plot_visits_real_unpaired_instants_and_equal_values` switches views across a missing reading and exercises keyboard navigation and real zero.

Combined code tree `6986ea5aa43872ef7786ccb4111caea834ecbda7` before the evidence update. Windows startup smoke and UI Automation passed, including switching at the missing reading at 12 s without advancing playback. Synthetic evidence only. Release builds, clean install and upgrade, rollback, comparative performance, review and vehicle acceptance remain pending.

### Per-ECU navigation · F08/F22 · #514 · #531 · IN_PROGRESS

In ECU view each button counts missing and multiple readings for one source. It advances to the next occurrence, wraps to the first and becomes a high-contrast label when no other target exists. Comparison tests cover the 44 s to 12 s round trip and distinguish duplicates from missing observations.

Combined tree before the final notes. Synthetic data only. Release, upgrade, rollback, review and vehicle acceptance remain pending. 91376718b67baf9c982c16ff3e074fb68f5f28bb · cargo test --locked --offline --features test-support · Windows 404 · Linux 409.

### Reading order · #514 · #531 · F08/F22 · IN_PROGRESS

The expanded view plots observed values, separates 25 and 30 km/h in the same bin and breaks the line at gaps. A band and square markers identify the selected interval.

64967d812ae441326c8ae83837eee4f4ee72ef80 · cargo test --locked --offline --features test-support · Windows 404 · Linux 409 · Synthetic data. F22.09 acceptance remains pending.

### Largest adjacent change · #514 · #531 · F08/F22 · IN_PROGRESS

The histogram highlights the largest absolute change between consecutive readings. A button alternates between endpoints, retaining sign and unit. Gaps break adjacency and the latest pair wins ties. The compact test visits both ends of a rise of 870 RPM in 2 s.

c641708c01c477b6029c68059becc3324939a6c2 · cargo test --locked --offline --features test-support · Windows 405 · Linux 410. The startup test with --verify-upgrade preserved five synthetic files and rejected an inconsistent backup on both systems. Development builds without installation. F22.09 acceptance remains pending.

### Signed changes · #514 · #531 · F08/F22 · IN_PROGRESS

Show changes plots adjacent differences around zero. The cursor distinguishes unchanged values from absent pairs and shows elapsed time. The compact test checks negative bars and selection retention.

c4431fc1d672f7c54b10787b8dc324487886cda5 · cargo test --locked --offline --features test-support · Windows 406 · Linux 411. Local development builds. The portable Windows ZIP preserved the synthetic profile. On Linux, check_debian compared against 27754595a4df5c2b27800ee27d4da56f270873b2, rejected an invalid update and verified installation, upgrade, recovery by reinstall and removal. Production packages and F22.09 acceptance remain pending.

### Rises and falls · #514 · #531 · F08/F22 · IN_PROGRESS

The change view shows the symmetric scale and locates both endpoints of the strongest rise and fall. Gaps break pairs and recent ties win. The first test hit the rise while seeking the fall. A 960 × 540 capture identified the target and all four jumps now pass.

d514bdafadbfca1a9f6aec422f2ee185645cb5c4 · cargo test --locked --offline --features test-support · Windows 406 · Linux 411 · Python 459. Local optimized packages checked with scripts/ci/slint_package.py (ZIP and private DEB). F22.09 remains pending.

### Interval histogram · #514 · #531 · F08/F22 · IN_PROGRESS

The Histogram button and H toggle manual and recorded views without changing endpoints. Equal-width bins exclude gaps and include the maximum. Constant readings use one bin. Switching in place keeps the chart within 960 × 540. A pixel test checks the count above the selected bar.

c51bc392907a7487c58efa2a4d30847d00455055 · cargo test --locked --offline --features test-support · Windows 406 · Linux 411 · Python 459. Local optimized packages checked with scripts/ci/slint_package.py (ZIP and private DEB). Windows UI Automation, AT-SPI (seven pages), X11 and Wayland passed locally. F22.09 remains pending.

### Sign reversals between ECUs · #514 · #531 · F08/F22 · IN_PROGRESS

Arrows and R or Shift+R navigate sign reversals between consecutive paired differences. Gaps and equality break the chain. An isolated synthetic fixture shifted the largest step from 2 to 14 s. Both endpoints and jumps from 42 to 48 and 22 s were checked. Linux x86_64 · Xvfb 960 × 540 · --chart-benchmark · SHA-256 af0531386d4ad4d929c1317801b9dbaa9ceb5e3dcd840587b4413de9bb9cd32d · 3 × 45 · ms (p50/p95) · modelUpdateMs 0.0203/0.0311, 0.0290/0.0370, 0.0260/0.0379 · wholeWindowSnapshotMs 4.991/5.321, 5.314/5.631, 5.170/5.570 · 61 → 60. Snapshot timing excludes compositor presentation and Tauri comparison (#462).

86bb206cb56129b9e97ecec475eb5dc6dfead9e1 · cargo test --locked --offline --features test-support · Windows 407 · Linux 412 · Python 459. Local optimized packages checked with scripts/ci/slint_package.py (ZIP and private DEB). Windows UI Automation, AT-SPI, X11 and Wayland passed locally. F22.09 remains pending.

### Locate readings by band · #514 · #531 · F08/F22 · IN_PROGRESS

Selecting a bar or pressing 1 to 5 in the histogram highlights corresponding readings on the trend. Gaps retain their slots and binning precedes rounding. A whole-window comparison varied on Windows. The regression checks plot pixels, cursor and anchor with five extra passes on Windows. Compact playback reserves room for the jump controls even when the mean labels wrap.

565cb9d8ee21cbf4dfa6d43fb8dbbdad6727055f · cargo test --locked --offline --features test-support · Windows 408 · Linux 413 · Python Linux 459. Python Windows (#531) 178 failures / 61 errors / 5 skipped. Local optimized packages checked with scripts/ci/slint_package.py (ZIP and private DEB). Windows UI Automation, AT-SPI, X11 and Wayland passed locally. Linux automated matrix of 817 captures. F22.09 remains pending.

### Review runs within a band · #514 · #531 · F08/F22 · IN_PROGRESS

Up and Down navigate consecutive runs in the selected band. The overview keeps gaps and a square identifies active points. The regression counts plot pixels separately from the mean strip and verifies file entries 11 and 17. The regression checks plot pixels, cursor and anchor with five extra passes on Windows.

ced752fc1973d7f8a393f7eaacd977d2be2fbbef · cargo test --locked --offline --features test-support · Windows 408 · Linux 413 · Python Linux 460. Local debug builds with Windows UI Automation, AT-SPI and X11. F22.09 remains pending.

### Inspect individual band readings · #514 · #531 · F08/F22 · IN_PROGRESS

Point buttons and Shift+←/→ move the marker independently of the anchor and cursor. Regression coverage follows adjacent readings across a gap in both directions. Plot comparison excludes the fading scrollbar and distinguishes marker pixels from the axis badge. Five Windows repeats passed.

bb17a8c9d3ab0f0e48deeb7aa7ecbc105e306fb3 · cargo test --locked --offline --features test-support · Windows 409 · Linux 414 · Python Linux 460. Local debug builds with Windows UI Automation, AT-SPI and X11. A baseline Linux unit preferences save failure did not recur in ten isolated runs. Cause unconfirmed. F22.09 remains pending.

### Compare selection halves · #514 · #531 · F08/F22 · IN_PROGRESS

In histogram view C switches between totals and comparison. The first half includes the middle slot. Means include zeros and exclude gaps without moving positions. The difference uses unrounded means and requires both halves. Minimum calculated bar contrast is 7.36:1.

74dfdabd757caa973c8ffd1fcdb440fa7ec1ce73 · cargo test --locked --offline --features test-support · Windows 409 · Linux 414 · Python Linux 460. Local debug builds with Windows UI Automation, AT-SPI and X11. F22.09 remains pending.

### Reading shares by range · #514 · #531 · F08/F22 · IN_PROGRESS

P toggles counts and shares in manual and file histograms. Each half uses its own observed sample count. Gaps remain separate and an empty half uses a dash.

2e647f62bcb1ffb1306d22488e0faf29a6704bc3 · cargo test --locked --offline --features test-support · Windows 409 · Linux 414 · Python Linux 460. Local debug builds with Windows UI Automation, AT-SPI and X11. F22.09 remains pending.

### Distribution shifts · #514 · #531 · F08/F22 · IN_PROGRESS

In split percentage mode D shows the change per band in percentage points around a zero baseline. Both halves must have observations.

8fd3bc1c54983bd5992da940e7a2cfe583258b2a · cargo test --locked --offline --features test-support · Windows 409 · Linux 414 · Python Linux 460. Local debug builds with Windows UI Automation, AT-SPI and X11. F22.09 remains pending.

### Local peaks and valleys · #514 · #531 · F08/F22 · IN_PROGRESS

With a cursor and no pinned reference, T and Shift+T cycle through peaks and valleys. Flat turns use the first equal sample after a reversal is confirmed. Gaps reset the direction.

17bd2a789c58b03d68ef8567d0e92a2f6f458cb5 · cargo test --locked --offline --features test-support · Windows 410 · Linux 415 · Python Linux 460. Local debug builds with Windows UI Automation, AT-SPI and X11. F22.09 remains pending.

### Direct interval selection · #514 · #531 · F08/F22 · IN_PROGRESS

Shift with drag or horizontal arrows selects a range on manual and recorded traces. A gap cannot start a range. Existing anchors and band navigation retain priority.

f04d01dfdf33f89f470611956378c90d5d79d465 · cargo test --locked --offline --features test-support · Windows 411 · Linux 416 · Python Linux 460. Local debug builds with Windows UI Automation, AT-SPI and X11. F22.09 remains pending.

### Cumulative histogram in both directions · #514 · #531 · F08/F22 · IN_PROGRESS

Expanded histograms can accumulate from the maximum. Each step includes the indicated bin and all higher bins. The 50% guide and direction preserve the cursor. The fixture yields 7, 6, 5, 4, 3 and 2 observations.

4b11f55908af000daf2e201a05830a342c5db3c2 · cargo test --locked --offline --features test-support · Windows 411 · Linux 416 · Python Linux 460. Local debug builds with Windows UI Automation, AT-SPI and X11. F22.09 remains pending.

### Cumulative thresholds and interval counts · #514 · #531 · F08/F22 · IN_PROGRESS

The summary separates bin and cumulative counts. The strip marks included bins and the axis highlights the threshold. Upper tails include the lower edge. Lower tails include the upper edge only for the last bin.

215821b0030d1fd05bc7652d4e34c3c7decfb4df · cargo test --locked --offline --features test-support · Windows 411 · Linux 416 · Python Linux 460. Local debug builds with Windows UI Automation, AT-SPI and X11. F22.09 remains pending.

### Interval comparison · #514 · #531 · F08/F22 · IN_PROGRESS

Expanded histograms compare observations below, inside and above the selected interval. Text remains independent of the proportional strip. The minimum contrast across both explicit palettes is 5.34:1 for the marks and 11.21:1 for the text. Short plots keep the original layout.

2e40032fda138569ba570eb86b3d0381e2b42dd3 · cargo test --locked --offline --features test-support · Windows 412 · Linux 417 · Python Linux 461 · F22.09 IN_PROGRESS.

### Consecutive changes · #514 · #531 · F08/F22 · IN_PROGRESS

The signed chart counts rises, unchanged values, falls and interrupted adjacent pairs. A hollow marker shows equality even at zero. No comparison crosses a missing observation.

b66598631f5343957f6b1891ec09de476565794e · cargo test --locked --offline --features test-support · Windows 413 · Linux 418 · Python Linux 461 · F22.09 IN_PROGRESS.
