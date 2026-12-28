# Desktop guide

**English** · [Português (Portugal)](desktop.pt-PT.md)

[Documentation](README.md) · [Build from source](development.md) · [Upstream manual](https://provrb.github.io/obdium/)

## Screenshots

The [Linux build of PR #131](https://github.com/croquete1/obdium/actions/runs/51421243553) rendered these views directly from the [Slint executable at 78f2fac3](https://github.com/croquete1/obdium/blob/78f2fac31b6ddcbed64593e4bdc13b5456133e96/scripts/capture_slint_visual_evidence.py). This development preview shows a disconnected session. No vehicle measurements were taken.

### Live data

The connection panel shows the serial port, baud rate and vehicle protocol. The empty reading area means that the session has no results yet.

![Slint live data in dark mode with no adapter connected](slint/live-dark-en-1440x880-open-1-default.png)

### Vehicle and ECUs

The light theme shows ECU capabilities and vehicle identification separately. The VIN action is unavailable while disconnected.

![Slint vehicle view in light mode before any VIN or ECU read](slint/vehicle-light-en-1440x880-open-1-default.png)

<a id="tauri-desktop-preview"></a>

## Using the Tauri desktop

The steps below apply to the existing Tauri application. The [native Slint preview](../experiments/slint-preview/README.md) has different controls.

## Demo mode

1. Use a trusted, sanitised `requests.json` in the application's data directory. The source tree includes a [sample recording](../backend/data/requests.json). Preserve existing recordings before changing files.
2. Open **Connection** and choose **DEMO MODE** from the serial port list.
3. Select **Connect** and confirm the demo banner appears. All readings in this mode are simulated.
4. Open **OBD Dashboard** and select a sensor. Compare its unit with the vertical axis in **Graphs**.

If a value is missing, check whether the recording includes the requested measurement. Do not substitute zero.

## Connecting to a vehicle

Keep the vehicle stationary and follow the manufacturer's diagnostic and ignition instructions. Never run an engine in an enclosed space or operate diagnostic controls while driving. Start with read-only diagnosis. Do not clear codes or invoke state-changing functions to test a connection.

1. Connect the compatible ELM327 adapter to the vehicle and computer.
2. Under **Connection**, use **Refresh serial ports**. The list shows ports reported by the operating system. Refreshing it neither opens them nor identifies which ones are adapters.
3. Choose the exact **Serial port** and the adapter’s configured **Baud rate**. Check the rate and **Protocol** against the equipment documentation.
4. Choose **Connect**. The application rechecks port availability. Wait for confirmation and check for actual ECU responses before interpreting results.

While a connection is pending, choose **Cancel** to request a stop. Wait for confirmation. If the connection completed first, use **Disconnect**. If the result is still unknown after 40 seconds, the application checks the connection status once. Check the adapter and the displayed status before trying again. A slow system driver may still be busy. Cancelling cannot undo setup commands already sent.

If you enable **Auto. connect on startup**, check that the port still belongs to the same equipment. The application checks the saved name, rate and protocol. A port name can be reassigned to another device. Older settings without a protocol keep automatic selection. If your port disappears, refresh the list and choose again.

## Reading the panels

- **OBD Dashboard** — select a tracked card to stop tracking it. Select it again at the bottom of the dashboard to resume.
- **PID List** — browse sensor identifiers and custom definitions. Verify the source and vehicle applicability of any custom formula.
- **DTC** — record the exact code and context. A failed read cannot establish that the fault list is empty. The **Scan** summary separates confirmed (03), pending (07) and permanent (0A) codes and flags missing replies. **Cancel** stops waiting. A read already sent may finish. After 22 seconds without confirmation, the interface rejects late results. Check the connection before trying again.
- **DTC references** — the English reference is identified by its local catalogue revision. A code can require vehicle and manufacturer context or lack a local entry. The app preserves the code even if it cannot load or verify the catalogue. Restart after repairing the resource. A reference cannot establish a failed component.
- **DTC export** — the JSON list keeps `category`, `name`, `location` and `description`. Strict readers must also accept `ecu`, `status`, `service`, `completedAtUnixMs`, `codeBytes`, `reference`, `scanComplete` and `outcomes`. Each timestamp records the completion of a service read on the computer in Unix milliseconds, or `null` if unavailable. `codeBytes` holds the two observed code bytes. Check `scanComplete` and the outcome of each service before comparing lists. A manual export can contain partial results. Only a complete scan with codes can replace the automatic log.
- **VIN Decoding** — check local catalogue matches. Missing data cannot establish which safety equipment is fitted.
- **Settings** — review units, privacy and startup options. During a real connection, **Record OBD Responses** can save a recording. Check the destination using **Choose a File** before recording.

Recordings may contain VINs and other identifiers. Keep originals private, obtain consent for authorised sharing and use synthetic examples for public reports.
