# F22.02 — Slint preview checkpoint

[Português (Portugal)](2026-12-05-slint-preview.md)

05/12/2026. PR [#15](https://github.com/croquete1/obdium/pull/15), head `945f5daa5844f669f2ce590f52191c7480a1fff8`, base `main` `9e20002c89b44ddd2ebe488913fdbd269803f7b2`.

## Isolated preview acceptance

The candidate keeps a separate Slint executable, pinned runtime and compiler 1.19.1, a version-controlled lockfile and synthetic samples. It involves no transport, ECU, diagnostic persistence or change to the cutover plan. The legacy Tauri build remains intact. The active Windows/Linux matrix passed. Policy still defers macOS. Native smoke testing covers the Windows window and, on Linux/X11, AT-SPI with labelled controls, keyboard focus and Space/Enter activation. The test observed 22 accessible nodes. This covers the F22.02 preview scope. Product parity, full screen reader support, Wayland, a real session, persistence, installation, upgrade, rollback and F22.03–09 remain unverified.

Exact head `945f5da` passed [CI Rust 47421694700](https://github.com/croquete1/obdium/actions/runs/47421694700), [Slint preview 47418330493](https://github.com/croquete1/obdium/actions/runs/47418330493), [House Rules 47418330483](https://github.com/croquete1/obdium/actions/runs/47418330483), [Rust format 47418330576](https://github.com/croquete1/obdium/actions/runs/47418330576) and [main push evidence 47418330500](https://github.com/croquete1/obdium/actions/runs/47418330500). No physical vehicle or adapter was used.

The command `cargo audit --file experiments/slint-preview/Cargo.lock --deny warnings --json` ran on the same head against the RustSec database updated on 05/12/2026 at 00:15 CET. Among 564 dependencies it found zero known vulnerabilities and four `unmaintained` warnings (`chrono`, `zbus_names`, `zvariant`, `zvariant_derive`). The advisories list no patched version. Without suppressions, the command exits with code 1 due to `--deny warnings`. The respective `OBDIUM-PATCH.md` files document the provenance of local Slint/Winit/SCTK patches, checksums and licences for embedded code and fonts. The full F22.08 SPDX audit remains outstanding.

No formal review has been submitted. The PR can proceed to review as an isolated proof of concept. Merge requires review under rule 33 or a properly recorded single-maintainer exception and all applicable gates. F22.02 remains short of DONE until integration. Tauri remains operational and cutover is unauthorised.

## Environment resources

C: had 55,127,384,064 bytes free at the start of sampling and 52,432,162,816 bytes after the audit. This worktree’s `experiments/slint-preview/target` folder occupies 0 bytes. The last observation found no `cargo.exe` or `rustc.exe` processes. A recursive scan of all `target` directories stopped after the measuring process consumed 28 seconds of CPU time. No caches or worktrees were deleted and 0 bytes were reclaimed. The cause of the free space change remains unknown. Shared Slint targets were not measured again in this batch.
