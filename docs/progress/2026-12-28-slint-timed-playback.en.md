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

At 960 × 540, the list beside the chart shows the four readings on the
current page or up to six numbered traces in **Compare**. It stays there
when you close the menu. Choose **Ranges** to see minima, maxima and gaps.
**Readings** brings the numbers back. On tall windows with enough width
the panels use two columns and the comparison legend sits below the plot.

The slider follows the file clock. The reading time is the position of
that observation in the file. With playback at 42 s in the example, engine
speed is 2600.25 RPM. In **Panels**, move the cursor back three positions.
**Cursor at 36 s · 1340.25 RPM** identifies the earlier observation.
The slider stays at 42 s. A panel can show an earlier reading than the
slider when an ECU reports less often. A missing reply has no value.

- **Panels** and **Histograms** step through positions in each trace's
  window of 15, 30 or 60 valid samples. A step can land on a gap. Each
  source keeps its own time. Histograms count valid readings up to the
  playhead.
- **Compare** uses [one cursor for the visible sources](2026-12-28-slint-comparison.en.md).
  The axis starts at the first visible reading and shows seconds since
  the start of the file, even after filtering or zooming. Each trace uses
  its own vertical scale. Moving the cursor pauses playback.

### If an adapter is connected

The header identifies the recording. The adapter notice, request recording
and available stop controls stay in the toolbar. After loading a file on
an idle connection, choose **Show connection panel** to inspect the port
and **Hide connection panel** to return to the readings. The other pages
keep their previous setting. A pending request, recording, error or
shutdown restores the ordinary session layout.

Cancelling a replacement leaves the current file and panel choice intact.
A successfully loaded file starts with its own view. If it opens while
you are on another page, the first readings and origin appear together
when you return.

### Gaps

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
