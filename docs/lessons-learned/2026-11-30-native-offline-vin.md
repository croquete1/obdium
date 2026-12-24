# Offline VIN inspection in Slint

[Português (Portugal)](2026-11-30-native-offline-vin.pt-PT.md) · F22.06 · [#86](https://github.com/croquete1/obdium/pull/86) · [#26](https://github.com/croquete1/obdium/issues/26)

The original preview handled VIN inspection as an English string. The current workbench carries a typed result so the user can change languages without decoding again. Editing the input clears all previous segments. Clearing the field also clears the result.

In **Vehicle and ECUs**, enter a VIN manually and press **Enter** or **Check VIN**. The app displays WMI, VDS and VIS after alphabet and length checks. A mismatch shows the expected and entered check digits. A matching digit cannot establish identity or confirm that the rule applies to this vehicle.

`VIN::new_offline` reuses the shared validator and skips path discovery and SQLite. No adapter request, recording, network lookup or persisted VIN is involved. Keep this path separate from live VIN responses. The core and presentation tests cover invalid alphabets, an extended WMI and mismatches. The window smoke checks language changes and stale results.
