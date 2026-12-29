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

## Limits and rollback

This PR covers Slint, verification and documentation. Storage, transport and authorization are unchanged. Revert `0d4e05f1`, then `83da0dcf`, to restore the previous presentation. The adaptive pane and chart changes are tested together in a separate temporary tree.

Actions remain disabled. Independent review, human accessibility and system palette evaluation, physical DPI checks, Windows installers, applicable CI and integration remain open. No vehicle test or release approval.
