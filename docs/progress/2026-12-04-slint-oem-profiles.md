# F23.02/04/06/08: OEM profiles on recorded evidence in Slint

State: IN_PROGRESS (partial). Issue: #161. Stacked on #160; carries #152, #153, #163, #164 and #166 into `backend/core`.

| Level | State |
| --- | --- |
| Implementation | OBDb, ODX and PDX definitions behind one registry; selection per VIN, ECU response address and software version (DID F189) |
| Integration | Slint "Offline recordings" page: the user selects a folder with `registry.json` and its definition files |
| Simulated validation | Synthetic recordings, plus 16 values from ECU replies recorded by OBDb contributors (Ford, Volkswagen, Chevrolet) and one third-party PDX archive. Fixture sources and licences: `backend/core/tests/fixtures/README.md` |
| Physical validation | None. BLOCKED on #28 |

- The evaluator has no transport. No OEM request is sent to a vehicle, and live reads through these profiles do not exist.
- Missing or conflicting VIN or software evidence selects no profile.
- A model year is taken from the VIN only for North American VINs.
- No OEM definitions are distributed. The registry is supplied by the user.
- Only replies recorded with CAN headers and spaces are readable. Extended addressing is not.
