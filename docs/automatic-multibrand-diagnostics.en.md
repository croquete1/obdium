# F23 — Automatic multi-brand diagnostic engine

[Português (Portugal)](automatic-multibrand-diagnostics.md)

**Status** — IN_PROGRESS (partial). See the [roadmap](ROADMAP.en.md) for evidence by item. **Issue** [#161](https://github.com/croquete1/obdium/issues/161).
**Platforms** — Windows and Linux. **Architecture** — Rust core, Slint interface and local SQLite storage. Follow ADR-001 and the F22 cutover criteria.

## User experience

A single explicit “Connect to vehicle” action starts a read-only session. If several adapters look plausible, ask the user to choose. Never open ports indiscriminately or assume a serial port is an OBD adapter. Show progress, cancellation, partial results and reasons for unavailability. The standard supported workflow requires no manual entry of formulas, PIDs or model. Accounts, Internet access and AI are optional. Clearly distinguish simulation and replay from a physical connection.

## Sequence and boundaries

| Stage | Verifiable outcome | Safe fallback |
| --- | --- | --- |
| Inventory and connection | Selected adapter, firmware, capabilities and a single session | Explicit choice, typed error, no ECU requests on failure |
| Protocol | Distinguish requested configuration, reported protocol and valid response | Never invent a protocol or force an unsupported fallback |
| Identification | VIN where available, identity per ECU, CALID/CVN and version where legitimately accessible | Missing or conflicting VINs allow generic OBD. Avoid ambiguous OEM selection |
| Capabilities | Standardised inventory per ECU with evidence of support and quality | Distinguish unknown from unsupported. Avoid indiscriminate OEM probing |
| Profile | Unique match by identity, protocol, addressing, version and validated source | For missing, ambiguous, incompatible or unvalidated profiles, use generic OBD and explain why |
| Reading | Bounded plan, permitted typed commands, correlated response, verified scale and unit | Distinguish timeout, error, pending response, missing data and genuine zero. Continue only when safe |
| Presentation | Adaptive dashboard, trouble codes, readiness and measurements per ECU with age and source | Never fabricate data or show misleading green indicators |

Reuse the existing worker, session and decoders in the orchestrator. Never build a second protocol engine in the UI. Model transitions explicitly (disconnected, connecting, identifying, discovering, selecting, reading, complete, partial, failed or cancelled). Require a session generation for every published response. Bound queues, memory and requests. Enforce monotonic deadlines per stage and overall, backpressure and cancellation. Serialise transactions per connection. Never automatically repeat a request after a pending response or uncertain effect. Apply verified protocol-specific policies. Supported OBD reads may follow the connection action. Additional OEM probes require validation and consent covering the profile, target, operation and conditions within the explicit scope. Never treat an imported definition as transport authorisation.

## Multi-brand knowledge

Separate standard OBD-II/EOBD parameter normalisation from OEM extensions. Each local declarative profile records source, version, hash, licence, redistribution rights, market, platform, ECU identity and compatible versions, bus, addressing, adapter capabilities, service/PID/DID, response identity and length, scale, signedness, byte order, unit and evidence. Validate the schema, limits and integrity before activation. A VIN, make or CAN ID alone cannot establish a match. Never pick the first candidate, accept implicit wildcards or infer the meaning of unknown bytes. Distinguish missing units from explicitly dimensionless values. DDT4All, OBDb, ODX/PDX, EDIABASLib and KW1281Test are candidates for research and independent Rust importers. Verify each source and profile legally and technically. Never distribute proprietary OEM databases without permission.

Investigate coverage for Renault/Dacia, Nissan/Infiniti, VAG (VW/Audi/SEAT/Skoda/CUPRA), BMW/MINI, Mercedes/Smart, Stellantis (Peugeot/Citroen/DS/Opel/Fiat/Alfa Romeo/Jeep/Abarth/Chrysler), Ford/Lincoln, Toyota/Lexus, Hyundai/Kia/Genesis, Honda/Acura, Mazda, Mitsubishi, Subaru, Suzuki, GM, Volvo/Polestar and Tesla. Treat platforms and generations separately. Hybrids and EVs may lack emissions OBD. Compatibility remains unproven for this list. Prioritise the common generic workflow, then families with verifiable data and hardware. Avoid adding Python dependencies or a new web runtime.

## Deterministic local learning

With user opt-in, store observed capabilities locally. Never infer new DIDs. Include verified vehicle and ECU identity and relevant context in the key (protocol, firmware/calibration, adapter capabilities, profile version/hash and schema version). Record source, timestamp and state. Cached data grants no authorisation and cannot establish current support. Revalidate on every connection and invalidate on changes to identity, version or profile, or on contradictory evidence. With insufficient identification, use only a disposable session cache. Never upload VINs or traces automatically. Allow users to inspect and clear the cache while preserving recordings, diagnostics and user data.

## Incremental deliveries

| ID | Deliverable | Reuse and dependencies |
| --- | --- | --- |
| F23.01 | Typed, cancellable generic orchestrator with fake transport | F03, F22.04, #23, #26 |
| F23.02 | Adapter/protocol/VIN/ECU identification and confidence | F03.05/07, F05.05, F09.03, F22.05 |
| F23.03 | Standardised capability inventory and initial read | F04/F05, #20/#21/#26 |
| F23.04 | Neutral OEM registry, exact matching and source validation | F10.01–03, #24/#33, #152–155/#159, F14–F20 once accepted |
| F23.05 | Bounded read plan and reason for selecting generic mode | F23.01–04, #125/#156/#160 without implicit authorisation changes |
| F23.06 | Adaptive PT-PT/EN Slint dashboard, progress, cancellation and source | F07, F22.05/06, #131 and existing components |
| F23.07 | Versioned local cache, revalidation and privacy | F09, F23.02–05 |
| F23.08 | End-to-end acceptance, simulator/replay and physical matrix | F02, F06, F22.08/09, #28, F21 once accepted |

Prioritise the integrated generic workflow and UX at P1 after the F01/F03/F22 foundation. OEM expansion depends on F10 evidence and specific profiles. Keep the generic workflow available without OEM support. Avoid eight simultaneous PRs. Claim independent slices and follow the concurrency and serialisation limits in AGENTS.md. F14–F21 remain in #13 outside main. This specification grants no approval for them. Reconcile the roadmap with #13 and Slint PRs while preserving history and IDs.

## Acceptance criteria

- From a single connection action, fake transport completes identification, capability discovery and supported reads with a corresponding dashboard and no manual PID entry. Test absent and conflicting VINs, multiple ECUs, 11/29-bit CAN and supported protocols. Limit coverage claims to the evidence.
- Capture synthetic outbound requests to prove they stay within the validated plan. Test multiple adapters, disconnection, timeout, cancellation at every stage, late responses from replaced sessions, the global limit, partial errors, genuine zero, missing data and negative responses.
- Test unique, ambiguous, missing, modified, incompatible and untraceable profiles. Only a unique, validated and authorised profile may trigger OEM reads. Otherwise retain generic mode and explain why. Use independent fixtures with expected scale, unit and addressing. Never import write permissions.
- Invalidate old cache evidence on ECU or firmware changes, incompatible adapters, profile changes, documented TTL or policy expiry and schema version changes. Always revalidate on reconnect. SQLite failures must preserve existing data and allow read-only diagnosis.
- Slint shows actual capabilities per ECU, quality and age. Localise progress and partial failures. Support keyboard use, accessibility and responsive layout. Never display missing data as zero or success.
- Require unit tests, real orchestrator integration with fake transport/replay, Rustfmt, Clippy, locked tests and builds, native smoke tests and the Windows/Linux CI matrix, diff review and integration rules. Only authorised humans may test hardware under safe conditions. Record vehicle, market, ECU, protocol, adapter and OS in the matrix. Physical compatibility remains BLOCKED without physical tests. Documentation or CI alone cannot justify DONE.

## Operational safety

This workflow is read-only. Never send Mode 04/08, UDS writes, resets, coding, security access, routines, regeneration, actuation or gateway bypass commands during discovery. Active operations remain under F11/F22.07 with separate authorisation and acceptance. Agents must never operate physical vehicles autonomously. AGENTS.md rules 14–18, 19–22 and 33 apply in full.
