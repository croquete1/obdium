# Native dependency remediation — 2026-12-03

F22.08 / validation-only PR #87. This is a remediation record, not licence clearance, security approval, or a new release. No warning suppression.

## Reproduced evidence

Audit run 46660244814, head ba4c2af381d5fc72da9d67c82fe47f69593cd98c, RustSec database de4a3c7e9234de943aab02d2def9a317873c6dc4. Native lock SHA-256 94bfb4a5c36178ef1410f90ebfa243577bc8f1e50cccb473d08f11565b622360. Verified downloaded ZIP SHA-256 against the GitHub artifact digests and checked ZIP CRCs: native audit 15494863417, target graphs 15492549693, core audit 15493054607. Native: zero reported vulnerabilities, seven unmaintained warnings, exit 1. Core: zero reported vulnerabilities and warnings, exit 0. This is a point-in-time audit, not a guarantee of security.

The same native Cargo.lock Git blob a65274e1a6cca1aa1b5555e24454b8bfbec310de is present in #15 head 30dca3e1. All seven package versions also appear in #133 head e33eb55d, but its lock blob differs; rerun the audit before relying on that candidate.

## Remediation groups

| Crate/version | Advisory | Observed dependency path and scope | Candidate to investigate |
| --- | --- | --- | --- |
| bincode 2.0.1 | RUSTSEC-2025-0141 | Lock: i-slint-compiler -> typed-index-collections 3.5.0 -> bincode (optional in upstream manifest); absent from all six captured normal and normal/build target graphs | Establish feature/lock resolution; upstream removal of optional dependency or reviewed compatible resolver change. Never delete lock entries manually. |
| chrono 0.4.45 | RUSTSEC-2026-0543 | i-slint-core; Windows/Linux graphs | Upstream migration to maintained time/jiff, with date/time semantics tests. |
| pin-utils 0.1.1 | RUSTSEC-2026-0441 | spin_on 0.1.1 -> slint-build / slint-macros; Windows/Linux graphs | Upstream spin_on replacement or maintained implementation using core::pin::pin!, preserving compile behavior. |
| ttf-parser 0.25.1 | RUSTSEC-2026-0192 | owned_ttf_parser -> ab_glyph -> sctk-adwaita -> winit; Linux graphs | Upstream font stack migration to maintained parser (e.g. skrifa); retain Wayland and font rendering. |
| zbus_names 4.3.5 | RUSTSEC-2026-0371 | zbus_macros -> zbus 5.19.0 -> i-slint-backend-winit; Linux graphs | Coordinated upstream zbus 6 migration. |
| zvariant 5.15.1 | RUSTSEC-2026-0370 | zbus 5 family; Linux graphs | Same coordinated migration; not an independent drop-in update. |
| zvariant_derive 5.15.1 | RUSTSEC-2026-0372 | zvariant / zbus 5 family; Linux graphs | Same coordinated migration. |

Graph absence only describes these captured target/feature/edge sets. It is not proof of no build-time use in every Cargo configuration, and does not waive the lockfile audit. The active platform scope remains Windows/Linux; historical macOS graphs are retained as evidence, not acceptance.

As checked on 2026-12-03, Slint 1.19.1 remains the published release. All seven advisory entries in the downloaded report list no patched version. Updating a direct OBDium dependency cannot by itself replace these transitive APIs. Do not mix Slint runtime/compiler versions or arbitrarily substitute crates; do not remove Wayland, accessibility, localization or other supported capabilities to obtain a green audit.

## Ordered acceptance

