# DTC scan outcomes per service in the legacy UI — 2026-12-09

[Português (Portugal)](2026-12-09-dtc-scan-outcomes.pt-PT.md)

F04.01/F04.05, BUG-003/BUG-008 partial (issue #20). After #195 the core reads 03/07/0A with typed per-ECU results, but the bridge still emitted only a flat list of 03+0A codes and the UI labelled every non-permanent code "PENDING", interpolated vehicle/database text into `innerHTML` and announced "Scanned" before any result.

Change: the bridge requests 03, 07 and 0A and emits `{codes, services}`. Each service outcome is `read` (with the number of answering ECUs), `no-data`, `unavailable` (replay) or `failed` (with the typed error text). Each code carries its service status and ECU header. The UI validates the whole payload (a code must come from a service that read successfully), renders static markup plus `textContent`, shows "NONE REPORTED BY n ECUS" only when all three services read, and otherwise "PARTIAL: …" or "UNAVAILABLE". Auto-save runs only for complete scans. Rows are cleared on every connection boundary.

Lesson: a "no codes" display needs evidence from every requested service; an empty array is not that evidence. Keep the outcome in the contract instead of inferring it in the UI.

Reuses ideas from #70 (literal rendering, boundary clearing, batch publication), which is stacked on the blocked #48. Limits: classic headered CAN only; NO DATA on 07/0A can mean "service not supported" on older vehicles and is shown as partial, not as failure. No hardware validation; no clear/write route changed.
