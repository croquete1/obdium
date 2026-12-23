<a id="obdium"></a>

# ![OBDium](docs/brand/banner.svg)

<a id="about"></a>

Offline-first OBD-II diagnostics for Windows and Linux. Connect a compatible ELM327 serial adapter to read fault codes and plot live sensor data. Look up a VIN locally without an adapter.

[Try the demo](docs/desktop.md) · [What's changed · Novidades](changelog/README.md) · [Documentation](docs/README.md) · [Build from source](docs/development.md)

[Native Slint workbench design](https://github.com/croquete1/obdium/blob/04c40d484bbe52410009426cc1727ce5d3ec53b6/docs/design/obdium-workbench.md) · [Current Tauri desktop](docs/desktop.md#tauri-desktop-preview) · [Upstream gallery](docs/desktop.md#screenshots)

<a id="demo-mode"></a>

<a id="connecting-to-a-vehicle"></a>

## Quick start

Explore the desktop without a vehicle. Open **Connection**, select **DEMO MODE** in the serial port list and choose **Connect**. Check the demo banner before exploring the dashboard. [Demo files and connection guide](docs/desktop.md)

<a id="understanding-each-feature"></a>

## Features

| Task | Where to look | What to check |
| --- | --- | --- |
| Investigate a fault | DTC | A reported code alone cannot identify a failed part. |
| Follow a sensor | OBD Dashboard and Graphs | Check support and units. Missing readings differ from zero. |
| Review emissions monitors | Readiness | Completion does not certify emissions compliance or roadworthiness. |
| Identify a vehicle | VIN Decoding | Local vPIC records can produce incomplete or ambiguous matches. |

## Download

This is the [croquete1 development fork](https://github.com/croquete1/obdium) of [provrb/obdium](https://github.com/provrb/obdium). Check [fork releases](https://github.com/croquete1/obdium/releases) for published builds. [Original releases](https://github.com/provrb/obdium/releases), [screenshots](docs/desktop.md#screenshots) and the [original manual](https://provrb.github.io/obdium/) describe the upstream application.

## Fork development status

The [native Rust and Slint preview](experiments/slint-preview/README.md) is under development. The planned workbench keeps compact navigation, a collapsible connection panel and native controls. The Tauri 2 desktop remains available during the transition. Windows and Linux are active validation targets. New macOS builds and acceptance are deferred. Compatibility depends on the adapter, protocol and vehicle.

[Roadmap](docs/ROADMAP.md) · [Build checks](https://github.com/croquete1/obdium/actions) · [Pull requests](https://github.com/croquete1/obdium/pulls)

<a id="build-from-source"></a>

<a id="implementation-and-logic"></a>

## Contributing

See [build instructions](docs/development.md#build-from-source) and [implementation notes](docs/development.md#implementation-and-logic). Read the [contribution guide](CONTRIBUTING.md) and [engineering and safety rules](AGENTS.md). Use synthetic examples in public reports. Keep vehicle identifiers and customer recordings private.

## License

[GPL-3.0](LICENSE). Original copyright and attribution are preserved. [Support the upstream author](https://ko-fi.com/provrb).
