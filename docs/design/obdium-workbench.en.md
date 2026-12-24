# OBDium — native technical workbench

[Português (Portugal)](obdium-workbench.md)

**IN_PROGRESS (candidate)**, F22.06 / #26. On 02/12/2026 the maintainer chose concept C (technical workbench), compact navigation from A, a custom palette and a collapsible connection panel. Avoid generic web dashboard styling.

## Identity and components

`experiments/slint-preview/ui/workbench-theme.slint` defines the palette through the `WorkbenchTheme` global and `WorkbenchHeading` component. Standard widgets retain native Slint styling, including focus and disabled states. No gradients, neon, decorative shadows, emoji or web dependencies.

| Role | Dark | Light |
|---|---|---|
| Header | #173B46 | #173B46 |
| Workspace | #1B2227 | #F5F7F8 |
| Panels | #242E34 | #E7EEF0 |
| Dividers | #3B4B53 | #CAD6DB |
| Text | #E5EDF0 | #25323A |
| Accent and graph | #79CAD2 | #166675 |
| Response observed | #8DD4AB | #24613D |
| Warning | #F2BF75 | #87551D |
| Failure | #F2A5A4 | #A43838 |

Appearance in Settings offers System/Light/Dark through Palette.color-scheme. This choice is temporary. Styles that omit scheme information use the native palette without guessing contrast. Support depends on backend and style. See https://docs.slint.dev/latest/docs/slint/reference/std-widgets/globals/palette/ and https://docs.slint.dev/latest/docs/slint/reference/std-widgets/basic-widgets/button/. Green signals an observed response. It guarantees neither vehicle health nor current communication. Colour supplements text. Unknown values, errors, zero and synthetic data remain distinct.

## Organisation

- A teal header and native status remain visible, including typed failures.
- Disconnect and cancel remain available in the top bar when the session permits, even with the panel collapsed.
- Connection includes explicit port, speed and protocol selection, validation, connection and probing. Hidden components remain instantiated to retain choices. Hidden controls have an additional disabling condition.
- Six areas cover live data, diagnostics (DTC/readiness), vehicle and ECUs (capabilities/VIN), synthetic demo, offline recordings and settings (appearance/language/preferences). Recordings do not enable replay.
- Preferred window size is 1440 × 850 with a proposed minimum of 1120 × 600 px. Manual inspection covered 1440 × 880 and 1120 × 600. Other sizes and DPI require actual tests.

## Provenance and safety

Base #128 `196f8d5d03c86ff8b6be8708e31338df1b0a512d` includes offline recordings and typed errors from #126. The remote PR branch is `feat/slint-professional-workbench` and the local synchronisation candidate is `codex/slint-professional-workbench-sync2`. The work reorganises the actual Slint file without HTML mock-ups or changes to Rust, dependencies, callbacks, public models, transport or data. Structural comparison of `main.slint` with #128 confirmed 149 unchanged public property declarations, 20 callbacks and 30 `root` calls. Added 14 PT-PT translations. Compilation, accessibility and vehicle behaviour require separate evidence.

## Local validation and outstanding acceptance

On Windows, code commit `541579b8a2a0048ae6a6d8e04e9a4264c230b3d9` passed 301 core + 9 bridge tests, 75 Slint tests, strict backend/preview Clippy, Rustfmt, 13 Python tests, House Rules and native release smoke testing. PR #127 Docker Linux validation on the same snapshot passed 302 core + 9 bridge tests, 75 Slint tests, Clippy, Rustfmt, release builds, dependency boundaries, X11/Xvfb smoke and 13 Python tests/House Rules. `core-probe` remained `SKIP` due to a missing manifest. The Xvfb D-Bus warning allowed smoke testing to finish. Window inspection covered 1440×880 and 1120×600. Tab showed visible focus and switching to PT-PT updated the interface. No vehicle operation started.

Integration still requires hosted CI on the exact pushed HEAD and independent review. Outstanding inspection and acceptance cover

- port/baud/protocol selection after collapsing and expanding, Tab/Shift+Tab order, menus, hidden controls and disconnect/cancel during a session
- disconnected, error and synthetic states, offline import, legacy preferences and data recovery
- complete EN/PT-PT translation, light/dark/system themes, widget contrast and long text
- 100/125/150/200% DPI, maximised windows, screen reader and Wayland
- clean installation, upgrade, data preservation and rollback on Windows/Linux.

No physical tests ran. Visual validation is partial. Accessibility and overall acceptance remain open. To roll back, revert these presentation commits. Keep Tauri operational until full migration parity and acceptance. Avoid additional dependencies and duplication of the final interface.
