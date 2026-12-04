# Third-party test fixtures

Test input only. No release package includes these files.

| File | Source | Licence |
| --- | --- | --- |
| `obdb_recorded.json` | Excerpts of [OBDb](https://github.com/OBDb) definitions and recorded ECU replies; repository and commit are in the file. Reformatted | CC BY-SA 4.0 |
| `somersault.pdx` | [odxtools](https://github.com/mercedes-benz/odxtools) `5ba43a67a85182e25384cffbc8d0a11542446baa`, `examples/somersault.pdx`, unchanged. SHA-256 `0394495a62d117820fcb18e47cc057761c1b8141c65797d4f4367c5c962a011d`. Describes a fictional ECU | MIT, see `somersault.LICENSE` |

OBDb asks anyone who ships a product with its data to contact support@clutch.engineering before launch.

`backend/core/data/oem-registry.json` is not a fixture and does ship. It holds links, hashes, ECU addresses, response lengths and VIN patterns, not OBDb definitions. `scripts/build_oem_registry.mjs` builds it from OBDb (CC BY-SA 4.0) and NHTSA vPIC.
