# F03.05.11 — Protocol compatibility matrix

Date: 2026-12-27 · Status: IN_PROGRESS · Issue: [#23](https://github.com/croquete1/obdium/issues/23) · Observed base: `37a70052468af6bf4869417f2d8451f5c23e35b4`.

This matrix records existing evidence. `SIM` means deterministic tests with simulated transport or replies. `CI` means the cited tests passed in Windows and Ubuntu/Linux CI. `DEC` means offline decoding of collected replies; it does not prove acquisition. `NOT TESTED` means no protocol-specific evidence is available; it does not mean the protocol forbids the service. `UNSUPPORTED` is used only where code declares that limit. `HARDWARE: NOT_RUN` means no physical adapter, vehicle or bench validation occurred.

## Selection, protocol and platform

| Selection | Protocol | Automated evidence | Adapter and firmware | OS | Physical |
| --- | --- | --- | --- | --- | --- |
| 1 | SAE J1850 PWM | SIM + CI; Mode 01 reads and readiness, [#386](https://github.com/croquete1/obdium/pull/386), [#387](https://github.com/croquete1/obdium/pull/387) | Simulated serial port; ELM/STN model/firmware unknown | Windows + Linux | NOT_RUN |
| 2 | SAE J1850 VPW | SIM + CI; Mode 01 reads and readiness, [#386](https://github.com/croquete1/obdium/pull/386), [#387](https://github.com/croquete1/obdium/pull/387) | Simulated serial port; ELM/STN model/firmware unknown | Windows + Linux | NOT_RUN |
| 3 | ISO 9141-2 | SIM + CI; Mode 01 reads and readiness, [#386](https://github.com/croquete1/obdium/pull/386), [#387](https://github.com/croquete1/obdium/pull/387) | Simulated serial port; physical timing unvalidated | Windows + Linux | NOT_RUN |
| 4 | ISO 14230-4 KWP, slow init | SIM + CI; Mode 01 reads and readiness, [#386](https://github.com/croquete1/obdium/pull/386), [#387](https://github.com/croquete1/obdium/pull/387) | Simulated serial port; physical timing unvalidated | Windows + Linux | NOT_RUN |
| 5 | ISO 14230-4 KWP, fast init | SIM + CI; Mode 01 reads and readiness, [#386](https://github.com/croquete1/obdium/pull/386), [#387](https://github.com/croquete1/obdium/pull/387) | Simulated serial port; physical timing unvalidated | Windows + Linux | NOT_RUN |
| 6 | ISO 15765-4 CAN 11-bit, 500 kbit/s | SIM + CI; selection and CAN parsing. Physical bitrate was not measured. | Simulated ELM replies; model/firmware unknown | Windows + Linux | NOT_RUN |
| 7 | ISO 15765-4 CAN 29-bit, 500 kbit/s | SIM + CI; 29-bit headers correlated with the session, [#370](https://github.com/croquete1/obdium/pull/370). Physical bitrate was not measured. | Simulated ELM replies; model/firmware unknown | Windows + Linux | NOT_RUN |
| 8 | ISO 15765-4 CAN 11-bit, 250 kbit/s | SIM + CI; selection and CAN parsing. Physical bitrate was not measured. | Simulated ELM replies; model/firmware unknown | Windows + Linux | NOT_RUN |
| 9 | ISO 15765-4 CAN 29-bit, 250 kbit/s | SIM + CI; 29-bit headers correlated with the session, [#370](https://github.com/croquete1/obdium/pull/370). Physical bitrate was not measured. | Simulated ELM replies; model/firmware unknown | Windows + Linux | NOT_RUN |

Selections 0–9 and manual/automatic reports have type and confirmation tests in [#11](https://github.com/croquete1/obdium/pull/11). The 29-bit tests do not prove physical support or every bitrate. PRs #386, #387, #389 and #390 each record 22 PR checks and six post-integration workflows; outcomes and limits are in the integration comments on [#23](https://github.com/croquete1/obdium/issues/23#issuecomment-8083426560), [#23](https://github.com/croquete1/obdium/issues/23#issuecomment-8083596648), [#23](https://github.com/croquete1/obdium/issues/23#issuecomment-8084023359) and [#23](https://github.com/croquete1/obdium/issues/23#issuecomment-8084203999).

## Service coverage

| Protocols | 01 | 02 | 03 | 04 | 06 | 07 | 09 | 0A |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1–5 | SIM + CI: measurements and readiness, [#386](https://github.com/croquete1/obdium/pull/386), [#387](https://github.com/croquete1/obdium/pull/387) | NOT TESTED per protocol | SIM + CI: confirmed DTCs, [#389](https://github.com/croquete1/obdium/pull/389) | NOT TESTED; sensitive operation follows F04/F11 | NOT TESTED per protocol | SIM + CI: pending DTCs, [#389](https://github.com/croquete1/obdium/pull/389) | SIM + CI: VIN 0902 read, [#390](https://github.com/croquete1/obdium/pull/390); other InfoTypes unproven | UNSUPPORTED: application limits 0A to CAN, [#389](https://github.com/croquete1/obdium/pull/389) |
| 6–9, classic CAN | SIM + CI: probe and per-ECU inventory, [#370](https://github.com/croquete1/obdium/pull/370), [#381](https://github.com/croquete1/obdium/pull/381) | SIM + CI: freeze-frame 00 only, [#444](https://github.com/croquete1/obdium/pull/444) | SIM + CI: per-ECU DTC read, [#195](https://github.com/croquete1/obdium/pull/195) | NOT TESTED per protocol; sensitive-operation gates apply | DEC + CI: result correlation, no acquisition, [#242](https://github.com/croquete1/obdium/pull/242) | SIM + CI: per-ECU DTC read, [#195](https://github.com/croquete1/obdium/pull/195) | DEC + CI: already collected CAN replies, [#238](https://github.com/croquete1/obdium/pull/238), [#240](https://github.com/croquete1/obdium/pull/240) | SIM + CI: per-ECU DTC read, [#195](https://github.com/croquete1/obdium/pull/195) |

The CAN evidence covers the classic CAN frame family; it does not provide physical validation per bitrate. Mode 06 and part of Mode 09 evidence prove response decoding, not vehicle discovery or acquisition. Mode 02 refers only to the validated frame 00. No adapter model or firmware has protocol-specific evidence.

## Gaps before matrix closure

- Identify exact ELM/STN models and firmware, then validate observed capabilities without inferring them from an advertised version.
- Complete untested service coverage per protocol without automatically enabling sensitive operations.
- Repeat applicable cases on physical adapters and record outcomes by Windows/Linux, protocol, service and firmware.
- F03.05.12 remains BLOCKED until an authorised human validates all nine protocols on an appropriate vehicle or bench. The matrix does not turn simulation or CI into physical compatibility.

## Procedure for authorized physical validation

This procedure prepares evidence collection. It does not authorize operations or replace the vehicle or bench safety procedure. An authorized person must perform the test with the vehicle stationary under safe conditions or on a suitable bench, using read operations only. Do not run Mode 04, Mode 08, UDS routines, coding, resets, or other state-changing commands.

1. Record the exact application version, OS and build, adapter, advertised firmware, transport, and configured protocol. Do not record a VIN, registration, customer name, or identifiable capture.
2. Verify ignition, power, connection, and bench conditions against the responsible person's procedure. Confirm no write task is queued. Cancel if uncertain.
3. For each protocol 1–9 supported by the vehicle or bench, perform one isolated manual-selection run. Record requested selection, `AT DPN`, PID 00 result, ECUs and source identifiers, observed monotonic duration, and final state. Do not infer confirmation from `AT DPN` alone.
4. Repeat one connection with automatic selection. Record each attempted protocol, result, and source. Confirm the application sends no write command and does not turn a missing response into success.
5. For each applicable service in the table, perform explicit reads only. Record positive response, NRC/negative response, no data, timeout, or framing error as distinct states. Test unavailable services and modes with a simulator only; never force them on the vehicle.
6. Disconnect and reconnect once, then perform a read. Confirm no response or ECU from the previous session appears in the new session.
7. Repeat each protocol/adapter/OS combination three times. If results differ, mark `INCONCLUSIVE` and retain enough anonymized evidence to reproduce it. Do not extend deadlines or retry sensitive commands.
8. Submit an updated matrix with one row per combination: protocol, service, adapter/model, firmware, OS/build, manual/automatic selection, result, repetition, duration, ECU source, error type, and link to a redacted record. Mark `HARDWARE_VALIDATED` only for the identified observed combination.

Possible results: `PASS_READ_ONLY`, `UNSUPPORTED_CONFIRMED`, `NO_RESPONSE`, `TIMEOUT`, `NEGATIVE_RESPONSE`, `MALFORMED`, `DISCONNECTED`, or `INCONCLUSIVE`. No response does not confirm incompatibility; an acquisition failure is not zero or proof that an ECU is absent. The owner must review the redacted data and confirm the conditions before closing F03.05.12 or #28.
