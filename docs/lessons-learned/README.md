# Engineering lessons

[Português (Portugal)](README.pt-PT.md) · [Documentation](../README.md) · [Roadmap](../ROADMAP.en.md)

## 2026-12-16

- [DTC request and session correlation — 2026-12-16](2026-12-16-dtc-session-correlation.md)

## 2026-12-10

- [Blocking session work moved off the async executor — 2026-12-10](2026-12-10-blocking-io-off-executor.md)
- [Coalesced idempotent read requests — 2026-12-10](2026-12-10-coalesce-read-requests.md)
- [One live polling scheduler per session — 2026-12-10](2026-12-10-single-live-poll-scheduler.md)

## 2026-12-09

- [DTC scan outcomes per service in the legacy UI — 2026-12-09](2026-12-09-dtc-scan-outcomes.md)
- [Legacy DTC reads through the typed per-ECU decoder — 2026-12-09](2026-12-09-legacy-dtc-typed-path.md)
- [Live polling tasks bound to the active session — 2026-12-09](2026-12-09-live-polling-ownership.md)
- [Session request listeners installed once — 2026-12-09](2026-12-09-session-listeners-once.md)

## 2026-12-05

- [Preserve diagnostic failure through cleanup](2026-12-05-session-primary-failure.md)

- [AT-SPI repeat-read evidence](2026-12-05-atspi-repeat-sample-evidence.md)
- [Native initialization and worker freshness gates](2026-12-05-native-reset-and-worker-bound.md)

## 2026-12-03

- [Calibrated graph labels — 2026-12-03](2026-12-03-calibrated-chart-labels.md)
- [Compact workbench layout — 2026-12-03](2026-12-03-compact-workbench-layout.md)
- [Honest chart labels and diagnostic result consistency — 2026-12-03](2026-12-03-diagnostic-presentation.md)
- [Native visual evidence — 2026-12-03](2026-12-03-native-visual-evidence.md)
- [Responsive workbench slice — 2026-12-03](2026-12-03-responsive-workbench.md)
- [Result presentation and chart contrast — 2026-12-03](2026-12-03-result-presentation.md)
- [Workbench shared navigation, fields and chart — 2026-12-03](2026-12-03-shared-workbench.md)
- [Workbench navigation focus — 2026-12-03](2026-12-03-workbench-navigation-focus.md)
- [AUTO-021 — Engine fuel mass rate, run-time semantics and counter precision](2026-12-03-engine-rate-counter-integrity.md)
- [AUTO-022 — OEM DID provenance and false oil-life readings](2026-12-03-oem-did-provenance.md)
- [AUTO-020 — Distinguish valid PID values, unavailable fields and missing replies](2026-12-03-pid-value-state-integrity.md)

## 2026-12-02

- [AUTO-019 — PID 74 turbocharger RPM and field support](2026-12-02-turbocharger-rpm-pid74.md)

## 2026-12-01

- [Adapter reset identification — 2026-12-01](2026-12-01-adapter-reset-identification.md)
- [Boost and exhaust reading integrity — 2026-12-01](2026-12-01-boost-exhaust-reading-integrity.md)
- [ISO-TP receive-padding policy — 2026-12-01](2026-12-01-isotp-receive-padding-policy.md)
- [Mode 06 raw CAN monitor records — 2026-12-01](2026-12-01-mode06-raw-monitor-records.md)
- [Mode 09 CAN calibration evidence — 2026-12-01](2026-12-01-mode09-calibration-evidence.md)
- [AUTO-013 — Native sensor scaling and ECU provenance](2026-12-01-native-sensor-scale-provenance.md)
- [AUTO-013 — Configured sensor scaling per ECU](2026-12-01-configured-sensor-scaling.md)
- [Sensor configuration and pedal reading integrity — 2026-12-01](2026-12-01-sensor-configuration-integrity.md)
- [Narrowband oxygen readings — 2026-12-19](2026-12-01-validated-oxygen-evap-readings.md)

