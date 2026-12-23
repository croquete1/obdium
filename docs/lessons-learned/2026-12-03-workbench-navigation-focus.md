# Workbench navigation focus — 2026-12-03

[Português (Portugal)](2026-12-03-workbench-navigation-focus.pt-PT.md)

F22.06 / #26 / PR #131. User-reported Windows screenshot: activate Diagnostics, then click Vehicle and ECUs. The latter is blue and the main content changes, but the former retains a black focus outline. Selection is already single-valued (workbench-page); keyboard focus is separate.

Slint 1.19.1 Fluent Button forwards focus to its FocusScope; that scope has zero width so pointer clicks do not automatically focus it. The clicked callback previously set only workbench-page. Assign stable element IDs to the six navigation buttons and call the activated button's focus() in its clicked callback after updating the page. Keyboard/accessibility activation uses the same callback. Do not remove the native focus border or disable Tab traversal. A later intentional Tab movement may focus an unselected button; that is valid keyboard navigation, not a second selection.

Local regression: exact navigation source excerpt reconstructed from the fetched file; original fails the six page subtests and focus-call count, candidate passes. This is a structural check, not a rendered GUI or compiler test. No Rust runtime, localization, diagnostic callbacks, dependencies, transport or ECU operations changed.

Acceptance before merge: run the existing exact-head CI and native Slint build/smoke on Windows and Linux. In the actual application with no vehicle connected, Tab to Diagnostics, activate with Enter, click Vehicle and ECUs, then click all other sections including reverse direction. Verify one selected page, selected control receives focus on activation, previous outline disappears, Tab/Shift+Tab retain visible focus, Space/Enter activate, and screen-reader labels remain available. Repeat with both themes and PT-PT/English. Verify at the minimum supported window size. No hardware needed. Keep draft until actual rendered validation. Propagate only this navigation change and regression to downstream #141/#122 and descendants after coordination and exact-head validation; preserve their accessibility and diagnostic changes.

References: https://github.com/slint-ui/slint/blob/v1.19.1/internal/compiler/widgets/fluent/button.slint and https://docs.slint.dev/latest/docs/slint/guide/development/focus/ .
