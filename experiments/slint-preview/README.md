# Slint native migration preview — F22.05

This preview uses the shared Rust diagnostic core in `backend/core`. Tauri remains the production desktop pending parity and F22.09 acceptance under [ADR-001](../../docs/decisions/ADR-001-slint-migration.md). See the [workbench report](../../docs/progress/2026-12-26-slint-workbench.md) for tested revisions and open criteria.

Select a serial adapter and connect explicitly, or use the synthetic demo. A capability probe enables individual live PID, readiness, VIN and confirmed or pending DTC reads across nine protocol selections. Classic CAN also supports permanent DTCs, freeze frame 00 and explicit custom Mode 01 and Mode 22 reads. Mode 01 definitions require a completed same-session PID inventory and are sent only when an ECU reported support for that PID. Mode 22 definitions use the current classic-CAN probe. The opt-in temporary monitor holds up to 32 definitions and sends one request at a time, at least one second apart, until stopped or disconnected; an in-flight request may finish after Stop. Definitions are held in memory only. The reported PID support does not verify user-supplied meaning, source or scaling. Results retain ECU identity and observation age. Live trends keep a bounded history across probes on the same connection. Changing the connection, disconnecting or encountering a session failure clears that history.

In custom PID history, select two ECUs and choose **Difference**. Each bar
shows the first ECU reading minus the second for the same request, in the
original unit. A mark on the centre line means equal readings. Shaded
columns indicate incomplete pairs. **Largest difference** selects the most
recent pair with the largest absolute difference. Its counter shows valid
pairs out of retained requests. Choose **Traces** to compare raw readings.

Choose **Statistics** to inspect all retained requests. The tall ticks mark
missing or non-numeric results in request order. Each row has its own count.
The mean gives equal weight to each valid reading. The difference row uses
only complete pairs, so its mean can differ from subtracting the two ECU
means. Select a minimum or maximum to inspect the most recent matching
request on the chart.

In **Statistics**, select an ECU or **Δ** under **Histograms**. The five
rows divide the chart scale into equal intervals from lowest to highest.
The last includes the upper endpoint. A constant scale uses one row.
Labels show the lowest and highest values actually observed within each
interval. Bar length represents the share of valid readings or complete
pairs. Select the count to inspect the latest matching request. Empty
intervals have no jump target. **Statistics** returns to the table.

In **Statistics**, choose **Gaps** to inspect the selected gap or the most
recent one. Each strip has one slot per request. Tall marks identify missing
or non-numeric results. Select a slot to see both ECU responses at that
request. The chart below uses elapsed time. The outer arrows step between
gaps and the inner arrows find complete readings before or after a gap.
With two ECUs, a complete request needs numeric responses from both.
Choose **Chart** and **Latest** to resume following the newest request.

In the custom PID chart, select **Pin A** and move the cursor or follow
**Latest**. The shaded interval links A to the current request. Each ECU
shows its value at A and its change since A in the original unit. Time
and value differences use current minus A, including when inspecting an
earlier reading. Missing endpoints yield no comparison for that ECU.
When A leaves the retained history, use **Clear A** before pinning another
request. The chart never moves A to a different request automatically.

After pinning A, move to a different request and choose **Zoom**.
Both endpoints are included, even if A is the later request. The plot,
statistics, histogram and gap navigation use this interval. **Full chart**
keeps the cursor on the same request. **Latest** resumes live tracking.
If either endpoint leaves history the chart restores the retained range.

During recording, separate meters show exchange count and space including
conversion. A text warning identifies each budget at 90% or more. The
recording state is authoritative for whether acquisition has stopped.

In custom PID **Statistics**, switch to **P25–75** to compare the middle
half of each series on its chart scale. Each marker uses the nearest
rank among at least four valid observations in the visible interval.
Select a percentile to inspect the newest request with that value.
Differences require both ECUs to have replied to the same request.

In the vehicle catalogue, **Clear** removes the search text. When no
results match, **All fields** clears both the query and the status filter,
selects all sections and returns focus to search. This leaves the entered
VIN and the original-value preference unchanged.

In a custom PID histogram, the bar shows the share of valid readings.
Ticks underneath mark request order, with gaps retaining their slots.
Use the arrows on a band to step through matching requests without
leaving the histogram. Select its count to open the latest match on the
chart. For differences, only requests with both ECU values qualify.

The read-only console identifies the last response independently of
the draft. **Fill in** copies a known response code to the editor.
It does not send anything. **Run one read** remains a separate action.

Select **Changes in read order** (Δ in compact windows) in **Cards** to
compare neighbouring readings. Visible cards with matching PID and unit share the largest
absolute change across their paired readings. A diamond marks each
card’s own largest nonzero change, using the latest tie. The centre mark means
no change. Shading indicates that at least one observation was missing.
The signed axis shows the range across matching cards. **Peak** is the
signed change of greatest magnitude on that card. Hold a card and select
a bar to read the two observation times, relative to the first visible
observation in Live or to the file origin in playback. Missing pairs
have no invented time range. The bars show differences in the displayed
unit. Elapsed time can vary.

For live or recorded freeze frames, select **Show only replies to review**
to filter multiple warnings by type. When several replies all need review, the
category selector appears directly. Selecting another ECU resets the
category and preserves unattributed evidence.

In **Changes in read order**, hold a card to inspect its largest absolute
change. The newest pair wins ties. Drag across the bars or use Left and
Right to see each pair, the signed difference and elapsed time. Home and
End reach the first and last positions. Shift+Up and Shift+Down jump to
the largest rise and fall. Escape returns to the largest change. Both
positions next to a missing reading remain unpaired. Moving the cursor
leaves acquisition and playback untouched.

Under vehicle identification, select **Show alerts and general results
only** to group ECU alerts by category. The category counts exclude
general results, which remain visible even when no ECU alert matches.

In a monitor PNG, the underline identifies the two consecutive readings
with the largest absolute change for each PID and ECU. The table shows
the signed change and the time between those readings. Gaps break pairs.
A dash means no valid pair was available.

In **Settings**, after importing a profile, save or discard any pending
unit changes and select **Save portable profile…**. Choose a new JSON
file outside the settings folder. The copy keeps the six saved units,
omits the serial port selection and disables automatic connection.
Review it through the preferences importer on the other installation.

On a section bar, use Left and Right to preview a destination. Home
and End focus the first and last sections. Enter or Space opens the
focused section. The filled button and underline mark the active section
even while the keyboard focus moves elsewhere.

Read each change chart in the PNG from left to right. Bars above and below
the line show increases and decreases between adjacent readings. Each row
uses its own largest absolute change as its scale. A dot means no change.
A cross marks an interval without two valid readings. These are differences,
not rates per second.

Hold a card in the live or recorded dashboard. In the line view, drag
or press Left and Right to inspect readings and gaps. Shift+Up and
Shift+Down jump to the highest and lowest readings. Escape returns
to the latest position. Times refer to the first visible live sample or
the recording origin. This cursor does not move playback or pause polling.

Manual and reported-code lookups share a local catalogue result.
The English description is separate from the source and technical note.
Warnings distinguish absent entries and codes requiring vehicle context
from catalogue failures.

Line cards label their own range. A constant trace has a single value
guide. The unheld time axis starts at the first displayed live observation
or at the actual offset in a recording. The dashed line shows the mean.

The temporary custom PID monitor counts each definition once.
The attention filter keeps all replies for each incomplete or
failed definition. It does not change the polling list or start a read.

Cards marked ↕ share a value scale with other visible cards for the
same PID and unit. Time ranges, means and keyboard jumps to extrema
remain specific to each source. Filtering or changing pages recalculates
the shared scale from the visible series.

With no imported profile, save at least one local unit choice before
selecting **Save portable profile…** in Settings. The legacy-compatible
copy carries the six effective units, requests VIN masking and leaves
automatic actions disabled and the connection unconfigured. Review
the file on the destination installation before applying it.

In the monitor sidebar, tall marks locate gaps in read order for each
series. One mark can represent several missed requests. A valid zero
remains a reading. The strip uses positions in each series, so marks on
different rows do not imply simultaneous events.

The recorded response summary follows the selected ECU and retains
unattributed replies. Category and byte filters only change the list
below it. This keeps pending and negative replies visible in the totals
even when the filtered list is empty.

The PNG export keeps the plotted time axis and adds a table below the
legend. Each row identifies the trace, PID, ECU and display unit. Minimum,
mean and maximum refer to the displayed sample window. The optional
pinned interval has its own table. Short marks show measurements in read
order, tall marks show gaps. The strip does not represent elapsed time.
PNG width stays at 1560 pixels. Height grows with the number of traces.

