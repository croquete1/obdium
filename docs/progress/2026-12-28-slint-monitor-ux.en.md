# Readability of the Slint monitor

F07.03 · F08.01–02/05 · F22.06 · [#514](https://github.com/croquete1/obdium/issues/514) · IN_PROGRESS

## Reproduction

The [comparison and histograms](https://github.com/croquete1/obdium/pull/510)
and [paused panels](https://github.com/croquete1/obdium/pull/512)
reproduce four problems with the built-in demo.

- At 960 × 540 with both sidebars open, inactive connection controls
  and repeated notices pushed every reading below the viewport.
  The menu cut off the shortcut at the top.
- At 1440 × 880 the save action was far from the scope selection.
  The bottom two panels lost the cursor caption. Pausing an idle demo
  also suggested that there might be an outstanding request.
- Two speed traces almost overlapped and relied on color to identify
  each source. Histogram bins repeated boundaries and gave no indication
  of the selected observation.

## Changes

Only the idle disconnected demo without an error, recording, cancellation
or shutdown may replace the connection column with the readings for this
page. Before monitoring starts, parameter selection uses the available
width to show all six demo parameters and their intervals. The header
identifies the simulation. A return to a normal session
restores the adapter status and controls. Pausing and a pending request
have independent indicators. The file format, scope and save action stay
together.

Panels account for text height and available space. The comparison links
each number to an observation and its ECU, using individual scales and
common elapsed time. Coincident observations may hide a marker. Select
the named trace to isolate it. Each histogram boundary appears once.
Brackets mark the count for the selected interval. A missing position
does not highlight a bin. The last interval includes the maximum.

## How to verify

1. Open **Live data** with Ctrl+1. Select the live monitor and start the
   demo. Choose at least four parameters including speed to see two ECUs
   and use the page controls.
2. Compare the traces, select each speed individually and return to all
   traces. Each numbered key should sit on an observation. Check the
   histogram intervals, missing readings and zeros.
3. Move the cursor back, pause and change export scope and format.
   Check keyboard access and that the demo does not indicate an
   outstanding vehicle request.
4. Repeat with both sidebars open at 960 × 540 and closed at 1440 × 880.
   Check the shortcut and first full chart in the small window and
   the four cursor captions in the wide window. Repeat in both languages
   and themes.

## Evidence and limits

The reference images failed the chart and caption checks for the paused
fixture. The automated checks use actual size, menu displacement and
rendered chart and caption pixels. Tests cover counts, the maximum,
missing readings, coincident markers and restoring the connection
column. The PR records platform results and screenshots. Simulation
leaves physical validation, human accessibility review and release
acceptance open.

This change preserves adapter requests, the data format and session
persistence. Reverting the presentation to #512 retains exported readings.
