# F23.01/02/03/05/06: one-action vehicle identification

State: IN_PROGRESS (partial). Issue: #161. Stacked on #167.

| Level | State |
| --- | --- |
| Implementation | `VehicleScan` runs one probe, VIN read, readiness read and each supported standard live value |
| Integration | "Identify vehicle" on the Slint "Vehicle and ECUs" page; rows depend on what the vehicle reports |
| Simulated validation | Simulated worker: complete scan, deadline and user cancellation |
| Physical validation | None. BLOCKED on #28 |

- The scan only calls existing session reads. It sends no OEM request and does not retry.
- The built-in registry, or an imported profile folder, names a profile per ECU. Without one VIN the page says why no profile is selected and keeps generic OBD values (F23.05). The software version is not read from a connected vehicle, so version-specific profiles stay unselected.
- A deadline of 90 seconds cancels the session. Evidence read before an interruption stays visible with its age.
- Only classic CAN vehicles get reads after the probe, as in the existing session.
