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
