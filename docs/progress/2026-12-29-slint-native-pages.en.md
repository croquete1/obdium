# Navigation and contrast across seven Slint pages

[#498](https://github.com/croquete1/obdium/issues/498) · [PR #530](https://github.com/croquete1/obdium/pull/530) · [0d4e05f1](https://github.com/croquete1/obdium/commit/0d4e05f1701208575618254d2b9a2f172c1fcf65)

F07.01, F07.03 and F22.06 remain **IN_PROGRESS**. The base is [PR #500](https://github.com/croquete1/obdium/pull/500), revision `d11bbae8`. The [native captures](https://github.com/croquete1/obdium/pull/530) use synthetic data.

## Working without an adapter

| Page | Observed problem and change |
| --- | --- |
| Live data | An empty selector and unavailable actions offered no guidance. Users can open the demo or recordings. The port placeholder does not select a device. |
| Diagnostics | Local DTC search appeared after the vehicle actions. It opens first and accepts Enter. Persistent links keep edits and reach code categories, readiness, past frames and custom PIDs. |
| Vehicle and ECUs | Identification, local VIN and ECU sections each have a shortcut. An idle page no longer suggests an outstanding request. |
| Demo | Actions precede the long capability list. The sample identifies the simulation, sensor and DTC category. The example distinguishes 0 km/h from a missing reply. |
| Recordings | JSON and JSONL import appears first. Detail requires a recording and profile feedback remains available if import fails. |
| Settings | Appearance, language and six units have labelled groups. Section links preserve drafts and the consent, migration and recovery controls. |
| Console | Thirteen shortcuts identify read codes. Choosing one fills the field and restores focus. Sending requires a separate action and the existing Rust authorization. |

Captures had a separate problem. Demo options and results missed normal initialization. Evidence now uses the same choice setup as startup and an accepted response from the synthetic session. The image does not imply a physical connection.

## Contrast and navigation targets

The [contrast report](https://github.com/croquete1/obdium/issues/498#issuecomment-8160498609) affected the enabled selector. Its outline reused the chart grid. On hover the same panel color surrounded both sides of the edge. Controls now have their own border color and a two-pixel focus ring.

| Edge against the panel | Light | Dark |
| --- | ---: | ---: |
| Previous hover | 2.71∶1 | 2.84∶1 |
| New resting edge | 3.75∶1 | 4.69∶1 |
| New hover and focus | 5.60∶1 | 7.39∶1 |

The same issue affected editable inputs. The shared outline covers twelve editor sites and retains native labels, text editing and validation. At 960 × 540 on Windows, the DTC field's outer contrast increased from 1.03∶1 to 3.75∶1 in light mode and from 1.49∶1 to 4.69∶1 in dark mode. Console contrast increased from 1.10∶1 to 4.10∶1 and from 1.48∶1 to 5.45∶1 respectively.

Icons were six pixels above centre and clicks missed the destination. The icon and label now activate one native button with one focus stop. Each destination adapts from 32 to 46 pixels high. Ctrl+1 through Ctrl+7 still work.

Fourteen extra snapshots were captured with Slint's software renderer on Windows. The test dispatched pointer, focus and keyboard events on an isolated copy of the same UI. The images document the visible outline and input behavior. The native release matrix and the keyboard checks run separately.

## Observed regressions

- `enabled_choice_has_a_distinct_edge_at_rest_on_hover_and_on_focus` measured 2.963∶1 on the previous light edge against the surface. It checks pixels inside and outside the actual selector, including after opening and dismissing it with Escape.
- `editable_fields_keep_an_outline_without_losing_native_text_entry` failed on the previous DTC edge. It covers the resting state, hover, focus and typing P0300.
- `navigation_centres_icons_and_accepts_the_whole_row_at_both_sizes` failed with the misplaced gauge. It checks alignment and clicks the icon outside the text button.
- `compact_navigation_and_each_workspace_fit_with_both_panels_open` exposed horizontal scrolling, including 14 pixels in Portuguese on Linux. It exercises seven pages and the recording view with and without a simulated session.
- `captures_show_the_localized_choices_and_accepted_demo_without_an_adapter` and `console_shortcuts_only_edit_the_current_field_and_keep_the_real_gate` check the displayed choices and shortcut effects.

## Local verification

Code `0d4e05f1701208575618254d2b9a2f172c1fcf65` with Rust 1.100.0. All the above checks passed. Each system rendered 197 native captures, covering the explicit themes, English, PT-PT, 960 × 540, 1024 × 768, 1440 × 880 and the additional scale cases in the matrix.

| System | Checks | Executable SHA-256 |
| --- | --- | --- |
| Windows x64 | 222 Rust tests, 143 Slint script tests, UI Automation and portable package | `2f9fe7eef511b1dfebebd3de47bcab5193036bbc98a095ab51cbb805ece7b597` |
| Linux x64 | 227 Rust tests, 418 script tests, AT-SPI, X11, Weston and private DEB lifecycle | `6adcc21d05b6223d199c5dd429bdca8da32255a69bf05515fd3321dcd277c47b` |

Run Cargo in `experiments/slint-preview` and the remaining commands at the repository root. Packaging uses the binary for the selected platform.

- `cargo +1.100.0 fmt --all -- --check`
- `cargo clippy --locked --offline --all-targets -- -D warnings`
- `cargo clippy --locked --offline --all-targets --features test-support -- -D warnings`
- `cargo test --locked --offline --features test-support`
- `cargo build --locked --offline --release`
- `python -B -m unittest discover -s scripts/tests -p "test_slint*.py" -q`
- `python -B scripts/capture_slint_visual_evidence.py <binary> <empty-directory>`
- `python -B scripts/ci/slint_package.py`
- `git diff --check`

The native input checks used `scripts/tests/slint_windows_choices.ps1` and `scripts/tests/slint_atspi_smoke.py`. Linux also ran discovery for `test_*.py` on an isolated copy of the repository.

## Action groups and assistive navigation

In [2a806725](https://github.com/croquete1/obdium/commit/2a80672519d8acf47326bf7bdf402464f5e72cf4), four local actions now have stable named groups in the accessibility tree. Observations and actions share the same visual layout and have separate checks. In Recordings, the JSON and JSON Lines formats name the group. Import status is announced separately. The demo, local lookup, import and console prefill shortcuts keep their existing access conditions.

The new AT-SPI check failed on the previous UI because the disconnected action group was missing. The first version of the group still exposed a duplicate unknown-role child with the same name. The visual heading now shares the theme tokens and leaves the label to the group. AT-SPI passed with a single named group. The Windows test checks each group role, name and associated control on all four pages and the separate readiness heading. Of 48 PT-PT Windows captures, 42 remained byte-identical. All six changes were on Recordings and were reviewed at 960 × 540, 1024 × 768 and 1440 × 880. A trial composition with [PR #485](https://github.com/croquete1/obdium/pull/485) at `73cd9435` no longer conflicts on the result count.

Formatting, strict Clippy with and without test support, release builds and 197 captures per system passed again. Windows passed 222 Rust tests, 144 Slint script tests, UI Automation and portable packaging. Linux passed 227 Rust tests, all 419 script tests, AT-SPI, X11, Weston and the private DEB install, upgrade, recovery and removal cycle.

- Windows x64 · SHA-256 `c5f743768a7e1ce4aab8fbc5f2edd2b80475f1c25406417e2a2eb5c522ace274`
- Linux x64 · SHA-256 `272c7cb0161add4dcd2071e701e3ac941246053791e6f7ebe978cff08ca3b31a`

## Record, save or discard

In [9f709799](https://github.com/croquete1/obdium/commit/9f709799e2ce1c46b5495c5590e20c434f47e55f), the Recording section stays at the top of Settings while a recording decision is available. Information about authorization, personal data, limits and possible loss of the in-memory copy sits with the relevant actions. Completed requests and bytes use exact integers with grouped digits. The JSON Lines format, capture limits, consent and separate discard confirmation are unchanged.

At 960 × 540 the start button extended below the visible area. The new `the_complete_recording_panel_and_its_confirmation_fit_the_short_settings_view` regression failed before the fix. It now checks both axes for all four states in English and Portuguese and both themes. The interaction test also exposed lost focus after clicking a native checkbox. Click, Tab and Space now activate the expected action only after confirmation. The test uses a simulated session and verifies the exact request count and absence of unexpected dialogs.

Rust 1.100.0 formatting, strict Clippy and tests with and without `test-support` passed. Windows ran 169 default and 225 extended tests, Linux 174 and 230 respectively. The 144 Windows Slint script tests, all 419 Linux script tests, release builds and 197 native captures on each system passed. Local verification included UI Automation and the portable package on Windows, AT-SPI, X11, Weston and private-root DEB install, upgrade, recovery and removal on Linux. Only the nine recording images changed across the 48 Portuguese light-theme Windows comparisons.

- Windows x64 · SHA-256 `5112481d74bb2fc808f6d13980f52f07ae7de775f2649a07f8ac1ef9e729fc0e`
- Linux x64 · SHA-256 `0639a95ff5b3bb4917980d1a26fe5bc86b72b3cb7b6cfac22baaa586d32c2ea1`

## Focus between sections

In [99c2b156](https://github.com/croquete1/obdium/commit/99c2b1562a912d3daf6af8088ffdfd7fe2c19812), section links on Diagnostics, Vehicle and ECU, and Settings move focus away from the previous editor. Previously scrolling to a new section could leave a hidden field accepting keystrokes. Clicking Read VIN and typing added a letter to the local VIN. On Diagnostics the first letter of a custom PID name missed the visible field. On Units the arrow key missed the speed selector.

The link takes focus first, then transfers it to a suitable editor or an available selector with options. Otherwise focus stays on the link. Existing drafts survive. Switching sections does not submit requests, start imports or recordings, confirm consent or save preferences.

On Windows, `diagnostic_links_move_typing_between_the_lookup_and_the_custom_pid`, `vehicle_links_never_type_in_the_manual_vin_after_leaving_it` and `settings_links_preserve_drafts_and_move_arrows_away_from_inactive_fields` failed before the change and passed afterwards using pointer and key events on the Slint window. Two more cases cover enabled and unavailable selectors and the extra recording section without granting consent. To repeat the five cases, run `cargo test --locked --offline --features test-support core_boundary_tests::window::sections::` in `experiments/slint-preview`.

Repeated the local checks with Rust 1.100.0. Formatting, strict Clippy in both configurations, Rust tests, release builds, accessibility and packaging checks described above passed. Windows passed 169 default tests and 230 with test support, plus 144 Slint script tests. Linux passed 174 and 235, plus all 419 script tests. The 197 native captures on each system passed. All 192 Windows images at rest across two languages, two themes and three sizes were byte-identical to the previous revision.

- Windows x64 · SHA-256 `6b88906d0382d3d63324611d549100026b7576d1d4b209870f09995b17c7e39d`
- Linux x64 · SHA-256 `6240058a45983f35dffa8042119200889a0dd7894db45cdc3f0d91f2a1545e73`

## Limits and rollback

This PR covers Slint, verification and documentation. Storage, transport and authorization are unchanged. Revert `99c2b156`, `9f709799`, `2a806725`, `0d4e05f1` and `83da0dcf` in this order, to restore the previous presentation. The adaptive pane and chart changes are tested together in a separate temporary tree.

Actions remain disabled. Independent review, human accessibility and system palette evaluation, physical DPI checks, Windows installers, applicable CI and integration remain open. No vehicle test or release approval.

## December 30 · Navigation contrast (#498)

Each of the seven pages has one full-row target. A leading bar, heavier text and a tinted background identify selection. A double outline identifies focus. Selected text and icons measure 6.58∶1 in light mode and 9.09∶1 in dark mode. Inactive rows measure 11.21∶1 and 11.68∶1 respectively. Automatic palette values depend on the system.

Local Windows validation with Rust 1.100.0 and debug symbols disabled passed 230 test-support tests, 144 Slint script tests, 197 captures and the UI Automation smoke test. The geometry regression measures selection and focus after pointer exit before clicking the next icon. This separates the hover outline from selection after resizing. Revert this batch first to restore the previous buttons. Linux and packaging evidence above applies to the earlier revision.

## Sections and console · #498 · #530

Diagnostics, vehicle, settings and console sections now use a selected fill, underline and separate focus ring. Selected text reaches 10.12∶1 in light mode and 8.62∶1 in dark mode. The outline reaches at least 3.39∶1. Console jumps between entry, response and available codes preserve drafts without sending requests. The console_sections_preserve_drafts_and_move_focus_without_sending_a_read regression failed before the change and passed on Windows in the local composition with #531. Independent review and Linux validation remain pending.

## Demo and ECU responses · #498 · #530

Three destinations stay visible while scrolling through an active demo. Navigation preserves choices without repeating a request. The demo_sections_preserve_choices_without_requesting_another_sample regression failed before the change and passed in the local composition with #531.

Demo, vehicle and console use ResponseRow to separate long responses while retaining identifiers, values and units. Text reaches 13.16∶1 in light mode and 14.37∶1 in dark mode. The automatic scheme depends on system colours. Windows UI Automation exercises demo selection and console entry. Linux and independent review remain pending.

## Recording navigation and diagnostic contrast · #498 · #530

A complete recording with replay available exposes direct access to file, PID, codes and tests. The charts destination appears when traces exist. Navigation changes only scroll position and focus. The recording_sections_do_not_advance_the_file_or_change_the_selected_codes regression failed before the change and passed locally in combination with #531.

Diagnostic, console and recorded responses share the presentation of fault codes, missing ECU replies and incomplete tests. Recorded negative replies retain their text and code. Warning text on the response surface reaches 6.27∶1 in light mode and 10.14∶1 in dark mode. The automatic palette depends on the system. Windows verification uses synthetic data. Linux and independent review remain pending.

## Compare support by PID · #498 · #530

Under Vehicle and ECUs, ECU support jumps to the inventory when available. Choose a block and a PID to compare the same hexadecimal position across all ECUs. The first option restores the full block. Comparison uses the detached inventory without issuing a read. Switching blocks or disconnecting resets the selection. Unobserved blocks retain unknown status. Continuation bits stay outside the selector.

The comparing_one_pid_keeps_unseen_blocks_distinct_and_never_queries_the_vehicle regression covers both languages and distinguishes supported, unsupported and unknown. After language and source setup, the initial 960 × 540 snapshot failed to detect warning ink in the viewport. The section shortcut now prioritizes results and warning rows add a contrasting edge while retaining explanatory text. ECU scans, custom PID and recorded VIN, monitor, frame and OEM results share the same presentation. Synthetic Windows validation. Linux and independent review remain pending.

### 30 December · Readiness by ECU · #498 / #530

Long lists made incomplete monitors hard to find in Diagnostics, Console and Recordings. Each ECU now shows counts based on observed tests. The filter hides only complete and unsupported tests. It retains the malfunction indicator, code count, raw data, unknown states and missing replies. Replacing results restores the full list.

The readiness_focus_keeps_each_ecu_missing_reply_and_incomplete_monitor regression reduces 26 rows to five. Side-by-side actions overflowed in Portuguese at 960 × 540 with both panels open. Compact labels retain full accessible names. Local checks passed for 235 Windows Rust tests and 419 Linux script tests. F07.01 remains in progress pending Linux GUI checks and independent review.

### 30 December · Freeze frames by ECU · #498 / #530

Mixed replies made one ECU hard to follow in Diagnostics and Recordings. Each filter uses the original source key, retains rows with no identified ECU and reports the visible count. Filters are independent and reset when results change. Selection only reads the in-memory model. Warning rows share the contrast and edge treatment of other response cards. Separate replies may still describe different events.

The each_frame_keeps_its_request_and_query_time_across_settings_and_navigation test covers a genuine zero from the second ECU, a pending reply, no data and an invalid selection. The presentation check failed before the change and passed with the shared component. F07.01 remains in progress pending Linux GUI checks and independent review.

### 30 December · DTC replies · #498 / #530

Demo lacked the warning treatment used by Diagnostics. Console and Recordings now share the same component. Counts distinguish rows with codes, explicit zero, missing replies and unverified results. The optional filter hides only explicit zero replies and resets on model replacement. Category, source and omitted code counts remain intact. The dtc_focus_only_excludes_explicit_zero_replies test checks row order, retained evidence and the original model. F07.01 remains in progress. Local synthetic checks only.

### 30 December · Readings and original bytes · #498 / #530

Console and Demo presented missing replies like ordinary readings. Both now share the manual reading list. Replay also distinguishes warnings from errors. The byte filter only appears for eligible readings. Full detail remains the default. Selection does not change the file, the request or stored evidence.

The presentation check now covers the full and compact paths. The compact_readings_keep_zero_and_never_hide_negative_or_unattributed_bytes regression retains zero, the NRC and the reply without a source. Local checks passed for 237 Windows Rust tests and 419 Linux script tests. F07.01 remains in progress.

### 30 December · Mode 06 limits · #498 / #530

In Recordings, scaled readings and limits were difficult to distinguish from identifiers and raw bytes. The bar follows the numerical limits already provided by the core. A diamond locates the reading and text describes its position. The domain includes outliers. Coincident limits mark one point. Unknown scales and inverted limits retain textual evidence without drawing a misleading interval.

The numeric_bands_include_outliers_and_keep_unusable_limits_off_the_scale test covers signed readings, zero, extremes and unavailable scaling. The indicator establishes neither completion nor test outcome. F07.01 remains in progress.

### F07.01 · #498 · #530 · IN_PROGRESS

Identification can isolate one ECU when multiple sources respond. General evidence stays visible and a new scan restores all sources. Identification and recorded OEM results distinguish invalid or conflicting versions from missing data. Warning and error text on the row background has a calculated minimum contrast of 6.27:1 across both themes.

scan_selection_preserves_general_evidence_and_resets_on_replacement covers grouping, states and replacement. Local checks passed 239 Windows Rust tests and 419 Linux script tests. Full visual review remains open.

### PID support status · F07.01 · #498 · #530 · IN_PROGRESS

Vehicle and ECU, demo and console now summarize PID 00 results by status. Filtering retains protocol and source context. Totals count per-ECU responses without inferring valid measurements. Unknown status and unverified scales have text and warning emphasis, including sensor support.

capability_filter_keeps_protocol_warnings_and_separates_uncertain_scales covers four choices and the full list. Local checks passed 240 Windows Rust tests and 419 Linux script tests. Full visual review remains open.

### Recorded Mode 01 replies · F07.01 · #498 · #530 · IN_PROGRESS

Replay can isolate one ECU and focus on warnings. Unattributed responses remain in every selection and error bytes stay visible. A new response restores all sources and clears the warnings filter.

replay_filters_preserve_unattributed_responses_and_negative_bytes checks selection, negative response bytes and reset. Local checks passed 241 Windows Rust tests and 419 Linux script tests. Linux GUI validation remains open.

### DTC replies by ECU · #498 · #530 · F07.01 · IN_PROGRESS

One reply with five codes occupied two rows and counted as two replies. Extra rows now carry a continuation flag. Diagnostics, demo, recordings and console can select one responding ECU while retaining missing or unverified replies. Changing source resets the zero-code filter.

dtc_display_rows_preserve_source_codes_omitted_count_and_missing_reply covers continuation flags. dtc_source_filter_counts_replies_once_and_keeps_missing_sources checks totals and filters. Local checks passed 242 Windows Rust tests and 419 Linux script tests. Linux GUI validation remains open.

### Mode 06 triage · F07.01 · #498 · #530 · IN_PROGRESS

Recorded results can be filtered by ECU with counts by numeric position in the available rows. The warnings view retains outliers, incomparable readings, uncertain support and missing replies for the selection. Inverted limits and partial lists receive text emphasis. A reading inside the range does not establish completion.

mode06_filters_preserve_repeated_tests_and_uncertain_support covers repeated tests, sources, uncertain support and filter reset. Local checks passed 243 Windows Rust tests and 419 Linux script tests. Linux GUI validation remains open.

### Response triage · F07.01 · #498 · #530 · IN_PROGRESS

Manual readings, demo, console and custom PIDs now distinguish readings, invalid measurements, missing replies and other responses needing review. New responses reset the filter. Unattributed responses keep their bytes. Failed conversions retain the original value with warning emphasis.

response_review_keeps_unknown_sources_and_conversion_failures_separate_from_zero covers zero, missing sources, conversions and errors. 244 Windows Rust tests and 419 Linux script tests passed. Linux UI validation and contrast review remain open.

### Recorded warnings · F07.01 · #498 · #530 · IN_PROGRESS

The ECU filter already separated warnings from readings. Reviewers can now select negative replies, pending replies, empty or NO DATA responses, scale details and readings without a source. Each option shows a count. Empty selections explain how to restore other responses. Changing source or recording resets the selection.

replay_filters_preserve_unattributed_responses_and_negative_bytes covers combined filters, recordings with only warnings and reset. The control height test caught the missing shared height and passed after correction. 419 Linux script tests passed. Linux GUI validation remains open.

### Legacy unit choices · F22.05–08 · #498 · #530 · IN_PROGRESS

All six choices show the imported unit and local override. Preview stages Auto until Save. It preserves unfinished edits and does not connect. imported_units_are_a_reversible_draft_and_never_replace_an_unfinished_edit covers refusal, preview and discard.

245 Windows Rust tests and 419 Linux script tests passed. Combined with #531, tree 458c24708cad1af7ad326cb76638ba9c612c206e passed 384 Windows Rust tests, UI Automation and 817 captures. The development executable with staged resources and a synthetic profile passed --smoke-test --verify-upgrade, rejected an inconsistent backup and preserved the profile hashes. The offline Linux build passed --smoke-test under Xvfb (XDG settings bus unavailable warning) and the Weston smoke using the development binary path.

F22.09 remains blocked. This evidence does not establish clean installation, distinct-version upgrade, rollback, comparative performance, complete data and dialog parity, independent review or physical acceptance. Keep Tauri operational.

### Action and consent contrast · F07.01/F22 · #498 · #530 · IN_PROGRESS

Unavailable buttons use text contrast of 5.60:1 in light mode and 7.23:1 in dark mode. Focus and accessible action share one control. The restore warning stays available in both states. Only the active checkbox can change consent.

`unavailable_actions_keep_their_own_readable_face_in_both_schemes`, 419 Linux script tests and Windows automation with #531 passed. X11 and Wayland started on Linux. AT-SPI lost a node during Ctrl+3 while the application remained active. A repeat passed all seven pages. Transition stability remains unproven.

### Locked fields and keyboard inspection · F07.01/F22 · #498 · #530 · IN_PROGRESS

Locked choices and inputs share the unavailable button mark, fill and edge. The native editor retains its value and semantics. `locked_connection_choices_keep_their_values_and_change_surface_in_both_themes` compares states with populated options.

The AT-SPI reader resolves each subtree before requesting its next sibling. Result order, retries, node count, depth and deadlines are preserved. `test_reads_each_child_before_a_sibling_can_invalidate_it` failed before and passed after the change. Linux passed 420 script tests and Windows passed 145 Slint script tests. The combined Linux run with #531 passed all seven pages in isolation. Timeline inspection timed out under load. Stability remains unproven.

### Alert severity and result contrast · F07.01/F22 · #498 · #530 · IN_PROGRESS

Card edges reach at least 3.75:1 against the panel. Warning triangles and error octagons accompany the text. Text contrast on the light panel is 5.34:1 and 5.59:1 respectively. `live_chart_alerts_render_separate_warning_and_error_marks` checks all four rendered states.

The Linux smoke lost a descendant while opening Settings. The harness now queries the AT-SPI provider for children instead of reusing cached child lists. `test_registered_app_reads_current_children_after_a_page_change` failed before and passed after the change. Three isolated sessions with #531 passed all seven pages without changing deadlines or retries. Recovery from replaced elements was still observed. Windows acceptance and independent review remain pending.

### Console selection · F07.01/F22 · #498 · #530 · IN_PROGRESS

Code and description share one button. A tick identifies the current draft. Minimum contrast across both explicit themes is 8.62:1 for the code, 6.58:1 for the selected description and 5.60:1 when unavailable.

`console_description_fills_the_draft_without_submitting` clicks the description, verifies 0100 and edits the field by keyboard without submitting. Its first run exposed a missing callback in the test window. The corrected test uses the Rust editor. With #531, Linux passed 396 Rust and 457 script tests. Windows passed 146 script tests. Native Windows acceptance and independent review remain open.

### Results by status · F07.01/F22 · #498 · #530 · IN_PROGRESS

Support, reading and readiness results use four columns on the same scale. In narrow panes a proportional strip accompanies the text. Reading the scroll viewport width avoids a layout cycle. Counts keep their original meaning with active filters.

`capability_filter_keeps_protocol_warnings_and_separates_uncertain_scales` checks all four proportions with the connection pane open and closed. Both explicit themes provide at least 5.34:1 text contrast on the card and 4.82:1 for bars against the track. Windows native acceptance and independent review remain open.

### Looking up reported DTCs · F07.01/F22 · #498 · #530 · IN_PROGRESS

Diagnostics, demo, recordings and console can look up reported codes in the offline catalogue. The action updates the diagnostic search and displays the reference in place. The selector removes duplicates while preserving continuation rows, source and warnings in the results. The summary distinguishes replies with codes, zero codes, missing replies and unverified results.

`dtc_source_filter_counts_replies_once_and_keeps_missing_sources` verifies that the selector respects the source filter, excludes invalid entries and retains missing replies. Windows acceptance and independent review remain open.

### Recording limits and navigation · F07.01/F22 · #498 · #530 · IN_PROGRESS

Light separator contrast rose from 1.26 to 3.41 on panels and reached 3.73 on surfaces. The active underline is three times as thick. Recording now separates exchange count, JSON Lines bytes and storage including the conversion reserve. Indicators emphasize 90% without changing stop decisions, consent or files.

The regression in `test_slint_theme_contrast.py` failed on both backgrounds before the fix and passed afterwards. All 51 Linux core recording tests passed. ADR-001 acceptance remains open.

### Result legends · F07.01/F22 · #498 · #530 · IN_PROGRESS

The compact strip had no direct category keys. The grid pairs each count with its category and uses an empty square for zero. Diagnostics, readiness, PID support and readings share the legend. The accessible summary retains the numbers and the bar keeps its overall scale. The support regression checks all four keys and proportions at both widths.

### Console search · F07.01/F22 · #498 · #530 · IN_PROGRESS

Search filters the 13 existing codes by code and words from translated descriptions. A counter shows visible matches and clearing returns focus to search. Blocked reads use the shared warning symbols and contrast. Search is local and separate from editing and submission. The regression in `window/sections.rs` checks both languages, draft preservation and absence of commands.

### Paged response review · F07.01/F22 · #498 · #530 · IN_PROGRESS

Review applies source and warning filters first. Each page shows up to eight responses, its row range and its position in the filtered result. Changing source, category or recording returns to the first page. The raw byte control for valid readings retains its context across pages. The regression `recorded_pages_keep_warning_bytes_and_reset_after_filtering` checks the partial last page, order and negative response bytes.

### VIN responses by ECU · F07.01/F22 · #498 · #530 · IN_PROGRESS

Vehicle and Console now share counts for VIN replies, missing replies and unreported support. Summary labels stay readable without colour. Minimum explicit text contrast across panel and surface is 5.34:1 in light mode and 7.05:1 in dark mode. The console requires a matching completed command and only 0902 can count VIN values. The session already clears prior observations. The presentation regression injects mismatched state and checks that the summary contains no VIN.

Local combined validation (tree `03c3428457c539609a28c5e802dab08cb09b07c0` before notes). In the preview, `cargo test --locked --offline --features test-support` passed 402 tests on Windows and 407 on Linux. All 457 Python tests passed on Linux, as did five private portal dialogs. The intermittent AT-SPI duplication did not reproduce here. Simulated evidence only. Release, installer, comparative performance, independent review and vehicle acceptance remain pending.

### Mode 01 comparison map · F07.01/F22 · #498 · #530 · IN_PROGRESS

Each of the 31 data positions in a block shows supported, unsupported and unknown ECU reports. The bitmap continuation bit is excluded. Select a column or use the keyboard selector to compare individual ECUs. Buttons cycle through positive and conflicting reports. Missing blocks never constitute a disagreement. The map separates adjacent segments with the plot background. The lowest explicit mark contrast against that background is 6.27:1 in light mode and 9.61:1 in dark mode. The test `comparing_one_pid_keeps_unseen_blocks_distinct_and_never_queries_the_vehicle` selects a rendered column, resets it and checks block changes, translations and disconnection.

Local combined tree `bb6b6ae8d21437c554a353bb02c85c0baaa83d9d` before notes. In the preview, `cargo test --locked --offline --features test-support` passed 403 tests on Windows and 408 on Linux. All 457 Python tests passed on Linux. Synthetic data only. Production builds, installers, comparative performance, review and vehicle acceptance remain pending.

After cancelling the OEM folder dialog, the same navigation proxy appeared at `application/0/3/2` and `application/0/4/2`. The reader rejects an invalidated traversal only after confirming the old window position changed and the new one still holds that proxy. Existing recovery bounds and deadlines apply. Stable duplicate proxies and distinct duplicate buttons still fail. The insertion regression exercised recovery. Three final private runs passed all five dialogs each without triggering it. The combined Linux script suite passed 459 tests including two new regressions.

### Search across vehicle catalogue sections · F07.01/F22 · #498 · #530 · IN_PROGRESS

Search matches terms across translated field names and displayed values in all six sections. Clearing the query restores the selected section. A separate filter keeps only fields with a single value, including zero. Ambiguity and missing data remain distinct from invalid and unreadable fields. The lowest explicit result text contrast against the panel is 5.34:1 in light mode and 7.05:1 in dark mode. The test `catalogue_search_tracks_language_section_and_missing_values_without_another_lookup` checks language and original-value changes, hidden data, oversized input and offline filtering.

Combined code tree `6986ea5aa43872ef7786ccb4111caea834ecbda7` before the evidence update. Windows startup smoke and UI Automation passed, including switching at the missing reading at 12 s without advancing playback. Synthetic evidence only. Release builds, clean install and upgrade, rollback, comparative performance, review and vehicle acceptance remain pending.

### Read console filters · F07.01/F22 · #498 · #530 · IN_PROGRESS

The console filters 13 read codes by category and search term without editing the draft or issuing requests. Explicit card fills give minimum text contrast of 5.60:1 in light mode and 7.23:1 in dark mode. Console tests cover both languages and the selected description background.

Combined tree before the final notes. Synthetic data only. Release, upgrade, rollback, review and vehicle acceptance remain pending. 91376718b67baf9c982c16ff3e074fb68f5f28bb · cargo test --locked --offline --features test-support · Windows 404 · Linux 409.

### Reporting ECUs · #498 · #530 · F07.01/F22 · IN_PROGRESS

Diagnostics, demo, recordings and console identify the sources of each selected code without counting continuations twice or attributing missing replies. Replies without an identifier show an unknown source. Contrast is 10.12:1 in light mode and 8.62:1 in dark mode.

64967d812ae441326c8ae83837eee4f4ee72ef80 · cargo test --locked --offline --features test-support · Windows 404 · Linux 409 · Synthetic data. F22.09 acceptance remains pending.

### Readiness by ECU · #498 · #530 · F07.01/F22 · IN_PROGRESS

Diagnostics, recordings and console can focus monitor details on one ECU. Other summaries, incomplete or unknown monitors and missing replies remain visible. Invalid selection restores all rows. Unknown sources are explicit.

c641708c01c477b6029c68059becc3324939a6c2 · cargo test --locked --offline --features test-support · Windows 405 · Linux 410. The startup test with --verify-upgrade preserved five synthetic files and rejected an inconsistent backup on both systems. Development builds without installation. F22.09 acceptance remains pending.

### Recorded byte search · #498 · #530 · F07.01/F22 · IN_PROGRESS

Search accepts one to four whole bytes, preserves source and warning filters and resets pagination. A replacement response clears the query. Tests cover invalid input, original bytes and no recording advancement.

c4431fc1d672f7c54b10787b8dc324487886cda5 · cargo test --locked --offline --features test-support · Windows 406 · Linux 411. Local development builds. The portable Windows ZIP preserved the synthetic profile. On Linux, check_debian compared against 27754595a4df5c2b27800ee27d4da56f270873b2, rejected an invalid update and verified installation, upgrade, recovery by reinstall and removal. Production packages and F22.09 acceptance remain pending.

### Restore one unit · #498 · #530 · F07.01/F22 · IN_PROGRESS

Each unit can return to its saved choice without discarding other edits. A live count announces pending edits. The test restores one of six imported choices without saving. Warning text on the surface reaches 5.84:1 in light mode and 9.57:1 in dark mode.

d514bdafadbfca1a9f6aec422f2ee185645cb5c4 · cargo test --locked --offline --features test-support · Windows 406 · Linux 411 · Python 459. Local optimized packages checked with scripts/ci/slint_package.py (ZIP and private DEB). F22.09 remains pending.

### Frame 00 by ECU · #498 · #530 · F07.01/F22 · IN_PROGRESS

Manual and recorded frames share review counts and optional filtering. A source or model change clears the filter. Unassigned failures remain visible.

c51bc392907a7487c58efa2a4d30847d00455055 · cargo test --locked --offline --features test-support · Windows 406 · Linux 411 · Python 459. Local optimized packages checked with scripts/ci/slint_package.py (ZIP and private DEB). Windows UI Automation, AT-SPI (seven pages), X11 and Wayland passed locally. F22.09 remains pending.

### Mode 06 limits · #498 · #530 · F07.01/F22 · IN_PROGRESS

Four labelled counts per source distinguish below, within, above and unavailable. Numerical filtering combines with warnings and resets on source changes. Limits do not imply a test verdict.

86bb206cb56129b9e97ecec475eb5dc6dfead9e1 · cargo test --locked --offline --features test-support · Windows 407 · Linux 412 · Python 459. Local optimized packages checked with scripts/ci/slint_package.py (ZIP and private DEB). Windows UI Automation, AT-SPI, X11 and Wayland passed locally. F22.09 remains pending.

### Offline OEM review · #498 · #530 · F07.01/F22 · IN_PROGRESS

The OEM shortcut in recordings opens per-ECU review. Profile headings delimit sources. Filtering can hide verified-length values while preserving truncation and unreadable record warnings. Missing profiles receive an explicit warning.

565cb9d8ee21cbf4dfa6d43fb8dbbdad6727055f · cargo test --locked --offline --features test-support · Windows 408 · Linux 413 · Python Linux 459. Python Windows (#531) 178 failures / 61 errors / 5 skipped. Local optimized packages checked with scripts/ci/slint_package.py (ZIP and private DEB). Windows UI Automation, AT-SPI, X11 and Wayland passed locally. Linux automated matrix of 817 captures. F22.09 remains pending.

### OEM search and field contrast · #498 · #530 · F07.01/F22 · IN_PROGRESS

Search by name, DID or unit retains headings and global warnings. Minimum calculated input border contrast against theme surfaces is 3.75:1 at rest and 5.60:1 with focus.

ced752fc1973d7f8a393f7eaacd977d2be2fbbef · cargo test --locked --offline --features test-support · Windows 408 · Linux 413 · Python Linux 460. Local debug builds with Windows UI Automation, AT-SPI and X11. F22.09 remains pending.

### DTC and identification review · #498 · #530 · F07.01/F22 · IN_PROGRESS

Identification separates confirmed codes from zero-code replies and supports per-ECU alert review. All four DTC panels preserve continuations, missing and unverified replies when focusing on a code.

bb17a8c9d3ab0f0e48deeb7aa7ecbc105e306fb3 · cargo test --locked --offline --features test-support · Windows 409 · Linux 414 · Python Linux 460. Local debug builds with Windows UI Automation, AT-SPI and X11. A baseline Linux unit preferences save failure did not recur in ten isolated runs. Cause unconfirmed. F22.09 remains pending.

### Read selection, search and unit preferences · #498 · #530 · F07.01/F22 · IN_PROGRESS

Read selection shows the chosen operation and search respects byte order. Portuguese labels support accent-insensitive search in console and OEM results. A duplicate handle reproduced a persistent unit file lock on Linux. Explicit unlock ends the transaction. Nine preference tests passed ten times. Earlier failures may have other causes.

74dfdabd757caa973c8ffd1fcdb440fa7ec1ce73 · cargo test --locked --offline --features test-support · Windows 409 · Linux 414 · Python Linux 460. Local debug builds with Windows UI Automation, AT-SPI and X11. F22.09 remains pending.

### Readiness comparison by monitor · #498 · #530 · F07.01/F22 · IN_PROGRESS

Diagnostics, recordings and console group differing results by monitor across identified ECUs. Full evidence remains available. Unknown states have distinct wording and emphasis.

2e647f62bcb1ffb1306d22488e0faf29a6704bc3 · cargo test --locked --offline --features test-support · Windows 409 · Linux 414 · Python Linux 460. Local debug builds with Windows UI Automation, AT-SPI and X11. F22.09 remains pending.

### Selector navigation and contrast · #498 · #530 · F07.01/F22 · IN_PROGRESS

Page Up and Page Down step through choices. Menu height accounts for both margins. Long lists show selection position. Selected text contrast is 10.12:1 in light mode and 8.62:1 in dark mode. Local viewport checks covered seven pages in PT and EN, light and dark, 1024×768 and 1440×880. Physical DPI remains unverified.

8fd3bc1c54983bd5992da940e7a2cfe583258b2a · cargo test --locked --offline --features test-support · Windows 409 · Linux 414 · Python Linux 460. Local debug builds with Windows UI Automation, AT-SPI and X11. F22.09 remains pending.

### PID support by ECU · #498 · #530 · F07.01/F22 · IN_PROGRESS

Comparison preserves totals and protocol warnings. It groups differing PID states across distinct identified ECUs. Unverified scales use the same error ink in the summary and detail.

17bd2a789c58b03d68ef8567d0e92a2f6f458cb5 · cargo test --locked --offline --features test-support · Windows 410 · Linux 415 · Python Linux 460. Local debug builds with Windows UI Automation, AT-SPI and X11. F22.09 remains pending.

### Codes shared by multiple ECUs · #498 · #530 · F07.01/F22 · IN_PROGRESS

Across four DTC views the lookup filter includes only valid codes reported by multiple identified ECUs. Continuations from one ECU do not duplicate sources and totals remain visible.

f04d01dfdf33f89f470611956378c90d5d79d465 · cargo test --locked --offline --features test-support · Windows 411 · Linux 416 · Python Linux 460. Local debug builds with Windows UI Automation, AT-SPI and X11. F22.09 remains pending.

### Direct filters in recorded tests · #498 · #530 · F07.01/F22 · IN_PROGRESS

Mode 06 bars show fractions and filter by pointer or keyboard. A second activation clears the category. Clearing filters preserves the selected ECUs. The test activates the rendered bar and verifies the resulting list.

4b11f55908af000daf2e201a05830a342c5db3c2 · cargo test --locked --offline --features test-support · Windows 411 · Linux 416 · Python Linux 460. Local debug builds with Windows UI Automation, AT-SPI and X11. F22.09 remains pending.

### Byte positions in recordings · #498 · #530 · F07.01/F22 · IN_PROGRESS

Search can match only the start of a response. Each badge gives the first one-based match position and counts overlapping occurrences. Original replies and warnings stay visible.

215821b0030d1fd05bc7652d4e34c3c7decfb4df · cargo test --locked --offline --features test-support · Windows 411 · Linux 416 · Python Linux 460. Local debug builds with Windows UI Automation, AT-SPI and X11. F22.09 remains pending.

### Keyboard navigation · #498 · #530 · F07.01/F22 · IN_PROGRESS

Up, Down, Home and End move focus across the seven menu entries. The chevron marks the destination and the solid bar marks the open page. Only Enter or Space activates the focused page from the menu keyboard handler.

2e40032fda138569ba570eb86b3d0381e2b42dd3 · cargo test --locked --offline --features test-support · Windows 412 · Linux 417 · Python Linux 461 · F22.09 IN_PROGRESS.

### Shared alerts · #498 · #530 · F07.01/F22 · IN_PROGRESS

Shared alerts expose the same localized severity and message to sighted and screen reader users. Only the icon uses severity ink. The warning and error screenshot test checks that the message uses independent ink.

b66598631f5343957f6b1891ec09de476565794e · cargo test --locked --offline --features test-support · Windows 413 · Linux 418 · Python Linux 461 · F22.09 IN_PROGRESS.
