# F23.01/02/03/05/06: one-action vehicle identification

[Português (Portugal)](2026-12-04-slint-vehicle-scan.pt-PT.md)

State: IN_PROGRESS (partial). Issue: #161. Stacked on #167.

| Level | State |
| --- | --- |
| Implementation | `VehicleScan` runs one probe, VIN read, readiness read and each supported standard live value |
| Integration | "Identify vehicle" on the Slint "Vehicle and ECUs" page; rows depend on what the vehicle reports |
| Simulated validation | Simulated worker: complete scan, deadline and user cancellation |
| Physical validation | None. BLOCKED on #28 |

- Confirmed trouble codes (Mode 03) are read last, and only when readiness reported at least one (F23.03).
- An opt-in option, off by default, starts the identification as soon as a connection completes, so one Connect action reaches the vehicle report (F23.01).
- The scan only calls existing session reads. It sends no OEM request and does not retry.
- The built-in registry, or an imported profile folder, names a profile per ECU. Without one VIN the page says why no profile is selected and keeps generic OBD values (F23.05). The software version is not read from a connected vehicle, so version-specific profiles stay unselected.
- A deadline of 90 seconds cancels the session. Evidence read before an interruption stays visible with its age.
- Only classic CAN vehicles get reads after the probe, as in the existing session.

## F23.07 capability memory (opt-in)

- `capability_cache` remembers, per VIN hash, protocol and ECU, the Mode 01 PIDs 01-20 reported in the probe. The VIN is never stored.
- Off by default. Each completed identification compares with the memory and shows new, unchanged or changed per ECU; every session still probes.
- An invalid file is reported and left unchanged. Writes use a unique temporary file and a rename. "Forget remembered capabilities" empties the memory.
- Observations older than 180 days are reported as expired and replaced. The file format is versioned; another version is rejected and left unchanged.
- Each entry records the hash of the OEM profile registry in use. A different registry replaces the entry and says so.

## 22/12/2026 — F23.06 / F22.06 · IN_PROGRESS

