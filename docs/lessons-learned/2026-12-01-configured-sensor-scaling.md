# Configured sensor scaling per ECU

[Português (Portugal)](2026-12-01-configured-sensor-scaling.pt-PT.md) · AUTO-013 · [#104](https://github.com/croquete1/obdium/pull/104) · [#21](https://github.com/croquete1/obdium/issues/21) · [#33](https://github.com/croquete1/obdium/issues/33)

The same measurement bytes can mean different values on two ECUs. In this historical profile, MAP byte `7F` means 127 kPa with an explicit zero maximum and about 383.49 kPa with maximum byte `4D`. Matching only the first responder or silently substituting a default can therefore produce a plausible but incorrect reading.

The offline decoder uses the shared PID 4F parser from #103 and also checks the reserved bytes of PID 50. It pairs each measurement with its exact CAN identifier, preserves the original bytes and rejects incomplete or duplicate sets. A batch that combines 11-bit and 29-bit replies is inconsistent with a single selected OBD protocol, even if every pair matches. Correlated negative responses retain the source and code. Regression tests cover these cases, zero, signed oxygen current and the separate scaling factors for pressure, air flow, oxygen voltage and equivalence ratio.

The caller still needs evidence of the vehicle, session, protocol and applicable profile. Keep the [native scale guard](2026-12-01-native-sensor-scale-provenance.md) in place until that evidence is available. These functions issue no requests and make no claim of physical verification or coverage of newer editions.

The historical reference is [SAE J1979, May 2007](https://saemobilus.sae.org/standards/j1979_200705-e-e-diagnostic-test-modes), [tables B60 and B61](https://yabb.autonerdz.com/yabbfiles/Attachments/1979v3.pdf#page=143). The implementation and fixtures are independent. No reference tables are distributed.
