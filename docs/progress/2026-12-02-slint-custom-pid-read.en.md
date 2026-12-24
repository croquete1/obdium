# F22.05 — User-defined Mode 22 read

[Português (Portugal)](2026-12-02-slint-custom-pid-read.md)

**Status** `IN_PROGRESS (PR draft #156)`
**Branch** `codex/slint-custom-pid-read`
**Base #122** `c26724803bc8d517cc03ed9ac46956fe0597eac2`
**Code commit** `818eb18c37f2a0e64acda2f8f9766b2bc9d1c56f`
**Locally validated platform** Windows

## Changes

- Slint accepts a name, DID, length of 1–5 bytes, formula `A`–`E`, allowlisted unit and text reference. The definition lives in memory only during the read.
- The core creates just one typed `0x22` request with a 16-bit DID. The session requires a current classic CAN probe and at least one observed ECU. Reads use sources from that session.
- The decoder checks ISO-TP/CAN framing, service `0x62`, DID, exact length, negative response code `0x7F 0x22 NRC`, ECU source and formulas restricted to `+ - * /` and parentheses. Per-ECU values, zero, payload, NRC and silent ECUs remain distinct.
- Empty replies, `NO DATA`, negative replies and pending `0x78` never become values. The path neither repeats the request nor presents `0x78` as final rejection.
- The screen warns that the definition and OEM support are unverified and includes PT-PT/English labels and accessible control names.

