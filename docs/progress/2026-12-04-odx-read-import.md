# Restricted ODX/PDX read importer (F23.04, #161)

Status: IN_PROGRESS. Offline only; no ODX data is distributed.

- `backend/src/odx_import.rs` reads ODX-D documents, directly or from a PDX archive held in memory.
- It imports constant ReadDataByIdentifier services with fixed-length integer fields and identical or linear scaling, reusing `ReadProfile`.
- Other read services are listed with the reason for rejection. Write services are never imported.
- Document types, unknown entities, duplicate IDs, excessive depth and false archive sizes are rejected.

Not supported: inherited services, references to other documents, structures, text tables, floating point, session or security preconditions, and communication parameters. The ECU address must come from another verified source.

`quick-xml` 0.42.0 (MIT) and `flate2` 1.1.11 (MIT OR Apache-2.0) were already pinned transitively in the desktop lockfile; they are now direct dependencies of both manifests. Fixtures are synthetic. Acceptance still needs legally obtained ODX files. Roll back by reverting this branch.
