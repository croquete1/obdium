# Legacy DTC reads through the typed per-ECU decoder — 2026-12-09

[Português (Portugal)](2026-12-09-legacy-dtc-typed-path.pt-PT.md)

F04.01 / BUG-002/003 partial (issue #20). The native Slint path already decoded 03/07/0A with `decode_elm_dtc_transaction`, but the Tauri bridge still called `get_trouble_codes`/`get_permanant_trouble_codes`, which split the reply text on `43`/`4A`, trimmed `00` and flattened ECUs. A reviewed decoder existing in the crate is not proof that the production consumer uses it: test the public method the bridge calls.

Reproduction (RED on main `35b9292`): a single-frame `7E8 06 43 02 14 3C 01 43` reply (P143C, P0143) returned an empty list through `get_trouble_codes`, because the old ISO-TP helper dropped the first payload byte and the text split then lost the codes.

Fix: one `OBD::read_trouble_codes(DtcService)` sends exactly 03, 07 or 0A, reads the headered prompt reply and returns typed per-ECU results or a `DtcReadError` (replay, transport, NO DATA, decode). The legacy `Vec<TroubleCode>` getters are projections that keep status and ECU; a failure is logged and still returns an empty list because the bridge contract cannot carry it yet. `get_pending_trouble_codes` adds service 07 for the follow-up bridge/UI change. The textual parser and the unused `read_iso_tp_response` were removed.

Limits: classic CAN with headers only (ATH1, set by `init`). Non-CAN protocols, `SEARCHING...` and other adapter text now fail closed instead of producing guessed codes. Bridge/UI wiring of 07 and of failure versus absence depends on #68/#70. No hardware validation; no write or clear route changed.
