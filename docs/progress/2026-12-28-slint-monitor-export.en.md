# Saving a Slint monitor selection

**IN_PROGRESS** · F08.05 and F22.05–06 · [#511](https://github.com/croquete1/obdium/issues/511) · Built on the [live monitor in PR #510](https://github.com/croquete1/obdium/pull/510).

## Offline walkthrough

1. Open **Live data** with Ctrl+1. Select **Live monitor**, start the synthetic demo, select all parameters and start simulated monitoring.
2. Choose the ECU, layout and range. The comparison view also supports isolating one trace.
3. Choose **Pause monitoring** or **Stop monitoring**. Allow any in-flight request to finish. Save the readings or chart before starting a new selection.
4. Choose a new local file in a directory that supports hard links. The selection expires after five minutes. Saving leaves the retained series in memory.

CSV, JSON and TXT contain the full retained history in canonical units unless **Current chart only** is checked. This option applies the current ECU filter, page, isolated trace and 15, 30 or 60 point window. PNG always uses that scope and the display units. An isolated trace uses its own time range. No export reconstructs points that have already left the bounded history.

## File contract

- CSV is UTF-8 with comma separators, CRLF line endings and a decimal point. Text fields are quoted. A fixed PID prefix preserves leading zeros in spreadsheet imports. Only typed numbers can carry a minus sign. Text containing control characters, formula prefixes or leading whitespace is rejected.
- JSON uses `obdium.monitor.v1`. Each series names a service/PID, source ECU, canonical unit and target interval in seconds. The last read age and duration are in nanoseconds when available. `completed_reads_in_run` counts all accepted reads across the run. A single read can have multiple responding ECUs.
- TXT and CSV order timed entries oldest first. An outstanding `waiting` signal with no observation follows the timed entries. A final `missing` reply carries no value. A genuine zero remains numeric.
- `selected_utc` is the computer's selection time. Each `age_ns` is a monotonic offset backwards from selection. `gap_after` marks one or more missing replies or a pause. No wall timestamp is manufactured for these discontinuities.
- PNG uses a separate software surface and the same Slint chart components, in a light print layout. The figure includes the selection time and provenance. No desktop or application window is captured.

The output omits raw replies, port names, VIN, paths and free-form descriptions. Review times and driving patterns before sharing. All formats mark simulated data. The local publication limit is 8 MiB per file.

## Selection lifetime and recovery

A monitor stopped during an outstanding probe used to forget that probe, leaving an older chart visible after a network change. Stop now keeps just enough information to check the returning probe. A different source set, protocol or changed support retires the chart without dispatching a measurement. A separate foreground probe keeps its own checkpoint.

An export worker cannot keep a session alive. The same selection deadline as diagnostic reports applies before publication. Resuming the acquisition, replacing the demo, starting another diagnostic transaction or disconnecting retires the selection. One export can run at a time. A synced, verified file is linked exclusively into the selected directory. A post-link failure is reported as unverified. Inspect the destination before trying again.

## Verification and dependencies

The Slint tests read the actual CSV, JSON, TXT and PNG bytes. Regressions cover two ECUs, an isolated and zoomed trace, a zero, gaps, negative numbers, malformed text, an occupied file, a cancelled picker, session replacement, and all 128 series of 60 points. The clock, synthetic worker and selected paths are controlled in tests. No vehicle or real adapter is used.

PNG encoding uses `png 0.18.1`, already locked for the Slint preview. RFC 3339 selection times use `time 0.3.55` with formatting support. The newly locked packages match the existing repository versions and registry checksums for `time`, `time-core`, `time-macros`, `powerfmt`, `deranged` and `num-conv`. The cached packages carry MIT or Apache-2.0 licences. The Windows inventory reports 558 locked entries and 346 target graph entries. The distribution review must retain the applicable notices.

Persistent-session export depends on F08.04. Platform acceptance, independent review and integration remain open.
