# Desktop guide

[Documentation](README.md) · [Build from source](development.md) · [Upstream manual](https://provrb.github.io/obdium/)

These instructions cover the Tauri desktop. The native preview has a [separate guide](../experiments/slint-preview/README.md).

## Demo mode

1. Use a trusted, sanitised `requests.json` in the application's data directory. The source tree includes a [sample recording](../backend/data/requests.json). Preserve existing recordings before changing files.
2. Open **Connection** and choose **DEMO MODE** from the serial port list.
3. Select **Connect** and confirm the demo banner appears. All readings in this mode are simulated.
4. Open **OBD Dashboard** and select a sensor. Compare its unit with the vertical axis in **Graphs**.

If a value is missing, check whether the recording includes the requested measurement. Do not substitute zero.

## Connecting to a vehicle

Keep the vehicle stationary and follow the manufacturer's diagnostic and ignition instructions. Never run an engine in an enclosed space or operate diagnostic controls while driving. Start with read-only diagnosis. Do not clear codes or invoke state-changing functions to test a connection.

1. Connect the compatible ELM327 adapter to the vehicle and computer.
2. Under **Connection**, refresh the serial port list and select the adapter. Check the protocol and baud rate against the adapter documentation.
3. Choose **Connect**. Wait for confirmation and check for actual ECU responses before interpreting results.

## Reading the panels

- **OBD Dashboard** — select a tracked card to stop tracking it. Select it again at the bottom of the dashboard to resume.
- **PID List** — browse sensor identifiers and custom definitions. Verify the source and vehicle applicability of any custom formula.
- **DTC** — record the exact code and context. A failed read cannot establish that the fault list is empty.
- **VIN Decoding** — check local catalogue matches. Missing data cannot establish which safety equipment is fitted.
- **Settings** — review units, privacy and startup options. During a real connection, **Record OBD Responses** can save a recording. Check the destination using **Choose a File** before recording.

Recordings may contain VINs and other identifiers. Keep originals private, obtain consent for authorised sharing and use synthetic examples for public reports.

## Tauri desktop preview

These views use the frontend at [adce734b](https://github.com/croquete1/obdium/commit/adce734b6f0fe4d30adc24b5710f695e281e3bf2) in Edge with a simulated Tauri bridge. The controls show their initial state before any adapter or vehicle data arrives.

![Connection settings with demo mode selected and no active session](brand/connection.png)

![VIN decoding panel with an empty input](brand/vin.png)

## Screenshots

These images show the original upstream desktop. Available controls can differ in this fork.

![Serial port selection before connection](../examples/connect-screen.png)

![Connected adapter](../examples/connected-screen.png)

![OBD dashboard overview](../examples/obd-overview-screen.png)

![Emissions monitor status](../examples/readiness-tests-screen.png)

![Supported PID list](../examples/supported-pids-screen.png)

![VIN decoder](../examples/vin-decoding-screen.png)

![Desktop settings](../examples/settings-screen.png)
