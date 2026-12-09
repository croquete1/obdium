# F23.01/02/03/05/06: one-action vehicle identification

State: IN_PROGRESS (partial). Issue: #161. Stacked on #167.

| Level | State |
| --- | --- |
| Implementation | `VehicleScan` runs one probe, VIN read, readiness read and each supported standard live value |
| Integration | "Identify vehicle" on the Slint "Vehicle and ECUs" page; rows depend on what the vehicle reports |
| Simulated validation | Simulated worker: complete scan, deadline and user cancellation |
| Physical validation | None. BLOCKED on #28 |

- Confirmed trouble codes (Mode 03) are read last, and only when readiness reported at least one (F23.03).
- An opt-in option, off by default, starts the identification as soon as a connection completes, so one Connect action reaches the vehicle report (F23.01).
- The scan only calls existing session reads. It sends no OEM request and does not retry.
- The built-in registry, or an imported profile folder, names a profile per ECU. Without one VIN the page says why no profile is selected and keeps generic OBD values (F23.05). The software version is not read from a connected vehicle, so version-specific profiles stay unselected.
- A deadline of 90 seconds cancels the session. Evidence read before an interruption stays visible with its age.
- Only classic CAN vehicles get reads after the probe, as in the existing session.

## F23.07 capability memory (opt-in)

- `capability_cache` remembers, per VIN hash, protocol and ECU, the Mode 01 PIDs 01-20 reported in the probe. The VIN is never stored.
- Off by default. Each completed identification compares with the memory and shows new, unchanged or changed per ECU; every session still probes.
- An invalid file is reported and left unchanged. Writes use a unique temporary file and a rename. "Forget remembered capabilities" empties the memory.
- Observations older than 180 days are reported as expired and replaced. The file format is versioned; another version is rejected and left unchanged.
- Each entry records the hash of the OEM profile registry in use. A different registry replaces the entry and says so.