1. Reproduce current canonical #15 and downstream lock/feature graphs with Cargo 1.100.0. Use exact package versions, target-specific inverse trees and feature graphs, including build dependencies.
2. Investigate optional bincode lock resolution first; then coordinate upstream spin_on and chrono changes. Treat the three zbus-family advisories as one migration; review the font-stack change separately.
3. For each candidate, generate lockfiles with Cargo, review licence/source/provenance, run locked fmt/Clippy/tests/build, dependency boundaries, strict RustSec and native smoke on active platforms. Verify font rendering, date/time behavior and Linux integration where applicable. No ignore lists or allow-warnings. Do not claim removal until strict audit passes.
4. Keep #87 validation-only. Use an independently reviewed dependency change on the canonical Slint parent when a reproducible candidate exists. Propagate sequentially through #73, #74, #75 and the remaining stack only after exact-head evidence. Preserve current native feature work and operational legacy app.

The separate evalexpr licence issue remains open; it is not one of these seven RustSec warnings.

References: https://github.com/slint-ui/slint/releases ; https://docs.rs/crate/typed-index-collections/3.5.0/source/Cargo.toml ; https://docs.rs/crate/i-slint-core/1.19.1 ; https://docs.rs/crate/slint-build/1.19.1 ; https://github.com/croquete1/obdium/actions/runs/46660244814 .

## Isolated bincode experiment

Verified the Slint v1.19.1 workspace manifest (Git blob 2c6a55c093aa84c587ccaff420e37e8141690fbf) requires typed-index-collections version 3.2 with default features disabled. The v3.2.3 manifest (blob ed0445e2d959a0db23d4eef8c6621b90e0ee6be8) contains no bincode dependency; bincode support was introduced in 3.3.0. The v3.2.3 release declares Rust 1.81 and MIT OR Apache-2.0. Version compatibility is not proof of API or build compatibility.

The validation-only security job now makes an isolated tracked-source snapshot and invokes Cargo 1.100.0 update --package typed-index-collections@3.5.0 --precise 3.2.3. The original manifest and lock remain unchanged. Candidate lock records must differ only in the collections package and removal of bincode/unty. Metadata, active-target feature and dependency graphs and an audit using the same RustSec database are captured as an artifact. Candidate validation rejects any new vulnerability, additional warning or unrelated lock change, and requires removal of exactly the bincode warning. The existing strict audit remains failing with the other warnings. Candidate experiment success does not imply a green audit.

Six synthetic checks and Bash syntax passed locally; the historical audit plus a simulated removal produced six remaining warnings. Cargo resolution, actual candidate audit and compilation are not locally performed. If the hosted resolution experiment succeeds, Codex should review the generated lock diff, reproduce it on the current canonical Slint branch, and run all locked builds/tests and GUI acceptance before proposing integration. If it fails, inspect the captured failure and do not manually edit the lock or relax the gate.

Sources: https://github.com/slint-ui/slint/blob/v1.19.1/Cargo.toml ; https://github.com/zheland/typed-index-collections/blob/v3.2.3/Cargo.toml ; https://docs.rs/crate/typed-index-collections/3.4.0/source/CHANGELOG.md .

## Hosted experiment result and new registry finding

