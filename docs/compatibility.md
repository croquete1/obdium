# Vehicle and adapter compatibility

**English** · [Português (Portugal)](compatibility.pt-PT.md)

[Desktop guide](desktop.md) · [Roadmap](ROADMAP.md#6-roadmap-operacional) · [Report a result](https://github.com/croquete1/obdium/issues/new)

**Can I use my adapter?** The desktop targets serial ELM327-compatible adapters on Windows and Linux. A visible port establishes only that the operating system can enumerate it. Confirm the adapter, protocol and individual service separately. No specific vehicle and firmware combination has a physical validation record in this table yet.

**Compatibilidade física por confirmar.** Os exemplos abaixo documentam testes com dados sintéticos. Uma porta detetada ou uma resposta de uma ECU não confirma a cobertura do veículo.

## Coverage by evidence

The links point to test cases at [adce734b](https://github.com/croquete1/obdium/commit/adce734b6f0fe4d30adc24b5710f695e281e3bf2). They describe the scope of each fixture. A test definition alone makes no claim about a successful run or the availability of a control in the desktop.

| Interface or protocol | Operation | Evidence and limits |
| --- | --- | --- |
| Desktop without an adapter | [Demo replay](desktop.md#demo-mode) | Simulated responses from a local recording. No physical link is required. |
| Serial adapter selection | [Protocol selection](https://github.com/croquete1/obdium/blob/adce734b6f0fe4d30adc24b5710f695e281e3bf2/backend/core/src/adapter_connection.rs#L538) | Synthetic transport checks that the requested selection is forwarded once. Physical negotiation remains unverified. |
| CAN 11-bit | [Mode 01, PID 00](https://github.com/croquete1/obdium/blob/adce734b6f0fe4d30adc24b5710f695e281e3bf2/backend/core/src/adapter_connection.rs#L376) | Synthetic capability replies retain the two ECU sources separately. |
| CAN 29-bit | [Mode 01, PID 0D](https://github.com/croquete1/obdium/blob/adce734b6f0fe4d30adc24b5710f695e281e3bf2/backend/core/src/adapter_connection.rs#L363) | Synthetic speed of zero from one ECU remains distinct from a missing peer. |
| CAN 11-bit | [DTC services 03, 07 and 0A](https://github.com/croquete1/obdium/blob/adce734b6f0fe4d30adc24b5710f695e281e3bf2/backend/core/src/adapter_connection.rs#L405) | Synthetic confirmed, pending and permanent requests check the selected read command. [Missing replies](https://github.com/croquete1/obdium/blob/adce734b6f0fe4d30adc24b5710f695e281e3bf2/backend/core/src/adapter_connection.rs#L425) cannot establish an empty fault list. |
| ISO 9141 | [CAN reader boundary](https://github.com/croquete1/obdium/blob/adce734b6f0fe4d30adc24b5710f695e281e3bf2/backend/core/src/adapter_connection.rs#L389) | Negative control. The CAN reader rejects legacy evidence. This does not evaluate a dedicated legacy adapter. |

## Physical validation

The [F12.04 matrix](ROADMAP.md#6-roadmap-operacional) tracks hardware acceptance. Windows and Linux results are recorded independently. macOS validation is deferred. Do not extrapolate between models, firmware versions, services or operating systems.

For each authorised stationary bench or vehicle test, record the following information in a sanitised report.

- **Build** — full commit, desktop or core, OS version and architecture.
- **Equipment** — adapter model, firmware, transport and protocol, including CAN identifier width where relevant.
- **Vehicle** — model family, generation and powertrain only where disclosure is authorised. Exclude VINs, plates, serial numbers, customer data and raw captures.
- **Scope** — service, PID or DID, ECU role, expected result and source of that expectation.
- **Result** — observed, partial, unsupported, timed out or untested, with date, limitations and a link to reviewed evidence.

Keep diagnosis read-only. Do not clear codes, operate actuators or attempt writes for compatibility checks. Report security issues privately.
