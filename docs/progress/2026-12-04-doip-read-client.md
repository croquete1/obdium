# DoIP read-only client (F23.02, #161)

Status: IN_PROGRESS. Compiled only under `cfg(test)`. Not connected to the UI, session worker or any vehicle.

- `backend/core/src/doip.rs` implements ISO 13400-2 routing activation, alive checks, vehicle announcement parsing and diagnostic messages.
- The only UDS request it can send is ReadDataByIdentifier (0x22) to one physical ECU address.
- Activation that needs authentication or in-vehicle confirmation is refused.
- An overall deadline caps each exchange. The client checks each phase deadline before and after I/O and before extending the window on ACK or pending. A fake clock covers late sends and all eight receive boundaries. An ambiguous failure closes the session, so a late reply cannot be attributed to a newer request.
- Tests use a fake link and one loopback connection. No physical gateway was used; message layouts need confirmation against the licensed standard and authorized hardware before activation.

Not included: UDP discovery, TLS, functional addressing, sessions, security access and any write service. Roll back by reverting this branch.
