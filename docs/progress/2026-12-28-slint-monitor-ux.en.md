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

In the [#517 demonstration](https://github.com/croquete1/obdium/pull/517),
readings replace connection setup while the adapter is disconnected and
idle, with no error, recording, cancellation or shutdown. Before monitoring starts, parameter selection uses the available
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

## Monitor during a session

The original captures showed the disconnected demo. With a simulated
active session at 960 × 540, serial setup left only one of six example
parameters fully visible. While paused or waiting for a reply the footer
cut off the first graph. While running it hid the cursor caption. The
single-read message also asked the operator to repeat a capability
check that the monitor already performs between reads.

After observing supported parameters, selection uses the available width.
The initial live selection is empty. The fixture shows four already
selected to exercise disabled interval controls too. Once started, use
**Readings** and **Connection** to switch between the current page and
connection details. The header keeps adapter status separate from a
paused monitor. An earlier response cannot establish ongoing ECU reachability.

Pausing suspends new requests. A pending measurement received after
pausing does not add a sample. If a capability check is still underway,
the source is checked before export becomes available. Recording, cancel
and disconnect retain their session controls. Errors and shutdown restore
the full message.

To verify without an adapter, exercise the window and fake worker in
`core_boundary_tests::live_workbench::active` and capture
`monitor-session-selection`, `monitor-session-running`,
`monitor-session-pending` and `monitor-session-export` with both
panels open. These captures only use synthetic history. The check covers
the position of the sidebar selector so that it cannot obscure the
readings, as well as chart and cursor visibility. Revert the active
session layout to #520 without converting user files.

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

The presentation changes preserve adapter requests, the data format
and preferences. The #517 demo correction can be reverted to #512
while retaining exported readings.
