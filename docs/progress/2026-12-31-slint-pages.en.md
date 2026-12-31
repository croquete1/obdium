# OBDium Slint · pages, files and preferences

31 December 2026 · **IN_PROGRESS** · [#530](https://github.com/croquete1/obdium/pull/530) · [#498](https://github.com/croquete1/obdium/issues/498) · [#26](https://github.com/croquete1/obdium/issues/26) · [Português](2026-12-31-slint-pages.pt-PT.md)

The native preview can now review and back up preferences before import, keep a recording open when replacement fails and save a vehicle profile. Keyboard search is available for controls and results. The review covered contrast, unavailable actions and section visibility in short windows under both themes.

The most recent result appears first. Subsequent sections record earlier changes and the tests run on each revision. Counts are independent. Composition trials also include [#531](https://github.com/croquete1/obdium/pull/531). Tauri remains available during the migration under [ADR-001](../decisions/ADR-001-slint-migration.md).

## Save vehicle details · F09.03 and F22.05–06

Tauri already saved the result of a local lookup as `vin_details.json`. Before [c3cef82c](https://github.com/croquete1/obdium/commit/c3cef82cc646782368618d8d39a5f11aeb500943), a test with the real GTK window completed a catalogue lookup but found no way to save the result. The vehicle page now offers two explicit choices.

- **Save without VIN** is the default. The `obdium.vehicle-catalogue.v1` document contains all 41 fields regardless of the current filter. It identifies NHTSA vPIC as the source, includes the database SHA-256 and flags partial results. Numbers retain their type and applicable unit. Zero stays zero. Missing, invalid, ambiguous, unavailable and unsupported fields carry their status without an invented value.
- **Include VIN** requires a second choice for that file alone. It preserves the flat Tauri format, uppercase string values, omission of absent values and the historical spelling `axel_count`. Catalogue information cannot establish which equipment is installed. Even a copy without a VIN can reveal vehicle characteristics.

The exporter uses the verified lookup shown on screen without repeating the database query. Editing the input, cancelling or running another lookup invalidates the previous selection. Retyping the same VIN cannot reactivate an old dialog. The picker and writer share the report export reservation and require a new destination. Closing the window, changing the result or exceeding the deadline cannot generate a false confirmation.

The first Windows run showed that cancelling the picker returned focus to VIN entry. The view now retains the results section. Three Portuguese actions did not fit on one row at 960 × 540. The save action now has a row of its own. Synthetic captures disable writes. The real dialog tests use temporary profiles.

### Regressions and local verification

- `legacy_export_requires_a_new_identified_choice_and_preserves_the_tauri_contract`, `report_keeps_all_statuses_units_and_zero_but_never_needs_an_identifier`, `retyping_the_same_vin_cannot_revive_a_picker_or_overlap_another_export`, `completion_before_retyping_never_confirms_the_next_profile` and `export_consent_keeps_the_results_section_after_cancellation_and_reopening` passed.
- Standalone #530 passed 300 Rust tests on Linux and 295 on Windows. Formatting, both Clippy modes, release compilation, 427 script tests and the House Rules check passed. Each system produced 245 verified captures across seven pages, including 24 cases for the two vehicle formats.
- On Windows, `slint_windows_choices.ps1 -IncludeVehicleExport -IncludePreferenceMigration` installed the catalogue in the test profile and verified the lookup, cancellation and both files. On Linux, `slint_import_dialogs.py` and its `--vehicle` variant exercised real GTK pickers, installation, documents and restore. X11 and Wayland startup, AT-SPI navigation, Windows smoke and UI Automation also passed.
- Local executable SHA-256 on Linux `0bcc6c9539553e89ea2d01e0c9e11616982a5d94e1db857b6b38e33f337cc8ae` and Windows `3cb53ebca1567b1dad26f68acc9d43a18e20e608cb4d36363132989e902c75c4`. The trials used no vehicle. Independent acceptance, CI and distribution checks remain separate requirements.

## Replace a recording without losing progress · #498 · F22.05/F22.06

Before [41144986](https://github.com/croquete1/obdium/commit/411449860c1cd2d71d809b0a138a445f63575592), an invalid second selection in the native Linux picker removed both the current recording and the Close button from the interface. Import closed the active reader before it knew the outcome.

- Keep each PID's position, in-memory replies and displayed results while a separate candidate reader validates the selection. Swap only after that reader returns a valid recording. Each file retains its 16 MiB limit with at most one candidate under review.
- The message explains that the earlier file is still open. Closing discards a pending choice and any late result. Another picker cannot open while the first one remains on screen. Close sits next to Import. Compact views use three rows to keep the totals and their labels visible.
- The regression checks a genuine zero followed by 42 km/h without relying on the original file remaining on disk. It covers inaccessible, oversized and malformed files, closure, a successful replacement and partial recording restrictions. The first close-during-selection test still allowed a second picker. The pending selection now ends only after the first picker returns.

Standalone #530 passed 294 Rust tests on Linux and 289 on Windows, both Clippy modes and 427 script tests. Each system produced 221 PNGs. Linux AT-SPI and Windows UI Automation passed. The 11 GTK dialogs included a rejected replacement followed by a valid one and byte checks of the test files. The Windows run covered the preference profile and cancellation. The native two-recording selection was exercised on Linux. Local release executable SHA-256 on Linux `43eafe2d4221cb6d9f9ff0db1183b052822d9d585801a6df369657535442075b` and Windows `ff4e62aa255212ccc6fca79b41bb9d2de38cfefb4c7c96c369259f4b8fb1ba92`.

## Keep a section selected through import and resize · #498 · F07.06

The first valid file exposed a separate problem. Its scroll target was calculated before both rows of saved units existed. At 960 × 540 the summary extended 165 px beyond the viewport. After revealing both rows the underline still indicated Units because two different sections could reach the same end position.

Section shortcuts in Diagnostics, Vehicle, Recordings, Demo, Settings and Console now keep the chosen destination while the user stays there. Resizing or inserting content adjusts the scroll position without sending focus back to the first field. Scrolling away returns the indicator to the visible position. Opening a picker, restoring and saving units still require their own actions.

`migration_review_reveals_both_rows_on_the_first_import_and_after_restore` checks the first and second imports, restore and expanded panels. `a_new_profile_keeps_the_migration_tab_until_the_user_moves_to_another_section` checks the actual Slint underline and edits a field with the keyboard. Before the shared component change, the correct tab lost its underline on resizing to 1024 × 768.

On Windows, three of five runs with `-IncludePreferenceMigration` failed while verifying the redundant request to expand Language. The UI Automation tree withdrew the element between queries. I reused the #531 `Set-Expansion` procedure (introduced in `9a9ddef2`). It sends the original transition once. The probe requires the correct state and visible content on a valid tree both before and after the redundant request, within the original five seconds. Eight consecutive runs with isolated profiles passed.

Another reproduced regression moved the active tab when a recording destination appeared during a unit edit. The selection now tracks the section even when that destination is added or removed. `unit_edits_keep_the_same_section_when_a_recording_destination_appears_and_disappears` and `recorded_dtc_section_survives_the_insertion_and_removal_of_the_chart` cover both sets of sections.

Revision [3e0bc713](https://github.com/croquete1/obdium/commit/3e0bc713a5d0b138eef29c986feed2392fe4ccf7) passed 282 Windows and 287 Linux tests. At [f59f7985](https://github.com/croquete1/obdium/commit/f59f7985eabe6f94d6b7742e45c74914b019dff7), 286 Windows tests, 291 Linux tests, 426 Linux script tests, House Rules, formatting, Clippy with and without `test-support` and release builds passed. The visual matrix verified 221 PNGs per platform, including review and restore. The nine GTK dialogs, AT-SPI, X11, Wayland and Windows UI Automation navigation passed using isolated profiles. The Windows run included `-IncludePreferenceMigration`. Executable SHA-256 digests were `f83ee54baae5cb71776f5d40ab2debfe4c847c2ea1df3c39644f3f7d4039f507` (Windows) and `b31c0c3030275f89a50b9d8bf2dc0cb6d6f949e404a184e6de3f06dd5cadc279` (Linux).

## Keep the saved profile visible after an error · #498 · F22.06

With #530, #531, main and #490 together, choosing a malformed file removed the saved summary from the accessibility tree. The saved bytes had not changed. The GTK file chooser exposed a 24 px shift when the error appeared. At 960 × 540, `migration_review_shows_the_error_and_saved_profile_without_scrolling_after_bad_input` measured a 77 px overflow.

After a failed selection the import action regains focus. A grid groups the six saved units apart from the reference settings. The test covers English and Portuguese with the panel open and closed. On Linux, `slint_import_dialogs.py` passed all nine native dialogs. It requires the error, saved status, six exact unit values and diagnostic settings in one reading without scrolling. The invalid file and earlier profile remained unchanged.

[#530 at `3e0bc713`](https://github.com/croquete1/obdium/commit/3e0bc713a5d0b138eef29c986feed2392fe4ccf7) adds `-IncludePreferenceMigration` to `scripts/tests/slint_windows_choices.ps1`. It uses `frontend/tests/fixtures/legacy-preferences-v1.json` and a temporary profile with the user folders required by the picker. It closes only the test process's modal dialog, verifies cancellation, checks both file hashes before confirmation and compares the entire JSON contents after restoring. The first string comparison exposed a field order change during Rust serialization. The updated assertion checks types, values and field names. Selecting a file with the Windows picker was not tested. GTK on Linux selected synthetic files.

## Review imported settings and recovery · #498 · F22.06

In the native file chooser, importing malformed JSON after a valid snapshot left the saved file intact but removed the active summary and the option to apply its connection. A backup could also replace six units without showing the effective result. [dff1c6b9](https://github.com/croquete1/obdium/commit/dff1c6b9f2a02f200c0b29e1464ef487aa698735) separates selection, review and application.

- The table shows current, proposed and effective values. A local override stays visible even when the file proposes another value. A marker identifies only changed rows. The connection summary masks the port and distinguishes automatic actions requested in the old file from what the native app will actually do.
- Opening a file never commits it. The default focus is on cancel. Leaving the page discards the pending review. Restoring a backup requires new consent. A changed snapshot invalidates confirmation. A malformed file leaves the saved profile and draft intact.
- No connection, diagnostic request, database conversion or change to the original Tauri file is involved.

The six `migration_review_` regressions cover layout, row markers, all units, repeated or stale confirmation, bad input and consent. The compact check first caught text extending 13 px and 23 px past its panel, then a 7 px overflow on Windows. The corrected view passed 281 Windows and 286 Linux tests, with 221 captures per platform. The isolated Linux chooser exercise now covers nine native dialogs. It compares the bytes on disk during review, after cancellation, after an invalid selection and across backup and restore.

Composing both branches exposed duplicated `Speed` and `Cancel` messages despite a clean Git merge. The translation checks rejected the composition. The table now reuses the vehicle-speed term and the cancel action identifies the review. The common catalogue is checked with both branches present.

## Local vehicle review, settings and console · #498 · #530 · F07.03/F22.06 · IN_PROGRESS

At 960 × 540 with both panels open, the unit action fell 149 logical pixels below the viewport. The console showed no complete code, the demo hid its first responses under filters and the catalogue clipped the result header. These failures are covered by the compact window tests and the native capture checks.

- Settings keeps the six-unit draft visible when changing sections. Save and discard use the existing persistence callbacks. An error takes priority over a success message. The recording consent section keeps its full height.
- The demo presents a real zero and a missing response separately. The read-only console accepts a unique search match into the draft on Enter. It sends nothing until the user explicitly requests a read.
- Vehicle and ECUs opens the result filter from the new Results shortcut. Search all 41 fields across six sections or filter by status. Counts use the matching set before the status filter. The query accepts up to 256 UTF-8 bytes and uses displayed values, including the selected language. Unresolved raw content stays out of search. Replacing the profile clears the filters. No new lookup, installation or vehicle request occurs.
- The section bar used to highlight Local VIN at the bottom of a short result. The active underline now follows manual scrolling while preserving explicit shortcuts with the same scroll position. Two Portuguese captures on Windows still overflowed in the first pass. Showing the count next to the original-values option fixed both with the full-height check in place. All 12 catalogue cases passed.

At `342219b108dcb8922683ee9c50a050028cd9f46c`, the locked preview passed 271 Windows and 276 Linux tests with `test-support`, both Clippy configurations, the offline release build, UI Automation on Windows, AT-SPI, X11 and Wayland on Linux, and 197 native captures on each system. All 426 script tests passed on Linux. Named regressions include `compact_unit_actions_follow_a_draft_across_sections_without_implicit_saves`, `compact_console_search_accepts_only_one_match_and_never_submits_a_read`, `compact_demo_exposes_zero_and_no_reply_before_filters` and the six `catalogue_review_` tests. The evidence uses a synthetic profile and simulated sessions.

## Keyboard traversal across both branches · F07.06/F22.06

The extended chart exercise reached its last action without enough time to verify the result. The limit is eight seconds. Each Tab queried the roles of all elements, including unfocused labels. On each key the test now reads all states and only requests roles for focused nodes and every candidate matching the requested name. It still rejects duplicates, wrong roles, invalid states, lost focus and replaced processes. The deadline, keystroke limit and tree recovery budget are unchanged.

`test_tab_preserves_the_focus_role_without_querying_unrelated_labels` detected three role queries for a control focused once. There is now one. Traversal reads each subtree before its siblings as in #530 and reuses the previous observation as in #531. `test_reads_each_child_before_a_sibling_can_invalidate_it` and `test_tab_moves_focus_to_the_button_without_activation` check both behaviours. After reducing the queries, three instrumented #531 runs reached the final observation with 1.66 to 1.91 seconds left. The checks use simulated data and drive the native window by keyboard. Evaluation with screen reader users remains open.

## Measuring the #498 type proposal

The family is still under consideration. The in-memory [Inter 4.1](https://github.com/rsms/inter/releases/tag/v4.1) archive contained 33,707,794 bytes. The upright `InterVariable.ttf` is 879,708 bytes. The 4,380-byte [license](https://github.com/rsms/inter/blob/v4.1/LICENSE.txt) matches the Git file for the tag. GitHub returned a null asset `digest`. These SHA-256 values identify the files measured locally.

| File | SHA-256 |
| --- | --- |
| Inter-4.1.zip | `9883fdd4a49d4fb66bd8177ba6625ef9a64aa45899767dde3d36aa425756b11e` |
| InterVariable.ttf | `4989b125924991b90d05b2d16e0e388c48f7d5bb8b30539bbf9c755278d0ccaf` |
| LICENSE.txt | `262481e844521b326f5ecd053e59b98c8b2da78c8ee1bdbb6e8174305e54935a` |

With `fc-query --index 0 --format '%{charset}'` (fontconfig 2.15.0), the font advertised 2,851 Unicode code points. These cover the 109 distinct printable characters in the 1,430 Portuguese messages on #530 (`3e0bc713`) and all 124 in the 1,639 messages on #531 (`72fa4092`), plus the English messages and symbols in Slint string literals at those revisions. Counts exclude catalogue headers. Filenames, user input and arbitrary device text may require fallback.

Subtracting an empty archive from one with `fonts/InterVariable.ttf` and `fonts/LICENSE.txt` gave an extra 884,320 bytes for the stored ZIP format used by the portable check. For the Linux payload, the same two files under `opt/obdium-slint-preview/` added 564,227 bytes in a tar archive with gzip level 1. Final installers include other data and metadata. Family approval, visual comparisons at 12 and 13 px and a measurement of the integrated package remain open. The app still uses system fonts. The font has not been installed, committed or bundled.

## Selection and readiness on compact screens · #498 · #530 · F07.01/F22.06 · IN_PROGRESS

On all seven pages a selector with more than six options now offers local search. In the open menu, arrows and Page Up or Page Down move a preview. Enter confirms and Esc dismisses. Matching tolerates Portuguese accents and different word order. The original source index and exact label still identify each item. A replacement model closes the menu. The checkbox, caption and associated description share a single focus target.

Readiness previously retained space for hidden source controls, pushing an ECU with no reply below the fold. The focused view removes those controls and condenses the ECU summaries. The full view retains every monitor, source and raw response. The keyboard regression exercises restoration of an individual unit without resetting the other five drafts.

Tests first caught a preview changing a PID, the missing focus treatment and a lost warning in the compact standalone layout. Coverage includes both schemes, no matches, duplicate labels, query bounds, model replacement and modified keys. The Linux file dialog and Windows console checks require the translated warning level. Windows UI Automation and AT-SPI also check why VIN comparison is unavailable.

At 960 × 540 the historical panel needed 424 px of a 328 px viewport. The source selector and the review filter now share a row in Diagnostics and Recordings. The query age is next to the heading. Only read-only rows use tighter vertical padding. The six historical replies, including a pending observation, fit with their original data. A two-result search now takes two rows instead of leaving four blank ones. The rendered test measured a 331 px menu both before and after filtering on the old layout.

The Linux comparison probe used the previous upper-case sidebar name and could miss a broken resource path with a prepared profile. It now checks the actual Settings role and the Cargo output marker before measurement. A clean profile first failed to find the catalogue. Mounting the full build layout let Tauri install and verify all 1,453,146,112 bytes without changing the product or its deadlines.

In the 960 × 540 connection panel the Connect button ended 106 px outside the Windows viewport. The compact layout removes repeated idle messages, keeps errors and the disconnected or demo state, and exposes the capability query when connected. Scrolling follows the rendered action after port, protocol and validation details have wrapped. An earlier state-only handler still clipped 31 px. The regression checks startup, port selection, validation and the connected view in both languages on Linux and Windows. It never opens a port.

A full pass over the recordings found a separate 960 × 540 overflow of 40 px on Windows and 36 px on Linux. The trend title and response interval now share a line and compact result cards use less vertical padding. The test exercises a recorded eight-position history as well as a live trace and all six diagnostic rows. It checks both viewport edges in English and Portuguese.

For #498, the legacy interface inherited from #500 draws the inactive outlines and labels in #d4dadf on #0f0f0f (13.59:1, up from 2.05:1 in the report). The active item uses #f7f3ff on #173b46 (10.98:1). Edge computed these colors for all nine destinations at the three tested sizes. The lowest button height was 40 px. This isolated browser exercise used the local benchmark bridge. It does not validate Tauri or an adapter.

In the [hover case reported on #498](https://github.com/croquete1/obdium/issues/498#issuecomment-8160498609), the Slint selector outline now uses the accent on the panel. Its contrast is 5.60:1 in light mode and 7.39:1 in dark mode (previously 2.71:1 and 2.84:1). At rest, the outline against the same panel measures 3.75:1 and 4.69:1. The native regression checks the rendered pixels at rest, on pointer hover and with focus.

The #530 base retains the #500 lockfile. The inventory resolved 552 entries, with 434 in the Linux graph and 340 on Windows. The 64 missing licence file flags matched the identities, provenance and platform roles in the [earlier inventory](f22-registry-license-files/provenance.json). For integration with `main`, use the 557-entry inventory in [#531](https://github.com/croquete1/obdium/pull/531).

## Local checks on 31 December · F22.08 · IN_PROGRESS

Before documentation, branch tree `4d2df942558edf5ed29454169632743559f60ff9` passed 261 Windows, 266 Linux and 426 Linux script tests. Tree `bdb141d38326932080278f0b21d34f588c528bb7` combines the changes from #530 and #531 with `main` (104253ee) and the #490 data safeguards (829e35e6). It passed 427 Windows, 432 Linux and 497 script tests. An additional merge preflight with #485 (73cd9435) found no conflicts and passed 430 Windows, 435 Linux and 501 script tests.

- Rust 1.100.0 with `cargo fmt --all -- --check`, `cargo clippy --locked --offline --all-targets -- -D warnings`, `cargo test --locked --offline --features test-support` and `cargo build --locked --offline --release` in `experiments/slint-preview`. On both branches and the combined tree Clippy also passed with `--features test-support`.
- At the repository root, `python3 -B scripts/check_house_rules.py` and `python3 -B -m unittest discover -s scripts/tests -p 'test_*.py'`. The legacy interface passed 170 JavaScript tests on Windows with Node 24.22.3.
- The combined build passed the shared core and native dependency checks, Windows UI Automation and AT-SPI navigation, X11 and Wayland launch, five Linux import dialogs, Windows portable ZIP and Linux DEB upgrade and recovery checks with synthetic profiles.
- Per platform, #530 passed 197 captures and #531 passed 657. The 921 captures of the combined build on each platform covered seven pages, Portuguese and English, light and dark themes and three sizes (960 × 540, 1024 × 768, 1440 × 880). They include 104 lane cases. A separate density sweep passed 132 combinations on each platform (44 each at 125%, 150% and 200%). The check measures spacing and the axis label in logical pixels. All data came from simulation or replay.
