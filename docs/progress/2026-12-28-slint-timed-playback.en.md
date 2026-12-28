# Slint recording timeline

F08.06 · F22.05–06 · [#513](https://github.com/croquete1/obdium/issues/513) · IN_PROGRESS

## Review a recording

1. Press **Ctrl+5** and choose **Monitor timeline…**. **Try an example** runs
   without an adapter. It shows six traces from two ECUs at 29 instants over
   56 seconds.
2. Choose **Open monitor JSON…** to review a
   [monitor export](2026-12-28-slint-monitor-export.en.md) or a sharing copy.
   The origin label reports the file's claim. The player cannot verify the
   ECU's identity or the accuracy of the measurements.
3. Playback starts paused at the first available instant. **Previous** and
   **Next** advance across distinct instants. Simultaneous readings move
   together. **Start**, **End** and the position slider also pause playback.
   A single instant can be inspected with the clock stopped.
4. Press **Play** and select a rate from 0.25× to 8×. The monotonic clock
   excludes pauses. Leaving the timeline pauses playback. **Return to timeline**
   retains the position and filters. **Close file** releases the in-memory
   recording and keeps the original on disk.

**Import request recording…** remains available on **Offline recordings**.
Older request logs without a shared clock retain their independent per-PID
reader. The timeline cannot open an adapter, send commands or populate a
diagnostic session's history. An active session keeps its status and stop
controls.

## Reading the chart

At 960 × 540 with the menu open, a summary beside the chart lists the
readings on the current page. During an active connection the adapter panel
keeps its place and the header identifies the replay source. If a replacement
file opens while you are on a different page, its first readings and its
origin appear together when you return.

The slider follows the file clock. The cursor buttons near the filters step
through positions in each trace's 15, 30 or 60 sample window. Moving the
cursor pauses playback. Comparison ticks count seconds from the first instant
in the file even when filtering. Each trace uses its own vertical scale.
Panels follow read order. Histograms count only valid observations up to the
selected position.

At 12 seconds in the example, CAN 7E8 reported 54 km/h and CAN 7E9 gave no
reply. The second trace has a gap. At 10 seconds it showed 39 km/h. Changing
the playhead also recalculates statistics, bounds and cursor values. A genuine
zero remains a measurement.

The monitor can coalesce several breaks into one gap marker. Only the latest
explicit missing read or evidence from another ECU on the same PID transaction
can date a missing response inside the retained interval. A break alone cannot
establish a pause duration. A trace with no earlier samples may have reached
the retention limit and dropped older readings.

## Saving a copy

**Prepare copy…** includes every trace in the file, even hidden ones. To limit
the contents, first export only the desired chart from the monitor. The copy
replaces each ECU address with a stable per-file alias such as `ECU 1`. It
removes wall time, the session read count and latency values. Measurements,
units, declared origin, intervals and relative timing remain. These patterns
can still identify people.

Read the notice and choose **Save copy…** or **Cancel**. The app parses its
encoded copy before publication and verifies the saved bytes. Choose a new
name in a local directory that supports hard links within five minutes.
Nothing is sent. Review the file and obtain consent before sharing.

## Limits and verification

- The player accepts local `obdium.monitor.v1` and `obdium.monitor.share.v1`
  JSON files up to 8 MiB, 128 traces and 60 measurements per trace.
  Cancelling or choosing an invalid file keeps the current recording.
- Files carry no verified ECU scale evidence. MAP and MAF remain unverified
  file values throughout playback.
- The `live_workbench::playback` tests cover both formats, clock behavior,
  Slint models, language and unit changes, exclusive publication and reopening
  all 7,680 measurements at the retention limit.
- Local keyboard, accessibility and screenshot checks use synthetic data.
  Independent review, human assistive-technology testing, a long session
  and physical adapter measurements remain open. No database migration is
  involved. Reverting the batch preserves the files. Earlier builds lack
  the timeline reader.
