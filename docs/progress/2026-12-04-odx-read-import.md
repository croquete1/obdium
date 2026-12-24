# Restricted ODX/PDX read importer (F23.04, #161)

[Português (Portugal)](2026-12-04-odx-read-import.pt-PT.md)

Status: IN_PROGRESS. Offline only; no ODX data is distributed.

- `backend/core/src/odx_import.rs` reads ODX-D documents, directly or from a PDX archive held in memory.
- It imports constant ReadDataByIdentifier services with fixed-length integer fields and identical or linear scaling, reusing `ReadProfile`.
- Other read services are listed with the reason for rejection. Write services are never imported.
- Document types, unknown entities, duplicate IDs, excessive depth and false archive sizes are rejected.

Not supported: inherited services, references to other documents, structures, text tables, floating point, session or security preconditions, and communication parameters. The ECU address must come from another verified source.

`quick-xml` 0.42.0 (MIT) and `flate2` 1.1.11 (MIT OR Apache-2.0) were already pinned transitively in the desktop lockfile; they are now direct dependencies of both manifests. Fixtures are synthetic. Acceptance still needs legally obtained ODX files. Roll back by reverting this branch.

## Follow-up — positive header and PDX consistency

Require complete nonoverlapping coverage of 62/DID from matching constants or explicit request byte references, with byte-aligned header positions. ODXTools matchingrequestparameter.py blob 1b63fa4b975dab12eacea0be60faf7a08d5d61fc confirms REQUEST-BYTE-POS and BYTE-LENGTH semantics; no upstream code copied. Reject unsupported reserved/value header overlap. PDX is intentionally a narrow single-disk subset: consistent EOCD/central/local records, bounded checked offsets, matching names/CRC/flags/sizes, no duplicate names or overlapping local spans, no encryption/data descriptor/ZIP64 or unsupported flags. Stored sizes checked before copying, bounded deflate and CRC retained. Two synthetic regression functions added; not a general ZIP validator or verified OEM compatibility. Real legally obtained ODX fixtures remain required; no local RED/GREEN or hardware evidence. No additional dependencies.

## Parser hardening — 2026-12-19

- Reproduced a byte-order defect: XML boolean `0` was treated as big-endian and decoded the synthetic value as `2213` instead of `20`. The parser now defaults an omitted flag to `true`, accepts the XML Schema boolean forms `true`, `false`, `1`, and `0` (including surrounding XML whitespace), and rejects malformed forms. Multi-byte little-endian request constants remain unsupported and fail closed.
- XML parsing now resolves namespaces before reducing nodes to local names. It rejects namespaced ODX elements, foreign namespaced attributes, repeated fields that this profile treats as singletons, and non-whitespace outside the root. `xsi:type` and schema-location metadata are explicitly handled; repeated ODX lists remain allowed.
- PDX entries are fully indexed and all local spans checked for overlap before any ODX payload is decompressed. A nested over-limit entry regression verifies structural rejection takes precedence over decompression.
- RED/GREEN: the targeted test failed on `0` before the fix; all 13 `odx_import` tests pass after it, including malformed XML, ambiguous fields, byte order and overlapping PDX spans.
- Local Windows validation on the synchronized `main` base `eb7cfed`: Rust format check passed; `cargo test --manifest-path backend/Cargo.toml --locked` passed (561 core, 41 application, 0 doc tests); Clippy with `-D warnings` passed; `scripts/check_house_rules.py` passed. The Python tests that do not require a Linux shell passed (78; 5 platform skips).
- The complete script suite is not a Windows pass: shell-dependent cases could not launch `/bin/bash` because this machine's WSL shim has no Linux distribution, and the real apt simulation needs `apt-get`. Exact-head Linux CI is required after publication.
- Acceptance remains blocked: no legally obtained ODX/PDX fixture was available for compatibility validation. The importer remains offline-only; no hardware or vehicle was used. Keep #166 draft and do not merge until the licensing and acceptance decision is resolved.

