# Comparing readings at a single instant

F08.01 · F08.05–06 · F22.06 · [#514](https://github.com/croquete1/obdium/issues/514) · IN_PROGRESS

## What the screenshots showed

Two speed curves nearly overlapped in the
[original comparison](https://github.com/croquete1/obdium/pull/510).
The [numbered legend](https://github.com/croquete1/obdium/pull/517)
identified the sources but still left readers estimating the values at
a crossing. The panel cursor counts positions in each history. Applying
the same offset to traces sampled at different rates would compare
different instants.

## Reproduce the comparison

1. Open the monitor timeline in **Offline recordings** and try the
   local example. Step to 14 seconds and select **Compare**.
2. Choose **Inspect readings**. During playback, **Pause and inspect**
   suspends the clock. The minus button steps back one instant and the
   plus button steps forward. You can also click the chart.
3. At 12 seconds CAN 7E8 shows 54 km/h and CAN 7E9 shows **No sample**.
   The playhead stays at 14 seconds. At zero seconds both report 0 km/h.
4. Isolate the third trace. Inspect again and step back from 14 seconds.
   Its previous observation was 39 km/h at 10 seconds. Its number and
   colour still identify the third trace.
5. With navigation open at 960 × 540, switch between **Ranges** and
   **Readings** in the sidebar. Closing the cursor leaves playback or
   monitoring paused until you explicitly resume it.

## Compare with both panes closed

In the live monitor, select **Compare** and hide the menu and readings
pane. At 960 × 540 the plot fills the available width. Up to six keys
sit below the time axis in two rows. Each number identifies the same
trace, parameter and ECU. The latest reading includes its status and
age in seconds. Limits and gaps stay visible. With the pane open,
use **Ranges** when the details do not fit alongside the readings.

With the cursor open, check the exact value at that instant or
**No sample**. Without the cursor, **Waiting** means the monitor is
waiting for an observation. **No reply** indicates a missing reply
from that source. A reading of 0 km/h is still a measurement. In the
simulation, isolating the sixth trace preserves key 6. Changing pages
removes the previous trace from the key.

## Reading the chart

The cursor steps through distinct visible observation times across up
to six traces of 60 valid readings. A click snaps to the closest time
once. The buttons can distinguish instants even if they occupy the same
pixel. File time starts at the beginning of the recording. Live time
starts at the first visible reading. Each trace keeps its own vertical
scale and unit.

Only measurements observed at the selected instant have a value.
**No sample** can mean that the parameter was read at a different
instant. A gap represents a recorded break in the series. Neither
means zero or establishes an ECU fault. Changing the selected trace,
page, mode, filter or sample window closes the previous inspection.

During a session the monitor retains ownership of a pending request
when paused. Saving remains unavailable until the request completes.
Cancelling the session clears both readings and cursor. A PNG keeps
the selection, cursor time, display units and visible gaps. The cursor
does not trim CSV, JSON or TXT output to one reading. **Current chart
only** still controls the scope.

## Evidence and limits

- The mixed-rate regression returned 21 instead of 42 with positional
  offsets. A shared time returns 42 and leaves the unsampled trace
  empty. One observation produces a single time label.
- Invalid filter input could clear an isolated selection. Navigation
  validates the current page before changing scope. A visible export
  refuses a selection that no longer exists.
- Tests exercise actual Slint pointer events, gaps, generated PNGs,
  pause, cancellation and late replies. The compact rendering checks
  the final reading and both ends of the time scale.
- Evidence uses synthetic data and a fake worker. Independent review,
  platform accessibility acceptance, integration checks and authorized
  hardware validation remain open. Revert the comparison change on
  top of the [previous session layout](https://github.com/croquete1/obdium/pull/522)
  to roll back. Existing files keep their format.
