# F01 — Closure checklist and evidence

Audit snapshot: 2026-11-30. Main at `ddc48a2be885b5cae9cb7c5cbe94d4807df8444a`. This checklist supports the [canonical roadmap](ROADMAP.md); it does not waive any acceptance criterion or mark any item complete.

| ID | Observed evidence | Remaining acceptance |
|---|---|---|
| F01.01 | Upstream and baseline SHA documented in roadmap; GPL-3.0 LICENSE present | Verify remotes, full ancestry and synchronization procedure at exact revision. |
| F01.02 | CI uses Rust 1.100.0, locked resolution and Linux Tauri prerequisites | Reproduce local build; reconcile original failed runs; verify packaged installs and architecture-specific prerequisites. |
| F01.03 | [CI 46441823687](https://github.com/croquete1/obdium/actions/runs/46441823687), [format 46441823790](https://github.com/croquete1/obdium/actions/runs/46441823790), [House 46441823841](https://github.com/croquete1/obdium/actions/runs/46441823841) all passed on exact main | Native Intel and ARM macOS coverage, Fedora/Ubuntu installation, Markdown lint, hosted formatting-failure artifact acceptance; retain current gates. |
| F01.04 | CI read-only, checkout pinned, credentials not persisted. Main branch reports protected=false; rulesets list empty; branch-protection details returned 403 | Maintainer must configure/verify protection and required checks; audit every workflow, modernize legacy publish, ensure no untrusted privileged execution. |
| F01.05 | Dependabot configuration present; activation not independently verified | Audit Rust advisories and licenses, record findings, SBOM, checksums, tag-based release candidate pipeline; no fabricated signature or paid service. |
| F01.06 | [PR #48](https://github.com/croquete1/obdium/pull/48) addresses filesystem restrictions in draft; current main still needs CSP/schema and capability remediation | Native negative IPC/filesystem and UI lifecycle tests on target platforms; no duplicate implementation of #48. |
| F01.07 | README badge and Tauri config versions differ | Single version source, portable resource resolution, clean install, upgrade and rollback tests. |
| F01.08 | AGENTS.md requires evidence-based review | Confirm CodeRabbit OSS/free eligibility and actual configuration or record manual review fallback; no spending. |
| F01.09 | AGENTS.md, CONTRIBUTING and House Rules present; PR/issue templates and security policy added in this candidate | Review final diff, update contributing guidance, ADRs, release and compatibility records; integrate only with applicable gates. |

## Candidate and installation acceptance

- Record exact commit, tag/version, architecture, runner image, Rust toolchain, locked dependencies, packaging command, artifact filename, SHA-256 and SBOM.
- Build without release credentials or publication. Verify Windows x64, macOS Intel and ARM, Ubuntu and Fedora installation/launch; record actual platform and installer type, not just a compiled executable.
- Exercise launch from arbitrary working directory, bundled database/resource lookup, read-only demo, export authorization, cancellation, denied filesystem operations and disconnected-state handling.
- Test clean install, upgrade with existing user data, preservation of recordings and settings, and rollback in an isolated environment. Document unsupported platforms; do not claim compatibility without evidence.
- A failed/absent/cancelled required check remains a blocker. No publication or paid service without separate approval.

## Integration order

1. Preserve currently approved checks and resolve exact-head pending checks selectively; [incident #71](https://github.com/croquete1/obdium/issues/71) tracks macOS cancellations.
2. Prioritize F01.04/F01.05 release and dependency security, then F01.06 native permission acceptance, coordinating existing PR #48.
3. Complete F01.07 install/upgrade and F01.09 documentation; verify F01.08 review option and F01.01 ancestry.
4. Review each candidate against current main and integrate individually under AGENTS.md. Record post-merge evidence and update ROADMAP.md without losing historical evidence.

F01 is not DONE until every roadmap acceptance criterion is satisfied. Physical vehicle tests for later phases are separate from F01 native application and installer acceptance.