## List-member regression and dependency cleanup — 2026-12-19

- Cross-checking the parser against the PDX example in [#167](https://github.com/croquete1/obdium/pull/167) exposed a valid-list regression: `UNIT-REF` and `CODED-VALUE` were treated as singletons everywhere, so repeated members inside `UNIT-REFS` and `CODED-VALUES` were rejected. Singleton exceptions are now scoped to those exact parent/member pairs; repeats in unrelated wrappers still fail closed.
- Added `xml_accepts_repeated_members_only_inside_odx_list_containers`. RED reproduced the rejection before the fix; GREEN passed after it. The focused ODX module now has 14 passing tests.
- Removed the unused direct `time` dependency from both backend manifests and regenerated the backend, core and Slint-preview lockfiles. The application uses `std::time`/Tokio time APIs and has no `time::` crate references. This removes stale direct declarations and their unused transitive lockfile entries without changing runtime behavior.
- Local Windows checks: `cargo test --manifest-path backend/Cargo.toml --locked` passed (562 core, 41 application, 0 doc tests); `cargo test --manifest-path experiments/slint-preview/Cargo.toml --locked --offline` passed (28 tests); `cargo clippy --manifest-path backend/core/Cargo.toml --all-targets --locked -- -D warnings`, `cargo fmt --manifest-path backend/core/Cargo.toml -- --check`, and `git diff --check` passed.
- Main advanced from `eb7cfed` to `11c26ec` after the earlier validation. The synchronized source commit `bdc71c17700af5bc576d01454c7a8ef80f942b14` then passed 20/20 applicable hosted jobs on the exact SHA: [CI](https://github.com/croquete1/obdium/actions/runs/50433370616), [Slint preview](https://github.com/croquete1/obdium/actions/runs/50433370589), [headless core probe](https://github.com/croquete1/obdium/actions/runs/50433371015), [Linux package installation](https://github.com/croquete1/obdium/actions/runs/50433370588), [dependency refresh preview](https://github.com/croquete1/obdium/actions/runs/50433370572), [House Rules](https://github.com/croquete1/obdium/actions/runs/50433370609), [Rust format preflight](https://github.com/croquete1/obdium/actions/runs/50433370558), and [Main push evidence](https://github.com/croquete1/obdium/actions/runs/50433370547). Nine jobs from a later description-only `pull_request.edited` event were skipped by event filters; the code-synchronization runs above had zero failures.
- The MIT-licensed sample referenced by #167 contains a `0x22` service byte but no supported two-byte DID/known decoded value. It is useful for archive interoperability, not sufficient for positive ODX read-decoding acceptance; no OEM data was copied into this PR.
- Added an original MIT-licensed synthetic PDX fixture under `tests/fixtures/odx/`. The focused test opens the checked-in archive, verifies its ODX-D payload, imports DID `0x1234`, and decodes the expected positive response to `20.0 °C`. This validates the supported parser path without asserting OEM compatibility or using a vehicle.
- Owner authorization in the 2026-12-19 PR-maintenance request covers integration of this bounded offline importer after the final technical review and exact-head CI. F23.04 remains open: no OEM registry, OEM source/rights/hash record, real manufacturer file or hardware acceptance is claimed.

## Positive fixture and validation against current `main` — 2026-12-19

- The XML fixture became the single source for synthetic tests, avoiding duplicate definitions in code. A PDX test replaces the in-memory compressed archive test and exercises the versioned fixture through to the expected decoded value.
- After a regular merge of current `main`, `cargo test --manifest-path backend/Cargo.toml --locked` passed (562 core tests, 41 application tests and 0 doc tests). The 14 focused `odx_import` tests, Clippy with `-D warnings`, Rust format check, House Rules and `git diff --check origin/main...HEAD` also passed on Windows.
- No OEM data, ECU connection or real vehicle was involved. F23.04 remains open. The fixture establishes only the supported synthetic semantics and PDX archive reading.
