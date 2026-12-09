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
- No OEM definitions are distributed. The built-in registry references 327 OBDb models of 33 makes (every OBDb repository whose model has vPIC patterns), including 29-bit CAN ECUs (Honda, Acura), 21 of them electric or hybrid, 32 of them with European VIN rules. The generator removes patterns that overlap between profiles in the same years, and the user supplies the files.
- Built-in VIN patterns come from NHTSA vPIC. North American VINs give the model year directly. For VW, Audi and Porsche, European rules use the model code at positions 7-8 and the model year at position 10, each declared per rule; the profile year range resolves the 30-year cycle. Other European VINs select no profile yet.
- OBDb does not restrict software versions, so those entries declare every version. Selection is not proof of compatibility.
- Known gaps: extended addressing (BMW), 29-bit commands with a non-default priority or tester, and makes without vPIC patterns (Renault, Dacia, Peugeot, Citroën).
- Only replies recorded with CAN headers and spaces are readable. Extended addressing is not.
