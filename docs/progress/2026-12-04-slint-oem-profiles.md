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
- No OEM definitions are distributed. The built-in registry references 22 OBDb models of 14 makes, 11 of them electric or hybrid, and the user supplies the files.
- Built-in VIN patterns come from NHTSA vPIC and need a North American model year. European VINs mostly select no profile yet.
- OBDb does not restrict software versions, so those entries declare every version. Selection is not proof of compatibility.
- Known gaps: extended addressing (BMW), 29-bit addressing (Honda), and makes that OBDb or vPIC does not cover (Renault, Dacia, Peugeot, Citroën).
- Only replies recorded with CAN headers and spaces are readable. Extended addressing is not.
