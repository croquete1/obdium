# F22.05–08 — Native live chart elapsed span

**Status:** IN_PROGRESS · issues [#26](https://github.com/croquete1/obdium/issues/26) and [#462](https://github.com/croquete1/obdium/issues/462) · no physical validation

## Behavior

The Slint live chart model now reports the monotonic elapsed span between the oldest and newest observed sample in each ECU/PID series. It derives the interval from the `Instant` values already stored in `LiveHistory`. The UI formats the number with the existing locale-aware measurement callback, showing seconds to three decimal places for spans of at least one second and milliseconds for shorter spans. A single observed sample keeps the existing “no time axis” text. Read order remains explicit; the display does not assign timestamps to missing replies or gaps.

The plot still spaces positions by read order. The elapsed span describes the actual duration between the endpoint observations and does not establish a time-scaled x axis or per-sample labels.

## Regression evidence

- The shared nine-position trace includes two no-data gaps and verifies an 8.000-second interval between its first and latest observed samples.
- The multi-ECU regression checks an independent 2.000-second span for CAN 7E8 and 0.000 seconds for the single-sample CAN 7E9 series.
- A dedicated regression confirms that a 250-millisecond span displays as 250.000 ms instead of rounding to zero seconds.
- The 61-input capacity probe verifies that the retained 60-sample window spans 59.000 seconds in the Slint model and UI.
- The native translation smoke checks PT-PT plural interval strings in seconds and milliseconds, plus the single-sample case. The translation suite checks all existing Slint translations.

## Limits

This adds truthful temporal context to the native chart. It does not close #462: the chart geometry remains in read order, and equivalent visible latency in a packaged Tauri/WebView2 host is not measured. `take_snapshot()` still measures a software-renderer snapshot, not compositor presentation. No adapter or vehicle was used and no ECU command was sent.
