# F22.08 — Partial live chart measurements

**Status:** IN_PROGRESS · issue [#462](https://github.com/croquete1/obdium/issues/462) · no physical validation

## Paths and data

Both timed probes use `scripts/benchmarks/fixtures/live-chart-parity.csv`: nine positions from one CAN 7E8 ECU, seven observed RPM values, one valid zero and two no-data gaps. Each interface runs one warmup cycle and five measured cycles, for 45 updates. The browser verifies displayed values, time labels and gaps. Slint compares exact history values, timestamps and gaps, then checks source, unit, counts, extrema, plot commands and axis labels in the UI model. The Slint chart does not display a time label per sample.

A second trace, `scripts/benchmarks/fixtures/live-chart-capacity.csv`, contains 61 RPM observations from the same ECU, including a valid zero. Outside the timed series, the legacy and Slint paths verify all 61 input values and timestamps and the exact final window of 60 values and labels; the initial zero remains a valid observation before it leaves the window. Slint also confirms that the native chart snapshot fits the visible window. The legacy path was changed from a nine-sample limit to 60 points per graph, matching the native history capacity per series.

- **Chart.js:** a local server serves the production frontend. `trackGraph()` receives synthetic events through a Tauri IPC stub. The harness captures and deterministically calls the production interval callback for each event, measures only `Chart.update()` and excludes scheduling. It reads canvas pixels before and after the timed and capacity traces to verify both visible changes.
- **Slint:** `--chart-benchmark` exercises `LiveHistory`, `observed_live_chart` and the native trends model used by the UI. `Window::take_snapshot()` measures a whole-window software-renderer snapshot.

## Local results

Windows 11 Pro x86-64, build 26200, Rust 1.100.0, Intel Core Ultra 9 185H. Chrome 159 used a 1,440 × 810 CSS-pixel viewport at device scale factor 1; the canvas backing store was 518 × 260 pixels. The Slint snapshot covered 1,440 × 810 physical pixels at scale factor 1.5. The Slint UI draws across a different area and rendering boundary.

| Path | Measurement | Median (ms) | p95 (ms) |
| --- | --- | ---: | ---: |
| Chart.js Canvas2D | Synchronous `Chart.update()` | 1.7 (1.5–1.9) | 2.5 (2.2–2.7) |
| Slint software renderer | History and UI-model update | 0.0429 (0.0389–0.0446) | 0.0732 (0.0656–0.0775) |
| Slint software renderer | Whole-window snapshot | 12.2963 (11.9289–13.3301) | 13.7796 (13.3235–14.6515) |
| Slint software renderer | Update plus whole-window snapshot | 12.3552 (11.9661–13.3606) | 13.8309 (13.3632–14.7130) |

Slint values are medians from six native launches. Browser values are medians from four page loads with the final deterministic harness. Parenthesized ranges show the minimum and maximum of each launch's median or p95. Slint's six median/p95 pairs were: model 0.0417/0.0775, 0.0440/0.0772, 0.0442/0.0771, 0.0389/0.0656, 0.0446/0.0693 and 0.0409/0.0678 ms; snapshot 12.0433/13.6724, 11.9289/13.7946, 12.5492/13.7646, 13.3301/14.6515, 13.0476/14.2741 and 12.0370/13.3235 ms; update plus snapshot 12.1150/13.7439, 11.9661/13.8586, 12.5954/13.8031, 13.3606/14.7130, 13.1074/14.3074 and 12.0909/13.3632 ms. Browser results by launch were 1.9/2.7 ms, 1.6/2.2 ms, 1.8/2.4 ms and 1.5/2.6 ms (median/p95). An earlier harness version waited for its real 1-second timer and intermittently hit the 3-second update-7 watchdog. The final version deterministically calls the same production callback; all four launches passed with 61 inputs, 60 retained rows and verified changed canvas pixels. Slint update timing covered `LiveHistory`, chart derivation, native trend conversion and the Slint model setter. Exact trace assertions were outside the timed interval.

`take_snapshot()` does not measure compositor presentation. The browser uses a Tauri stub and does not run inside a packaged WebView2 host. Capacity checks prove exact retention and visible native output, not equivalent presentation latency. These are partial local measurements; they do not support a direct comparison or general performance claim.

## Reproducibility identifiers

- Base checked before this work: `origin/main` `688323735a9eb2a2106954ec8da01d746273389a`.
- Measured code revision: `c5e300deaa8e3d5f8d9901cd5949abc250f73f5f`, on benchmark commit `e4cf6231059e2a86e212c7c2a716674140ca7124`.
- Slint release executable SHA-256: `42e49df81c0dbb89068ae1437ec809dc230e176597fa7c6935e67ea851699bba`.
- Nine-row trace SHA-256: `4666769e089dbab59fe5cb5c88b46c485d658c756f224566b3d0a74b69ca45c8`.
- 61-row capacity trace SHA-256: `d5b2ffd8a84a0a7d82f31dcdd19578f4dbd2d2c1a2e2f0845b7ca6f8010cbc39`.
- `frontend/scripts/features.js` SHA-256: `2bef3334b2e315cb832a11764010dfdcdfad3775ac7130a7c3798ed0a796e413`.
- `scripts/benchmarks/live-chart-browser.mjs` SHA-256: `ebff36cdf75443e528c9816de9cdb2fdda08cbcfa5dc777285df2591772396ca`.

## Reproduction

Start the local browser server:

```powershell
node scripts/benchmarks/serve-live-chart-browser.mjs
```

Open `http://127.0.0.1:4173/?benchmark=1` in Edge or Chrome. The server listens only on `127.0.0.1`; its stub sends no adapter commands.

Run the Slint release probe:

```powershell
cargo run --manifest-path experiments/slint-preview/Cargo.toml --release --locked -- --chart-benchmark
```

## Local verification

- `cargo fmt --manifest-path experiments/slint-preview/Cargo.toml --all -- --check` — PASS.
- `cargo clippy --manifest-path experiments/slint-preview/Cargo.toml --all-targets --locked --features test-support -- -D warnings` — PASS.
- `cargo test --manifest-path experiments/slint-preview/Cargo.toml --locked --features test-support` — PASS, 204/204.
- `node --test frontend/tests/graph-samples.test.mjs` — PASS, 21/21, including the 61-to-60 capacity regression.
- RED/GREEN: using `frontend/scripts/features.js` from the base commit, the regression failed with 9 rows where 10 were expected on the 10th observation; with the fixed source, it passed in the 21/21 suite.
- `node --check` for the four benchmark JavaScript files plus `frontend/scripts/features.js`, `python3 scripts/check_house_rules.py` and `git diff --check` — PASS. (The JavaScript syntax check covered the three `.mjs` harness files and `tauri-stub.js`.)
- The release Slint series passed in six launches. The browser harness passed four page loads, and capacity checks passed in both paths.
- `python3 -m unittest discover -s scripts/tests -p 'test_*.py' -v` — NOT PASS on the earlier full run: 415 tests, 178 failures, 60 errors and 5 skipped. Linux tests invoke WSL, whose distribution returned `execvpe(/bin/bash) failed: No such file or directory`; this is neither evidence of a patch regression nor a passing suite.

No physical validation occurred. No adapter was connected and no ECU command was sent.
