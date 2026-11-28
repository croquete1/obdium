# DTC scan session boundaries — 2026-11-28

Baseline `041c1dc`: CI 46176365903 and House Rules 46176365954 succeeded; frontend job 141075888913 confirmed 78/78 JavaScript tests. The existing backend mutex serializes access to the OBD object, but the legacy confirmed/permanent DTC reads were concatenated without checking session identity or connection availability between them.

The legacy bridge now rejects a stale listener before acquiring the OBD lock, avoids panicking on a poisoned OBD mutex, revalidates after the existing delay, and checks the current session/connection before and after each read. A failed boundary discards partial results and skips the next read. The mutex remains held across the reads, and the final publication check includes connection availability. Four synthetic Rust tests exercise the actual sequencing helper with a fake session, including loss before/between/after reads and the valid/empty path.

Lesson: each step of a multi-command read must revalidate its ownership; a partially collected result must not be published as a complete-looking scan.

Limits: this is a boundary check, not atomic publication with session transition, cancellation of a command already in flight, request/response correlation, backend duplicate queue suppression, a typed acquisition outcome or physical vehicle validation. The legacy methods can still return empty vectors on failures while connected; an empty result remains unverified. No added ECU commands, changed delay, dependency, DTC clear activation or live hardware test. Local official Rustfmt/build/test execution unavailable; exact new CI pending; keep draft pending independent review.

## Clippy recovery

CI 46177446868 on `cb64336`: House Rules and frontend (78/78) passed, Clippy failed on all three operating systems. The macOS artifact `clippy-macos-latest` (15276386781) explicitly reports `clippy::items_after_test_module` at events.rs:450. Move the complete unchanged test module to the end of the file, leaving production code and all four regression tests intact. Do not suppress the lint. New CI pending; original run was still completing when the artifact was recovered. Lesson: place Rust test modules after all production items; inspect actual CI artifacts rather than guessing at failures.