The VIN, DTC, readiness, support and reading summaries place a separate
bar under each count. Each bar uses the total of that group. An empty
track represents a count of zero. Unknown and unsupported results retain
their separate labels.

In searchable lists, **Ctrl+Home** and **Ctrl+End** preview the first and
last matching choices. **Clear** restores the list, **Enter** applies the
preview and **Esc** leaves the original selection unchanged.

The preview does not automatically connect to a vehicle, retry diagnostic commands or write to an ECU. Users can save preferences and reports, opt into remembering capabilities and install the local vPIC database on demand. Packaging tests use isolated preview builds. Do not distribute them.

Candidate Slint 1.19.1 runtime and compiler, Winit + software renderer, GPL-3.0-only option. Rust 1.100.0 in repository CI. The dependency tree still needs independent licence and security review. The standalone and integrated Cargo.lock files were generated by CI and committed byte-for-byte after artifact integrity checks. Active native CI targets Windows and Linux; macOS is deferred by repository policy. Historical three-OS runs below document past evidence only. The Linux bootstrap is not proof of Windows support or actual window launch. Existing Tauri CI remains in place until staged acceptance permits cutover.

From this directory:

    cargo fmt --all -- --check
    cargo clippy --locked --all-targets -- -D warnings
    cargo test --locked --features test-support
    cargo build --release --locked
    cargo run --locked

The `--smoke-test` window path does not enumerate hardware, open file dialogs, or read/write preference and recording files. It checks localized recording labels with synthetic counts and looks up synthetic codes in the packaged DTC resource. [Startup, CPU and memory measurements](../../scripts/benchmarks/README.md) use separate Windows and Linux trials. A comparison of chart refresh with identical samples is still pending.

## Offline DTC reference — F22.05 / #358

Open **Diagnostics** with **Ctrl+2**. Enter a five-character DTC and choose **Look up DTC**. The first request loads the bundled `code-descriptions.sqlite` in a background reader. The reference stays separate from live and recorded results, makes no vehicle request and retains no search history on disk. Editing removes the old result. A definition alone cannot establish that a component is faulty.

