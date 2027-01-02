# F22.08 · Linux validation on 1 January 2027

**IN_PROGRESS** · [#26](https://github.com/croquete1/obdium/issues/26). Upgrade and recovery passed on a prepared Linux host with synthetic data. Tauri remains the production desktop.

## Revisions and reproduction

| Input | Git SHA |
| --- | --- |
| [#531](https://github.com/croquete1/obdium/pull/531) | `4e993837a079d7996b7b16641997291c348345d6` |
| [#530](https://github.com/croquete1/obdium/pull/530) | `2daf1d53fa6355a457f5163d65ad430e54e251aa` |
| main | `104253ee4bf739e08e7485df14a1a5cc4af94b55` |
| [#490](https://github.com/croquete1/obdium/pull/490) | `829e35e682d95e7eda454119911fc4f3772421ff` |
| Git tree | `cf4d069c9e43ae3f2221ae6716f26294c67ae3b1` |
| [#396](https://github.com/croquete1/obdium/pull/396) | `57447fe3ad83543dc9c9b4b498ac9ce1ff7db7a3` |

| Release | SHA-256 |
| --- | --- |
| Slint | `bc80248b4002cd4b2f554458f5605b000e291f22156827a0a077ffb2195d5bb1` |
| #396 | `a30639280734d891cdd3ca41dcc97f8aa01083159e43811e1211627f90a27b22` |

Combine the first four revisions in order without changing their branches. Use the resulting tree and #396 in `.baseline`, each with a separate build directory. On Ubuntu 24.04.5 x86-64 with Rust 1.100.0 run `cargo build --release --locked --offline` in each `experiments/slint-preview`. Place each binary under its Slint project's `target/release`. The package checks include additional controls from #490. Results apply to the combined tree.

## Results

- Run `python3 -B scripts/ci/slint_package.py` from the root and repeat with `--compare-baseline`. Both unprivileged private dpkg cycles passed installation, invalid package rejection, upgrade, removal, previous version reinstallation and preservation of the user profile and unmanaged file. The non-empty directory warning is expected. Recovery requires explicit reinstallation.
- On X11, `slint_atspi_smoke.py` passed keyboard and simulated replay checks across all seven pages. `slint_import_dialogs.py` passed import, backup, consent and restore checks. With `--vehicle`, it verified JSON export, cancellation and reset of the VIN choice. The initial Weston probe lacked bundled data in its test copy. With `data/` beside the executable and the image user, `slint_wayland_smoke.py` passed.
- The licence inventory covered 557 dependencies, including 443 in the Linux graph and 351 in the Windows graph. `cargo audit --no-fetch` passed against the local 28 December 2026 database. Redistribution review remains open.
- Windows counter tests passed. MSI, NSIS and Windows measurements require the authorised runner. Clean machines, real data, independent review and applicable hardware checks remain outstanding. Disabled workflows stayed disabled.

## Local performance

Follow the [isolated procedure](../../scripts/benchmarks/README.md) with two virtual CPUs and a 5 GiB limit. Alternate empty and vPIC-prepared profiles. Times start at process launch. Idle CPU is a percentage of one core. The last column counts AT-SPI recoveries.

| Profile | Window (ms) | Settings (ms) | RSS (MiB) | Startup CPU (s) | Idle (%) | AT-SPI |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| empty 1 | 59.67 | 165.93 | 54.63 | 0.1 | 0.4 | 0 |
| empty 2 | 59.69 | 165.77 | 54.45 | 0.11 | 0.2 | 0 |
| empty 3 | 58.94 | 164.33 | 54.94 | 0.11 | 0.4 | 0 |
| empty 4 | 59.41 | 167.76 | 55.04 | 0.11 | 0.2 | 0 |
| empty 5 | 59.2 | 172.56 | 54.65 | 0.11 | 0.2 | 0 |
| **empty p50** | 59.41 | 165.93 | 54.65 | 0.11 | 0.2 | 0 |
| prepared 1 | 58.87 | 162.07 | 54.27 | 0.1 | 0.4 | 0 |
| prepared 2 | 58.99 | 159.85 | 54.72 | 0.1 | 0.2 | 0 |
| prepared 3 | 59.83 | 161.74 | 55.13 | 0.11 | 0.2 | 0 |
| prepared 4 | 60.18 | 173.74 | 54.54 | 0.11 | 0.2 | 0 |
| prepared 5 | 66.47 | 205.14 | 55.54 | 0.13 | 0.2 | 0 |
| **prepared p50** | 59.83 | 162.07 | 54.72 | 0.11 | 0.2 | 0 |

One `--chart-benchmark` launch at 960×540 verified 45 updates over five cycles, nine distinct snapshots and the latest 60 of 61 readings. Update plus window snapshot took 5.22 ms median and 5.63 ms p95. This excludes compositor presentation and cannot establish a performance advantage over Tauri.
