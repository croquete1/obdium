# Keep measurement provenance tied to the actual PID

F22.05 / F03.08, issue #79. The legacy stats scheduler called both coolant_temp_sensors and engine_oil_temp_sensors in cycle 0; both sent 0167, the standardized coolant sensor PID, yet the latter results were emitted as oil temperatures. J1979 reference: https://www.dashlogic.com/docs/technical/obdii_pids . The generic single oil temperature PID is 015C, not a basis for inventing two independent oil sensors.

Fail closed: retain the dual-channel API and event keys, return two NoData scalars without I/O, and preserve the existing separate generic/OEM oil methods and coolant method. This removes one invalid duplicate request per affected scheduler cycle. No measured latency claim, no new PID or vehicle write. The existing generic/OEM parser limitations and capability labels are separate work. The native Slint typed registry does not currently expose the affected dual channels.

Use the actual synthetic serial fixture to assert no writes or consumed replies, then exercise distinct valid coolant/oil replies and missing oil data. This is authored regression coverage, not yet executed: official Rustfmt and Rust toolchain unavailable locally. Require hosted RED/GREEN where practical, exact-head CI and review; no physical tests or merge. Preserve legacy source coordination with #76/#78.