## 2026-11-30

- [Avoid duplicate ready-state builds — 2026-11-30](2026-11-30-ci-ready-duplicate-builds.md)
- [Evaluate a format prerequisite for the desktop CI matrix (F01.03)](2026-11-30-desktop-format-first-candidate.md)
- [DTC read listener ownership — 2026-11-30](2026-11-30-dtc-read-listener-ownership.md)
- [Keep recorded capability evidence separate from live readings (F22.05)](2026-11-30-native-capability-presentation.md)
- [Preserve per-ECU capability evidence at the native boundary (F22.05)](2026-11-30-native-capability-snapshot.md)
- [Filter native sensor choices by recorded ECU capabilities (F22.05)](2026-11-30-native-offline-sensor-selection.md)
- [Offline VIN inspection in Slint (F22.06)](2026-11-30-native-offline-vin.md)
- [Recheck the deadline at the actual receipt boundary (F22.05)](2026-11-30-native-worker-receipt-deadline.md)
- [PID catalog idempotent rendering — 2026-11-30](2026-11-30-pid-catalog-idempotent-render.md)
- [PID catalog readiness publication — 2026-11-30](2026-11-30-pid-catalog-ready-publication.md)
- [PID catalog display lifecycle — 2026-11-30](2026-11-30-pid-catalog-rendering.md)
- [Keep application selection independent from widget defaults (F22.05)](2026-11-30-slint-selection-ownership.md)
- [Verify raw stacked branch ancestry before starting dependent work](2026-11-30-stacked-base-preflight.md)
- [Use one timestamp for native worker admission](2026-11-30-worker-admission-timestamp.md)

## 2026-11-29

- [Automotive diagnostic engineering knowledge — 2026-11-29](2026-11-29-automotive-diagnostic-knowledge.md)
- [Sequential CAN capability ranges — 2026-11-29](2026-11-29-can-pid-range-chain.md)
- [CAN PID 20 capability evidence — 2026-11-29](2026-11-29-can-pid20-capability.md)
- [Per-ECU capability report — 2026-11-29](2026-11-29-capability-report.md)
- [Connection-owned initial capability checkpoint — 2026-11-29](2026-11-29-connection-pid00-checkpoint.md)
- [ECU-specific Mode 01 PID 00 inventory — 2026-11-29](2026-11-29-ecu-pid00-inventory.md)
- [Explicit bounded capability acquisition — 2026-11-29](2026-11-29-explicit-pid-collection.md)
- [External engineering knowledge — 2026-11-29](2026-11-29-external-engineering-knowledge.md)
- [Headless dependency declaration drift — 2026-11-29](2026-11-29-headless-manifest-drift.md)
- [Legacy capability range continuation — 2026-11-29](2026-11-29-legacy-pid-range-chain.md)
- [Main push evidence: bounded polling — 2026-11-29](2026-11-29-main-push-evidence-polling.md)
- [PID catalog listener ownership — 2026-11-29](2026-11-29-pid-listener-ownership.md)
- [Readiness decoding: one response, one monitor snapshot — 2026-11-29](2026-11-29-readiness-single-can-snapshot.md)
- [Readiness presentation and typed snapshot — 2026-11-29](2026-11-29-readiness-typed-presentation.md)
- [Watchdog session ownership — 2026-11-29](2026-11-29-watchdog-session-ownership.md)

## 2026-11-26

- [2026-11-26 — Bootstrap CI, formatting and diagnostic placeholders](2026-11-26-bootstrap-ci.md)
- [Checked PID measurements — 26 November 2026](2026-11-26-checked-pid-values.md)
- [Freeze-frame presentation safety — 26 November 2026](2026-11-26-freeze-frame-safety.md)
- [Absolute adapter receive deadline — 26 November 2026](2026-11-26-serial-receive-deadline.md)

- [F23 catalogue and identification lessons — 2026-12-09](2026-12-09-f23-catalogue-lessons.md)