Run 47104846147, head 7944767fd0967290019d9236f9b11c8bc77b54fc: Cargo removed bincode 2.0.1 and unty 0.0.4 and resolved typed-index-collections 3.2.3. Verified artifact 15717024531 SHA-256 4758932bfa65448327db2a215d76279d66e0fb96a7c1ba438f3678be27e64552 and ZIP CRC. Parsed both complete lockfiles; only one other record changed: bindgen 0.73.2 dependency edge syn 3.0.10 -> syn 2.0.119, both syn package records unchanged, no other package identity/checksum/record change. The published bindgen manifest permits syn >=2, <4 (https://docs.rs/crate/bindgen/0.73.2/source/Cargo.toml). The old checker rejected the edge, so the candidate audit did not execute. Recognize only that exact observed edge, requiring both syn records unchanged and all other bindgen fields identical. No audit suppression or general lock-diff exception. Added regression RED 6/7, GREEN 7/7; updated checker accepts the actual downloaded lock pair. Actual candidate RustSec and build remain pending.

The same run reported a new yanked package pin-project-lite 0.2.18 in both native and headless audits. Native: 0 vulnerabilities, 8 warnings (7 unmaintained + 1 yanked); headless: 0 vulnerabilities, 1 yanked warning. This supersedes the older clean-core observation. Separate priority: inspect all active manifests/locks and resolve to a verified non-yanked compatible version via Cargo, capture inverse graphs, compare lock changes and rerun strict audit and both platform builds. Do not mix this change into the bincode-only experiment or suppress the registry finding.

## Successful bincode resolution and independent yanked-package experiment

Run 47105719045 on PR head aabdf9d1963f945635176e0d99cf7a9729456b7d: isolated candidate step succeeded; strict native/core baseline audits remain failed. Verified artifact 15720790368 SHA-256 fdcf587c351a96e9cd9bfe1c227591687e120be8cdac35157817a101127f707e and ZIP CRC. Candidate lock SHA-256 59e06873b04072a90a6bb3e582ba72a7fe2cb177a4a303a85b536a13828c8bfc, Git blob 286088b2367ad8e3af6f20eeaca8ccb6469a0935, RustSec database 181bf75f2fc981102dbe7e47bd398bf2048cb57d. Artifact source-commit is the CI checkout d2362d59a93494df86189b260e0c9c6472dcdcac, not the PR head. Cargo generated the exact reviewed delta, active target graphs succeeded, actual same-database audit removed RUSTSEC-2025-0141 only: 8 -> 7 warnings, zero reported vulnerabilities, strict exit 1. No compile/native acceptance or product lockfile change. Codex may reproduce the candidate against the current canonical Slint parent and validate builds; do not infer security clearance.

All three historical validation-branch locks (backend, experiments/core-probe and experiments/slint-preview) resolve pin-project-lite 0.2.18. Core depends on it through Tokio; the native and legacy applications have multiple transitive consumers. Published 0.2.17 is a candidate, not an accepted replacement (https://docs.rs/crate/pin-project-lite/0.2.17/source/CHANGELOG.md). Independent Cargo experiment per scope resolves only pin-project-lite 0.2.18 -> 0.2.17, requires the entire remaining lockfile to match, captures actual registry checks, two target inverse graphs and same-database strict audit deltas. For legacy backend establish a fresh baseline rather than assuming it is clean. Reject any additional changes or warning/vulnerability changes other than removal of the exact yanked finding. Preserve original audits, exit statuses, source and manifests. Six synthetic verifier tests and Bash syntax passed locally; actual resolution and all builds pending. Do not mix with bincode, manually edit lockfiles, or propagate historical core paths into extracted backend/core.

## Registry preflight correction

Run 47106970803 rejected 0.2.17 in all three scopes: Cargo explicitly warned that the selected version was also yanked; the exact candidate audit delta correctly failed. Do not retry 0.2.17. Checked the official rust-lang/crates.io-index entry pi/n-/pin-project-lite (Git blob 26b9a32f93f174db13751b7aa42a855dc686b986): versions 0.2.12 through 0.2.18 are yanked; 0.2.19 is marked non-yanked and has checksum f120c8d5021b34abd2f2ffd7ee96687cbcd6c54a3e68d86b6169f4a5cd480ffe. The experiment now requires the live HTTPS sparse-index record to match name/version/checksum and explicitly have yanked=false before Cargo runs, and compares the resulting Cargo lock checksum against the verified value. A changed or unavailable registry entry fails closed. Existing strict audit still checks current advisories and yanked state; registry availability alone is not security approval. Seven local synthetic tests passed (including malformed, duplicate, missing, yanked and wrong-checksum registry records); local tests used transcribed unchanged helper functions. Actual 0.2.19 Cargo resolution, audit and build remain pending. No production lockfile change. Source: https://github.com/rust-lang/crates.io-index/blob/master/pi/n-/pin-project-lite .