[PR #168](https://github.com/croquete1/obdium/pull/168) · [#26](https://github.com/croquete1/obdium/issues/26#issuecomment-7966449221). The workbench formatter covers live values, custom PIDs, trends, chart range and ticks. Bilingual checks distinguish -2,50 from -2.50 and preserve N.m, CAN ID and raw bytes. Windows passed 89 Slint tests, Clippy, rustfmt, debug build and native smoke. Offline Linux passed 94 Python tests. No hardware, independent review or full visual acceptance.

[F22.06 update](https://github.com/croquete1/obdium/issues/26#issuecomment-7967694057) on 22/12/2026 · The workbench shares complete phrases for identification and VIN age, distinguishes one port search result from other counts and shows preferences and recording filters in PT-PT and English. The picker includes JSON Lines. Windows passed 89 Slint tests, Clippy, rustfmt and bilingual smoke. Linux passed 94 Python tests. Smoke did not open native dialogs. CI and review pending.

## 22/12/2026 — F23.07 · IN_PROGRESS

[PR #168](https://github.com/croquete1/obdium/pull/168) · [#161](https://github.com/croquete1/obdium/issues/161#issuecomment-7968108425). Clearing stored capabilities now tracks language changes without repeating messages in ECU rows. The failure warning distinguishes unconfirmed removal. The temporary file collision regression failed before the fix and passed afterwards. Windows passed 582 core, 89 Slint tests, Clippy, rustfmt and bilingual smoke. Offline Linux passed 94 Python tests. Candidate CI and independent review pending. No hardware.

## F22.06 · Slint demo · IN_PROGRESS

[PR #168](https://github.com/croquete1/obdium/pull/168) · [#26](https://github.com/croquete1/obdium/issues/26#issuecomment-7969337190). The demo receives sample state and sequence separately. Changing language updates the simulation indicator, RPM and per-ECU replies without another read. Preview uses the same rows as live presentation. The bilingual test distinguishes zero from missing response and checks that sample identity clears when unavailable. Windows passed 582 core, 89 Slint tests, Clippy, rustfmt and bilingual smoke. Offline Linux passed 94 Python tests. New SHA CI, native accessibility and independent review pending. No hardware.

## F22.06 · Imported preferences · IN_PROGRESS

[PR #168](https://github.com/croquete1/obdium/pull/168) · [#26](https://github.com/croquete1/obdium/issues/26#issuecomment-7969533807). The fixed English summary now uses the Slint catalogue. PT-PT/EN switching preserves units and distinguishes the legacy application's automatic connection request from disabled native connection. The model excludes the serial port. The native test checks language switching and stale data removal. Windows passed 89 Slint tests, rustfmt, Clippy and smoke. Offline Linux passed 94 Python tests. No hardware. Remote CI and review pending.

## F22.06 · Protocols · IN_PROGRESS

[PR #168](https://github.com/croquete1/obdium/pull/168) · [#26](https://github.com/croquete1/obdium/issues/26#issuecomment-7970637242). The capabilities summary retained the CAN identifier in English. The native PT-PT test failed before the fix and passed with the same Slint catalogue for selection and capabilities. Coverage includes automatic mode, all nine protocols in both languages, port speed independent of network speed and clearing selection. Windows passed 89 Slint tests, rustfmt, Clippy and smoke. Offline Linux passed 94 Python tests. No hardware. Remote CI and review pending.

## F22.06 · Selectors and units · IN_PROGRESS

[PR #168](https://github.com/croquete1/obdium/pull/168) · [#26](https://github.com/croquete1/obdium/issues/26#issuecomment-7971062086). Presentation used internal unit names directly. The native test failed before the fix and passed with the Slint catalogue. Tests check all 26 unit selector positions and four CAN options in PT-PT and English. Custom results, measurements and charts share a presentation function. Raw content and configuration stay unchanged. Windows passed 89 Slint tests, rustfmt, Clippy and smoke. Offline Linux passed 94 Python tests. No hardware. Remote CI and review pending.

## F22.06 · DTC count and response age · IN_PROGRESS

[PR #168](https://github.com/croquete1/obdium/pull/168) · [#26](https://github.com/croquete1/obdium/issues/26#issuecomment-7971529953). The PT-PT test reproduced “+1 adicionais”. Counts stay numeric until presentation. The native test passed in both languages with synthetic replies containing four, five and six pending codes. DTCs, capabilities, readiness, measurements and custom PIDs share a Slint elapsed-time function. Windows passed 89 Slint tests, rustfmt, Clippy and smoke. Offline Linux passed 94 Python tests. No hardware. Remote CI and review pending.

## F22.06 · JSON Lines recordings · IN_PROGRESS

[PR #168](https://github.com/croquete1/obdium/pull/168) · [#26](https://github.com/croquete1/obdium/issues/26#issuecomment-7972186462). OEM analysis accepted only JSON arrays after validating the JSON Lines summary. The offline read test failed before the fix and passed with the shared reader. Limits remain 16 MiB and 100 000 entries. A truncated final line after valid entries allows only a partial summary with a PT-PT/EN warning. Analysis rejects partial data and import rejects complete invalid lines. No user file changes or vehicle commands. Windows passed 90 Slint tests, Clippy, rustfmt and bilingual smoke. Offline Linux passed 94 Python tests. No hardware. Remote CI and review pending.

## F22.06 · Recording identity · IN_PROGRESS

[PR #168](https://github.com/croquete1/obdium/pull/168) · [#26](https://github.com/croquete1/obdium/issues/26#issuecomment-7972860213). Replacing the file after import changed the analysed data without changing the summary. The regression failed before the fix and passed with a single read. The app keeps complete entries in memory until closing the recording, replacing the import or exiting. Input limits remain 16 MiB and 100 000 records. Closing clears the summary and offline result without deleting the file or unloading identification profiles. Windows passed 91 Slint tests, rustfmt, Clippy and smoke. Offline Linux passed 94 Python tests. No hardware. Remote CI and review pending.

## F23.07 and F23.06 · Time validity · IN_PROGRESS

[PR #168](https://github.com/croquete1/obdium/pull/168) · [#161](https://github.com/croquete1/obdium/issues/161#issuecomment-7973517749). Saturating subtraction treated future observations as recent. The regression failed before the fix and passed with time validation before any update. Because retention ordering is global, any future entry blocks batch comparison and saving until the clock reaches the stored date. Diagnosis continues. Slint explains missing unique VIN, scan data or valid time in PT-PT/EN. Windows passed 583 core, 91 Slint tests, Clippy, rustfmt and bilingual smoke. Offline Linux passed 94 Python tests. No hardware. Remote CI and review pending.

## F23.01, F23.03 and F23.06 · Session, deadline and partial responses · IN_PROGRESS

[PR #168](https://github.com/croquete1/obdium/pull/168) · [#161](https://github.com/croquete1/obdium/issues/161#issuecomment-7974142070). The deadline was checked only with outstanding requests. Completion at the limit could start another read and old identification could cancel another session. Both regressions failed before the fix. Identification validates instance and generation before acting and discards late completion while retaining earlier evidence. A two-ECU simulation keeps missing VIN, readiness and DTC responses alongside valid replies. The UI distinguishes partial results from unsupported PID 01. Windows passed 587 core, 91 Slint tests, Clippy, rustfmt and bilingual smoke. Offline Linux passed 94 Python tests. No hardware or write commands. Remote CI and review pending.

## F23.04/05/06/08 · OEM coverage per ECU · IN_PROGRESS

[PR #168](https://github.com/croquete1/obdium/pull/168) · [#161](https://github.com/croquete1/obdium/issues/161#issuecomment-7974776528). A regression with two profiles sharing a request address but distinct CAN replies reproduced false ambiguity. Response matching excludes only known different response addresses. Overlap and missing required versions still block selection. A two-ECU simulation checks one match, one missing version and the exact standard OBD request sequence. The PT-PT/EN panel summarises detected ECUs, unique matches and generic OBD ECUs. Reconnecting clears old results. No new manufacturer definitions, OEM requests or hardware. Windows passed 589 core, 91 Slint tests, Clippy, rustfmt and bilingual smoke. Offline Linux passed 94 Python tests. Remote CI and review pending.

## F23.04/06/08 · Software evidence and offline panel · IN_PROGRESS

[PR #168](https://github.com/croquete1/obdium/pull/168) · [#161](https://github.com/croquete1/obdium/issues/161#issuecomment-7975227659). An invalid version reply could be ignored alongside a valid version. Two regressions failed before the fix. Analysis retains at most one version per ECU and distinguishes invalid data, conflicting versions and negative replies including 0x78 without retries. Only the affected ECU loses its profile. The PT-PT/EN panel computes coverage before limiting rows and clears data when the recording closes. Simulations cover two ECUs, reversed order, duplicate versions, universal profiles and negative replies. Windows passed 591 core, 91 Slint tests, Clippy, rustfmt and bilingual smoke. Offline Linux passed 94 Python tests. No hardware, new profiles or vehicle requests. Remote CI and review pending.
