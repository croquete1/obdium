# F23.02/04/06/08: OEM profiles on recorded evidence in Slint

[Português (Portugal)](2026-12-04-slint-oem-profiles.pt-PT.md)

State: IN_PROGRESS (partial). Issue: #161. Stacked on #160; carries #152, #153, #163, #164 and #166 into `backend/core`.

| Level | State |
| --- | --- |
| Implementation | OBDb, ODX and PDX definitions behind one registry; selection per VIN, ECU response address and software version (DID F189) |
| Integration | Slint "Offline recordings" page: the user selects a folder with `registry.json` and its definition files |
| Simulated validation | Synthetic recordings, plus 16 values from ECU replies recorded by OBDb contributors (Ford, Volkswagen, Chevrolet) and one third-party PDX archive. Fixture sources and licences: `backend/core/tests/fixtures/README.md` |
| Physical validation | None. BLOCKED on #28 |

- The evaluator has no transport. No OEM request is sent to a vehicle, and live reads through these profiles do not exist.
- Missing or conflicting VIN evidence selects no profile. Missing software version is accepted only by a profile that explicitly declares `"*"` (all versions); conflicting software versions always produce incomplete evidence.
- A model year is taken from the VIN only for North American VINs.
- No OEM definitions are distributed. The built-in registry references 327 OBDb models of 33 makes (every OBDb repository whose model has vPIC patterns), including 29-bit CAN ECUs (Honda, Acura), 21 of them electric or hybrid, 32 of them with European VIN rules. The generator removes patterns that overlap between profiles in the same years, and the user supplies the files.
- Built-in VIN patterns come from NHTSA vPIC. North American VINs give the model year directly. For VW, Audi and Porsche, European rules use the model code at positions 7-8 and the model year at position 10, each declared per rule; the profile year range resolves the 30-year cycle. Other European VINs select no profile yet.
- OBDb does not restrict software versions, so those entries declare every version. Selection is not proof of compatibility.
- Known gaps: extended addressing (BMW), 29-bit commands with a non-default priority or tester, and makes without vPIC patterns (Renault, Dacia, Peugeot, Citroën).
- Only replies recorded with CAN headers and spaces are readable. Extended addressing is not.

## Robustness review — 2026-12-19

- **ODX/PDX parser:** reused the hardened parser from #166. XML boolean byte-order values are interpreted as `true`, `false`, `1` and `0`; malformed values, ambiguous XML fields/namespaces and overlapping PDX spans are rejected before decompression.
- **Profile folder:** canonicalizes the user-selected root, bounds the directory entry count as well as file count/bytes, rejects symlinks and opens regular files without following Unix symlinks or Windows reparse points. Unix opens are nonblocking so a replaced FIFO cannot stall import.
- **Software evidence:** an explicit `"*"` profile covers a missing version, but conflicting versions from one ECU are rejected before wildcard matching. Version-specific profiles still require one exact version.
- **Presentation:** the offline table now stops traversing after the row cap and only builds rows that fit; a truncation marker occupies the final available row.
- **Local validation:** `cargo test --manifest-path backend/Cargo.toml --locked` passed (562 core, 12 app); preview tests reported 89 passed; Clippy with `-D warnings` and Rustfmt passed for the core and preview; House Rules and 94 Python tests passed.
- **Platform limitation:** the Windows host lacks the privilege to create symlinks (Win32 error 1314), so the preview symlink fixture returned early despite the test harness reporting it as passed. Linux CI must execute the real symlink assertions; the Windows run validates the other cases.
- **Acceptance:** remains IN_PROGRESS and draft. The PR is stacked on #160, independent review and the parent chain remain outstanding, and physical validation remains blocked on #28. No transport or vehicle-write behavior is added.

## CI regression follow-up — 2026-12-19

- The Core probe failed on Linux and Windows at `real_pdx_archive_is_read_without_approximating_its_services`. The valid ODX 2.2 archive repeats `UNIT-REF` inside `UNIT-REFS` and `CODED-VALUE` inside `CODED-VALUES`; the duplicate-field guard had treated both list members as singletons.
- The guard now considers the parent element and exempts only those two list-member pairs. Duplicate singleton fields elsewhere remain rejected. The existing real-PDX integration test is the regression.
- Local checks after the fix: core tests passed (562 unit, 2 headless, 4 OEM integration); Slint preview tests passed (89); core and preview Clippy with `-D warnings` passed; Rustfmt and `git diff --check` passed. The core manifest no longer lists unused direct `time` and `once_cell` dependencies; its lockfile drops those and their unused transitive packages.
- The prior exact-head CI result on `c893959` remains red for Core probe on Linux and Windows. Fresh CI is required on the corrected commit. The Windows host still cannot create symlinks, so the real symlink assertion depends on Linux CI.
- **Acceptance:** still IN_PROGRESS and draft. This branch is stacked on #160; parent-chain integration and physical validation blocked on #28 remain outstanding. No transport or vehicle-write behavior is added.
