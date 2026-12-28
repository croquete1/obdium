# Tauri startup and passive serial discovery

[Português (Portugal)](2026-12-28-tauri-startup.pt-PT.md) · [Desktop guide](../desktop.md) · [Roadmap](../ROADMAP.en.md)

F03.03, F03.08 and F06.01 remain in progress. [PR #504](https://github.com/croquete1/obdium/pull/504) builds on [#502](https://github.com/croquete1/obdium/pull/502) and covers parts of [BUG-014](https://github.com/croquete1/obdium/issues/21) and [BUG-009](https://github.com/croquete1/obdium/issues/503).

## What changed

Startup could lose both port and status requests before the listeners were installed. A fixed delay could also initiate another connection. In `f532783e`, the backend acknowledges the page after installing its listeners. The UI may repeat only the page announcement. A five-second deadline limits automatic startup to one attempt on an idle page.

The old query tried to open each port at six rates and reset the adapter. In `2d22b94d`, the query uses Slint’s passive inventory. After three seconds the UI stops waiting and allows a manual refresh. It distinguishes an empty list, a failure and an oversized inventory. Only an explicit connection request or an opted-in startup preference can initiate a port opening. Demo mode remains available when enumeration fails.

## Source migration

The Tauri port listener was the sole internal consumer of `OBD::get_open_serial_ports()`. The function was removed because the operating system cannot provide the adapter’s configured rate. To migrate an external Rust consumer, follow these steps.

1. Obtain `SerialPortInventory::discover()?` in `adapter_discovery`. Display `names()` without changing case, spaces or identifiers.
2. Ask the user for the configured rate from `SERIAL_BAUD_RATES`. Validate the rate with `NonZeroU32` and the protocol with `ProtocolSelection::try_from`.
3. Before opening the port, obtain a fresh inventory and call `select` with the exact name, rate and protocol. Refuse the connection if enumeration fails or the port has disappeared. Tauri also refuses inventories with over 256 ports or any name exceeding 512 bytes.

Preference and recording formats are unchanged. Automatic connection retains the selected protocol. Legacy records without a protocol use automatic selection. Another device can reuse a port name.

## Evidence and limits

- Windows with Rust 1.100.0 passed formatting, Clippy with warnings denied and optimized builds in all three packages. Core passed 1,081 tests and 16 integration tests. Tauri passed the same 1,081 and 86 application tests. Slint passed 216 with `test-support`. All 246 frontend tests passed.
- Edge with simulated Tauri events reproduced both lost requests and premature connection. After the fix, 100 page loads produced 100 listings and 100 status requests. The 50 existing sessions were preserved. Only the 50 idle pages requested a connection. With no rate selected, keyboard focus moved to the rate picker. After selecting 38,400, Enter sent one request.
- A temporary combination with [#497](https://github.com/croquete1/obdium/pull/497) at `3f00cc14` passed 247 frontend tests, 1,212 Rust tests and two extra synthetic replay checks. [PR #500](https://github.com/croquete1/obdium/pull/500) requires reconciling three CSS files inherited from the base of #504.
- No physical connection. The full Windows/Linux matrix, review, integration, permissions diagnostics and authorized hardware tests remain open.
