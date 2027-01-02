# OBDium development roadmap and technical audit

[Português (Portugal) · Canonical roadmap](ROADMAP.md) · [Operational roadmap](#6-operational-roadmap) · [Slint migration](#f22--native-slint-migration) · [Delivery gates](#7-delivery-and-gates) · [History](roadmap-history.en.md)

**Baseline** 2026-11-25 · **Repository** `croquete1/obdium` · **Licence** GPL-3.0

**Upstream** https://github.com/provrb/obdium · **Audited SHA** `fdaef0a3bdc293b1621e1b2f96b482fba7e4ee69`

This plan alone completes no implementation item. The aim is an open-source alternative to OBD Auto Doctor Premium, starting with reliable standard OBD-II/EOBD diagnostics and progressing to workshop functions. This does not imply universal parity with OEM equipment.

## 1. Principles and limits

- Retain Rust, Tauri 2, SQLite, offline VIN lookup, custom PIDs, demo mode and GPL-3.0. Windows and Linux remain active. Since 1 December 2026, macOS Intel/ARM is **BLOCKED**. Preserve portable code and historical evidence. Suspend new mandatory tests, dedicated development and distribution for macOS until a reviewed decision and fresh platform acceptance. Preserve upstream authorship and history and comply with dependency and data licences.
- Improve incrementally. Avoid a full rewrite. TypeScript/Vite and React were proposals subject to an architecture decision. Engine fixes do not depend on them.
- Default to offline use. Users own their data. No required account, telemetry, AI or subscription. Paid services require explicit authorisation.
- Separate generic OBD capabilities from OEM/UDS functions. Availability depends on vehicle, ECU, protocol, adapter and platform. Require evidence before claiming PID or ECU support.
- Default to reads. Writes and activations require explicit confirmation, documented preconditions, backend authorisation, mutual exclusion, audit and physical tests. Exclude odometer manipulation, immobiliser or gateway bypass, emissions defeat and unrestricted programming.
- Failure, timeout and missing data never mean zero or a pass. A DTC alone cannot prove component failure. Alerts cannot replace technical assessment.
- Obtain standards and OEM information from legitimate licensed sources. Do not copy proprietary databases, code, wording or interfaces from reference products.

## 2. Verified baseline

- Last release found: [v1.5.1](https://github.com/provrb/obdium/releases/tag/v1.5.1), published 9 June 2026. The [author](https://github.com/provrb/obdium/issues/37#issuecomment-5622965294) reported updating macOS assets in September.
- Latest [main commit inspected](https://github.com/provrb/obdium/commit/fdaef0a3bdc293b1621e1b2f96b482fba7e4ee69) dated 10 September 2026. Latest [author comment reviewed](https://github.com/provrb/obdium/issues/41#issuecomment-6103409841) dated 10 October 2026. The project was unarchived, with recent activity mainly from the community. Do not assume abandonment.
- The three most recent runs failed: [run 34507299894](https://github.com/provrb/obdium/actions/runs/34507299894) · [run 34505664605](https://github.com/provrb/obdium/actions/runs/34505664605) · [run 34505066945](https://github.com/provrb/obdium/actions/runs/34505066945). Job causes still require investigation.
- The tree contained `backend/src` (engine, PID, bridge, replay and VIN), `frontend/` (HTML/CSS/JS), `.github/workflows/publish.yml`, SQLite databases and demo data. No dedicated PR workflow or test directory was identified. Inventory inline tests before concluding that tests are absent.
- Upstream [#42](https://github.com/provrb/obdium/pull/42) and [#43](https://github.com/provrb/obdium/pull/43) were open at audit time. The author of #42 reported BMW F30/OBDLink EX tests. Independent verification remains outstanding. Review the patches themselves, preserve authorship and add regressions. Never automatically integrate UDS writes.

## 3. Feature comparison

OBDium: **E** identified or documented implementation without physical certification, **P** partial, faulty or unverified coverage, **N** absent from audit findings, **?** insufficient information. Auto Doctor: **F/P** Free and Premium, **P** Premium, **L/P** limited Free and Premium, **?** unconfirmed. Features vary by platform and vehicle. Fxx refers to the phases below.

| Feature | OBDium at baseline | OBD Auto Doctor | Phase |
| --- | --- | --- | --- |
| Confirmed DTCs (03) | P | F/P | F04 |
| Pending DTCs (07) | N | F/P | F04 |
| Permanent DTCs (0A) | P | F/P | F04 |
| Clear DTCs/MIL (04) | P | P | F04 |
| Freeze Frame (02) | P | P | F04 |
| Share/export diagnosis | E (JSON) | F/P | F08 |
| DTC search | P (description database, global search unverified) | F/P | F04 |
| Manufacturer-specific DTCs | P (coverage unverified) | P | F10 |
| Readiness since reset | P | F/P | F05 |
| Current cycle readiness | N | F/P | F05 |
| Oxygen tests (05 where applicable) | N | P | F05 |
| On-board monitor results (06) | N (stubs) | P | F05 |
| Service activation (08) | N | P | F11 |
| IUPR counters (09) | N | P | F05 |
| Live sensors (01) | E/P (coverage to measure) | L/P | F03/F05 |
| Live charts | E | L/P | F07/F08 |
| Chart grid | P | P | F08 |
| Histograms | N | P | F08 |
| Export charts as images | N | P | F08 |
| Timestamped sensor logs and CSV | N | P | F08 |
| OBD protocol and requirements | E/P | F/P | F05 |
| ECU name and description | P | F/P | F03/F05 |
| VIN (09) | P (parser needs correction) | P | F05 |
| CALID (09) | N | P | F05 |
| CVN (09) | N | P | F05 |
| Engine serial number | N | P | F05 |
| Emissions approval/standard | N | P | F05 |
| Multiple standard OBD ECUs | P | F/P | F03 |
| Petrol/diesel | E/P | F/P | F05 |
| Metric/imperial units | E | F/P | F07 |
| Technical console | E (restrict writes) | P | F06/F11 |
| Data/communication log | E (replay JSON) | P | F08 |
| USB/serial | E/P | Yes | F06 |
| Bluetooth Classic via virtual COM | P (reported issues) | Yes | F06 |
| Native Bluetooth Classic | N | Yes, depending on OS | F06 |
| BLE | N | Yes, depending on OS/adapter | F06 |
| Wi-Fi/TCP | N | Yes | F06 |
| Windows | E/P | Yes | F01/F12 |
| macOS Intel/ARM | E/P | BLOCKED — temporarily suspended | F01/F12 |
| Linux | E/P | Yes — active platform | F01/F12 |
| Android/iOS | N | Yes (features vary) | F13 |
| PT-PT and internationalisation | N | Languages unconfirmed | F07 |
| Detailed offline VIN (vPIC) | E/P | ? | F09 |
| Custom PIDs/Mode 22 | E/P | ? | F10 |
| Deterministic offline replay | P (random) | ? | F02/F08 |
| Open source | GPL-3.0 | Commercial/proprietary | All |
| Vehicle history and workshop PDF reports | N | ? | F09 |
| Before/after session comparison | N | ? | F09 |
| Alerts, statistics and dashboard profiles | N/P | ? | F08 |
| API/CLI and plugins | N | ? | F12 |

Comparison sources checked on 25 November 2026: [plans](https://www.obdautodoctor.com/pricing/), [features](https://www.obdautodoctor.com/features/), [parameters](https://www.obdautodoctor.com/help/articles/supported-obd-parameters/), [protocols](https://www.obdautodoctor.com/help/articles/supported-obd-protocols/), [adapters](https://www.obdautodoctor.com/help/articles/supported-obd-adapters/), [system requirements](https://www.obdautodoctor.com/help/articles/system-requirements/), [Linux history](https://www.obdautodoctor.com/release-notes/linux/), [IUPR counters](https://www.obdautodoctor.com/tutorials/understanding-in-use-performance-tracking-counters/). The product documents over 126 powertrain parameters, up to six overlaid series and four independent charts. Measure coverage, quality and performance instead of chasing counts. A question mark does not imply absence.

## 4. Defects and risks

All open at the 25/11/2026 baseline; current status is in the table below. **C** confirmed by code inspection, **R** risk requiring reproduction, **U** upstream or community report. P0 blocks reliable releases, P1 is important and P2 covers enhancements. Links target the baseline SHA. Where applicable each test must fail before the fix and pass afterwards.

| ID | Priority/evidence | Problem and location | Fix and acceptance |
| --- | --- | --- | --- |
| BUG-001 | P0 C/U  | [`obd.rs:655-701`](https://github.com/provrb/obdium/blob/fdaef0a3bdc293b1621e1b2f96b482fba7e4ee69/backend/src/obd.rs#L655-L701) Clearing RX after sending loses fast responses (#42). | Clear only before a new transaction where appropriate. Test immediate, late and partial responses with a fake transport. |
| BUG-002 | P0 C/U  | [`diagnostics.rs:424-529`](https://github.com/provrb/obdium/blob/fdaef0a3bdc293b1621e1b2f96b482fba7e4ee69/backend/src/pid/diagnostics.rs#L424-L529) Text splitting on 43/4A, trimming and concatenation are incorrect. P143C appears as C0A01 (#43). | Parse binary data by protocol, ECU and service. Validate count and padding. Test embedded 43, multiple codes and ECUs, legitimate zeros and incomplete frames. |
| BUG-003 | P0 C  | `bridge/events.rs:339-363` `frontend/scripts/events.js:281-329` Only 03/0A are queried. The frontend calls the rest pending. | Use Confirmed/Pending/Permanent types. Query 07 separately and retain ECU and status. Test one DTC in all three states. |
| BUG-004 | P0 C  | `frontend/scripts/features.js:15-33` `bridge/events.rs:365-371` The UI announces clearing before the response and the bridge ignores the result. | Require explicit confirmation and a valid ACK per ECU. Show failure, timeout and partial results, then reread. Never clear the UI or report success early. |
| BUG-005 | P0 C/R  | `response.rs` Payload extraction drops later replies and combines ECU information. | Structure frames by address, service, PID, timestamp and quality. Keep ECU identity on every sample and DTC. |
| BUG-006 | P0 C  | `response.rs:get_component` Missing bytes become zero and invalid hex triggers panics. | Typed Result/Option, explicit limits and errors. Fuzz bytes and distinguish absence from zero. |
| BUG-007 | P1 C  | `mid.rs` `todo!()` Several Mode 06 placeholders remain. | Implement reading and decoding or return Unsupported without panicking. Validate limits and scaling. |
| BUG-008 | P0 C  | `tauri.conf.json` Null CSP, v1 schema with Tauri 2 and dynamic HTML in scripts. | Restrictive CSP, correct schema, safe rendering and injection tests. |
| BUG-009 | P1 C/U  | `obd.rs` SerialPort coupling, Bluetooth failures (#19/#39/#45) and virtual ports (#38). | Abstract Transport, manual and automatic detection, permission diagnostics. Test USB, SPP, BLE and TCP. |
| BUG-010 | P0 R  | `stats.rs` Multiple loops share a mutex and tasks use synchronous I/O. Contention and cancellation remain unverified. | One worker per session with queue, priorities, deadlines and backpressure. Prevent starvation and stress-test disconnects. |
| BUG-011 | P0 C  | `.github/workflows/publish.yml` Old actions, v3 upload/download and publishing tied to release. CI failed. | Pin maintained actions by SHA. Check OS-specific Tauri 2 dependencies, logs and builds. Diagnose before fixing. |
| BUG-012 | P0 C  | No dedicated PR workflow found. | Run format, Clippy, tests, builds, frontend lint and tests and security audit on PRs and pushes. Block unvalidated code merges. |
| BUG-013 | P1 C  | README 1.5.1 differs from Cargo/tauri.conf 1.5.0. | Use one source, check consistency and synchronise tags and manifests. |
| BUG-014 | P0 R  | `bridge/events.rs:206-338` `bridge/mod.rs` Each connection creates listeners but only two are explicitly removed. Old sessions may persist. | One lifecycle with session generations and RAII cleanup. Run 100 connection cycles without duplicate callbacks or stale commands. |
| BUG-015 | P0 C  | `obd.rs:655-701` read_until stops on errors and may return partial Ok without a prompt. | Set an overall deadline and maximum size. Distinguish timeout, disconnect and truncation. Test incomplete streams and zero-byte reads. |
| BUG-016 | P0 C/R  | `obd.rs:813-846` `response.rs:get_payload_components` 01 redirects to 02. Payload parsing accepts 41/62 but not 42. The observed path lacks a frame index. | Use explicit Mode 02 per ECU and frame, parsing 42 and PID 02 according to protocol. Keep live and snapshot data separate. |
| BUG-017 | P0 C  | `backend/capabilities/migrated.json` File write and removal permissions have scope `*/**`. | Limit privileges to selected authorised paths and app data. Forbid arbitrary deletion and add negative tests. |
| BUG-018 | P1 C  | `replay.rs:save_request` Every request reads, deserialises and rewrites all JSON. | Batch append-only or SQLite writes with quotas and flushing. Avoid quadratic cost. |
| BUG-019 | P1 C  | `replay.rs` Uses expect and turns invalid JSON into an empty vector, risking overwrite. | Preserve originals, write atomically, recover and return typed errors. Test full disk, permissions and corrupt JSON. |
| BUG-020 | P1 C  | `replay.rs:get_recorded_response` Randomly chooses a reply per command. | Deterministic chronological replay with optional seed, virtual clock and fixtures. Retain random demo separately if useful. |
| BUG-021 | P2 C  | `main.rs:try_load_vpic_database` Requires about 1.45 GB unpacked. | Measure storage and startup. Offer optional lazy loading, disclose requirements and consider compression, sharding and lossless migration. |
| BUG-022 | P1 C  | `main.rs:try_load_vpic_database` Checks size, writes directly and returns Ok after copy failure. | Verify hash, version, SQLite and free space. Use temporary files and atomic rename, propagate errors and recover from interruption. |
| BUG-023 | P0 C/R  | `diagnostics.rs:408-422` Skips Mode 03 when PID 0101 indicates zero despite a warning about more than three DTCs. | Query per service and ECU without shortcuts. Distinguish zero from unavailable. Test multiple ECUs and more than three codes. |
| BUG-024 | P0 U/R  | #42 concerns ECU filtering, STN initialisation, STOPPED and ISO-TP/VIN assembly. | Validate patches independently with 11/29-bit CAN, sequence, length and timeout checks. Compare with known captures and hardware. |
| BUG-025 | P1 C  | `frontend/scripts/events.js:384-389` Monitor availability is displayed as COMPLETE/NOT COMPLETE. | Distinguish unsupported, incomplete, complete and unknown. Check petrol and diesel readiness. |
| BUG-026 | P1 R  | `lib.rs` Relative DTC/Mode22 database paths resolve differently in bundles. | Resolve Tauri resources and app data. Test installed builds from arbitrary working directories on three operating systems. |
| BUG-027 | P1 R  | `obd.rs:get_vin` Hex parsing uses expect. | Validate messages and VINs. Never panic on external replies. Test invalid and partial VINs and multiple ECUs. |
| BUG-028 | P1 R  | [#21](https://github.com/provrb/obdium/issues/21) DTC and custom PID data may conflate manufacturers or engines. | Resolve by context and provenance. Leave ambiguous descriptions unknown. |
| BUG-029 | P1 U  | [#46](https://github.com/provrb/obdium/issues/46) [#16](https://github.com/provrb/obdium/issues/16) Fedora AppImage (#46) and libgcrypt incompatibility (#16). | Reproduce on a supported distribution, fix packaging, verify installation and startup and document limits. |
| BUG-030 | P1 U  | [#41](https://github.com/provrb/obdium/issues/41) Incomplete documentation. | Base the manual and compatibility matrix on actual tests. |

### Status verified on 25/12/2026

Checked against `main` `070336a5` and merged PRs. PARTIAL and INTEGRATED do not mean DONE: the acceptance criteria above, including physical validation, still apply.

| ID | Status | Evidence and what remains |
|---|---|---|
| BUG-001 | PARTIAL | [#4](https://github.com/croquete1/obdium/pull/4) keeps immediate replies and rejects incomplete serial reads. Real-adapter validation pending. |
| BUG-002 | PARTIAL | [#5](https://github.com/croquete1/obdium/pull/5) and [#195](https://github.com/croquete1/obdium/pull/195) decode DTCs per ECU without a textual parser (P143C RED/GREEN). Headered classic CAN only; other protocols unvalidated. |
| BUG-003 | PARTIAL | [#195](https://github.com/croquete1/obdium/pull/195) and [#196](https://github.com/croquete1/obdium/pull/196) read 03, 07 and 0A separately, with status and ECU per code, in the Tauri UI. |
| BUG-004 | MITIGATED | The legacy clear is neither registered nor sent (`frontend/tests/dtc-clear-safety.test.mjs`). Mode 04 with confirmation and per-ECU ACK remains in F04.04. |
| BUG-005 | PARTIAL | [#6](https://github.com/croquete1/obdium/pull/6) reassembles classic CAN ISO-TP per ECU. Non-normal addressing and CAN FD excluded. |
| BUG-006 | PARTIAL | [#169](https://github.com/croquete1/obdium/pull/169) removes the `get_component` panic. [#348](https://github.com/croquete1/obdium/pull/348) moves categorical PIDs 01 1C, 1E and 12 to `checked_pid_data` (absence is an error, not zero). Byte fuzzing still to do. |
| BUG-007 | PARTIAL | `mid.rs` has no `todo!()`. Slint Mode 06 presentation is IN_PROGRESS (F05.04). |
| BUG-008 | PARTIAL | Tauri 2 schema and active CSP ([#217](https://github.com/croquete1/obdium/pull/217)). Chart cleanup and Windows/Linux WebView validation outstanding. |
| BUG-009 | OPEN | Only the DoIP-over-TCP prototype exists (`doip.rs`); no validated Bluetooth or TCP/ELM transport. |
| BUG-010 | PARTIAL | [#200](https://github.com/croquete1/obdium/pull/200) ends loops of stale sessions; [#202](https://github.com/croquete1/obdium/pull/202) moves blocking I/O off the async executor; [#203](https://github.com/croquete1/obdium/pull/203) uses one polling scheduler per session; [#204](https://github.com/croquete1/obdium/pull/204) coalesces repeated read requests. The `PAUSE_OBD_COUNT` + 50 ms wait coordination is **BLOCKED** pending a bench test (owner decision, 25/12/2026). |
| BUG-011 | PARTIAL | `publish.yml` uses current SHA-pinned actions. No release candidate published and verified. |
| BUG-012 | PARTIAL | `ci.yml` runs fmt, clippy, tests, build and frontend tests on PR and push. Dependency and licence audit (F01.05) missing. |
| BUG-013 | PARTIAL | [#346](https://github.com/croquete1/obdium/pull/346) fails CI if `tauri.conf.json` and `Cargo.toml` diverge; [#357](https://github.com/croquete1/obdium/pull/357) rejects a release tag that differs from them. Single source still to do. |
| BUG-014 | PARTIAL | [#68](https://github.com/croquete1/obdium/pull/68), [#198](https://github.com/croquete1/obdium/pull/198) and [#215](https://github.com/croquete1/obdium/pull/215): listeners registered once per window and disconnects bound to the session generation. The 100-cycle test is outstanding. |
| BUG-015 | PARTIAL | [#4](https://github.com/croquete1/obdium/pull/4), [#214](https://github.com/croquete1/obdium/pull/214), [#341](https://github.com/croquete1/obdium/pull/341) and [#342](https://github.com/croquete1/obdium/pull/342): deadlines and cancellation on serial write and setup. Physical validation pending. |
| BUG-016 | PARTIAL | [#197](https://github.com/croquete1/obdium/pull/197) removes the 01→02 redirect. Explicit per-frame, per-ECU Mode 02 remains in F04.03. |
| BUG-017 | RESOLVED (scope) | [#48](https://github.com/croquete1/obdium/pull/48): writes limited to `$APPDATA/dtc_log.json` and user-selected files; no removal. |
| BUG-018 | INTEGRATED | [#173](https://github.com/croquete1/obdium/pull/173): append-only JSON Lines recording. Long-session performance unmeasured. |
| BUG-019 | INTEGRATED | [#170](https://github.com/croquete1/obdium/pull/170) and [#173](https://github.com/croquete1/obdium/pull/173): no panic, atomic writes and corrupted recordings preserved. |
| BUG-020 | PARTIAL | `ReplayMode::OrderedByRequest` gives deterministic replay ([#133](https://github.com/croquete1/obdium/pull/133)); random choice is kept as a separate demo mode (`ReplayMode::RandomDemo`). Virtual time and seek outstanding. |
| BUG-021 | OPEN | The vPIC database still needs ~1.45 GB uncompressed. |
| BUG-022 | PARTIAL | `prepare_vpic_database` leaves no partial database. Database hash and version unchecked. |
| BUG-023 | RESOLVED | An explicit DTC read is no longer skipped on the PID 0101 count; an invalid count is an error, not zero (tests in `obd.rs`). |
| BUG-024 | OPEN | Depends on hardware validation (#42). |
| BUG-025 | PARTIAL | Typed readiness presentation (`frontend/tests/readiness-state.test.mjs`); diesel unvalidated. |
| BUG-026 | PARTIAL | The Tauri app resolves resources and data through `RuntimePaths` ([#112](https://github.com/croquete1/obdium/pull/112)). `OBD::new()` without `RuntimePaths` still falls back to `./data/` (`lib.rs`). An installed test with an arbitrary working directory is outstanding. |
| BUG-027 | RESOLVED | `get_vin_checked` has no `expect` on external replies. |
| BUG-028 | OPEN | — |
| BUG-029 | OPEN | — |
| BUG-030 | PARTIAL | `docs/compatibility.md` exists; full manual outstanding. |

## 5. Incremental target architecture

```text
Tauri 2 desktop (typed UI, i18n, charts)
  -> Typed internal API (commands, responses and events with session_id)
     -> Session manager / scheduler / safety policy
        -> Protocol core: OBD-II, ELM/STN, ISO-TP, restricted UDS extensions
           -> Transport: Serial/USB, SPP, BLE, TCP, Mock/Replay
        -> Diagnostics: DTC, readiness, MID, VIN, PID registry
        -> Storage: SQLite, migrations, sessions, samples, reports
        -> Rules: explainable alerts, no fabricated diagnosis
```

Possible Rust workspace: `obd-core`, `obd-protocols`, `obd-transport`, `obd-diagnostics`, `obd-storage`, `obd-simulator`, `obd-reports`; `apps/desktop`, `packages/ui`, `packages/shared-types`, `tests/{fixtures,integration,hardware,regression}`. Avoid empty crates. Extract after defining contracts and tests. Models: `Session`, `AdapterCapabilities`, `EcuId`, `Request`, `Frame`, `DiagnosticResult<T>`, `Measurement{timestamp,ecu,pid,value,unit,quality}`, `Dtc{service,status,ecu,code,description,source}`, `Vehicle`, `DiagnosticSession`, `FreezeFrame`, `MonitorResult`. Stable IDs, typed errors and canonical units.

## 6. Operational roadmap

**States** TODO / IN_PROGRESS / REVIEW / BLOCKED / DONE. Unchecked boxes do not mean no work: partial progress is in each item's notes, in the bug status (section 4) and in the [delivery records](progress/). P0 comes first, P1 follows a reliable engine and P2 covers extensions. Closure requires acceptance criteria, a PR and evidence. Use stable IDs for issues and observe phase dependencies.

### Caruspex — priorities and acceptance criteria

[Issue #260](https://github.com/croquete1/obdium/issues/260) · [Fixed reference 97115b6a](https://github.com/SenseiIssei/Caruspex/tree/97115b6ab43f94383686fbc4d403c981ad47bf1c). The increments below are **TODO**, ordered for assessment within each priority. Track work and evidence against the existing IDs. Preserve states, dependencies and priorities, including F01 and F22. Use the existing catalogue, diagnostic engine and implementation queue.

**Before reuse (F01.05, F10.02)** consult the [project licence](https://github.com/SenseiIssei/Caruspex/blob/97115b6ab43f94383686fbc4d403c981ad47bf1c/LICENSE) and [third-party notices](https://github.com/SenseiIssei/Caruspex/blob/97115b6ab43f94383686fbc4d403c981ad47bf1c/THIRD_PARTY_NOTICES.md). For each file or homogeneous set record primary source, revision, hash, authorship, transformations, licence, GPL-3.0 compatibility and distribution terms. Document the decision and review.

- Individually verified MIT code and tests may be considered with notices and licence intact. Prefer original synthetic cases and independent validation.
- Assess OBDb and CC BY-SA 4.0 adaptations separately, including attribution, change notices and share-alike obligations. Check each OVMS, evDash, opendbc and DBC contribution, DTC text, translation, font, image and OEM datum. Inclusion remains **BLOCKED** until rights and obligations are resolved. Use original alternatives where necessary.
- Reconcile data and decoders with [#13](https://github.com/croquete1/obdium/pull/13) and discovery with [#161](https://github.com/croquete1/obdium/issues/161) and [#162](https://github.com/croquete1/obdium/pull/162). #13 was merged on 24/12/2026 with passive DBC decoding only; F14–F21 are not in the roadmap. F23 is in progress. Check the integrated diff before claiming gaps. PR references indicate overlap without implying acceptance.

#### P0 — establish reliability before optimising

| Order and scope | Increment | Acceptance evidence |
| --- | --- | --- |
| 1 · F02.02–04 | Extend simulated transport with virtual time, ELM/STN, byte and baud costs, resets, ECU delays, ISO-TP intervals and prompts. Reuse #133 and #154 replay when available. | Replay identical sequences with immediate, late and truncated responses, NO DATA, overload and disconnection. Compare commands, virtual times and published events. No old data after reconnect. |
| 2 · F03.01–03, F03.05, F03.07 | Separate advertised firmware, observed behaviour, confirmed protocol and per-ECU inventory in the Rust core from #99. Correlate errors with #118–122 and #125. | Simulate conflicting versions, negative replies, echo and multiple sources. Retain partial results by service, source and time. Silence establishes neither authenticity nor module absence. |
| 3 · F03.04, F08.03, F01.03 | Measure single requests before assessing batching, per-PID rates and learned response counts on supported reads. Invalidate learning on configuration or session changes. | Compare request counts, median and p95 latency, valid samples per second, CPU and memory under identical load. Introduce late or additional ECUs and adapters that reject or truncate requests. Require equivalent sources, values and errors. Disable optimisation if completeness cannot be assured. |

Test references: [serial simulation](https://github.com/SenseiIssei/Caruspex/blob/97115b6ab43f94383686fbc4d403c981ad47bf1c/crates/caruspex-demo/src/serial_sim.rs), [response count tests](https://github.com/SenseiIssei/Caruspex/blob/97115b6ab43f94383686fbc4d403c981ad47bf1c/crates/caruspex-link/tests/count_hint.rs) and [reproducible measurements](https://github.com/SenseiIssei/Caruspex/blob/97115b6ab43f94383686fbc4d403c981ad47bf1c/docs/performance.md).

#### P1 — useful, verifiable results

| Order and scope | Increment | Acceptance evidence |
| --- | --- | --- |
| 4 · F03.05.09–11, F06.01–05 | Slint assistant for observed capabilities, latency, stability and compatibility mode across ELM/STN, USB, SPP, BLE and TCP. | Distinguish tested, unknown and rejected features. Report successes over total attempts. Verify cancellation and recovery without persistent adapter changes. |
| 5 · F09.01–03, F12.02 | Link VIN/vPIC, generation, year, engine, transmission, OBD socket and dimensions to the local catalogue. Report coverage by region, source and version. | Publish denominators, gaps and conflicts. Distinguish catalogue presence, simulated decoding and physical compatibility. Retain generic diagnostics on ambiguous VINs (#113, #168). |
| 6 · F04.01–05, F05.02–06, F08.07 | Explainable offline rules for DTCs, Freeze Frame (#258/#259), readiness (#102), drive cycles, Mode 06 and time series. Correlate misfires, bank trims, lambda, catalyst, MAF/MAP, cooling and 12 V voltage. | Show sources, conditions, units, time, limits and next checks per hypothesis. Test contradictory, expired and absent evidence. Abstain when insufficient. Never automatically conclude part failure, safe driving or legal approval. |
| 7 · F09.04–06 | Used vehicle inspection and workshop comparisons. Cross-check VIN, mileage, distance and cycles since clearing, permanent codes, monitors, battery and unread modules. | Local PT-PT/EN PDFs with Unicode, pagination, charts, notes, scope and verifiable anonymisation. Test replaced modules and missing sources. Discrepancies cannot prove fraud or intentional clearing. |
| 8 · F08.04–07, F12.01 | Analyse trips, idle time, consumption, estimated cost, efficiency and trends using bounded recordings from #253. Share calculations across UI, export and CLI. | Replay missing samples and unit changes. Exclude invalid intervals, disclose prices and assumptions and compare replay, JSON and CSV totals. |

#### P2 — extensions subject to demonstrated coverage

| Order and scope | Increment | Acceptance evidence |
| --- | --- | --- |
| 9 · F10.01–04, F10.06 | Link OBDb, ODX and DDT profiles to the existing registry (#156, #160, #166, #167). Inventory modules by exact profile. Assess OBDonUDS separately. | Reject unbounded formulas, incompatible profiles and ambiguous addresses. Start with synthetic recordings. Imported profiles cannot authorise traffic. |
| 10 · F10.05, F09.04 | Diesel and hybrid/EV. Correlate DPF, EGR, SCR, turbo and EGT with #150/#151. Show SoC, reported SoH, capacity, power, temperatures, cell voltages and spread, counters and battery trends. | Validate scale, sign, units and conditions per variant. Separate measurements, estimates and BMS values. Flag missing cells and prevent unsupported aggregate conclusions. |
| 11 · F06, F10.03, F12.04 | Evaluate DoIP with #165, SocketCAN, SLCAN, BMW ENET, KKL/KWP1281, VAG TP 2.0 and J2534. Assess isolated processes, verified origins and restricted IPC for 32-bit Windows drivers. | Matrix by transport, protocol, service, adapter, firmware and OS. Test driver failures, limits and disconnection. Review before loading external native code. |
| 12 · F08.06, F10.01–02 | Decode passive CAN recordings with authorised DBCs, including EV profiles. | Check 11/29-bit identifiers, multiplexing, byte order, bounds and overlap. Demonstrate replay without opening physical transport or transmitting. |
| 13 · F07, F22.05–06 | Original Slint topology view with connector and approximate module locations and per-ECU diagnostics. | Distinguish documented locations from illustrations. Provide an equivalent list, keyboard and screen reader access, PT-PT/EN text and colour-independent states. |
| 14 · F10.04, F12.04 | Study J1939 heavy vehicles separately, covering DM1/DM2, SPN/FMI, source, multipacket transport and fleet history. | Begin with passive replay of multiple sources and incomplete packets. Require scope approval and specific validation before physical support. |

**Lowest priority, outside delivery commitments** — assess in F08.06 whether an educational mechanical simulator could compare recordings with a documented model. Require a scope decision, assumptions, measured error and offline execution without transport, writes or ECU maps.

**Common acceptance** — use Rust session and cancellation contracts. Restrict discovery to authorised reads with explicit service, destination and parameter allowlists, deadlines and resource bounds. Exclude sensitive commands from discovery, retries and recovery. Keep F11 separate. Run synthetic and negative cases on Windows/Linux. Physical acceptance required by F03.05.12 or F12.04 remains **BLOCKED** until authorised human evidence under safe conditions. Never publish personal identifiers or captures.

### F01 — Foundation, CI/CD and security (P0)

No dependencies. Defects 008, 011–013, 017, 026 and 029.

- [ ] F01.01 Record upstream SHA, full fork, remotes, licence and synchronisation strategy. Preserve history.
- [ ] F01.02 Reproduce local and CI builds and diagnose the three failed runs. Fix system, GTK and WebKit dependencies and Tauri 2 packaging. Pin Rust and respect the lockfile.
- [ ] F01.03 PR and push CI with fmt, Clippy, cargo test --locked and release build. Active Windows x64/Linux x64 matrix, Fedora/Ubuntu installation, frontend checks and Markdown lint. Intel and ARM macOS BLOCKED until scope resumes.
- [ ] F01.04 Update supported actions, minimise permissions, pin SHAs, protect secrets and main. Never run untrusted code with write tokens.
- [ ] F01.05 Rust, dependency and licence audits (cargo audit/deny), Dependabot or equivalent, SBOM, checksums and tagged releases. Never misrepresent signing.
- [ ] F01.06 Fix CSP, IPC/HTML and capability scopes. Validate paths, imports, parameters and commands.
- [ ] F01.07 Unify versions, resolve app-data resources and verify clean installation, upgrades and documented rollback.
- [ ] F01.08 Configure CodeRabbit OSS only with verified eligibility and free use. No payment or extra consumption. Manual review and CI remain available. Tool output alone cannot establish correctness.
- [ ] F01.09 Create issue and PR templates, CONTRIBUTING, security policy, ADRs, publishing rules and a compatibility matrix.

**Acceptance** — green CI on target systems, verified release candidate installation and launch, negative IPC/filesystem tests, no implied spending approval, reproducible documentation and baseline.

### F02 — Upstream review, tests and simulator (P0 after F01.01)

- [ ] F02.01 Review actual #42/#43 patches, divergence and write risks. Split changes, retain authorship and test before integration. Require clear scope for upstream PRs.
- [ ] F02.02 Golden fixtures for ELM/STN, echo on/off, headers, prompts, NO DATA, STOPPED, errors, fast and slow replies, multiple ECUs, 11/29-bit CAN and legacy protocols.
- [ ] F02.03 Mock Transport and virtual clock, ordered timestamp replay, reproducible scenarios and optional seed. Test disconnects, latency, dropped frames and corruption.
- [ ] F02.04 Unit, integration, property, fuzz and regression tests. Remove VINs and identifiers from fixtures and disable automatic sharing.
- [ ] F02.05 Reproduce DTC P143C, multiframe VIN, immediate replies and clear confirmation without a real vehicle. Separate opt-in hardware runner from CI.

**Acceptance** — deterministic defect reproduction, typed errors for invalid bytes without panics and a working demo.

### F03 — Communication and session engine (P0, F01/F02)

**IN_PROGRESS** · F03.01–02 · [#19](https://github.com/croquete1/obdium/issues/19). The serial port allows one pending request. Reinitialization preserves the unread reply and its original deadline. The session distinguishes setup, write and reply timeouts. [#351](https://github.com/croquete1/obdium/pull/351) merged in [102d24fe](https://github.com/croquete1/obdium/commit/102d24fe3134677836bc11c5ed48d6f9805443b4) with [18 successful CI checks on main](https://github.com/croquete1/obdium/pull/351#issuecomment-8077210605). Driver timing still needs validation with physical adapters.

- [ ] F03.01 Transport interface with open/read/write/close, cancellation, deadlines, buffer bounds and error classification. Retain the serial backend.
- [ ] F03.02 Fix RX clearing and prompt parsing. Require complete transactions, absolute timeouts and bounded retries only for idempotent operations. Distinguish adapter connection from ECU communication.
- [ ] F03.03 Single session with disconnected/connecting/ready/degraded/disconnecting states. Cancel queues and listeners, reject stale events by session_id and reconnect without repeating writes.
  - **IN_PROGRESS** · [#356](https://github.com/croquete1/obdium/pull/356) · [9de87106](https://github.com/croquete1/obdium/commit/9de87106f2501d32e99043ea4426bb4f03d0fe59) · [CI 18/18](https://github.com/croquete1/obdium/pull/356#issuecomment-8078573489). The Tauri view clears the VIN, make and model when the connection changes. It rejects events from other sessions and applies privacy changes immediately. If a change cannot be saved, the VIN stays partially masked for that session.
  - **IN_PROGRESS** · [#377](https://github.com/croquete1/obdium/pull/377) · [42e318e3](https://github.com/croquete1/obdium/commit/42e318e3f2ee0f3463a2d73491f1c670e2100636) · [CI 18/18](https://github.com/croquete1/obdium/pull/377#issuecomment-8082169076). Tauri discards stale card, chart and PID support events on reconnect. Four charts released all 9,600 listeners in 1,200 simulated cycles.
- [ ] F03.04 One scheduler with priorities, fairness, per-PID rates, supported batches, backpressure and latency metrics. Keep the UI responsive.
- [ ] F03.05 Protocol negotiation, automatic/manual selection, ELM/STN initialisation and firmware quirks. Distinguish 11/29-bit replies, ISO 9141-2, ISO 14230-4, SAE J1850 and ISO 15765-4 according to capabilities.
  - [ ] F03.05.01 (P0) Model automatic selection 0 and protocols 1–9 with Rust types. Verify AT SP acknowledgement and clear failed sessions. First module and tests under development.
  - [ ] F03.05.02 (P0) Query AT DPN after a positive OBD response. Distinguish request, reported configuration and confirmed ECU communication. Reject manual mismatches without inventing a fallback.
  - [ ] F03.05.03 (P1) SAE J1850 PWM 41.6 kbit/s and VPW 10.4 kbit/s. Parse by source, verify integrity and applicable services.
  - [ ] F03.05.04 (P1) ISO 9141-2, 5-baud initialisation, 10.4 kbit/s. Verify real responses and timing.
  - [ ] F03.05.05 (P1) ISO 14230-4 KWP, slow/fast initialisation, 10.4 kbit/s. Check format, length, source and errors.
  - [ ] F03.05.06 (P0) ISO 15765-4, 11/29-bit CAN at 500 kbit/s. Integrate F03.06 and existing PRs.
  - [ ] F03.05.07 (P0) ISO 15765-4, 11/29-bit CAN at 250 kbit/s. Same guarantees without assuming host speed.
  - [ ] F03.05.08 (P0) Deterministic fixtures for nine protocols and auto mode, initialisation failures, timeout, missing data, negative replies and multiple ECUs.
    - **REVIEW** · [#23](https://github.com/croquete1/obdium/issues/23#issuecomment-8078841476) · F03.05.06–08 / F03.06–07. Once the session confirms 29-bit CAN, native reads accept identifiers written as four separate bytes. Simulated serial tests cover live data, DTCs, readiness, custom PIDs and ECU-advertised PID ranges. The simulated adapter reports 250 and 500 kbit/s. Physical validation remains pending.
  - [ ] F03.05.09 (P1) Establish ELM/STN capabilities through evidence beyond version claims. Separate adapter, transport and bus.
  - [ ] F03.05.10 (P1) Connection panel with selection, reported protocol, ECU confirmation, measured latency, errors and explicit unknowns.
  - [ ] F03.05.11 (P1) Matrix by protocol, adapter, OS and service (01/02/03/04/06/07/09/0A where applicable). Distinguish unsupported, simulated, CI and physical evidence.
  - [ ] F03.05.12 (P0) Physically validate all nine protocols on appropriate vehicles or benches. Read only by default, no new writes. Mode 04 follows F04/F11.
  - Reference: [ELM327DSL](https://elmelectronics.com/wp-content/uploads/2020/05/ELM327DSL.pdf), AT SP, AT DP/DPN. Reported configuration cannot prove ECU communication. J1939, UDS/OBDonUDS, DoIP, CAN FD, J2534 and KWP1281 remain separate future extensions outside equivalent ELM selections.
- [ ] F03.06 Binary ISO-TP parser with sequence, length, timeout and source ECU. Keep frames separate. Distinguish transport errors, negative responses, unsupported, unavailable and malformed replies.
  - **IN_PROGRESS** · [#354](https://github.com/croquete1/obdium/pull/354) · [aaac60e3](https://github.com/croquete1/obdium/commit/aaac60e37bbd76c98b76313075829525ce6e3f59) · [CI 18/18](https://github.com/croquete1/obdium/pull/354#issuecomment-8078388175). The core checks the source, sequence, length and content before returning a single VIN. Across 100 simulated cycles with 11-bit and 29-bit CAN, it accepted all 50 valid replies and rejected all 50 with incorrect sequence numbers. Each cycle sent one VIN request. Opening the port through the operating system and the USB connection still need validation.
- [ ] F03.07 Discover standard OBD ECUs and supported PIDs per ECU. Cache per session and avoid indiscriminate OEM probing.
  - **IN_PROGRESS** · [#360](https://github.com/croquete1/obdium/pull/360) · [57297630](https://github.com/croquete1/obdium/commit/57297630bcefdca7fe27d70ec042027712980f49) · [CI 18/18](https://github.com/croquete1/obdium/pull/360#issuecomment-8078747522). The native adapter requires a new PID 00 probe after a lost connection or a failed inventory refresh. Across 100 simulated resets with the same ECU address, no read request used the previous inventory.
- [ ] F03.08 Fix missing values and panics (BUG-005/006/010/014/015/024/027). Test reconnection, stress and memory.
  - **REVIEW** · [#21](https://github.com/croquete1/obdium/issues/21#issuecomment-8095584242) · The legacy EVAP pressure reader (PID 32) requires two bytes from one matching CAN source. Signedness and scaling still need a verified fixture or normative evidence.
  - **IN_PROGRESS** · [#380](https://github.com/croquete1/obdium/pull/380) · [2dd87e21](https://github.com/croquete1/obdium/commit/2dd87e21e00e86daf9596112f7c12175223ec5d4) · [CI 18/18](https://github.com/croquete1/obdium/pull/380#issuecomment-8082276315). PIDs 24–2B require a complete reply before either series is displayed. The menus offer 121 series. Other legacy readers and physical testing remain open.
  - **IN_PROGRESS** · [#388](https://github.com/croquete1/obdium/pull/388) · [d1e7cdff](https://github.com/croquete1/obdium/commit/d1e7cdffac595d74dc8258dedf5b749608f85e22) · [CI 18/18](https://github.com/croquete1/obdium/pull/388#issuecomment-8083073329) · PIDs 14–1B share the CAN source and length checks. Ordered replay preserves voltage when fuel trim is unavailable.
  - **IN_PROGRESS** · [#391](https://github.com/croquete1/obdium/pull/391) · [51096b9e](https://github.com/croquete1/obdium/commit/51096b9e971ea8d833810d63663e2ed958690229) · [CI 18/18](https://github.com/croquete1/obdium/pull/391#issuecomment-8084618867) · MAF PIDs 10 and 66 validate the CAN source and data length before applying the existing scales and support mask.
  - **IN_PROGRESS** · [#399](https://github.com/croquete1/obdium/pull/399) · [3b708c86](https://github.com/croquete1/obdium/commit/3b708c868a4f959b13c2c40e7e18ffead41068a3) · [CI](https://github.com/croquete1/obdium/actions/runs/51938275520) · PID 50 requires a complete MAF configuration. The base scale leaves the maximum unspecified. PID 10 still reports a measured zero.
  - **IN_PROGRESS** · [#438](https://github.com/croquete1/obdium/pull/438) · [2ef072eb](https://github.com/croquete1/obdium/commit/2ef072ebba33d0c9872d03498572f6d9ab545ebd) · [CI](https://github.com/croquete1/obdium/actions/runs/51943475354) · Distance and time counters (PIDs 21, 31, 4D and 4E) require two bytes from a single matching CAN source and preserve a measured zero.
  - **REVIEW** · [#21](https://github.com/croquete1/obdium/issues/21#issuecomment-8092102968) · PID 42 requires two bytes from a single matching CAN source before converting millivolts to volts. A measured zero remains valid.

**Acceptance** — 100 simulator reconnect cycles without duplication, correct fast responses, ECU isolation, bounded queues and USB ELM/STN validation before claiming physical support.

### F04 — DTC and Freeze Frame (P0, F03)

- [ ] F04.01 Decode 03/07/0A by service and ECU, retaining status, timestamps and raw evidence. Never skip queries based on the 0101 count.
  - **IN_PROGRESS** · [#20](https://github.com/croquete1/obdium/issues/20). [#466](https://github.com/croquete1/obdium/pull/466) merged implementation `879ce817` at `688323735a9eb2a2106954ec8da01d746273389a`: the CAN scan requests Mode 03 even when the PID 01 count is zero; legacy #389 validation remains, and Mode 07 is independent. A complete empty Mode 03 reply is an observed zero. `NO DATA`, failures and missing ECU sources stay distinct; Mode 0A remains unsupported on non-CAN protocols.
  - **Post-merge:** all six `push` workflows passed on the exact `main` SHA: [CI](https://github.com/croquete1/obdium/actions/runs/52040063404), [Slint](https://github.com/croquete1/obdium/actions/runs/52040063466), [Linux installation](https://github.com/croquete1/obdium/actions/runs/52040063423), [headless core](https://github.com/croquete1/obdium/actions/runs/52040063452), [House Rules](https://github.com/croquete1/obdium/actions/runs/52040063406), and [formatting](https://github.com/croquete1/obdium/actions/runs/52040063459).
  - **Merged:** [#467](https://github.com/croquete1/obdium/pull/467) at `8c3468ced53b09e718032ebcbdf45652ba196cf5`. The report retains per-ECU `DtcRead`, status, payload, missing sources, worker completion timestamp and typed failure/timeout outcomes while preserving the UI code projection. Cancellation during Mode 03 makes the report partial; rejected replies are capped at 4,096 in-memory bytes and mark truncation. All six push workflows passed on that exact SHA: [CI](https://github.com/croquete1/obdium/actions/runs/52075800682), [Slint](https://github.com/croquete1/obdium/actions/runs/52075800741), [Linux installation](https://github.com/croquete1/obdium/actions/runs/52075800707), [headless core](https://github.com/croquete1/obdium/actions/runs/52075800694), [House Rules](https://github.com/croquete1/obdium/actions/runs/52075800708), and [formatting](https://github.com/croquete1/obdium/actions/runs/52075800747). The hosted House Rules job ran 417/417 Python tests and 72/72 maintenance tests. The full Python suite remains unvalidated locally on Windows due to missing `/bin/bash` and Linux utilities; that run is not reported as passed.
  - **Limit:** F04.01 remains partial; the controlled physical matrix remains pending in [#28](https://github.com/croquete1/obdium/issues/28). Raw evidence is capped at 4,096 bytes per rejected DTC response and may be truncated; transport failures without a response have no raw payload.
- [ ] F04.02 Resolve generic P/B/C/U descriptions locally. Separate OEM codes by context, source, version and language. Codes alone cannot establish diagnoses.
  - **IN_PROGRESS** · [#358](https://github.com/croquete1/obdium/issues/358) · [#468](https://github.com/croquete1/obdium/pull/468) · [#471](https://github.com/croquete1/obdium/pull/471) · [#472](https://github.com/croquete1/obdium/pull/472) · [#475](https://github.com/croquete1/obdium/pull/475) · [#476](https://github.com/croquete1/obdium/pull/476) · [secondary-air notes](progress/2026-12-27-slint-dtc-secondary-air.en.md). Merged slices cover 24 oxygen-sensor, four EGR, four catalyst and three EVAP codes. The new batch adds original PT-PT notes for 34 secondary-air codes: exhaustive P0 coverage rises from 126 to 138 notes, with 22 additional P2 entries covered by a dedicated regression. On Windows, 216 Slint tests, Clippy, rustfmt, release build and synthetic native-window smoke passed; hosted checks for this batch are pending. TCEQ August 2026 Table B-5 was used only to confirm generic grouping, without copying descriptions. Catalogue origin/licensing, independent technical editorial review and vehicle-specific applicability remain open; F04.02 is incomplete.
- [ ] F04.03 Mode 02 with frame index, ECU, associated DTC and original data. Keep snapshots separate from live values.
- [ ] F04.04 Mode 04 requires saving diagnostics, warning about Freeze Frame/readiness loss, explicit confirmation, per-ECU ACK, partial/error reporting and rereading. Never promise permanent code removal or retry automatically.
- [ ] F04.05 DTC filters, state, description, ECU, context, typed export and comparisons. Causes, symptoms and checks require validated licensed sources.

**Acceptance** — fixtures with embedded 43, more than three codes, multiple modules, duplicates and valid zeros. Separate Mode 07, validated Freeze Frame 42, no premature success and controlled physical testing for writes.

### F05 — Standard diagnostic parity (P1, F03/F04)

- [ ] F05.01 Compare supported SAE J1979/DA PIDs with the reference. Record service, bytes, units, scaling, limits and bitmaps. Extend without duplication for petrol, diesel and additional supported parameters.
- [ ] F05.02 Readiness since reset and this cycle (01/01 and 01/41), spark/compression differences, MIL, distance and time since reset, warmups. Distinguish unsupported, incomplete, complete and unknown.
- [ ] F05.03 Mode 05 where applicable. Use relevant Mode 06 monitors on CAN.
- [ ] F05.04 Mode 06 MID/TID discovery, results, limits, units, scaling and signedness. Include available catalyst, misfire, O2, EGR, EVAP, NOx and particulate tests. Remove stubs or explicitly identify unsupported cases.
  - **IN_PROGRESS** · Slint displays a CAN request index, raw evidence per ECU and six supported scales. See [Mode 06 in complete recordings](progress/2026-12-25-slint-integration.md#mode-06-in-complete-recordings) ([#310](https://github.com/croquete1/obdium/pull/310#issuecomment-8056437606), [#314](https://github.com/croquete1/obdium/pull/314#issuecomment-8057159446), [#315](https://github.com/croquete1/obdium/pull/315#issuecomment-8057522243)).
- [ ] F05.05 Mode 09 VIN, ECU name, CALID, CVN, IUPR and other available standard items including engine serial and approval where supported. Include protocol and OBD standard. Assemble ISO-TP before decoding.
- [ ] F05.06 Emissions and inspection page with monitors, DPF/EGR/SCR/NOx context, supported values and OEM/generic distinction. No certification of legal compliance.

**Acceptance** — positive, negative, unsupported and truncated fixtures per service. Check scales against authorised specifications and reference measurements. Publish the coverage and comparison matrix.

### F06 — Adapters and transports (P1, F03)

- [ ] F06.01 USB/serial Windows COM and Linux tty/udev. macOS BLOCKED pending resumption. Manual selection, baud rate, virtual ports, permissions and diagnostics (#19/#38/#45).
- [ ] F06.02 Bluetooth Classic SPP native or virtual port, guided discovery and pairing. BLE GATT with adapter-specific profiles, MTU and fragmentation.
- [ ] F06.03 TCP/Wi-Fi with configurable host and port, timeout and reconnect. Limit optional discovery and communicate only with the selected device.
- [ ] F06.04 Test ELM327, STN/OBDLink EX/MX+/CX, Vgate/vLinker and clones individually. Identify firmware and capabilities without universal claims.
- [ ] F06.05 Connection assistant, error diagnosis, latency test, redacted log, saved profiles and adapter/OS/protocol matrix.
  - F06.05 / #248: IN_PROGRESS in [#249](https://github.com/croquete1/obdium/pull/249). Tauri startup recovers invalid preferences, checks port and speed before auto-connect and corrects kPa without rewriting settings on startup. Simulated frontend tests on Windows. Physical validation pending.

**Acceptance** — fake tests per transport, physical trials per method and OS before claiming support. Disconnecting the adapter or ignition must not block tasks or UI.

### F07 — Interface and accessibility (P1, F03/F04 contracts)

- [ ] F07.01 UX audit and original design system. Connection/Dashboard/DTC/Readiness/Monitors/ECU/VIN/History/Reports/Settings navigation with clear identity and actions.
- [ ] F07.02 Original proposal: migrate JavaScript incrementally to TypeScript and Vite and decide on React or an alternative by ADR. Avoid a full rewrite. Use typed IPC and contract tests. See [the migration decision](#f22--native-slint-migration) for the native direction.
- [ ] F07.03 Responsive desktop layout, light and dark themes, keyboard, visible focus, labels and contrast. Reduce minimum width and never communicate status through colour alone.
  - **IN_PROGRESS** · [#514](https://github.com/croquete1/obdium/issues/514) · [PR #517](https://github.com/croquete1/obdium/pull/517) · [59519cd6](https://github.com/croquete1/obdium/commit/59519cd6c8c1cfcdca3b76cc6e8cf96c91d82b7d) · The [Slint monitor](progress/2026-12-28-slint-monitor-ux.en.md) shows four readings and the first plot at 960 × 540. Numbered series keys and the selected histogram count complement colour. Windows passed 243 Slint tests, 88 synthetic renders and automated accessibility checks. Full CI, review and human accessibility validation remain open.
  - **IN_PROGRESS** · [#514](https://github.com/croquete1/obdium/issues/514) · [PR #522](https://github.com/croquete1/obdium/pull/522) · [7e655741](https://github.com/croquete1/obdium/commit/7e6557412c9a929112892e2d3aa0251cab2a7d65) · With a simulated adapter the [Slint monitor](progress/2026-12-28-slint-monitor-ux.en.md) shows all six example parameters before starting and lets users switch between readings and connection details. A paused monitor identifies a pending reply and keeps cancellation accessible. Passed 268 Slint tests and 373 renders on Windows and 273 Slint tests on Linux. Full CI, review, accessibility testing with users and hardware validation remain open.
- [ ] F07.04 Prioritise PT-PT and English, metric/imperial units per category and local number and date formats. Allow further community translations.
- [ ] F07.05 Editable dashboard with cards, digital and analogue indicators, per-ECU PID selection, saved profiles and full screen. Show data quality and staleness.
- [ ] F07.06 Simulator end-to-end coverage of connection, navigation, disconnection, DTC, readiness, export, accessibility and screenshots.

**Acceptance** — critical flows work without a mouse. Preserve existing functionality, validate the 1024×768 target, label simulated data clearly and perform visual and end-to-end checks.

### F08 — Monitoring, recordings and analysis (P1, F03/F07)

- [ ] F08.01 Live charts targeting at least six overlaid series and four independent panels. Per-ECU selection, units, axes, zoom, pause and cursors.
  - **IN_PROGRESS** · [#509](https://github.com/croquete1/obdium/issues/509) · [PR #510](https://github.com/croquete1/obdium/pull/510) · [ee6cabbd](https://github.com/croquete1/obdium/commit/ee6cabbd5ef9c78e400bcde2c7fed0446abeb494) · The [Slint monitor](progress/2026-12-28-slint-live-monitor.en.md) tracks readings per ECU with configurable intervals, four panels, six overlaid series, a cursor, pause and histograms. It preserves verified MAP/MAF scales in charts and replay. Tests cover 8,000 virtual transactions and the Windows UI. Adapter measurements, an extended memory soak and platform acceptance remain open.
  - **IN_PROGRESS** · [#514](https://github.com/croquete1/obdium/issues/514) · [PR #527](https://github.com/croquete1/obdium/pull/527) · [83f91a7b](https://github.com/croquete1/obdium/commit/83f91a7bd0227a25b6ceb08d2eb8f6267fc3497b) · [Shared comparison cursor](progress/2026-12-28-slint-comparison.en.md) in the Slint monitor and timeline. Up to six traces of 60 samples, exact time matching, gaps distinct from zero and isolated trace identity preserved in PNG. Local simulation passed 282 Slint tests and 453 renders on Windows and 287 Slint tests on Linux. Full CI, independent review, accessibility acceptance and physical validation remain pending.
  - **IN_PROGRESS** · [#514](https://github.com/croquete1/obdium/issues/514) · [PR #528](https://github.com/croquete1/obdium/pull/528) · [604ceb7f](https://github.com/croquete1/obdium/commit/604ceb7fefd58db317c74669de7279c487dc8d01) · In the [Slint monitor](progress/2026-12-28-slint-comparison.en.md), hiding both panes at 960 × 540 keeps up to six keys below the time axis, with ECU, value or missing sample, limits and gaps. With the cursor closed, each reading includes status and age. Local Windows simulation passed 289 Slint tests, UI Automation and 725 renders. Full CI, independent review, accessibility acceptance and hardware validation remain open.
  - **IN_PROGRESS** · [#514](https://github.com/croquete1/obdium/issues/514) · [PR #529](https://github.com/croquete1/obdium/pull/529) · [2f7654b5](https://github.com/croquete1/obdium/commit/2f7654b592715e8bc95fa89397393cd90849cd34) · [Slint chart inspection](progress/2026-12-29-slint-chart-inspection.en.md) · Compare a PID across ECUs, expand a series without losing the selected sample, and distinguish a gap from a zero during monitoring and playback. Histograms and exports show limits and scope. Local synthetic checks passed 301 tests on Windows and 306 on Linux, plus 389 captures per system. Integration, review, CI and physical validation remain open.
  - **IN_PROGRESS** · [#531](https://github.com/croquete1/obdium/pull/531) · [bce00912](https://github.com/croquete1/obdium/commit/bce0091299a10c18dab52682d2583aa1503d98e0) · [e87ccb97](https://github.com/croquete1/obdium/commit/e87ccb9744862c8ae286db455846281732b61b83) · Cards support search, priority and held readings per ECU in live and recorded sessions. The file map lets users inspect gaps and extrema without moving playback. The custom PID monitor compares two ECUs and retains the latest 60 attempts per definition in memory only. Tests use simulated responses. Physical acceptance and independent review remain pending.
  - **IN_PROGRESS** · [#531](https://github.com/croquete1/obdium/commit/daf22919e60d306aa8032424155d6d567494eeca) · [#530](https://github.com/croquete1/obdium/commit/36ca550c8aaf5770b20db16fbf8f9412d6feae75) · [#498](https://github.com/croquete1/obdium/issues/498) · Difference subtracts the second ECU from the first within each request. Gaps mark incomplete pairs. Selectors distinguish previews from applied choices. Local checks used simulated data.
- [ ] F08.02 Histograms, minimum, mean, maximum and optional percentiles. Exclude invalid samples and make timestamps and intervals clear.
  - **IN_PROGRESS** · [#26](https://github.com/croquete1/obdium/issues/26) · [#531](https://github.com/croquete1/obdium/commit/7b2bccb45c337d1410eb48595266ad2abf19e762) · [#530](https://github.com/croquete1/obdium/commit/6a7ecc3e5343ffe67bd4878cf801bef1569a3558) · [#498](https://github.com/croquete1/obdium/issues/498) · Charts show peak changes and time ranges per pair. Recording and OEM warnings. Windows ZIP checked with one synthetic profile across two builds. Update plus snapshot at 1440×810 increased from 8.90 to 9.65 ms. At 960×540 it went from 4.34 to 4.70 ms. MSI and NSIS pending.
  - **IN_PROGRESS** · [#26](https://github.com/croquete1/obdium/issues/26) · [#531](https://github.com/croquete1/obdium/commit/05b57c76470981eee58fcde28df6c7454b5578b4) · [#530](https://github.com/croquete1/obdium/commit/2daf1d53fa6355a457f5163d65ad430e54e251aa) · [#498](https://github.com/croquete1/obdium/issues/498) · Matching PID and unit cards share a change scale with individual peaks. Profile review flags local overrides. Local checks covered 514 Windows Rust tests and 525 Linux script tests.
  - **IN_PROGRESS** · [#26](https://github.com/croquete1/obdium/issues/26) · [#531](https://github.com/croquete1/obdium/commit/8554a82d5060d9b544114b25959ce4016b0386b1) · [#530](https://github.com/croquete1/obdium/commit/8ce656f404622e002d55b1c2a3c775392d79a1e5) · [#498](https://github.com/croquete1/obdium/issues/498) · Matching PID and unit cards share a value scale. Native display units can be transferred without a Tauri profile. Export errors have distinct feedback. Local checks covered 513 Windows Rust tests and 525 Linux script tests.
  - **IN_PROGRESS** · [#531](https://github.com/croquete1/obdium/commit/390336df36d81cac4829273dbc938969147680d5) · [#530](https://github.com/croquete1/obdium/commit/95559c5302bff72cb0a6c7f4d407648cbcbe7ef6) · [#498](https://github.com/croquete1/obdium/issues/498) · Dashboard cards show value and time axes. The custom PID monitor separates incomplete responses and failures per definition. Local checks covered 511 Windows Rust tests and 525 Linux script tests.
  - **IN_PROGRESS** · [#531](https://github.com/croquete1/obdium/commit/3959abf1c9203c3f25ac012759dbfbde6a8ea877) · [#530](https://github.com/croquete1/obdium/commit/63982a322de4ba505a9d6f26f2834c4c5c85f3cb) · [#498](https://github.com/croquete1/obdium/issues/498) · Held live and recorded cards expose readings, timing, extrema and gaps. Five local DTC lookup views distinguish failures, warnings and descriptions. Local checks covered 510 Windows Rust tests and 525 Linux script tests.
  - **IN_PROGRESS** · [#531](https://github.com/croquete1/obdium/commit/7d6e7f8ef3e535f7929c309a0bcb3320da6dbf63) · [#530](https://github.com/croquete1/obdium/commit/4cf8a5b258c71579e0b50de71bb91ef79c01201e) · [#498](https://github.com/croquete1/obdium/issues/498) · Six section bars separate focus from selection. PNG charts distinguish rises, falls, unchanged values and missing pairs. Local checks covered 509 Windows Rust tests and 525 Linux script tests.
  - **IN_PROGRESS** · [#531](https://github.com/croquete1/obdium/commit/6be50eb48260d4a583302dddd113e3ad5344faf4) · [#530](https://github.com/croquete1/obdium/commit/e2771dffcf8d79333dddd6d615adfd27e673d3de) · [#26](https://github.com/croquete1/obdium/issues/26) · PNG rows identify the largest change and elapsed time. Portable profiles include six saved units without the serial port or auto-connect. Local checks covered 508 Windows Rust tests and 525 Linux script tests.
  - **IN_PROGRESS** · [#531](https://github.com/croquete1/obdium/commit/0ffaf1b78c5734d793a079c0e9a30e04ed373975) · [#530](https://github.com/croquete1/obdium/commit/41398bd8dd262ac3c33dcf8cbf1367a39b1cba47) · [#498](https://github.com/croquete1/obdium/issues/498) · Held cards expose adjacent readings, elapsed time and extrema. Vehicle scan categories retain general evidence. Local synthetic checks covered 504 Windows Rust tests and 525 Linux script tests.
  - **IN_PROGRESS** · [#531](https://github.com/croquete1/obdium/commit/fb87193d31a82dcd753e78d6937b69ea2b74e75d) · [#530](https://github.com/croquete1/obdium/commit/4c20623cbdf66ffc37d41b07f72d0e3ad4e55d74) · [#498](https://github.com/croquete1/obdium/issues/498) · Live and recorded cards plot consecutive changes. Freeze frame review filters warnings by category and ECU. Local synthetic checks covered 503 Windows Rust tests and 524 Linux script tests.
  - **IN_PROGRESS** · [#531](https://github.com/croquete1/obdium/commit/5f5412c242ee7c2949e86f0abc77bd2d008a82a3) · [#530](https://github.com/croquete1/obdium/commit/8f62e98532157d9c7d900ce7443c32cbf2d246b7) · [#498](https://github.com/croquete1/obdium/issues/498) · All three monitor modes mark gaps in read order. Recordings show six source-scoped totals before search. Local synthetic checks covered 502 Windows Rust tests and 524 Linux script tests.
  - **IN_PROGRESS** · [#531](https://github.com/croquete1/obdium/commit/88970b001ddd05c228536bde3e290eb366f0f393) · [#530](https://github.com/croquete1/obdium/commit/9022e774be3d489ef516fbe51c8101a6bb73f02e) · [#498](https://github.com/croquete1/obdium/issues/498) · Monitor PNGs include statistics and gaps per PID and ECU for the exported window. VIN, DTC, readiness, support and reading summaries share labelled status tracks at both widths. Local checks used synthetic data with 501 Windows Rust tests and 524 Linux script tests.
  - **IN_PROGRESS** · [#531](https://github.com/croquete1/obdium/commit/d435d733eae3885149bd576666f3b98c9ba39389) · [#530](https://github.com/croquete1/obdium/commit/be2f926213b8bffec9f37c2da9b9fef0c1cded6b) · [#498](https://github.com/croquete1/obdium/issues/498) · Custom PID histograms show individual attempts per band and support stepping between matches. The console distinguishes session responses from the selected draft. Local checks covered 500 Windows Rust tests and 524 Linux script tests without a physical vehicle.
  - **IN_PROGRESS** · [#531](https://github.com/croquete1/obdium/commit/7b03a91379f0c46fc3f543a4e7f4cb28f643891a) · [#530](https://github.com/croquete1/obdium/commit/34b2d6418c22317dc22623280dd26bd288ac273d) · [#498](https://github.com/croquete1/obdium/issues/498) · Custom PID charts expose observed quartiles per ECU and for paired differences, linking to the selected request. Empty catalogue searches can restore all fields without a new lookup. Local Windows checks with simulated data covered 499 Rust tests, 72 captures and UI Automation.
  - **IN_PROGRESS** · [#531](https://github.com/croquete1/obdium/commit/2ea3f8f436a49c3f65cf7827ece60eafd43ecdf9) · [#530](https://github.com/croquete1/obdium/commit/37bc327fdd173ae119da964bf42ece292942399f) · [#498](https://github.com/croquete1/obdium/issues/498) · Zoom from A to the cursor keeps both ECUs, statistics and gaps on the same requests. Recording identifies the exchange and space thresholds in text from 90% usage. Local Windows checks with synthetic data covered 497 Rust tests, 96 captures and UI Automation.
  - **IN_PROGRESS** · [#531](https://github.com/croquete1/obdium/commit/7758523ae3720b51c2bb2469b9fdb74d8f1d51e5) · [#530](https://github.com/croquete1/obdium/commit/85aafc55f45356702d958fd034023b5baa1517c4) · [#498](https://github.com/croquete1/obdium/issues/498) · The per-ECU time comparison keeps request A during acquisition and distinguishes missing responses from expired references. Shared buttons suppress automatic Enter and Space repeats. Local checks used synthetic data.
  - **IN_PROGRESS** · [#531](https://github.com/croquete1/obdium/commit/6d4e8083d81154653104acc0b76f380fcdee906f) · [#530](https://github.com/croquete1/obdium/commit/57f7d20883edfe5501a9bc380a2ad25cf6446b9b) · [#498](https://github.com/croquete1/obdium/issues/498) · Inspect gaps by request and ECU and jump to surrounding complete readings. Empty fields use theme contrast at rest. Clear the offline DTC lookup and resume typing. Local checks used synthetic data.
  - **IN_PROGRESS** · [#531](https://github.com/croquete1/obdium/commit/796d45833361d102f026504810576c4d842a0c8c) · [#530](https://github.com/croquete1/obdium/commit/30b027375237010ba32434e2d25a55ad3d7a1a9f) · [#498](https://github.com/croquete1/obdium/issues/498) · Custom PID histograms by ECU and paired difference. Each count opens the most recent valid reading in that bin. Checkboxes distinguish focus and unavailable states in both themes. Local checks used synthetic data.
  - **IN_PROGRESS** · [#531](https://github.com/croquete1/obdium/commit/4c592349ffd9ff3cdb820e34085fffea3708632e) · [#530](https://github.com/croquete1/obdium/commit/a285a9e3bb648b5853440ed57dcc85ba09164dfd) · [#498](https://github.com/croquete1/obdium/issues/498) · Custom PID statistics show minimum, mean and maximum for each ECU and paired differences, with per-request gaps. Searchable selectors can clear a filter without changing the applied value. Local validation used simulated data.
- [ ] F08.03 Per-sensor rates, display downsampling without altering raw data, bounded buffers and long sessions. Measure polling and latency per adapter.
- [ ] F08.04 Persistent batched append-only/SQLite logs with timestamps, quality, crash recovery, quotas and rotation. Import legacy requests.json without destroying originals.
- [ ] F08.05 Export sensor CSV, structured JSON, TXT logs and PNG charts with units, ECU, timestamps and metadata. Test escaping, CSV injection protection and large exports.
  - **IN_PROGRESS** · [#511](https://github.com/croquete1/obdium/issues/511) · [PR #512](https://github.com/croquete1/obdium/pull/512) · [dacba25c](https://github.com/croquete1/obdium/commit/dacba25c5f43d114ce0888b844641ae0dc15e4aa) · The [Slint monitor](progress/2026-12-28-slint-monitor-export.en.md) saves CSV, JSON and TXT histories and renders the current chart as a PNG. History is limited to 60 readings per series. Windows passed 1,120 core and 239 Slint tests, UI Automation and portable installation. Full Linux validation, integration and review remain open. Persistent recording depends on F08.04.
- [ ] F08.06 Chronological replay, speed, seeking, series comparison and simulation without physical transport. Anonymise before sharing.
  - **IN_PROGRESS** · [#513](https://github.com/croquete1/obdium/issues/513) · [PR #520](https://github.com/croquete1/obdium/pull/520) · [acef8736](https://github.com/croquete1/obdium/commit/acef87365dfd268ebd099fe998ff357f5b7764f2) · [Slint timeline](progress/2026-12-28-slint-timed-playback.en.md) with pause, variable speed, seeking, stepping and ECU comparison. The separate copy keeps relative times and replaces addresses. Driving patterns may still identify people. Local Windows checks and Linux Rust tests used synthetic data. Full CI, review and physical validation remain open.
  - **IN_PROGRESS** · [#513](https://github.com/croquete1/obdium/issues/513) · [PR #528](https://github.com/croquete1/obdium/pull/528) · [dea2237e](https://github.com/croquete1/obdium/commit/dea2237ec753dc4a43b70e91094f7d14c0f4d997) · At 960 × 540 the timeline shows six series beside the plot and distinguishes the observation time, cursor and playhead. The adapter toolbar retains status and cancellation. Local Windows checks with synthetic data covered keyboard access and scaling from 125% to 200%. See the PR for platform results. Full CI, review and physical validation remain open.
- [ ] F08.07 Configurable alerts with hysteresis, debounce, explainable rules and context. Only calculate trip statistics and consumption estimates from valid inputs. Show uncertainty.

**Acceptance** — bounded memory over a long session (two-hour target), exports matching original samples, preserved corrupt sessions, reproducible demos and published hardware-specific benchmarks.

**Partial progress — issue #246 / PR #247 (19 December 2026).** `trackGraph()` resets values on sensor changes and immediately sets the expected axis unit. A different observed unit replaces the title and clears incompatible data. `frontend/tests/graph-samples.test.mjs` passed 11/11 on Windows/Node 24.22.3 at functional commit `895b0f6`. [CI 50443766172](https://github.com/croquete1/obdium/actions/runs/50443766172), [Linux packages 50443766158](https://github.com/croquete1/obdium/actions/runs/50443766158), [format 50443766126](https://github.com/croquete1/obdium/actions/runs/50443766126), [House Rules 50443766169](https://github.com/croquete1/obdium/actions/runs/50443766169) and [main evidence 50443766167](https://github.com/croquete1/obdium/actions/runs/50443766167) passed on that SHA. The regression uses the real listener with a simulated Chart. Manual desktop test NOT_RUN. F08.01 remains open for two-hour sessions, full parity and hardware benchmarks.

### F09 — Vehicles, storage and workshop mode (P1, F04/F08)

- [ ] F09.01 SQLite with transactional migrations, indexes and Vehicle/Session/ECU/DTC/Sample/Report schema. Enable backup, restore and user-controlled deletion and export.
- [ ] F09.02 Local garage with VIN, make, model, engine, year, optional registration, manual or supported mileage, notes and profiles. Distinguish inferred, manual and ECU values.
- [ ] F09.03 Offline vPIC VIN lookup with regional format validation, explicit US/European coverage, source, version, safe import and lazy loading. Check hashes, space, integrity and atomic installation. Do not impose the North American check digit on all European VINs.
- [ ] F09.04 Vehicle history with sessions, faults, snapshots and technical notes. Compare before and after by ECU and timestamp, accounting for context changes.
- [ ] F09.05 Custom PDF reports with workshop logo and details, identification, scan scope, DTCs, readiness, sensors, charts, limits, date and technician. Readable multipage layout, A4 printing and complementary CSV/JSON.
- [ ] F09.06 Multi-vehicle workshop mode with search, filters, archive and profiles. Configurable retention and no mandatory personal information.

**Acceptance** — create, edit and archive a vehicle. Compare two sessions, verify backup and restore, validate a multipage report and export without automatic external transmission.

### F10 — OEM, custom PIDs, diesel, hybrids and EVs (P2, F03/F05)

- [ ] F10.01 Declarative PID/DID registry with bounded safe formulas, types, endianness, bytes, units and provenance. Validate expressions and limits. Reject imported write commands.
- [ ] F10.02 Profile import/export and versioned community library with review, licences, signatures/hashes and compatibility matrix. No unauthorised proprietary redistribution.
- [ ] F10.03 Read-only Mode 22/UDS by documented profile, permitted addressing and discovery. Separate generic OBD and OEM diagnosis. Do not assume 7E0–7E3 cover all modules.
- [ ] F10.04 Additional modules (TCM, ABS, SRS, BCM, EPS, HVAC, BMS, TPMS, gateway) require legitimate documentation, hardware and test evidence. DPF is a system and may lack a dedicated ECU.
- [ ] F10.05 Diesel profiles (DPF differential pressure, load and regeneration state, EGR, SCR/AdBlue, NOx, turbo, fuel and EGT) and hybrid/EV profiles (SoC, temperatures, voltages and available SoH). Label estimates and limits.
- [ ] F10.06 Investigate OBDonUDS/J1979-2 and WWH-OBD/ISO 27145 separately, subject to documentation and testing. No universal claims.

**Acceptance** — at least one profile per selected family with licensed fixtures, validated vehicle and adapter, read-only defaults, explicit unsupported fallback and documented limitations.

### F11 — Active services and operational safety (P2, F04/F05/F10)

- [ ] F11.01 Mode 08 allowlist of supported standard operations, specific confirmation and documented preconditions. Separate command and result.
- [ ] F11.02 Risk model, permissions, concurrent polling exclusion, explicit session, timeouts, cancellation and per-ECU audit. Never repeat an active operation without consent.
- [ ] F11.03 Assess OEM operations individually with lawful documentation, controlled conditions, safety assessment and physical validation. DPF regeneration, adaptations and other potentially hazardous routines remain blocked pending specific assessment. No promises of support.
- [ ] F11.04 Technical console with permitted reads, validation and warnings for unknown operations. Writes disabled by default. Terminal, IPC and plugins cannot bypass policy.

**Acceptance** — reject unauthorised operations and unknown conditions. No execution in demo or reconnect. Preserve audit records and require approved physical testing per operation. Do not claim professional equivalence without validation.

### F12 — Ecosystem, documentation and release (P1/P2, F01–F11 as applicable)

- [ ] F12.01 Read-only CLI with JSON/CSV and simulation. Authenticated, limited opt-in local API if justified. Isolated declarative plugins without arbitrary hardware or filesystem access. ADR before SDK.
- [ ] F12.02 PT-PT/English manual, installation, adapters, troubleshooting, safety and compatibility. Resume upstream documentation #41 and community contributions.
- [ ] F12.03 Windows MSI/NSIS and Linux AppImage/deb/rpm installers according to support. macOS DMG Intel/ARM BLOCKED pending resumption. Checksums, SBOM, licences, updates and rollback. Sign only with available infrastructure.
- [ ] F12.04 Hardware-in-the-loop matrix for USB ELM, STN, SPP, BLE, TCP, petrol/diesel, 11/29-bit CAN and available legacy protocols. Record protocol, firmware, anonymised vehicle, build and limitations. Never test writes in motion.
- [ ] F12.05 Close P0 regressions, pass CI and minimum physical tests and prepare release notes. Beta precedes stable. Only contribute reviewed compatible changes upstream and maintain fork independence.
- [ ] F12.06 Preserve the project through a Git mirror, copies of releases, docs and issues as needed, synchronisation plan, attribution and parity matrix updates.

**Acceptance** — documented reproducible releases for supported OSs, no open in-scope P0, CI and hardware reports and audit. Do not claim support while hardware remains a blocker.

### F13 — Mobile applications (optional P2 after desktop stability)

- [ ] F13.01 ADR comparing Tauri 2 mobile with alternatives. Consider Rust core reuse, Android/iOS permissions, iOS Bluetooth Classic limitations, BLE/Wi-Fi, background operation and battery.
- [ ] F13.02 Touch interface, dashboards, DTCs, history and local export. Desktop parity where feasible.
- [ ] F13.03 Physical validation, store requirements, signing and distribution. No paid accounts or automatic publication without approval.

**Acceptance** — test on real devices and supported transports. Document limitations. Mobile work must not block desktop parity.

### F22 — Native Slint migration

**IN_PROGRESS** · [ADR-001](decisions/ADR-001-slint-migration.md) · [Preview](../experiments/slint-preview/README.md) · [Evidence](roadmap-history.en.md)

On December 25, [reconciliation of 50 of 51 PRs](progress/2026-12-25-slint-integration.md) included local VIN inspection, per-ECU freeze-frame bytes and manual measurement selection. [#127](https://github.com/croquete1/obdium/pull/127) closed without merging. Replacement [#287](https://github.com/croquete1/obdium/pull/287) remains an open draft; its two original review threads remain unresolved and its published base (`c9c8173a`) predates current `main` (`8b74f15b`). The Mode 01 selectors include codes alongside measurement names in live and replay flows since [#308](https://github.com/croquete1/obdium/pull/308). Tauri remains in use.

**IN_PROGRESS** · F22.05–06 · Slint displays [DTCs and readiness by ECU](progress/2026-12-25-slint-integration.md#dtcs-and-readiness-by-ecu) in complete CAN recordings. Live readiness also identifies each monitor’s ECU and shows the original bytes in the summary.

**IN_PROGRESS** · F22.05 · [#473](https://github.com/croquete1/obdium/pull/473) merged at `cfee9c9d3469ccfc94482992a7e34db47c6adf82`; the temporary Mode 22 monitor accepts up to 32 definitions, serializes requests and preserves unrelated session evidence. [#474](https://github.com/croquete1/obdium/pull/474) merged at `d29a93bb0860889f3f29b5ce1998a29efded9e59`, adding Mode 01 reads gated by same-session per-ECU support. All six push workflows passed on that exact SHA: [CI](https://github.com/croquete1/obdium/actions/runs/52096775141), [Slint](https://github.com/croquete1/obdium/actions/runs/52096775223), [Linux installation](https://github.com/croquete1/obdium/actions/runs/52096775225), [headless core](https://github.com/croquete1/obdium/actions/runs/52096775153), [House Rules](https://github.com/croquete1/obdium/actions/runs/52096775144), and [formatting](https://github.com/croquete1/obdium/actions/runs/52096775145). [#475](https://github.com/croquete1/obdium/pull/475) added three EVAP notes and merged at `8b74f15b1e9e0b27fce59f0dda945ebb54e63140`; CI, Slint, House Rules and formatting passed on that push SHA. Headless core and Linux installation were not triggered by path filters. The [Mode 22](progress/2026-12-27-slint-custom-pid-monitor.en.md), [Mode 01](progress/2026-12-27-slint-custom-pid-mode01.en.md), and [EVAP](progress/2026-12-27-slint-dtc-evap-circuits.en.md) reports preserve their limits. F22.05, overall acceptance and production cutover F22.09 remain incomplete.

**IN_PROGRESS** · F22.05–08 · The [26 December report](progress/2026-12-26-slint-parity.md) covers individual reads across nine protocols using simulated responses, six display units, DTC and readiness export and PT-PT profile checks after installation and rollback. Slint supports 41 local vPIC fields, on-demand database installation and switching between PT-PT translations and original values. The [workbench report](progress/2026-12-26-slint-workbench.md) covers Windows and Linux startup trials, charts by ECU, freeze frame 00, accessible selectors and rollback between two preview versions. Physical validation comes last.

**IN_PROGRESS** · F22.08 · [#462](https://github.com/croquete1/obdium/issues/462) · [Native WebView2 probe (PT)](progress/2027-01-01-slint-webview.md) verified readings, gaps and retention at 100% and 150%. Compositor latency remains open.

**IN_PROGRESS** · F22.08 · [#462](https://github.com/croquete1/obdium/issues/462) · The [trend update in #531 (PT)](progress/2027-01-02-slint-tendencias.md) preserves unchanged selections and air flow precision. The p95 improved at both scales. The 960×540 median and the Windows runner remain open.

**IN_PROGRESS** · F22.08 · [#462](https://github.com/croquete1/obdium/issues/462) · [Chart parity (PT)](progress/2027-01-01-slint-paridade.md) covers isolated zeros, gaps, contrast, timing and compact preference review. A native Tauri presentation latency comparison remains open.

**IN_PROGRESS** · F22.08 · [#26](https://github.com/croquete1/obdium/issues/26) · [Windows validation (PT)](progress/2027-01-01-slint-windows.md) covers MSI and NSIS builds, extracted resources, MSI transaction sequencing and version boundaries, twenty launches across ten isolated profiles, saved units across versions, PID scales, ECU comparisons and missing readings on live and recorded chart axes. The [combined Windows run for #530 and #531](https://github.com/croquete1/obdium/actions/runs/53148646592) passed NSIS installation and refusal tests, MSI installation, cross-version upgrade, rollback and removal, and comparative startup. PR CI and independent acceptance remain open.

**IN_PROGRESS** · F22.08 · [#26](https://github.com/croquete1/obdium/issues/26) · [Combined Linux validation](progress/2027-01-01-slint-linux.en.md) covers two Slint builds, DEB recovery, seven pages and startup measurements. Windows acceptance and independent review remain open.

**IN_PROGRESS** · F22.05–08 · [#462](https://github.com/croquete1/obdium/issues/462) · The [partial chart probe](progress/2026-12-27-slint-chart-benchmark.en.md) measures 45 updates per interface against the same synthetic trace and verifies exact retention of the latest 60 positions. The legacy frontend now matches the native history limit. The [elapsed-span follow-up](progress/2026-12-27-slint-chart-elapsed-span.en.md) displays the monotonic interval between the oldest and newest observed sample for each ECU in Slint. Plot points remain in read order and gaps receive no invented timestamps. Equivalent visible latency in a packaged Tauri/WebView2 host remains unproven; #462 stays incomplete.

Prioritise F01 and F22 while keeping Tauri operational. F14–F21 were not adopted: [#13](https://github.com/croquete1/obdium/pull/13) was merged with passive DBC decoding. The F23 plan was merged in [#162](https://github.com/croquete1/obdium/pull/162).

| Scope | Gate |
| --- | --- |
| F22.01–03 | Architecture decision, isolated compilation and Rust core extraction with verified parity |
| F22.04–06 | Typed session and worker, reads and demo, files, local databases, translations and accessibility |
| F22.07 | Keep sensitive operations blocked until specific review and validation |
| F22.08 | Clean installation, upgrade, offline startup, performance and rollback on Windows and Linux |
| F22.09 | Replace the previous UI only after parity, data preservation and independent acceptance under the ADR |

### F23 — Automatic multi-brand diagnostics (P1, F01/F03/F22, OEM subject to F10)

**Goal** — One “Connect to vehicle” action in the native Rust/Slint app should identify the vehicle with verifiable evidence, discover capabilities, select compatible profiles and adapt the read-only workspace. Keep generic OBD-II/EOBD available where supported if no OEM profile is validated. Never promise universal coverage. See [#161](https://github.com/croquete1/obdium/issues/161) and the [specification and acceptance criteria](automatic-multibrand-diagnostics.en.md). Status IN_PROGRESS (partial). Inclusion in the plan does not establish implementation or PR approval.

- [ ] F23.01 Typed, cancellable, bounded orchestration reusing F03/F22.04.
- [ ] F23.02 Identify adapter, protocol, VIN and ECU with confidence evidence.
- [ ] F23.03 Inventory standard capabilities and take initial readings per ECU.
- [ ] F23.04 Neutral OEM registry and unique validated profile selection with source, version, hash, licence and identity.
- [ ] F23.05 Bounded read plan with explicit generic fallback. Additional OEM operations require verification and consent.
- [ ] F23.06 Adaptive Slint dashboard with status, source, quality, age, progress and cancellation.
- [ ] F23.07 Optional local cache per vehicle and ECU with session revalidation, invalidation and privacy.
- [ ] F23.08 End-to-end acceptance with fake transport, replay, native Windows/Linux tests and an authorised hardware matrix.

**Acceptance** — Demonstrate the integrated flow from connection through fallback, partial failures, absence of unauthorised commands, stale cache and replaced sessions. Preserve every AGENTS.md gate. Prioritise generic diagnosis and Slint integration. Reuse F03/F04/F05/F07/F09/F10/F22 as their respective work is accepted. Avoid duplicating parsers, orchestrators or active work. Sensitive operations remain in F11/F22.07.

**Evidence on 09/12/2026** — IN_PROGRESS, partial, no completed items. Passing CI alone cannot establish acceptance. These PRs were drafts on that date. Since then #166 (19/12), #13, #167, #168 and #165 (24/12) have been merged.

| Item | Implementation | Integration | Simulated validation | Physical validation |
| --- | --- | --- | --- | --- |
| F23.01 | One action probes, reads VIN, readiness, supported standard measurements and confirmed DTCs when reported, with a deadline and cancellation. Starting immediately after connection is opt-in ([#168](https://github.com/croquete1/obdium/pull/168)). | Existing Slint session without OEM requests | Simulated vehicle. Full CI passed for #168 `f60e1a1` and #167 `e736c93` (327-model registry), with rule 33 author audits published for both, including Rust tests, core and Slint preview on Linux and Windows. | None |
| F23.02 | VIN and ECU address in sessions and recordings. Software version (DID F189) in recordings only ([#167](https://github.com/croquete1/obdium/pull/167)). | Slint | Synthetic tests | None |
| F23.03 | Per-ECU capabilities and supported standard values (#168) | Slint | Simulated vehicle, CI passed | None |
| F23.04 | OBDb (#163), DDT (#152, #153, #155, #159) and registry ([#164](https://github.com/croquete1/obdium/pull/164)) merged into main. ODX/PDX ([#166](https://github.com/croquete1/obdium/pull/166)) subsequently merged in `d65298c6`. Shared registry with SHA-256, explicit software rule and exact length (#167). | Shared core (#167). Registry references 327 models across 33 brands (all OBDb models with vPIC patterns), including Honda and Acura 29-bit CAN ECUs and 21 electric or hybrid models. Definitions are excluded from distribution. European VIN rules also cover 32 VW, Audi and Porsche models. Shared patterns in overlapping years select neither model. Overlapping profile patterns are removed. | 16 values from real responses published by OBDb and one third-party PDX | None |
| F23.06 | Rows grouped by ECU according to vehicle responses, with age and status (#168) | “Vehicle and ECUs” page | OEM row test | None |
| DoIP (F23.02) | Read-only client with per-phase and overall deadlines ([#165](https://github.com/croquete1/obdium/pull/165)) | None | Simulated connection. Message formats compared with python-doipclient (MIT). No comparison against the ISO 13400-2 text. | None |

F23.05 and F23.07 IN_PROGRESS (partial, #168). Without a VIN the page explains why and retains generic OBD values. Optional capability memory keyed by VIN hash, protocol and ECU is off by default, revalidated every session, expires after 180 days and is replaced when the OEM registry changes. F23.08 IN_PROGRESS (partial). An end-to-end simulated vehicle test covers identification, profile selection and memory (#168). The bundled recording without VIN selects no profile (#167). Identification replay still depends on deterministic per-request replay in [#133](https://github.com/croquete1/obdium/pull/133) to avoid duplicate work. Hardware evidence remains pending (#28). Security work in [#199](https://github.com/croquete1/obdium/pull/199) complements #188 with serde_json 1.0.157 in the core and Slint lockfiles. Dependencies include the Slint stack (#26), synchronised with main via #99, independent review and the hardware matrix (#28). Vehicle OEM reads through these profiles remain unimplemented and blocked.

Registry limits — VIN patterns come from NHTSA vPIC. European VINs select VW, Audi and Porsche profiles only, using model codes in positions 7–8 and the year in position 10 as declared by each rule. Skoda, Seat and Cupra are absent from vPIC. Catalogue references to 29-bit CAN do not establish physical communication with Honda or Acura vehicles. BMW extended addressing and Renault, Dacia, Peugeot and Citroën VIN patterns still require validation. Manufacturer ODX/PDX definitions with usage rights are missing. OBDb requests contact before launching a product using its data.

22/12/2026 — F23.06 **IN_PROGRESS** · [#161](https://github.com/croquete1/obdium/issues/161) · [#168](https://github.com/croquete1/obdium/pull/168) at ba1dafc. Identification and OEM profile values in PT-PT and English preserve units and identifiers. Passed 89 Slint tests, Clippy, bilingual Windows smoke and 94 offline Linux Python tests. [#154](https://github.com/croquete1/obdium/pull/154) at a528368 preserves the incomplete recording warning during replay. CI confirmed on previous bases [#131](https://github.com/croquete1/obdium/pull/131) (5de111c, 12/12) and [#122](https://github.com/croquete1/obdium/pull/122) (e932760, 18/18). New candidate validation, independent review and hardware acceptance pending.

23/12/2026 — F23.06/08 **IN_PROGRESS** · [#168](https://github.com/croquete1/obdium/pull/168) at `2133a57` distinguishes invalid measurements, unverified scale, missing responses and absence of validated readings. OEM units follow the selected language in summaries and offline analysis. [Slint CI](https://github.com/croquete1/obdium/actions/runs/51326809302) passed on Windows and Linux. The [#28 matrix](https://github.com/croquete1/obdium/issues/28#issuecomment-7992613658) records simulations of nine protocols separately for #99 at `d3ab66a`. Hardware tests and integration into `main` remain pending.

## 7. Delivery and gates

| Milestone | Scope | Acceptance |
| --- | --- | --- |
| M0 baseline | F01/F02 | Reproducible build and CI, fixtures and initial security |
| M1 reliable diagnostics | F03/F04 | Engine/DTC P0 issues closed, regressions and minimum physical tests |
| M2 desktop parity | F05–F08 | Demonstrated coverage per comparison item and validated transports and UI. Mode 08 pending if blocked |
| M3 workshop mode | F09 | History, PDF, backup, sessions and privacy |
| M4 extensions | F10/F11/F12 | Individual approval of OEM profiles and active operations, verified releases |
| M5 optional mobile | F13 | Demonstrated platform compatibility |

Full Premium parity requires implementation of all applicable reference rows, including safe Mode 08, or explicit disclosure of exclusions. Feature counts alone cannot establish technical equivalence. Do not invent dates or percentages.

## 8. Execution process for Codex/Claude

1. Read the roadmap and `git status`, confirm the actual branch, HEAD and upstream, and search for existing implementations and PRs.
2. Select the highest-priority unblocked item. Create or link an issue with ID, scope, evidence, dependencies and criteria. Keep PRs small and atomic. Parallelise only independent work without conflicts.
3. Reproduce the defect, add a test, implement and validate lint, tests, builds and security. Preserve coverage, fix observed errors and add regressions.
4. Review diffs and CI, CodeRabbit and reviewer comments. Resolve valid findings, explain false positives and rerun checks. Do not spend credits or subscribe.
5. Merge only with successful checks and satisfied item criteria. Missing hardware means BLOCKED or pending validation. Documentation may proceed independently.
6. Record actual progress, status, issue/PR, merge SHA, commands, results, limitations, applicable hardware evidence, risks and next tasks. Estimated percentages cannot close phases.
7. Do not modify upstream without authorisation, delete other contributors’ code or branches, or publish VINs or identifiable captures. Preserve licences and data sources.

### Definition of Done

- [ ] Specific criteria met, regression tests added and results attached.
- [ ] Required CI passed on the PR SHA and post-merge status verified. No new panics or suppressed errors.
- [ ] Independent review, critical/high findings resolved, documentation, localisation, compatibility and licences updated as applicable.
- [ ] Physical tests where required. Explicit blockers and unverified capabilities.
- [ ] Roadmap and issue linked to the commit/PR. All support claims backed by evidence.

## 9. Execution history

See [delivery records](progress/) and [engineering lessons](lessons-learned/). Previous milestones remain in the archive.

- [9. Initial state and limitations](roadmap-history.en.md#9-initial-state-and-limitations)
- [Consolidated status — 29 November 2026](roadmap-history.en.md#consolidated-status--29-november-2026)
- [Verified progress — 26 November 2026](roadmap-history.en.md#verified-progress--26-november-2026)
- [Sequential integration — 26 November 2026](roadmap-history.en.md#sequential-integration--26-november-2026)
- [F22 — Native Slint migration governance proposal](roadmap-history.en.md#f22--native-slint-migration-governance-proposal)
- [F22.03 extraction and synchronisation](roadmap-history.en.md#f2203-extraction-and-synchronization)
