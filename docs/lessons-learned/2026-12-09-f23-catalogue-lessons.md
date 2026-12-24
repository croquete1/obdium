# F23 catalogue and identification lessons — 2026-12-09

[Português (Portugal)](2026-12-09-f23-catalogue-lessons.pt-PT.md)

Tracking: [#161](https://github.com/croquete1/obdium/issues/161), [#33](https://github.com/croquete1/obdium/issues/33). Dated learning record from PRs #163–#168 and #199, not a policy change. Each lesson was observed in this repository's CI or review, unless marked otherwise.

## Sources used and what each supports

| Source | Licence | Supports | Does not support |
| --- | --- | --- | --- |
| [OBDb](https://github.com/OBDb) signalsets and recorded replies | CC BY-SA 4.0 | Mode 22 definitions per model; exact response lengths from recorded replies | Software-version restrictions; physical validation in OBDium. OBDb asks for contact before a product launch |
| [NHTSA vPIC](https://vpic.nhtsa.dot.gov/) | US public domain | North American VIN patterns per model and year; VW, Audi and Porsche model codes at positions 7-8 | Most European-only models (Skoda, Seat, Cupra, Renault, Peugeot, Citroën) |
| [odxtools](https://github.com/mercedes-benz/odxtools) `somersault.pdx` | MIT | A real PDX/ODX file for parser tests | Any real ECU definition (the ECU is fictional) |
| [python-doipclient](https://github.com/jacobschaer/python-doipclient) | MIT | Independent cross-check of DoIP message layouts | The ISO 13400-2 text itself |

## Lessons

### F23-L01 — A second WMI region hides behind a simple prefix rule
- Observed: model-year inference accepted North American VINs only for prefixes 1–5. A registry test with a `7YA` Hyundai VIN failed in CI; prefixes `7F`–`70` are United States assignments.
- Prevention: keep one synthetic VIN per WMI region in registry tests, and require a valid check digit before reading position 10.

### F23-L02 — Moving the shared core can leave a module behind
- Observed: after main moved sources to `backend/core/src`, merging older branches registered the module in the new `lib.rs` while Git left the file in `backend/src` (DoIP, ODX). Git reported no conflict; compilation would have failed.
- Prevention: after merging a branch from before the move, list `backend/src/*.rs` and compare with `pub mod` entries in `backend/core/src/lib.rs`.

### F23-L03 — Three lockfiles resolve the same core
- Observed: `backend/Cargo.lock`, `backend/core/Cargo.lock` and `experiments/slint-preview/Cargo.lock` each pin core dependencies. A new dependency or a security update applied to one file left the others failing `--locked` or vulnerable (`serde_json` 1.0.154, #187/#199). Cargo also records optional crates named in weak features (`zlib-rs` through `flate2`).
- Prevention: update all three lockfiles together and check each dependency edge resolves to exactly one package entry.

### F23-L04 — Escapes written by scripts can become literal control bytes
- Observed: a test string meant as `\n\u{1b}` reached the source file as raw control characters; only the formatter diff showed it.
- Prevention: search changed files for control bytes (`grep -P '\x1b'`) before pushing generated edits.

### F23-L05 — An exclusive pattern must be compared in its real context
- Observed: European VIN rules first excluded every model because other models' patterns had unknown positions 7-8. Comparing the full pattern with the European `ZZZ` filler at positions 4-6 gave correct exclusivity.
- Prevention: test generated VIN rules for clashes between profiles with overlapping years before committing the registry.