Compared the service contract with public [Eclipse OpenBSW](https://eclipse-openbsw.github.io/openbsw/sphinx_docs/doc/dev/learning/uds/index.html) documentation illustrating ReadDataByIdentifier request `0x22`, the DID and positive response `0x62`. The [official ISO 14229-1:2026 page](https://committee.iso.org/cms/live/live/en/sites/isoorg/contents/data/standard/08/79/87962.html?browse=ics) identifies UDS application layer scope. This validates no OEM DID, formula, length or scale. The [SAE J1979 Digital Annex](https://saemobilus.sae.org/topics/electrical-electronics-and-avionics/on-board-diagnostics-obd) maintains regulated OBD data records. No OEM definitions were inferred from it.

## Initial local verification — 02/12/2026

- `cargo test --manifest-path backend/Cargo.toml --locked` passed 317 core and 9 bridge tests.
- `cargo test --manifest-path experiments/slint-preview/Cargo.toml --locked` passed 77 tests.
- Two additional regressions confirm the conversion limit for `Scalar` (`f32`) and ISO-TP reassembly of a five-data-byte reply. The second checks exactly `62 F4 0D 01 02 03 04 05` and result `54321` with a synthetic fixture.
- `cargo clippy --manifest-path backend/Cargo.toml --all-targets --locked -- -D warnings` passed.
- `cargo clippy --manifest-path backend/core/Cargo.toml --all-targets --locked -- -D warnings` passed with existing unused dependency warnings in the core manifest (`once_cell`, `regex`, `tokio`).
- `cargo clippy --manifest-path experiments/slint-preview/Cargo.toml --all-targets --locked -- -D warnings` passed.
- `cargo run --manifest-path experiments/slint-preview/Cargo.toml --release --locked -- --smoke-test` started the native window, verified offline status and closed successfully.
- Backend, core and preview Rustfmt, 13 Python tests, House Rules and `git diff --check` passed.

## Initial limitations — 02/12/2026

- Hosted Linux/Windows checks, independent review, physical testing, screen reader inspection and detailed visual validation had yet to run.
- Tauri package tests and Clippy passed. Release build and installer remained pending.
- Custom definitions are neither migrated nor saved. No OEM DID catalogue, universal coverage or support guarantee.
- Mode 02 awaits an authorised SAE/ISO specification or verified frame number and payload fixtures.
- F22.05, F22.06, F22.08 and F22.09 remain incomplete. Tauri stays operational. No merge, cutover, publication or vehicle access.

## Local revalidation — 03/12/2026

Repeated Windows checks on the current code in the `codex/slint-custom-pid-read` worktree over base HEAD `c26724803bc8d517cc03ed9ac46956fe0597eac2`.

- Backend, core and Slint preview Rustfmt passed.
- `cargo test --manifest-path backend/Cargo.toml --locked` passed 317 core + 9 bridge tests, `cargo test --manifest-path backend/core/Cargo.toml --locked` passed 317 core + 2 headless tests and `cargo test --manifest-path experiments/slint-preview/Cargo.toml --locked` passed 77 tests.
- Strict Clippy (`--all-targets --locked -- -D warnings`) passed on backend, core and preview. The core manifest still emits three existing unused dependency warnings (`once_cell`, `regex`, `tokio`).
- `cargo build --manifest-path backend/Cargo.toml --release --locked` passed, keeping the Tauri host buildable.
- `cargo run --manifest-path experiments/slint-preview/Cargo.toml --release --locked -- --smoke-test` passed native window startup and shutdown in the synthetic offline flow.
- `python -m unittest discover -s scripts/tests -p 'test_*.py' -v` passed 13 tests. `python scripts/check_house_rules.py` and `git diff --check` passed.

These local Windows results preceded hosted CI completion. The next section records Linux/Windows results. Independent review, visual, keyboard and screen reader inspection and hardware acceptance remain pending. Synthetic smoke accessed no adapter or vehicle. The Tauri development build provides no installer or upgrade/rollback evidence. Tauri stays operational without merge, cutover or legacy removal.

## Hosted CI — 03/12/2026

Draft PR [#156](https://github.com/croquete1/obdium/pull/156), code HEAD `818eb18c37f2a0e64acda2f8f9766b2bc9d1c56f`, base #122 `c26724803bc8d517cc03ed9ac46956fe0597eac2`. All applicable checks passed on that HEAD.

- Windows/Linux Rust and frontend [47133132042](https://github.com/croquete1/obdium/actions/runs/47133132042).
- Windows/Linux core probe [47133132363](https://github.com/croquete1/obdium/actions/runs/47133132363).
- Windows/Linux Slint preview including X11 smoke [47133132555](https://github.com/croquete1/obdium/actions/runs/47133132555).
- Rust format preflight [47133132084](https://github.com/croquete1/obdium/actions/runs/47133132084) and House Rules [47133132098](https://github.com/croquete1/obdium/actions/runs/47133132098).

The PR remains a draft without independent review. Visual, keyboard and screen reader inspection, installers, upgrade/rollback and physical validation remain untested. F22.05 and the full migration remain in progress. Tauri stays operational without merge or cutover.

## Workbench synchronisation — 2026-12-03

Reconciled with #122 `fb344ae8fd23ca629a9a3a40ce110bdb23398864`. Preserved seven core and README files byte for byte and reapplied original Rust presentation and callback registration hunks without new logic. Six fields use shared components and vertical layout, an explicit warning and a result card. Kept the original enabling condition and single callback. Reused the identical missing-response translation and statically checked all PT-PT keys for duplicates. Updated the card inventory test. Full-source JavaScript structural checks confirmed previous controls and properties. Local Python, Rustfmt, compilation and native tests did not run on this combination. Exact CI, independent review and physical acceptance remain pending. Commands, retries, persistence and main remain unchanged.

### Layout regression fix

At HEAD `60dec71`, CI, Rustfmt, Headless core probe and Slint preview passed. House Rules (47202246094, job 144596752415) failed one of 45 tests. The unit selector lacked the shared height, leaving 27 of 28 controls sized. Fixed the selector and five LineEdit fields without reducing coverage. Added a dedicated height and read condition test. Equivalent full-source JavaScript checks showed 28/27 before and 28/28 after, five sized fields and preserved callbacks, conditions, models, bindings and accessibility. Local Python and rendering for this commit remain pending. Fresh CI required.
