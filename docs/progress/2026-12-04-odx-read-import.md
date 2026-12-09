# Restricted ODX/PDX read importer (F23.04, #161)

Status: IN_PROGRESS. Offline only; no ODX data is distributed.

- `backend/core/src/odx_import.rs` reads ODX-D documents, directly or from a PDX archive held in memory.
- It imports constant ReadDataByIdentifier services with fixed-length integer fields and identical or linear scaling, reusing `ReadProfile`.
- Other read services are listed with the reason for rejection. Write services are never imported.
- Document types, unknown entities, duplicate IDs, excessive depth and false archive sizes are rejected.

Not supported: inherited services, references to other documents, structures, text tables, floating point, session or security preconditions, and communication parameters. The ECU address must come from another verified source.

`quick-xml` 0.42.0 (MIT) and `flate2` 1.1.11 (MIT OR Apache-2.0) were already pinned transitively in the desktop lockfile; they are now direct dependencies of both manifests. Fixtures are synthetic. Acceptance still needs legally obtained ODX files. Roll back by reverting this branch.

## Follow-up — positive header and PDX consistency

Require complete nonoverlapping coverage of 62/DID from matching constants or explicit request byte references, with byte-aligned header positions. ODXTools matchingrequestparameter.py blob 1b63fa4b975dab12eacea0be60faf7a08d5d61fc confirms REQUEST-BYTE-POS and BYTE-LENGTH semantics; no upstream code copied. Reject unsupported reserved/value header overlap. PDX is intentionally a narrow single-disk subset: consistent EOCD/central/local records, bounded checked offsets, matching names/CRC/flags/sizes, no duplicate names or overlapping local spans, no encryption/data descriptor/ZIP64 or unsupported flags. Stored sizes checked before copying, bounded deflate and CRC retained. Two synthetic regression functions added; not a general ZIP validator or verified OEM compatibility. Real legally obtained ODX fixtures remain required; no local RED/GREEN or hardware evidence. No additional dependencies.
