# F22.08 · Offline startup on Linux

[Português (Portugal)](README.pt-PT.md) · [#416](https://github.com/croquete1/obdium/issues/416) · [ADR-001](../../docs/decisions/ADR-001-slint-migration.md)

On 26 December 2026, with vPIC already installed, median time to open Settings was 164 ms for Slint and 1,177 ms for Tauri. These results apply to this virtual environment with a private X11 display, no network and no adapters. The Windows comparison and chart refresh measurements remain open.

## Results

Each cell gives the median of five runs and the range from minimum to maximum.

| Profile | App | Window (ms) | Settings (ms) | Initial CPU (s) | RSS (MiB) | Idle CPU (%) |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Empty | Slint | 59.56 (59.01–59.65) | 164.81 (137.97–171.12) | 0.09 (0.09–0.10) | 42.13 (41.29–42.48) | 0.00 (0.00–0.20) |
| Empty | Tauri | 87.94 (87.17–126.60) | 1077.04 (1013.79–1237.52) | 15.27 (15.16–17.41) | 561.68 (560.84–561.99) | 0.20 (0.00–2.80) |
| Prepared | Slint | 59.13 (58.73–63.79) | 163.53 (163.16–215.29) | 0.09 (0.09–0.11) | 42.03 (41.82–42.30) | 0.20 (0.20–0.40) |
| Prepared | Tauri | 89.17 (87.47–206.27) | 1176.96 (1037.66–1420.59) | 2.43 (2.37–2.95) | 555.00 (554.24–556.19) | 0.00 (0.00–0.20) |

Each run starts with a disposable home directory. A prepared profile contains only the verified vPIC database. Tauri installs the database automatically on an empty profile and verifies an existing file. Slint waits for an explicit user action. This difference contributes to initial CPU time. Profile preparation, external file verification and shutdown are outside the measurement. System caches may be warm.

## Measurements

- **Window** runs from process launch until X11 reports a visible OBDium window owned by the process. Polling takes place every 25 ms plus query time.
- **Settings** runs from the same start until one AT-SPI activation has a confirmed effect. Slint's language selector or Tauri's preferences export button must become visible and enabled. The test does not export data. Reading the two accessibility trees has different costs.
- **Initial CPU** sums user and system time at the 15 s sample. With two virtual CPUs the sum can exceed 15 s. **Idle CPU** measures the difference up to 20 s as a percentage of one core. At 100 ticks per second over 5 s, the resolution is about 0.2 percentage points. A zero value may reflect that limit.
- **RSS** sums resident pages at 20 s, with 4,096 bytes per page on this system. The [proc_pid_stat](https://man7.org/linux/man-pages/man5/proc_pid_stat.5.html) value is approximate. Shared pages can be counted more than once. The sum covers the Slint process or all three Tauri processes, including both WebKit helpers. It excludes the display server, observer and processes that exited before the first sample.

All 20 runs succeeded without AT-SPI snapshot recovery. The first sample was taken between 15.0008 and 15.0017 s. The second interval was between 4.9992 and 5.0001 s. A change in the process set between samples invalidates the run. Process identity includes both the PID and kernel start time.

## Reproduction

The following identify the source tree, executable SHA-256 digests and local test image.

- [main a1c3f040](https://github.com/croquete1/obdium/commit/a1c3f040194fa6d1020e44a9ea30381de84342cf) · Git `fcb83174e30f6d596fdd85f497a2817791aafe94`
- Slint `e6b83404a3d5a857f26cdffcbf925e5528b087ba959607e52bcb20676385ab1e`
- Tauri `372f1ff6f3dfa0cee23c68fe3f48b353a721e5daee83ea8ae6871f56252ed2ab`
- Docker `sha256:0cf1f0df0b8c91fb3874ba07bc2f6bcae2ead0619f3c53d07dce0fb44e65b492`
- Ubuntu 24.04 x86-64 · Rust 1.100.0 · Python 3.12.3 · WebKitGTK 2.52.6 · AT-SPI 2.52.0 · Xvfb 21.1.12 · 1920 × 1200

Use release builds from the same reviewed tree and a dedicated target directory. Prepopulate the dependency cache. Tauri needs the bundled frontend assets. Keep the four resources from `backend/data` under `target/release/data`. A different layout can stop Tauri from finding the database. The test rejects that result.

~~~sh
export CARGO_TARGET_DIR="$PWD/target"
cargo build --release --locked --offline --manifest-path backend/Cargo.toml --features custom-protocol
cargo build --release --locked --offline --manifest-path experiments/slint-preview/Cargo.toml
sha256sum "$CARGO_TARGET_DIR/release/obdium" "$CARGO_TARGET_DIR/release/obdium-slint-preview"
~~~

From the root of the revision containing the probes, point `CARGO_TARGET_DIR` at that target directory and set `IMAGE` to a reviewed local image. It needs both executables' runtime libraries, Python 3.12, python3-gi, gir1.2-atspi-2.0, at-spi2-core, dbus, busctl, xvfb, xauth and xdotool. Keep personal directories, devices and host sockets unmounted. Set `APP` to `slint` or `tauri`, `PROFILE` to `empty` or `prepared` and `SHA256` to the expected digest of the selected executable.

~~~sh
docker run --pull=never --rm --init --network none --read-only \
  --memory 5g --shm-size=256m --pids-limit 192 --cpus 2 --cap-drop ALL \
  --security-opt no-new-privileges --tmpfs /tmp:rw,exec,nosuid,nodev,size=3300m \
  --user 10001:10001 --entrypoint /usr/bin/timeout \
  --mount "type=bind,source=$CARGO_TARGET_DIR/release,target=/bench/target/release,readonly" \
  --mount "type=bind,source=$PWD/scripts,target=/probe,readonly" \
  "${IMAGE:?}" --kill-after=5 80 bash -euc '
    umask 077
    mkdir /tmp/user /tmp/runtime-private
    cd /tmp/user
    exec env -i HOME=/tmp/user OBDIUM_PRIVATE_ATSPI_BUS=1 PATH=/usr/bin:/bin \
      LC_ALL=C.UTF-8 XDG_RUNTIME_DIR=/tmp/runtime-private \
      xvfb-run -a -s "-screen 0 1920x1200x24" dbus-run-session -- \
      /usr/bin/python3 -B /probe/benchmarks/slint_startup_linux.py "$@"
  ' measure "${APP:?}" "${PROFILE:?}" "${SHA256:?}"
~~~

Use the JSON line only on exit code zero. In rounds 1, 3 and 5, run Tauri then Slint on the prepared profile, followed by Slint then Tauri on the empty profile. In rounds 2 and 4, reverse the profiles while keeping the same sequence of applications. Record deviations and investigate any rejection before starting a new series. Run the deterministic tests with `python3 -B -m unittest discover -s scripts/tests -p 'test_slint_startup_linux.py'`.
