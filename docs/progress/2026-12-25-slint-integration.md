# F22 — Slint integration and open acceptance criteria

[Português (Portugal)](2026-12-25-slint-integration.pt-PT.md) · [#29](https://github.com/croquete1/obdium/issues/29) · [ADR-001](../decisions/ADR-001-slint-migration.md)

**IN_PROGRESS** at [b9f23707](https://github.com/croquete1/obdium/commit/b9f2370795418e09a8bbf7e97ef43bab6fed21cd). Of the 51 PRs in the December 24 queue, 25 merged directly into `main`, 24 via the integration branch and the changes from [#186](https://github.com/croquete1/obdium/pull/186) landed through [#286](https://github.com/croquete1/obdium/pull/286). All six files match. The original closed without a direct merge. Reconciliation PRs do not increase the count.

**BLOCKED** · [#127](https://github.com/croquete1/obdium/pull/127) closed without merging. Replacement [#287](https://github.com/croquete1/obdium/pull/287) retains the fixes, but two threads on the original await reviewer resolution. Recheck the base and CI before merging.

## Direct merges

[#106](https://github.com/croquete1/obdium/pull/106), [#109](https://github.com/croquete1/obdium/pull/109), [#111](https://github.com/croquete1/obdium/pull/111), [#112](https://github.com/croquete1/obdium/pull/112), [#113](https://github.com/croquete1/obdium/pull/113), [#114](https://github.com/croquete1/obdium/pull/114), [#115](https://github.com/croquete1/obdium/pull/115), [#116](https://github.com/croquete1/obdium/pull/116), [#117](https://github.com/croquete1/obdium/pull/117), [#120](https://github.com/croquete1/obdium/pull/120), [#128](https://github.com/croquete1/obdium/pull/128), [#131](https://github.com/croquete1/obdium/pull/131), [#122](https://github.com/croquete1/obdium/pull/122), [#156](https://github.com/croquete1/obdium/pull/156), [#160](https://github.com/croquete1/obdium/pull/160), [#167](https://github.com/croquete1/obdium/pull/167), [#168](https://github.com/croquete1/obdium/pull/168), [#257](https://github.com/croquete1/obdium/pull/257), [#258](https://github.com/croquete1/obdium/pull/258), [#259](https://github.com/croquete1/obdium/pull/259), [#262](https://github.com/croquete1/obdium/pull/262), [#263](https://github.com/croquete1/obdium/pull/263), [#264](https://github.com/croquete1/obdium/pull/264), [#269](https://github.com/croquete1/obdium/pull/269), [#277](https://github.com/croquete1/obdium/pull/277).

## Reconciliation on main

| PR | Commit | Queue PRs | Scope |
| --- | --- | --- | --- |
| [#285](https://github.com/croquete1/obdium/pull/285) | [2b0a89f2](https://github.com/croquete1/obdium/commit/2b0a89f2030525c4f3e3255ae2591166548d23ea) | — | Partial results and PT-PT source labels |
| [#286](https://github.com/croquete1/obdium/pull/286) | [604fb986](https://github.com/croquete1/obdium/commit/604fb9862cc0abd73c7c5b565f644f4126fb985c) | [#186](https://github.com/croquete1/obdium/pull/186) | Manual publication workflow, no release run |
| [#288](https://github.com/croquete1/obdium/pull/288) | [5e6c806a](https://github.com/croquete1/obdium/commit/5e6c806a0358d8964f9ee50f25560d7e55cad368) | [#86](https://github.com/croquete1/obdium/pull/86), [#118](https://github.com/croquete1/obdium/pull/118), [#119](https://github.com/croquete1/obdium/pull/119), [#121](https://github.com/croquete1/obdium/pull/121) | Local VIN and adapter error history |
| [#289](https://github.com/croquete1/obdium/pull/289) | [b137e0ce](https://github.com/croquete1/obdium/commit/b137e0ce3560bb6d5eb193db55942bd01ff1083c) | [#104](https://github.com/croquete1/obdium/pull/104), [#124](https://github.com/croquete1/obdium/pull/124) | Per-ECU scaling of historical data |
| [#290](https://github.com/croquete1/obdium/pull/290) | [c32ef0aa](https://github.com/croquete1/obdium/commit/c32ef0aa469d37b73f62417f0006b097842f12c8) | [#48](https://github.com/croquete1/obdium/pull/48) | Restricted Tauri exports |
| [#291](https://github.com/croquete1/obdium/pull/291) | [ed470765](https://github.com/croquete1/obdium/commit/ed47076541e339e5f15580d22dc8a47e005f5aa8) | [#70](https://github.com/croquete1/obdium/pull/70), [#8](https://github.com/croquete1/obdium/pull/8) | Final command checks and DTC lifecycle |
| [#292](https://github.com/croquete1/obdium/pull/292) | [d7296135](https://github.com/croquete1/obdium/commit/d7296135cc7d3a02c268ee72910daff90fa67768) | [#13](https://github.com/croquete1/obdium/pull/13) | Passive DBC decoding without external catalogs |
| [#293](https://github.com/croquete1/obdium/pull/293) | [e0bb2d43](https://github.com/croquete1/obdium/commit/e0bb2d433415b301950b5f48fee93e893017be63) | [#133](https://github.com/croquete1/obdium/pull/133), [#154](https://github.com/croquete1/obdium/pull/154), [#141](https://github.com/croquete1/obdium/pull/141), [#143](https://github.com/croquete1/obdium/pull/143), [#146](https://github.com/croquete1/obdium/pull/146), [#147](https://github.com/croquete1/obdium/pull/147), [#150](https://github.com/croquete1/obdium/pull/150), [#151](https://github.com/croquete1/obdium/pull/151), [#255](https://github.com/croquete1/obdium/pull/255), [#123](https://github.com/croquete1/obdium/pull/123), [#125](https://github.com/croquete1/obdium/pull/125) | Replay and package history, CVNs and deadlines |
| [#294](https://github.com/croquete1/obdium/pull/294) | [adc48c6c](https://github.com/croquete1/obdium/commit/adc48c6cf683852781cc4b56abc923339528f61b) | [#213](https://github.com/croquete1/obdium/pull/213) | Tauri dependencies and permissions |
| [#295](https://github.com/croquete1/obdium/pull/295) | [fdd320b0](https://github.com/croquete1/obdium/commit/fdd320b096c2f50652f299b498f6d66ff167cfe5) | [#194](https://github.com/croquete1/obdium/pull/194) | Three-lockfile audit |
| [#296](https://github.com/croquete1/obdium/pull/296) | [5ef63542](https://github.com/croquete1/obdium/commit/5ef63542bb5caecded0967c98aeafba0f9769169) | [#165](https://github.com/croquete1/obdium/pull/165) | Test-only DoIP |
| [#297](https://github.com/croquete1/obdium/pull/297) | [b9f23707](https://github.com/croquete1/obdium/commit/b9f2370795418e09a8bbf7e97ef43bab6fed21cd) | — | Mode 02 bytes and selection by Mode 01 code |

## Verification and limits

Each PR links to its CI runs. [#297](https://github.com/croquete1/obdium/pull/297) combined [#283](https://github.com/croquete1/obdium/pull/283) and [#284](https://github.com/croquete1/obdium/pull/284). On Windows, 814 core tests, 113 Slint tests, 80 Slint Python tests and the PT-PT and English window smoke passed. Manual selection only accepts measurements available in the session. Typing a code sends no requests.

Tauri remains operational. Cutover still requires nine-protocol coverage, read-only terminal parity, live scale verification, data preservation across upgrades and rollback, comparable performance measurements, accessibility evaluation and independent Windows and Linux acceptance. Integration does not authorize sensitive operations. Physical validation comes last and requires an authorized human.

## Subsequent changes on main

- [#299](https://github.com/croquete1/obdium/pull/299) · [561e1d97](https://github.com/croquete1/obdium/commit/561e1d973bfb8bce2effd68e2ffcc2c723169e1d) · Per-ECU Mode 01 bytes in manual readings.
- [#300](https://github.com/croquete1/obdium/pull/300) · [970d5a26](https://github.com/croquete1/obdium/commit/970d5a264ab750af478f507facffab3c29da77fa) · Demo states in both languages.
- [#301](https://github.com/croquete1/obdium/pull/301) · [d0db64c9](https://github.com/croquete1/obdium/commit/d0db64c91f778608a230cb23d2dd917c85fa001b) · Quarter RPM precision in chart summaries.
- [#304](https://github.com/croquete1/obdium/pull/304) · [40120b2a](https://github.com/croquete1/obdium/commit/40120b2aa871e4ac107aeb3bb633b2c6099a1ae0) · Load and throttle position in Mode 02 recordings.
- [#305](https://github.com/croquete1/obdium/pull/305) · [5767a105](https://github.com/croquete1/obdium/commit/5767a1050a09409e89715850069f67761e251ae2) · Recorded Mode 06 sequence validation in the core before Slint integration.
- [#306](https://github.com/croquete1/obdium/pull/306) · [4f52c87b](https://github.com/croquete1/obdium/commit/4f52c87b9a179c49b87237612c88027d1ea86dfc) · Mode 01 bytes in the identification report.
- [#307](https://github.com/croquete1/obdium/pull/307) · [f077f5a7](https://github.com/croquete1/obdium/commit/f077f5a7a06610f2ec998840bb84beac79a0ab49) · Codes in the live measurement selector.
- [#308](https://github.com/croquete1/obdium/pull/308) · [c7b7e05c](https://github.com/croquete1/obdium/commit/c7b7e05cb370b39200f5441378222455dda6eeee) · Replay codes and response identity independent of the next selection.

The #307 candidate passed 819 core tests locally. The #308 candidate passed 116 Slint Rust tests, 80 Python tests and the window smoke. Response 010C retained its code after selecting 010D and changing languages.

## Mode 06 in complete recordings

On the recordings page, import a complete CAN recording. The query runs offline and leaves Mode 01 replay positions unchanged. The index lists up to 32 requests with their original entry numbers. You can inspect later entries by number.

Synthetic example from the core test in #305. For the contiguous sequence below, enter **2** as the first entry and **21** as the hexadecimal MID. Select **Inspect recorded monitor**.

Save these four lines as `monitor.jsonl` and import it as a recording.

```jsonl
{"request":"ATI","request_type":"ATCommand","response":"ELM"}
{"request":"0600","request_type":"Arbitrary","response":"0600\r7E8 06 46 00 00 00 00 01\r7E9 06 46 00 00 00 00 01\r>"}
{"request":"0620","request_type":"Arbitrary","response":"0620\r\n7E8 06 46 20 80 00 00 00\r7E9 06 46 20 80 00 00 00\r>"}
{"request":"0621","request_type":"Arbitrary","response":"0621\r7E8 10 0A 46 21 80 24 00 64\r7E8 21 00 00 00 C8\r>"}
```

1. Entry 2 · `0600` — start of discovery
2. Entry 3 · `0620` — next support page
3. Entry 4 · `0621` — test request

In the fixture, ECU `7E8` returns `TID 80`, `UASID 24` and hexadecimal words `0064 / 0000 / 00C8`. The count is 100 with minimum 0 and maximum 200. ECU `7E9` advertised support and returned no result. This differs from a zero count and from adapter `NO DATA`.

The view retains the original words. The core converts UASIDs `0A`, `0C`, `10`, `16`, `24` and `90`. The view flags unknown scales and inverted limits. The 32-row result limit preserves complete ECU groups. Values alone do not establish monitor pass or failure.

All four main workflows passed after each merge ([#310](https://github.com/croquete1/obdium/pull/310#issuecomment-8056437606), [#314](https://github.com/croquete1/obdium/pull/314#issuecomment-8057159446), [#315](https://github.com/croquete1/obdium/pull/315#issuecomment-8057522243)). On #315, 123 Slint Rust tests, 80 Python tests and the bilingual window smoke passed. Physical reads and human accessibility testing remain pending.

## DTCs and readiness by ECU

Save these five lines as `diagnostico.jsonl` and import the file on the recordings page. The data is synthetic. No adapter is needed.

```jsonl
{"request":"03","request_type":"ServiceQuery","response":"03\r7E8 04 43 01 01 33\r7E9 02 43 00\r>"}
{"request":"07","request_type":"ServiceQuery","response":"7E8 03 7F 07 22"}
{"request":"0A","request_type":"ServiceQuery","response":"7E8 04 4A 01 03 00"}
{"request":"0101","request_type":"PIDCommand","response":"0101\r7E8 06 41 01 82 01 01 00\r7E9 06 41 01 00 11 00 00\r>"}
{"request":"0101","request_type":"PIDCommand","response":"NO DATA"}
```

Select each DTC category and read its next response. For confirmed codes (`03`), ECU `7E8` reports `P0133` and `7E9` reports zero codes. For pending codes (`07`), the negative response `NRC 0x22` does not establish a zero count. For permanent codes (`0A`), `7E8` reports `P0300`.

Read readiness twice. Entry 4 shows both ECUs. ECU `7E8` reports MIL on and two DTCs in bytes `41 01 82 01 01 00`. Entry 5 shows `NO DATA` and clears the previous rows. Each request advances independently. These entries are separate observations and cannot identify missing ECUs.

Windows and Linux checks on `main` after merging recorded DTCs, live readiness and recorded readiness, respectively. Human accessibility review and physical validation remain pending.

[#317 · 12ab252d · 6/6](https://github.com/croquete1/obdium/pull/317#issuecomment-8058321425) · [#318 · f2a4bdf3 · 4/4](https://github.com/croquete1/obdium/pull/318#issuecomment-8058655634) · [#319 · ce590895 · 6/6](https://github.com/croquete1/obdium/pull/319#issuecomment-8059136202)

## Select by code without an adapter

**IN_PROGRESS** · F22.05–06 and F11.04

1. Append the line below to `diagnostico.jsonl` and import the file again.
2. Enter `010C` in the Mode 01 field. The selection changes to “Engine speed”. Entry 6 should show `1726 RPM` from ECU `7E8` only after you press “Read next recorded response”.
3. Enter `0a` in the DTC field and press “Read next recorded DTC response”. Entry 3 shows `P0300`. Use `03` for confirmed codes and `07` for pending codes.
4. Enter `03 04` or `04`. The selection clears and the read button becomes unavailable. Close the recording and verify that the fields clear.

```jsonl
{"request":"010C","request_type":"PIDCommand","response":"7E8 04 41 0C 1A F8"}
```

Replay displays measurements for `0104`, `0105`, `010C`, `010D`, `010F` and `0111`. For intake manifold absolute pressure (`010B`) and mass air flow (`0110`), replay shows the raw bytes and the source when available. “Unverified ECU scale” means a measurement cannot be displayed. Negative responses retain their NRC.

Live reads depend on session capabilities. The selectors cannot run arbitrary commands. Terminal parity remains partial.

In the demo, invalid RPM values appear as “Invalid measurement” without a sample identifier. Zero remains valid.

Checks on `main` after merging the RPM fix, recorded PID selection and DTC service selection, respectively.

[#321 · fec052f6 · 6/6](https://github.com/croquete1/obdium/pull/321#issuecomment-8068458932) · [#322 · bb9e0dce · 4/4](https://github.com/croquete1/obdium/pull/322#issuecomment-8068643926) · [#323 · 86ce577b · 6/6](https://github.com/croquete1/obdium/pull/323#issuecomment-8069008965)

## Mode 02 freeze frames

Import these five synthetic lines as a separate JSONL file.

```jsonl
{"request":"020200","request_type":"Arbitrary","response":"020200\r7E8 05 42 02 00 03 00\r>"}
{"request":"020C0A","request_type":"Arbitrary","response":"020C0A\rSEARCHING...\rNO DATA\r>"}
{"request":"020200","request_type":"Arbitrary","response":""}
{"request":"020200","request_type":"Arbitrary","response":"020201\rNO DATA>"}
{"request":"020200","request_type":"Arbitrary","response":"7E8 05 42 02 00 00 00"}
```

Entry 1 shows `P0300` from ECU `7E8`. Entry 2 reports `NO DATA` for frame `0A`. Entry 3 has an empty response. In entry 4 the echo identifies another frame, so the reply remains unverified. Only entry 5 contains a valid response with no associated code. Each entry represents a separate transaction.

If the adapter reports a fault, Slint identifies the entry and frame, displays the fault and discards partial data. For example, a response ending in `BUFFER FULL>` cannot confirm a measurement. A reset indicated by `LV RESET` takes precedence over a full buffer warning.

Checks on `main` after the changes to MAP and MAF bytes, Mode 01 echoes and ASCII separators, respectively.

[#325 · 2b2fceeb · 4/4](https://github.com/croquete1/obdium/pull/325#issuecomment-8071130233) · [#327 · cf045bca · 6/6](https://github.com/croquete1/obdium/pull/327#issuecomment-8071373127) · [#326 · dac1f22d · 6/6](https://github.com/croquete1/obdium/pull/326#issuecomment-8071565126)

## F03.05 and F22.05–06 · IN_PROGRESS

The selector distinguishes KWP initialisation and spells out CAN rates. The selection summary names the requested protocol. A separate PID 00 row displays the protocol associated with the support reply. The bilingual window smoke checks automatic and nine manual choices, nine synthetic automatic probes, mismatched CAN widths and absent data. These fixtures do not measure bus speed or establish physical compatibility. Legacy live reads remain restricted.

Verified main pushes (six workflows each)

- [#329 · e1ee1d42](https://github.com/croquete1/obdium/pull/329#issuecomment-8072136742)
- [#330 · ce170e6f](https://github.com/croquete1/obdium/pull/330#issuecomment-8072423033)
- [#331 · 297a054e](https://github.com/croquete1/obdium/pull/331#issuecomment-8072641114)

## F03.03 and F22.05 · IN_PROGRESS

[Session errors](https://github.com/croquete1/obdium/pull/338) distinguish absence, malformed replies and timeouts. [Link loss](https://github.com/croquete1/obdium/pull/340) shows reconnection guidance only after session closure. Following [serial write timeouts](https://github.com/croquete1/obdium/pull/341), Slint preserves uncertain delivery during and after cleanup. The bilingual window and simulated session tests check the message and absence of retries. Physical validation remains pending.

## F22.05–06 · Custom units and command state · IN_PROGRESS

[PR #349](https://github.com/croquete1/obdium/pull/349) added g/s, degrees and count after the original 26 choices. All 29 round-trip through the custom PID constructor. Display symbols leave stored identifiers unchanged. [All four push workflows passed](https://github.com/croquete1/obdium/pull/349#issuecomment-8075973931).

The simulated session distinguishes a reply still pending (#347), an attempted read without a pending command (#350) and a serial configuration timeout (#342). The window retains each cause during and after cleanup in both languages. These checks do not establish hardware compatibility.