Only the classic two-byte P0, P2, B0, C0 and U0 ranges are eligible. The lookup conservatively defers mixed ranges such as P3 to verified vehicle-specific information. See [NHTSA §10.2.1](https://www.nhtsa.gov/sites/nhtsa.gov/files/documents/13497a_812574_hydraulicbrakingsystem.pdf#page=118) and the [Maryland DTC decoding chart](https://mde.maryland.gov/programs/air/MobileSources/Documents/dtc_decoding.pdf#page=2). The zero word is not a DTC observation. The index covers 1,968 entries in the existing resource. A missing entry says nothing about whether a code exists on a particular vehicle.

The English text comes from the existing offline resource and is labelled in both UI languages. The revision is the first 12 hexadecimal characters of its verified SHA-256. A changed, unverifiable or unavailable resource produces a separate error. When changing the catalogue, review provenance and redistribution rights before updating the file and row fingerprints. No external catalogue is downloaded.

In Portuguese (Portugal), a short OBDium note supplements 123 reviewed P0
entries. The original, its language and its revision stay visible. A note
only appears after the verified lookup succeeds. It describes the reported
condition and cannot identify a faulty component, a cause or a repair.

We checked code meanings against the [Delaware inspection reference](https://services.dmv.de.gov/VehicleServices/inspections/pdfs/dtc_list.pdf)
and checked individual examples for
[P0110](https://static.nhtsa.gov/odi/tsbs/2016/MC-10089685-0699.pdf#page=148),
[P0128](https://static.nhtsa.gov/odi/tsbs/2020/MC-10180322-9999.pdf#page=1),
[P0310](https://static.nhtsa.gov/odi/tsbs/2013/SB-10062087-2280.pdf#page=2)
and [P0456](https://static.nhtsa.gov/odi/tsbs/2015/SB-10105447-2532.pdf#page=1).
Catalyst notes for P0421, P0422, P0431 and P0432 follow the generic labels in
the [TCEQ June 2024 report, Table B-2](https://www.tceq.texas.gov/downloads/air-quality/mobile-source/2024-im-program-eval.pdf#page=152).
The table gives warm-up versus main-catalyst categories; it does not establish
vehicle-specific bank, cause or repair information.
See the [English evidence report](../../docs/progress/2026-12-27-slint-dtc-catalyst-notes.en.md) and its [PT-PT version](../../docs/progress/2026-12-27-slint-dtc-catalyst-notes.pt-PT.md).
These examples establish neither applicability to another vehicle nor rights
to redistribute a catalogue. Keep bank, cylinder and sensor identifiers
within the scope of the installed entry. Review the notes again if that
resource changes. The test visits every nonzero P0 key and checks both
language switching and loss of a verified result.

## Optional request recording

[Record a session](../../docs/progress/2026-12-26-slint-session-recording.md) · [Gravar uma sessão em PT-PT](../../docs/progress/2026-12-26-slint-session-recording.pt-PT.md)

Open Settings (Ctrl+6) on an idle connection to start or stop recording.
The in-memory recording can contain personal data. Saving to a new local
`.jsonl` file is explicit. The offline reader (Ctrl+5) can reopen it.
Neither starting nor stopping sends a command.

## Manual DTC and readiness exports

On **Diagnostics** (Ctrl+2), export the current connected-session response to
a new JSON file. The two buttons refer to the displayed reading. Changing
the category selector does not relabel an earlier response. A new read, probe,
disconnection or shutdown invalidates the previous result. File selection is
limited to five minutes after the export request. Cancelling leaves the
destination unchanged. No export is automatic, including after importing old
settings. The export path does not send any command to the vehicle.

The JSON format is **obdium-diagnostic-observation** version 1. It records
the request time in Unix milliseconds, the age of the observation at that
instant in milliseconds and the returned evidence by ECU. DTC categories
correspond to services 03, 07 and 0A. An empty code list is a confirmed zero
for that source. Readiness reports 0101, MIL state, count, monitor states and
the six decoded response bytes. Missing and unsupported sources are separate.
No VIN, adapter details, logs, database descriptions or file paths are included.
Treat the file as private diagnostic evidence. It does not establish vehicle safety.

Choose a writable local folder supporting hard links and a new filename ending
in .json. The exporter stages and syncs the completed file before linking it
without replacement. It keeps the original file open and checks its contents
before and after publication. Use a private folder. If confirmation fails,
check the selected location before retrying. The preview has no importer for this observation format.

## Adapter identification

In the read-only console (Ctrl+7), connect an adapter and submit **ATI** to request
its reported model and version once. The result is a bounded, recognized banner,
with the time since it was observed. It does not authenticate the firmware or
establish vehicle communication. The previous probe expires. Run **0100** again
before requesting vehicle data. The console never sends arbitrary input.

## Standard live monitor

Open **Live data** with Ctrl+1 and choose **Live monitor**. For a first
look without an adapter, select **Start synthetic demo**, then **Start
simulated monitoring**. The six demo parameters include a second ECU for
speed, deliberate gaps and real zero values. Ending the demo clears its
local monitor. The simulation makes no adapter requests.

Both the offline demo and a session with supported parameters give the
selection the full available width. After starting, the left column lists
the value, ECU, PID, age and state for each series on the current page.
During a session, switch between **Readings** and **Connection** without
leaving the monitor. **Hide readings** and **Hide navigation** make more
room for graphs. The adapter status, recording action and applicable
disconnect or cancel controls stay available. Errors and shutdown restore
the full session message. A previous response cannot confirm that an ECU
is still reachable.

For an authorized read-only session, connect explicitly and use **Probe
supported parameters**. Select one or more reported parameters and a target
interval of 2, 5, 10 or 30 seconds for each. Only **Start read-only
monitoring** authorizes repeated requests. The default live selection is
empty. MAP and MAF require a fresh, verified scale per ECU on each read.
The user-initiated probe and reads use the same one-shot diagnostic paths
as manual requests. They can replace the last manual results. If you have
enabled session recording, its normal consent and storage limits apply.

- **Panels** shows up to four series at once. The horizontal axis follows
  reading order, with breaks for missing replies and pauses. The cursor
  counts positions from the newest end of each trace. Times are ages at
  the host, based on the observation timestamp.
- **Compare** aligns up to six traces on one elapsed time axis. Each line
  spans its own minimum to maximum. Numbered keys mark real observations.
  Match a key with its ECU and range in the legend. When observations
  coincide a key can be hidden. Select a named trace to isolate it.
  **Inspect readings** or **Pause and inspect** freezes the view. Click
  a point or step with − and + to compare readings at the same instant.
  **No sample** means that the trace has no reading at that instant.
  **Ranges** shows limits and gaps beside the chart on compact screens.
  Hiding the live readings pane keeps the key below the time axis.
  Without the cursor, each value shows its status and age in seconds.
  Closing the cursor leaves monitoring or playback paused. The filter
  affects the display and exports limited to the current chart.
  See the [comparison guide](../../docs/progress/2026-12-28-slint-comparison.en.md)
  or the [guia em PT-PT](../../docs/progress/2026-12-28-slint-comparison.pt-PT.md).
- **Histograms** groups valid observations into six equal intervals.
  Each includes its lower bound. Only the last includes the maximum.
  A constant series uses one bin. Move the cursor back to highlight the
  count in brackets. A missing position has no highlighted bar.
  The sample window selects the latest 15, 30 or 60 valid observations
  per series without changing the source measurements.
- Pausing or leaving the page suspends further requests. Resume explicitly.
  Stop ends the run. A request already in flight can finish on the worker
  but its result will not be added to the paused or stopped monitor.
  Use **New selection** and probe again if required to begin a new run.

The session worker runs at most one transaction at a time. Probes and
measurements have at least one second between dispatches. A transaction
can include multiple requests. Slow responses and other selected readings
can extend the effective interval. The monitor never queues missed cycles.
A read failure ends monitoring without a retry. Disconnecting or detecting
a different protocol or set of ECUs retires the old history. A matching
address alone cannot establish that the source vehicle is unchanged.

This is a temporary monitor, limited to 128 ECU/parameter series and 60
observations per series. It is separate from the custom PID monitor.
A scan, export or active custom monitor blocks starting another monitor.

### Save readings or a chart

Pause or stop the monitor. Wait for any outstanding request to finish.
Pausing prevents new reads. It cannot recall a request already sent.
Saving stays disabled until the monitor has data and the session is idle.
Choose **CSV**,
**JSON** or **TXT** for the retained readings in canonical units. To narrow
the file to the displayed ECU, page, time window and isolated trace, check
**Current chart only**. **PNG** always saves that scope in display units,
including the time cursor when present. Inspecting one instant preserves
the selected sample window in data exports.
Use **Save readings** or **Save chart** and choose a new local file within
five minutes. Saving does not overwrite existing files or start recording.

The selection time is UTC. Sample ages count backwards from selection in
nanoseconds. Missing replies and breaks stay distinct from numeric zero.
Review timestamps and driving patterns before sharing. See the
[export guide](../../docs/progress/2026-12-28-slint-monitor-export.en.md)
or the [guia em PT-PT](../../docs/progress/2026-12-28-slint-monitor-export.pt-PT.md).

### Inspect a custom parameter

Open Diagnostics with Ctrl+2. With no adapter connected, choose **Explore custom PID charts · Example**. The two example sensors stay separate from the tracked definitions. The example sends no diagnostic requests.

For an existing temporary monitor, choose **Inspect history by ECU** under a definition. The last 60 attempts are kept in memory per definition. A circle and a square identify two sources on the same scale. The primary source determines the minimum and maximum buttons. Use Left and Right for individual attempts, Page Up and Page Down for gaps, and **Latest** to follow incoming readings. Changing the cursor does not pause acquisition. Disconnecting discards this history.

### Review cards and recordings

Choose **Cards** in the layout selector to filter by parameter or ECU. Holding a card freezes its display while polling continues. In playback, a backwards seek releases held values that would otherwise come from the future.

In **File map**, inspect the entire file independently of playback. Use the arrow keys to inspect an instant, then select a series to find its minimum or maximum. Only an explicit jump changes the playback position.

### Play a monitor file offline

Open **Offline recordings** (Ctrl+5) and choose **Monitor timeline…**.
**Try an example** plays a synthetic drive. **Open monitor JSON…** accepts the
monitor export above or its address-free copy. The player starts paused and
never opens a diagnostic session. Step between recorded instants, seek, or
play at 0.25× to 8×. Changing the chart or display units leaves the file intact.

The playhead, last reading and cursor can refer to different instants.
Panels show the observation time in the file. Compare keeps the latest
values and numbered keys beside the plot on short windows, even with the
menu closed. Use **Show connection panel** to inspect an idle adapter
without losing the playhead. Stop and recording controls stay in the
adapter toolbar.

**Prepare copy…** explains what will remain. **Save copy…** writes a new
local JSON with relative timing and numbered ECU aliases. The copy includes
hidden traces and can still identify people. Review it before sharing.
Use **Import request recording…** for older request logs without a shared
clock. See the [timeline guide](../../docs/progress/2026-12-28-slint-timed-playback.en.md)
and [guia em PT-PT](../../docs/progress/2026-12-28-slint-timed-playback.pt-PT.md).

## Individual Mode 01 readings on all nine protocol selections

After one explicit PID 00 probe, the live selector and the read-only console
offer only supported readings. The six candidates are engine load, coolant
temperature, engine speed, vehicle speed, intake air temperature and throttle
position. MAP and MAF remain unavailable without verified per-ECU scaling.
One measurement consumes the probe. Selection alone sends no requests.
A protocol change clears the session chart history, even if an address matches.

For J1850 PWM, J1850 VPW, ISO 9141-2 and both KWP initialization methods,
the reader requires three header bytes, a matching probed ECU address,
the exact service and PID, the expected data length and a valid checksum.
The supported ELM profile reserves F1 for the tester. A local AT DPN check
after a positive or negative reply rejects protocol and selection changes.
Bus timing and initialization method are still adapter reports. Headers-off,
extended-length KWP and segmented PID responses are outside this scope.
A malformed response invalidates the batch. A negative response withholds
measurements. A missing ECU is distinct from an ECU reporting zero.

The automatic identification sequence remains probe-only on these five
protocols. A change of protocol or responding ECU set during a repeated
probe interrupts identification before the next request. The individual
mode does not enable permanent DTC or custom PID requests on those
protocols. Tests use synthetic serial transcripts, with no physical
compatibility claim.

After an explicit probe reporting PID 01, the readiness button or the
read-only console can request 0101 once. The result separates missing
responders, ECUs reporting no support and explicit NO DATA. A negative
reply withholds the batch. A changed AT DPN report invalidates the response.
For non-CAN readings, reserved monitor positions in the historical
[SAE J1979 profile, May 2007, Table B2](https://www.autonerdz.com/yabbfiles/Attachments/1979v3.pdf#page=116)
remain unknown, including C4/D4 for spark ignition. Raw bytes remain visible.
The protocol selection alone cannot establish the model year or the
applicable revision of the standard.

The Vehicle page and console expose a single explicit VIN action. On classic
CAN it remains a 0902 read. On the other five selections that action checks
0900 (types 01 and 02), 0901 (five messages), then 0902. The console only
accepts 0902 and shows the actual last step if the sequence stops early.
A silent ECU in a prerequisite step stops the request. An ECU that does
not advertise both types is listed separately and cannot supply a VIN.
Only sources from the current probe may respond. For each eligible ECU the
five 0902 messages must arrive in order, with three leading zero bytes in
the first record and exactly 17 permitted ASCII characters. A partial set
of messages from one ECU or a negative response withholds the entire VIN
batch. The reader validates all peer responses before reporting negative
responses. It distinguishes pending from final replies and retains both
the positive sources and each source that returned an NRC, without any
VIN in the error. A completely silent peer is identified separately from
a validated VIN. No cross-ECU assembly, persistence, network request, new automatic
identification step or automatic retry is involved. VIN values remain
redacted in the typed debug output. A manual read is not proof of identity.
The existing worker deadline covers all steps and each protocol check.
Slow adapters may time out. See the historical
[SAE J1979 section 6.9](https://www.autonerdz.com/yabbfiles/Attachments/1979v3.pdf#page=60)
and [tables G1–G2](https://www.autonerdz.com/yabbfiles/Attachments/1979v3.pdf#page=212).

For these five protocols, the DTC button and the console route only
explicit 03 and 07 requests. Confirmed codes require PID 01 support.
The window describes the sequence before submission. Each explicit 03
requests a fresh 0101 count per ECU, checks AT DPN, then requests 03 and
checks AT DPN again. A missing count, a source change, a count mismatch,
cancellation or an expired worker deadline stops the sequence. A mismatch
requires a new manual probe and read. There is no automatic retry.
Pending codes use 07 without borrowing the confirmed count. Service 0A
remains unavailable on non-CAN selections.

Each seven-byte application message carries the service and three code
slots. Messages from the same ECU can be interleaved with peer messages.
Only trailing empty slots are accepted. Duplicate codes from the same
source, extra messages after padding, invalid checksums and more than
127 codes per ECU fail closed. For pending codes, 127 is an application
resource limit. Without a pending count the result describes observed
messages only. A silent ECU never supplies an invented zero. Negative
responses withhold the live batch. On CAN and non-CAN selections all
peers are validated before reporting negative responses. The display
identifies the positive sources and each source that returned an NRC.
A response pending (NRC 78 hex) does not establish a final refusal.
The selection and layout are based on the historical
[SAE J1979 sections 6.3](https://www.autonerdz.com/yabbfiles/Attachments/1979v3.pdf#page=41)
and [6.7](https://www.autonerdz.com/yabbfiles/Attachments/1979v3.pdf#page=56).

Native DTC observations now use EcuSource for the ECU identifier. CAN-only
decoders keep their CanId default and DtcRead::from_can converts their
output. The failure model is Clone because a bounded list of refused
responses can outlive disconnection. No recording or database is migrated.

The frame layout follows the existing PID 00 profile, the
[ELM327L data sheet, pp. 41–42](https://www.elmelectronics.com/wp-content/uploads/2017/04/ELM327L_DSB.pdf#page=41)
and [ISO 14230-4:2000 §4.2](https://law.resource.org/pub/us/cfr/ibr/004/iso.14230-4.2000.pdf#page=8).

Mode 01 reads validate all responding ECUs before reporting a refusal.
With multiple responding ECUs, a failed read retains every NRC and the
identities of positive responders without publishing any readings to the
live chart. A pending response is distinct from a final refusal. The
worker checks its original deadline before the request and before
confirming the legacy protocol. No request is retried.

## Legacy preference migration — F22.06

In the Tauri app, open **Preferences → Slint Migration → Export preferences for Slint**, then choose a JSON destination. The export contains only the known `userSettings` fields and is capped at 65,536 UTF-8 bytes. It can contain the previously selected serial-port name, so store the export privately. VINs, logs, recordings, telemetry and custom PID definitions are excluded.

In the Slint preview, choose **Import legacy preferences** and select that file. Import validates format/version, fields, units and bounds before saving to the current user's configuration directory. Replacing a valid snapshot stages a same-directory temporary file and keeps the previous snapshot as `preferences.json.bak`; restoring it requires the visible confirmation checkbox. Corrupt current files are preserved; when restoring a valid backup over a corrupt file, the corrupt file is retained as a hidden recovery link before restoration. Each of the six imported units applies unless an explicit local choice overrides it.

After listing the current serial ports in **Connection**, choose **Apply to selection** to copy the imported baud rate and protocol into the selectors. Both must match supported choices. An unavailable rate leaves both selectors unchanged. The saved port is never displayed or selected. Confirm the current port and validate the selection again before connecting. Applying a pair invalidates a previously prepared target. The action is unavailable during a connection or demo. The remaining imported options are for reference only. Import, restore and applying the pair never open a connection.

Open **Settings** with **Ctrl+6** to choose speed, temperature, distance, torque, pressure and fuel flow units independently, even without an import. **Save display units** applies the selection to readings, charts and recorded data. **Discard unit changes** cancels a pending edit. Choose **Use imported setting or default** and save to follow an import again. The defaults are km/h, °C, km, N·m, kPa and L/h.

Local choices use a separate versioned file, `display-units.json`, in the configuration directory. Saving checks for a concurrent change under a nonblocking file lock and replaces the file atomically. If another window saved first, review the reloaded values before editing again. An unreadable file is preserved and the application uses the imported units or defaults. The original measurements, exported settings and their backup remain unchanged.

Version 1 choices for speed and temperature are read without rewriting the file. The four remaining fields inherit the imported values or defaults. After an explicit change the application writes version 2. A null value in any of its six fields means “inherit”. A preview that only understands version 1 will leave this newer document untouched and use its fallback units. To restore the exact earlier choices when testing a downgrade, keep a copy of the old units file before changing the settings.

For a custom PID, the original result, unit and bytes stay visible. A compatible preference adds an approximate equivalent using the original double-precision value. When a conversion would overflow or underflow the display reports that the equivalent is unavailable. The unit list identifies the existing US liquid gallon convention. The shared core now handles all distance and pressure pairs, using the international foot and mile, conventional pound-force and US liquid gallon as in [NIST SP 811, Appendix B.8](https://www.nist.gov/pml/special-publication-811/nist-guide-si-appendix-b-conversion-factors/nist-guide-si-appendix-b8). This refines the previously rounded pressure, torque and fuel flow factors in both interfaces. It does not change stored samples, enable new queries or supply missing scale information.

This does not migrate SQLite data, logs, recordings, VIN history or custom PIDs. It is not feature parity or a desktop cutover. Normal interactive import/restore requires a local file picker and writable per-user configuration directory; the smoke path uses neither.

## Pending responses

A negative response with [NRC 0x78](https://www.autosar.org/fileadmin/standards/R24-11/CP/AUTOSAR_CP_SWS_DiagnosticCommunicationManager.pdf#page=64)
means the ECU reported that the response was pending. When a decoded observation
contains only this reply from that ECU, the console and recording views identify
the missing final result. This is separate from pending trouble codes (service 07).
The preview does not retry the command or join replies across recording entries.

## Comparing VIN replies in an offline recording

Open **Offline recordings** with Ctrl+5, import a complete recording and choose
**Compare next recorded VIN replies (0902)**. Each press advances only the recorded
Mode 09 PID 02 stream. A typed PID request and compact CAN headers are required.
Within one entry, the same group number means equal values. Numbers start again
at the next entry. A single positive reply cannot establish agreement.
The comparison preserves each ECU and any negative or pending response.
It neither queries an adapter nor updates the live VIN or identifies missing ECUs.

The result contains no VIN or fingerprint. The source recording may still contain
identifiers. Treat it as private. Closing or replacing it clears the comparison.

## Reading DTCs and readiness in an offline recording

Open **Offline recordings** with Ctrl+5 and import a complete recording. Each
DTC category (03, 07 or 0A) and readiness (0101) advances independently. In a
multi-ECU entry, negative and pending responses appear first with the CAN
address and NRC. Positive rows follow, including any ECU reporting zero codes.
An entry with only negative or pending replies supplies no DTC count or
readiness observation. No missing ECU is inferred.

Only compact CAN response addresses of one width are accepted in each entry.
The same address check applies to recorded VIN and Mode 01 sensor responses.
A single unframed Mode 01 measurement remains unattributed.
If any payload, source or service is invalid, the whole entry is rejected.
The next explicit read advances to the following entry for that request.
Reading a recording neither queries the vehicle nor updates a live session.

## Reading frame 00 on a verified session

Diagnostics (Ctrl+2) has a separate **Freeze frame 00 (Mode 02)** section.
After a current 0100 probe on classic CAN, choose **Stored DTC only** or
one historical measurement. **Read frame 00 once** checks the Mode 02 map
then requests the stored code and, when supported and associated with a
code, the measurement. The six fixed-scale choices use the same decoder as
offline frames. The selection alone never starts a read. Run 0100 again
before the next read. Responses are grouped by ECU with the requested PID
and the actual payload. Query age starts at the first request. The stored
event could be much older and may change between replies.

This does not extend the live chart or the current DTC service lists.
Missing replies, unsupported PIDs, negative and pending responses, NO DATA,
no indicated code and a measured zero are distinct. Read-only synthetic
tests and the final human validation procedure are described in the
[frame safety note](../../docs/lessons-learned/2026-11-26-freeze-frame-safety.md).

## Reading freeze frames in an offline recording

Open **Offline recordings** with Ctrl+5 and import a complete recording. Each
supported, indexed Mode 02 request is treated separately. The table retains
the application bytes and source of each compact CAN reply. For a negative
reply the PID and frame identify the request only. A pending response does
not supply a final result. An invalid reply or ambiguous source makes the
entire entry unverified. The view stops before splitting a transaction across
the 32-row limit. No recorded value is published as a live measurement.

## Inspecting reported PID support by ECU

In **Vehicle and ECUs** (Ctrl+3), **Check PID support by ECU** starts a
separate read-only inventory on an explicitly connected adapter. It checks
PID 00 and follows only the continuation blocks advertised by each source,
up to E0. A missing required source, a malformed response or a change of
protocol invalidates the inventory. No automatic retry is made.

Use **Data PIDs (hexadecimal)** to inspect each block locally. Discovery
positions 00, 20, 40, 60, 80, A0, C0 and E0 are excluded. An unobserved
block has unknown support even if a different ECU reported a value.
The inventory shows the protocol and elapsed time since collection.
It does not establish a working sensor, scale or permission to read.
Use the separate single probe before taking a reading. The report is
discarded when a new probe starts or the session ends.

## Explicit runtime paths — F22.06 candidate

The Slint host now resolves its bundled `data` directory beside the executable, with a source-tree fallback for this non-shipping preview. Developers may set `OBDIUM_RESOURCE_DATA_DIR` to an existing absolute resource directory. The host resolves writable user data under `com.obdium.app` in the platform data root; Tauri passes its own resolved resource and app-data directories to the same core API. Roots must be absolute and representable as UTF-8. Overlap checks compare normalized components, ignoring case on Windows. These lexical checks do not resolve symbolic links or junctions. DTC descriptions, model PIDs and VPIC databases are opened read-only, and a missing VPIC database is not created as an empty SQLite file.

The bundled `requests.json` remains the default offline replay fixture and replay no longer rewrites it. New default recordings go to the per-user app-data directory; an explicitly selected save path remains supported. The default destination uses the shared recording implementation from #173, including the destination lock, JSON Lines append, 16 MiB limit and backup before legacy conversion or torn-tail recovery. Existing recordings are not copied or deleted automatically. The Slint preview can import a user-selected JSON or JSON Lines recording for a read-only summary, bounded to 16 MiB and 100,000 entries. The summary reports entry and response counts and flags an incomplete final entry. A complete recording also supports offline replay and historical analysis, including raw application bytes for supported responses. Opening it does not send vehicle commands. Package-layout validation remains open F22.06 work. Tauri stays operational until F22.09 acceptance; this path change does not authorize cutover.

## Native interface localization — F22.06 (partial)

The Slint shell uses its built-in `@tr` annotations with a bundled Portuguese (Portugal) catalog and English source strings as the fallback. The language selector changes the interface at runtime without a network service or additional runtime dependency. The selected language is saved in a versioned `ui-language.json` file in the existing per-user configuration directory; replacement uses a flushed same-directory temporary file, and invalid state is preserved without overwrite. English remains the fallback if the saved locale cannot be loaded. The release smoke invokes the language selector callback with storage disabled and checks the heading, selector label, index and temporary status in PT-PT and then English. Both preference formats require named JSON objects and string choices. Positional arrays and externally tagged choices are rejected, and malformed saved language files are preserved. The House Rules unit suite checks that each `@tr` string has a nonempty PT-PT entry.

The bundled catalog covers controls, accessibility labels, safety text and dynamic session, port discovery, demo and preference statuses. Diagnostic failures retain their source and service codes while the translated cleanup phase changes. The Windows and Linux smoke path checks both languages, including the distinction between disconnecting, stopping and closed. DTC rows distinguish zero reported codes, missing replies and unvalidated replies. The native and synthetic views preserve ECU identifiers and code values across language changes. Live readings and trend labels use a decimal comma in PT-PT and a decimal point in English. Readiness reports each monitor’s support and completion separately. Capability rows retain protocol and ECU identifiers and distinguish unknown support from an unsupported PID. Reported support alone does not enable a measurement that requires an unverified scale. Screen-reader and visual acceptance remain open.

## Bootstrap findings — 2026-11-27

CI [45974704199](https://github.com/croquete1/obdium/actions/runs/45974704199) resolved 506 dependencies and reached compilation of Slint 1.19.1. The application build script failed because fixed `width`/`height` cannot coexist with `min-width`/`min-height` on a Window. Use `preferred-width`/`preferred-height` for the initial resizable geometry instead (https://docs.slint.dev/latest/docs/slint/reference/window/window/). No tests or release build ran on that failed attempt. Candidate lock artifact 15185934648 inspected: 131635 bytes, SHA-256 `1c619db7ff41375293340da20e62d1a4ec77f233f8151c85be77fbb85dce5e40`, 507 package records (including preview), all dependencies registry-sourced; Slint and Slint build both 1.19.1. This does not establish license or vulnerability compliance. The bootstrap exports only the generated public lockfile as bounded base64 lines, for exact Git blob readback where artifact-to-repository transfer is unavailable; remove this temporary export and require the committed lock on subsequent locked matrix. No secrets or private data are exported. Compare candidate digests before committing; do not assume registry resolution stays identical between runs. Legacy CI 45974704501 and House Rules 45974704054 passed. Final SHA needs fresh CI, review, actual window tests and lockfile consolidation.

## Locked matrix — 2026-11-27

Linux bootstrap [45976526678](https://github.com/croquete1/obdium/actions/runs/45976526678) passed metadata, Rustfmt, Clippy, both Rust tests, release build and manifest checks. Legacy CI 45976526643 and House Rules 45976526689 also passed. Lock candidate 15186544592 matches the independently inspected earlier artifact 15185934648: 131635 bytes, SHA-256 1c619db7ff41375293340da20e62d1a4ec77f233f8151c85be77fbb85dce5e40, Git blob a3d7b14188f6ab7588e49fd2e0414687d47a7365, 507 records including the preview, no Git dependencies. Committed exact blob; no fabricated resolution. Replaced temporary generation/export with a committed-lock requirement and a separate fast format job gating the new three-OS matrix. Existing legacy CI unchanged. New head CI, dependency/license/security review, actual window launch, keyboard/accessibility and parity remain pending. No release or merge.

## Native three-platform baseline — 2026-11-27

Commit `4337a5b` passed [Slint CI 45979089641](https://github.com/croquete1/obdium/actions/runs/45979089641): format and locked native matrix on Linux, Windows and macOS. Legacy CI 45979089490 and House Rules 45979089639 passed. All twelve then-open PR heads had successful CI evidence. F22.02 compilation evidence is complete for this baseline; actual UI launch, accessibility, dependency audit and independent review remain pending. F22.03 begins as a separate headless feasibility package at `../core-probe`, referencing actual library sources without editing shared protocol code. Its own candidate lock and CI remain pending. No merge or release.

- Headless feasibility `744c9fe` passed CI 45981742440; Slint matrix 45981742312, legacy CI 45981742320 and House Rules 45981742438 passed. The core lock is now fixed and its independent three-OS CI configured. See `../core-probe/README.md`. Existing diagnostic sources remain unmodified. No production UI integration yet.

## Core-linked preview — 2026-11-27

Baseline `4d1dce5` passed the three-OS headless matrix [45988713473](https://github.com/croquete1/obdium/actions/runs/45988713473), Slint matrix 45988713529, legacy CI 45988713439 and House Rules 45988713407. All 12 open PR heads had successful CI evidence. Added the actual core library as local dependency and reuse its `OBD` disconnected constructor and `Scalar`/`Unit` for synthetic sample formatting. Two new boundary tests distinguish valid zero, missing, wrong unit, negative and non-finite values and confirm no open port. No vehicle communication or session worker yet. Temporary candidate-lock job updates workspace resolution, exports artifact and verified Git blob; pinned download-artifact v8.0.2 (`9000827ccba6bdab643e8b6fd33ac0654aef8333`) delivers identical bytes to each OS before locked checks. Native workflow now watches core sources and installs Linux serial prerequisites. This is not a reviewed dependency audit; after the candidate is verified and committed, remove regeneration/export/download and restore strict tracked lock verification. All new head checks, independent review and real GUI launch pending; no production cutover.

## Integrated locked baseline — 2026-11-27

Commit `1adcbcd` passed [Slint CI 45992976723](https://github.com/croquete1/obdium/actions/runs/45992976723), including format, identical candidate hash, Clippy, four preview tests (two boundary regressions) and release builds on Linux, Windows and macOS. Headless core 45992976689, legacy CI 45992976680 and House Rules 45992976698 passed. All twelve open PR heads had successful CI evidence at inspection. Artifact 15193679694 independently inspected: 137180 bytes, SHA-256 `1be2e06bff192dd63ccb35d33569082e8604a9d9224b6bd4949774bca7f94ec6`, Git blob `3f3b01a88d4ad0a86f8051932778ba5bbddfa37d`, 530 package records (528 registry, two local), no Tauri/Wry/WebKitGTK records. The 23 added records reflect core integration (including the local core package); not 23 independent new product dependencies. Committed exact CI-tested bytes. Removed temporary candidate regeneration, log export and artifact download; native builds now require tracked lock and verify that normal/build dependency closure includes Slint and the core, excludes legacy WebView crates, and leaves tracked sources/manifests unchanged. New head CI pending. No security/license audit, actual graphical launch, physical adapter, session worker, independent review or merge claimed. F22.03 remains partial until canonical extraction and reviewed protocol fixes are integrated.

## F22.04 — Session identity and bounded observation contract

Baseline `5ba9dc8` passed [Slint CI 45996382818](https://github.com/croquete1/obdium/actions/runs/45996382818), including the native dependency boundary, tracked lock and all three operating systems. Headless core 45996382809, legacy CI 45996382756 and House Rules 45996383020 passed. All 12 open PR heads had successful CI evidence. Introduced `src/session.rs` with generation + request sequence tickets, at most one outstanding observation, explicit stop/cancel, no counter wrap, and rejection of late or duplicate completions. The existing synthetic demo callback now uses this contract; no transport, background worker, timer, deadline, hardware or production integration yet. Old readings clear before a new request; only the matching ticket may publish. Six session tests (including the two previous demo-state scenarios) plus the two core boundary tests cover stale sessions, duplicate/out-of-order replies, cancellation, zero, absence and exhaustion. Eight preview tests in total, four net new; exact new head CI not yet verified. No dependency changes or edits to shared diagnostic sources. F22.04 is partial; worker ownership, bounded async channel, timeout, shutdown and UI event-loop integration remain pending. No independent review or merge.

## F22.04 — Monotonic request deadlines

Baseline `7001a37` passed [Slint CI 45999329877](https://github.com/croquete1/obdium/actions/runs/45999329877), including all three platforms and format. Core probe 45999329952, legacy CI 45999329917 and House Rules 45999329928 passed; all 12 open PR heads had successful CI evidence. Added an injected `Instant` timestamp to request/completion, a fixed two-second synthetic preview deadline (not a vehicle protocol timing recommendation), checked deadline arithmetic, exclusive deadline semantics, explicit timeout display and expiration of the single outstanding request. A stale ticket cannot alter another request's state; a matching completion before its start time fails closed. Three deterministic tests cover just before/at/after deadline, repeated expiration, recovery, stale tickets and clock order; previous tests now pass explicit timestamps. Eleven preview tests total, three net new; final SHA CI not yet verified. Existing synthetic callback still completes synchronously; no background worker, periodic timer or vehicle IO, so expiration is checked at request/completion or explicit expire call, not autonomous while idle. No dependency or shared core change, independent review or merge. Future worker must enforce cancellation and deadlines independently and deliver typed events without blocking UI.

## F22.04 — Bounded synthetic worker and UI event integration

Baseline `c881f34` passed [Slint CI 46007802767](https://github.com/croquete1/obdium/actions/runs/46007802767) on Linux, Windows and macOS, format included; headless core 46007802755, legacy CI 46007802768 and House Rules 46007802761 passed. All twelve open PR heads had successful CI evidence. Introduced one named standard-library worker thread, capacity-one command and completion channels, nonblocking UI submission and receive, and a Slint 50 ms timer that consumes at most one result per tick, expires requests independently of incoming replies and only redraws session state when it changes. The UI conservatively uses receipt time for deadline validation; queued results from old sessions are rejected by the existing ticket contract. Full command queue and disconnected worker are explicit states; backpressure may block only the worker's completion send. Shutdown stops the timer, invalidates session, drops both channels and joins the worker after the event loop. Three worker tests cover correlated result, full/closed channels and shutdown with an unconsumed command/reply; fourteen preview tests in total, three net new, not yet run on this SHA. No runtime dependencies or shared core edits. The worker performs only constant-time synthetic computation: no real port, ECU command, blocking transport, cancellation of physical I/O, performance measurement or GUI launch verification. Timer is active while the preview window is running (including idle) and must be profiled/refined before production. Future worker must own the actual transport and enforce independently bounded physical cancellation/deadlines. Independent review, dependency audit and merge remain pending.

## F22.04 — Revocable worker permits

Baseline `fcf1198` passed [Slint CI 46010270113](https://github.com/croquete1/obdium/actions/runs/46010270113) on Linux/Windows/macOS; core 46010270279, legacy 46010270231, House Rules 46010270197 passed. All twelve open PR heads had successful CI evidence. Review found that the old worker received a bare ticket, so logically cancelled or expired queued work could still be computed. Introduced a typed permit carrying ticket, monotonic start/deadline and shared atomic revocation. Stop, cancel, timeout and successful completion revoke the permit; worker checks before synthetic computation and before enqueueing result. A racing publication is still rejected by the receiving session. No unbounded queue or additional crate. Two new deterministic tests cover revocation across terminal states and actual synthetic computation gate; sixteen preview tests total (new SHA not yet run). Existing queue and shutdown tests retained. Cancellation is cooperative, not a physical transport interruption; blocking completion send remains bounded in memory and is released by receiver drop. No real vehicle I/O or performance claim. Independent review and merge remain pending.

## F22.04 — Format regression and single-execution observation boundary

CI [46013898377](https://github.com/croquete1/obdium/actions/runs/46013898377) failed at the early Rustfmt gate only: one `matches!` assertion exceeded the pinned formatter's wrapping preference. Applied the exact correction shown by Rustfmt (patch artifact 15204876823). Native jobs were skipped, not passed; legacy CI 46013898345 and House Rules 46013898326 passed; core 46013898387 was queued at inspection. This reinforces separating formatting from costly build jobs and reading exact formatter output. Code review found an additional gap: a cloned permit could cause duplicate execution even though duplicate completion was rejected. Added shared atomic one-time execution claim and revoked outstanding permits on session drop. Worker now owns a narrow read-only `ObservationSource`, with only the synthetic implementation enabled; this is not a physical transport abstraction with bounded IO yet. Injected missing-data source test verifies one read and no false zero; cloned permit and session-drop regression test added. Shutdown test submits a distinct second ticket instead of reusing an already processed one. Eighteen preview tests total, two net new, pending new SHA CI. No dependency or shared backend edits, no adapter access, no release, no independent review or merge. Future physical sources must receive the cancellation/deadline contract inside actual IO, not merely be checked at the observation boundary.

## F22.04 — Fix Drop-related test compilation regression

CI [46015641435](https://github.com/croquete1/obdium/actions/runs/46015641435) passed Rustfmt but failed Clippy's all-targets compilation on Linux, macOS and Windows with Rust E0509 at the counter-exhaustion test: struct update syntax `..Default::default()` moves non-Copy fields out of a temporary `PreviewSession`, which now implements `Drop`. The two errors per platform concern `Option<Permit>` and `Option<Scalar>`, not independent runtime failures. Replaced that test's update syntax with explicit initialization of all six fields; retained the generation-overflow assertion, Drop-based revocation, one-time claims and all 18 preview tests. Avoid struct update syntax for Drop types with non-Copy fields; audit existing construction sites when adding Drop, and compile all targets, including tests, before considering a change validated. This is an isolated compilation fix, not a transport feature or a weakening of checks. House Rules 46015641244 passed; legacy CI 46015641417 was running and headless core 46015641555 queued at inspection. No successful native tests or release build on the failing SHA. New SHA CI pending, independent reviews for #4, #10, #14 and #15 absent at inspection. No new dependencies, shared source changes, physical IO or merge.

## F22.04 — Typed observation outcomes

Baseline `b4f6fa3`: Linux and Windows passed Slint 46017157757, core 46017157557 and legacy CI 46017157628; Linux Slint logs show 18 passed, zero failed. House Rules 46017157736 passed. All three macOS jobs cancelled twice; logs unavailable (BlobNotFound), cause unconfirmed. Preserve that baseline SHA as partial evidence, not a green matrix. PR #13 macOS retry and #10 conversion CI queued at inspection, left unchanged. Continued only the preview branch rather than endlessly rerunning without diagnostics. The prior observer exposed only Scalar, conflating missing data, invalid unit/value and source failures. Added typed Observation (Rpm, NoData, Invalid, SourceFailure); the worker maps its read-only source's io::Result to a typed outcome and publishes it through the existing correlated completion channel. Session stores that outcome, UI renders distinct messages, zero remains valid, timeout remains a separate lifecycle state. Two additional tests cover stale failure rejection and a simulated source error through observe and session completion; updated existing tests for explicit missing/invalid states. Twenty preview tests in source, new SHA CI pending. Source failure is deliberately generic, no raw error contents exposed; no automatic retry, no physical transport or typed protocol/adapter errors yet. No new dependencies, no changes to shared backend, no merge, independent reviews absent for #4/#10/#14/#15 at inspection.

## F22.04 — Source budget and typed I/O error categories

Baseline `1c4217e` passed Slint 46033394017 (20 tests on Linux, all three OS), headless core 46033394036, House Rules 46033394112 and legacy CI 46033394070 after targeted macOS retry. PR #10 remains green; PR #13 comment handling passed 22 lookup tests in Linux but needed isolated Rustfmt correction. This preview change passes the existing revocable permit into the observation source and exposes a monotonic remaining budget (exclusive deadline, cancellation, invalid clock order). Distinguish source timeouts, disconnection-related error kinds, unsupported, invalid data and generic source failures; do not confuse source timeouts with session deadlines or retry failed reads automatically. Check revocation after the source returns; the worker retains its fresh time check before enqueueing and the receiving session retains its deadline check. Three tests cover remaining budget, error mappings and cancellation inside a fake source. Twenty-three preview tests in source; new SHA CI pending. The post-source check inside observe uses its injected timestamp for deterministic tests; actual deadline checks remain in the worker and UI. This is a cooperative contract, not an enforced physical I/O timeout or a real transport. Only synthetic production preview source remains enabled. No new dependencies, shared backend changes, vehicle IO, independent approval or merge.

## F22.04 — Fresh monotonic timestamps at observation and receipt boundaries

Baseline `57ed7ae` passed all four workflows: Slint 46037699848 (23 Linux tests, Linux/Windows/macOS matrix), core 46037699863 and legacy CI 46037699868 after targeted macOS reruns, House Rules 46037699831. PR #13 `f91ad5f` Linux and macOS passed, Windows running at inspection; #10 remains green. Independent reviews absent for #4/#10/#13/#14/#15. Inspection identified two time-of-check gaps: observe reused the pre-read timestamp after source work, and the UI timer reused its pre-receive timestamp to accept a completion. Use a fresh injectable monotonic clock before and after reading, retain the worker pre-publication check, and sample again after receive. A helper expires the current session before accepting the reply and reports expiry as a UI change even if the reply is rejected. Two deterministic regression tests exercise deadline crossing inside observe and late reply rendering; 25 preview tests in source, new SHA CI pending. No physical I/O, additional dependencies, shared core modifications or merge. This enforces publication freshness, not interruption of a blocking transport. Next: implement a bounded fake transport with explicit read budget, before real adapters.

## F22.04 — Explicit bounded transport dispatch budget

Baseline `ccc2ac6` passed legacy CI 46042993160, Slint 46042993110 (25 Linux tests), House Rules 46042992987 and headless core 46042993064 attempt 2 after a cancelled macOS job. Refresh the permit budget after claiming and before dispatching; pass the remaining duration explicitly to the synthetic observation boundary. Three deterministic fake-transport tests verify partial budget propagation, deadline crossing before dispatch (zero reads), and an over-budget read capped at expiry without retry. The fake advances an injected monotonic clock, never sleeps or touches hardware. A source timeout before session expiry remains distinguishable from session expiry. No real I/O timeout enforcement, physical compatibility or independent approval; exact new HEAD CI pending. No dependencies or shared core changed.

## F22.04 — Standard engine-speed range validation

Baseline `3ff47ca` passed Slint preview 46046270629 (28 Linux tests), House Rules 46046270743, legacy CI 46046270796 and headless core 46046270644 (both attempt 2). The preview observation represents standard Mode 01 PID 0C engine speed, not an OEM-specific tachometer. The existing backend `engine.rs` uses two unsigned bytes divided by four; the representable interval is 0 to 16383.75 rpm. Reject values outside that interval, including nonfinite values, rather than displaying a plausible-looking measurement. Preserve valid zero, maximum, missing data and existing unit checks. One deterministic fake-source regression covers both endpoints, just above maximum, a huge finite value, negative, NaN and infinity through observe and session completion. No shared core changes, no rounding or quantization requirement for Scalar, no physical adapter access, no new dependencies. 29 preview tests in source; exact new HEAD CI and independent review pending. No local RED/GREEN execution claimed.

## F22.04 — Displayed sample freshness

Baseline `e37d4aa` passed Slint 46073934338, core 46073934423, CI 46073934396 and House Rules 46073934405. A successful synthetic RPM reading previously remained visible indefinitely. Store a conservative monotonic age bound from request start and invalidate the numeric display after five seconds (preview policy, not an OEM requirement). This is distinct from the two-second request deadline; error outcomes retain their diagnostic label until a new request or stop. Existing UI timer drives the stale transition. Two deterministic regressions cover the exact age boundary, true zero, duplicate rejection, refresh, invalid clock order and stop. No automatic reads, physical vehicle access, dependency changes or shared core modifications. New HEAD CI, actual GUI launch and independent review remain pending. Lesson: request correlation does not establish ongoing freshness; distinguish an old successful measurement from an unsuccessful request.

## F22.04 — Separate core identity from transient demo feedback

Baseline `665bf71` passed Slint 46078868484, headless core 46078868523, legacy CI 46078868462 and House Rules 46078868460. Previously dispatch errors overwrote the persistent core status, and stopping the demo could leave an obsolete retry message. Keep the real disconnected core status separate from synthetic dispatch feedback. Submitted means requested, not completed; sample results remain in the RPM field. Clear transient feedback on sample/expiry updates while preserving unavailable-worker messages, and explicitly reset feedback when stopping. One deterministic mapping regression; no GUI launch or physical tests, no new dependencies, no claim of independent approval. Exact new HEAD CI pending. Lesson: separate persistent connection identity from transient operation outcome.

## F22.04 — Revoke pending requests on invalid clock order

Baseline `1ce4821` passed Slint 46102387553, headless core 46102387485, legacy CI 46102387462 and House Rules 46102387519. A pending request previously stayed outstanding when timer time preceded request start, even though the worker permit rejected that timestamp. Revoke the permit immediately at the timer or matching completion boundary; distinguish invalid clock order from an ordinary timeout. Preserve stale-ticket rejection, retry and stop behavior. Added deterministic timer regression and updated the existing invalid-clock expectations. No physical tests, GUI launch or local Rustfmt execution; exact new HEAD CI pending. No dependencies or shared backend changes.

## F22.02 / F22.08 — Native window startup smoke gate

Baseline `13c7e01`: Slint 46105167616, headless core 46105167625, legacy CI 46105167667 and House Rules 46105167614 all passed. Compilation and unit tests alone did not launch the window. Add an explicit `--smoke-test` argument to the same experimental executable; the UI event loop must observe a visible window with disconnected core, inactive demo and unavailable RPM, then exit and join the synthetic worker. An early close or failed state is a nonzero exit. Linux CI runs the release executable under Xvfb with a bounded external timeout; no adapter access or automatic demo request. API reference: https://docs.rs/slint/1.19.1/slint/struct.Window.html and https://docs.rs/slint/1.19.1/slint/fn.quit_event_loop.html . This does not verify rendered pixels, keyboard/focus/accessibility, Wayland, Windows or macOS window launch. No dependency or lockfile changes; Xvfb/xauth are Linux CI-only prerequisites. Exact HEAD CI pending; no local Rustfmt or GUI launch claimed.

## F22.02 / F22.04 — Native synthetic session smoke

Baseline `90d4f88` passed Slint 46105999412, headless core 46105999395, legacy CI 46105999463 and House Rules 46105999464. Linux job 140858829246 ran 42/42 Rust tests and the actual Xvfb release startup check successfully; Windows/macOS window checks were skipped by design. Extend the explicit offline smoke argument to invoke the generated demo and repeat callbacks, observe two synthetic RPM results through the real worker/event loop, start a third request and stop before its completion can be processed, then verify the cleared UI remains stable for 250 ms. Check core identity and worker availability throughout; bound the whole flow by 10 seconds plus the existing external watchdog. No actual keyboard/mouse input, visual validation, physical adapter or additional dependency. New exact HEAD CI pending; no local compilation/formatting or GUI execution claimed. Lesson: startup success does not validate interaction and asynchronous session lifecycle.

## F22.04 — Native restart and stale measurement smoke

Baseline `9a27ed1` passed Slint 46107291830, headless core 46107291914, legacy CI 46107291894 and House Rules 46107291828. Linux job 140862833163 recorded 42/42 Rust tests and "Native window smoke passed: startup, two samples, cancellation and shutdown". Extend the existing runtime smoke after its 250 ms stopped-state guard: restart through the generated callback, require a pending state and a new synthetic observation, wait for the existing five-second freshness rule to remove the numeric sample and expose retry, then stop and check the idle state. Bound the entire flow to 15 seconds internally, 25 seconds externally plus 5-second kill grace. No change to product sampling deadlines, source, dependencies or lockfiles. The new smoke is pending CI, not locally executed or formatted. Windows/macOS/Wayland GUI, keyboard/focus, accessibility, licensing/security review and independent approval remain pending.

## F22.05 — Invalidate passive selection feedback on edits

The preview previously retained the last validation message after the operator changed the serial port, host baud rate or vehicle protocol. Each ComboBox now invalidates that feedback on user selection; only the existing explicit validation callback may report a newly validated target. No target is opened or stored and the disconnected vehicle state is unchanged.

Manual regression (synthetic/bench serial inventory, no vehicle connection): list ports, select a port and validate; confirm the message explicitly says no connection opened. Change the selected port, baud rate and protocol separately, revalidating between edits; after each edit the previous message must disappear and the UI must request revalidation. Repeat with keyboard selection and after a new scan; an empty inventory must not permit validation. Verify that no adapter opening, ECU command or database write occurs. Slint ComboBox callback reference: https://docs.slint.dev/latest/docs/slint/reference/std-widgets/basic-widgets/combobox/.

Source inspection only; local Slint/Rust toolchain unavailable, no runtime RED/GREEN, compile, GUI smoke or platform validation performed. Keep this development branch unmerged until exact-head CI, manual regression and review; no new dependency or lockfile change.

## Historical F22.05 slice — Typed live measurement presentation (synthetic only)

The Slint diagnostic preview now consumes the existing core LiveRead/EcuLiveReading contract for a labelled static vehicle-speed fixture. A genuine zero remains numeric, missing ECUs retain their source identifiers, and wrong-unit/non-finite measurements cannot appear as zero. The presenter handles all four currently supported native PIDs with canonical units; no protocol scaling is duplicated. Three new deterministic presentation tests cover the synthetic fixture, four units, extended CAN identity, missing data and invalid values. The existing offline window smoke additionally checks that the fixture appears in the demo and is cleared when the demo stops.

No physical adapter access, worker connection, ECU commands, automatic polling, database writes, new dependencies or lock changes. Local Rust/Slint toolchain unavailable: source changes and assertions inspected, no local formatting, compilation, test run or GUI smoke claimed. The branch has no open PR of its own at inspection, so previous parent CI is not evidence for this revision. Keep it unmerged until exact-head validation and review.

## Historical F22.05 slice — Offline native worker/event-loop acceptance

The explicit Linux window smoke spawns the Rust DiagnosticWorker and drives it from Slint's nonblocking timer before the synthetic demo. It submits a capability probe, RPM read and confirmed DTC read while disconnected, requires each matching sequence and typed Disconnected result, requires the UI to remain idle with no measurement, then confirms worker shutdown before starting the demo smoke. Any wrong result, unexpected sequence, channel error, shutdown failure or overall timeout fails the smoke. No Connect request, port enumeration, physical vehicle command, automatic retry, new dependency or lockfile change. This is offline acceptance, not production GUI wiring or proof of bounded physical I/O. Exact-head validation on #105 remains pending.

## F22.05 — Accessible control names and keyboard activation

Each preview ComboBox has an accessible label describing its purpose. The Linux AT-SPI smoke verifies the initial and active labels, checks button focusability, focuses the native X11 window, verifies keyboard focus on the start and sample buttons, starts the synthetic demo with Space and reads the sample with Enter. The test drives only the synthetic demo; it does not enumerate ports, open an adapter, send ECU commands or write data. xdotool is a Linux CI smoke prerequisite, not an application runtime dependency.

Use the arrow keys or Home and End on a focused selector. Enter and Space
open and close its list. Escape closes it and keeps the selected value.
The wheel changes the selection only while the field has focus. Windows
UI Automation can select an item or set a unique, exact label. Changing the
language updates the interface and saves the language while keeping unsaved
unit choices separate. A port selection never starts a connection.

On Windows, run the following from the repository root in PowerShell 7
with a local build and an interactive desktop.

    cargo build --manifest-path experiments/slint-preview/Cargo.toml --locked
    pwsh -NoProfile -File scripts/tests/slint_windows_choices.ps1 -Executable experiments/slint-preview/target/debug/obdium-slint-preview.exe

The test uses the application's own window, UI Automation and a new temporary
profile. It sends no global input. It checks an unavailable port, an unknown
language, a draft unit, both language directions, persistence and the original
DTC description alongside the Portuguese note. Use `-Verbose` to locate the
isolated test data. These checks complement the Linux AT-SPI test. Full
screen-reader review, rendered focus and all-control keyboard traversal
remain open. No adapter or vehicle is needed.

## 2026-12-01 — Bounded live trend candidate

The Slint preview now retains up to 60 successful samples per ECU/PID series and at most 128 series. It renders a separate vector line plot for each ECU, with an ECU-local vertical scale, oldest-to-newest sample order, unit, count, minimum, maximum, latest value and monotonic age. The same values remain available as text. Only finite values with the PID's expected unit enter history. History is session-local and memory-only; successful explicit reads append bounded, age-stamped ECU series across fresh capability re-probes within the same adapter connection. It clears on a new connection, disconnect or failure. This baseline used individual requests. The [standard live monitor](#standard-live-monitor) now also supports explicitly started series. No new dependency or lockfile change.

Windows local verification for vector rendering: Slint preview tests (36), strict preview Clippy, preview formatting, locked release build and offline window smoke passed. The core (257 unit + 2 headless) and legacy bridge (7) evidence is unchanged from the parent candidate; this follow-up changes only preview presentation and documentation. The smoke used only the disconnected worker and synthetic demo; no physical adapter or vehicle was used. Fresh hosted exact-head checks, screen-reader validation, remaining feature parity, data migration/restore and cutover acceptance are pending.

## 2026-12-01 — Expanded standard live measurements

The explicit classic-CAN live reader makes six standard Mode 01 PIDs available: engine load, coolant temperature, engine speed, vehicle speed, intake air temperature and throttle position. The MAP (0B) and MAF (10) default decoders remain covered by arithmetic tests, but their values are withheld from native selection, display and chart history until same-session per-ECU scale evidence is integrated; PID 00 support alone does not establish that scale. Readiness detail reports the readings as unavailable while scale is unresolved. Reads remain user-triggered and one-shot; no polling, retry, database write, transport change or new dependency was added. This remains a staged preview, not full parity or cutover acceptance.

## F22.08 — Native package verification (IN_PROGRESS)

Part of [#26](https://github.com/croquete1/obdium/issues/26), based on #168 at
`2133a57`. After the locked release build, run
`python -B scripts/ci/slint_package.py` from the repository root with Python
3.11+ on Windows x64 or Ubuntu x64 with dpkg-deb, Xvfb and the preview runtime
dependencies. The script creates a temporary Windows portable ZIP or Ubuntu
DEB, extracts it into a fresh path, verifies the binary, licence and four
bundled data files against their SHA-256 digests, runs the native synthetic
window smoke from another directory and verifies the files again.

These private fixtures are deleted after use. Extraction and launch on a
prepared host do not establish clean-machine dependencies, recovery of real
user data, signing, distribution rights, Wayland support or physical acceptance.
The development resource
fallback remains available. Tauri stays the production desktop.

The Windows CI runner uses its WiX 3 toolset for MSI installation, removal and an administrative image
and the SHA-256 pinned NSIS 3.13 compiler from the Tauri binary mirror for a
per-user extraction into an empty temporary directory. Both copies run the
synthetic window check and must preserve the portable manifest byte for byte.
These unsigned test packages are disposable. The MSI removal check must preserve an unmanaged file. A synthetic 0.0.9 package carries a distinguishable licence copy. The CI-only
failure package interrupts its replacement after removal of the prior product
inside the MSI transaction. CI must detect that specific error, verify the
restored payload and launch it, then upgrade to 0.1.0 and verify it again.
Regular PR and push runs use the same binary for this control. The manual
workflow also checks replacement of the executable.

### Installed profile continuity

The ZIP, NSIS, MSI and private DEB checks run the installed binary with
`--smoke-test --verify-upgrade` from the package test directory. This is a
fixture-only check. The ordinary window smoke stays independent of saved
state. Only the child process receives the isolated config and application
data locations. The test sets up one synthetic profile per installer run,
outside the package. It does not seed it again between versions.

The installed reader must recover PT-PT, the imported connection summary
and a distinct earlier backup. Two v1 metric overrides must coexist with
four inherited imperial units. The recording reader must preserve the order
and distinguish a response from an unanswered request. No serial port is
selected, even though auto-connect is true in the fixture. The checker
verifies the file hashes before and after each launch and after removal.
A separate inconsistent backup must fail in both the ZIP and DEB checks.
The private DEB cycle verifies recovery by removal and reinstallation after
an upgrade and rejects an invalid archive. MSI tests transactional rollback.

### Upgrade and recovery across two Slint builds

Run **Slint preview** manually on the candidate branch to repeat the MSI and
DEB cycles with the earlier profile reader from [#396](https://github.com/croquete1/obdium/pull/396)
(`57447fe3ad83543dc9c9b4b498ac9ce1ff7db7a3`). The job checks the pinned
checkout and builds it from source with its own lockfile and target directory.
This extra cold build only runs on manual dispatch. The ordinary checks still
run first, including the ZIP, NSIS and invalid-profile controls.

With the earlier build under `.baseline`, the additional checks run
`python -B scripts/ci/slint_package.py --compare-baseline` on Linux and
`python -B scripts/ci/slint_windows_install.py msi --compare-baseline` on a
disposable Windows Actions runner. Identical executables fail before either
installation. Each launch checks the installed files against the expected
build and the same external profile. The licence marker is checked separately.
MSI must restore the earlier build after the injected failure. DEB recovery
removes the upgraded package and explicitly reinstalls the earlier build.

These are two development revisions with synthetic installer versions.
Real user databases, signed releases and production upgrades remain outside
this test.
