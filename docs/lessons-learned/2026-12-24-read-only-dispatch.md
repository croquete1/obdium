# BUG-004 / F04.04 · Read-only dispatch

## What changed

Disabling a button and its event handler covers one client. Apply the same restriction at the last shared boundary before replay, logging and transport. A refusal must leave the session and the next reply intact. An apparent acknowledgement in a recording cannot authorize an operation. The compatibility method returns `CommandDisabled`. No physical clear is supported.

The legacy custom editor accepts Mode 01 with a two-digit hexadecimal PID or Mode 22 with a four-digit hexadecimal DID. Its response evaluator understands only these two formats. Re-enter other definitions using a supported read if applicable. Up to 32 names can be tracked at once. Remove a row to free a slot. No stored definitions, logs or diagnostic data are rewritten. The console accepts a complete read on one line. An oversized line ends the input loop to prevent interpreting a fragment as another command.

## Reconciling #8

The earlier snapshot `1646f3b9fc6df3cad2ca14170f8f5abf9ed2009c` remains in the PR history. Only the reviewed change against the integration branch is eligible for a squash. Keep the current CI, permissions and shared Rust core.

| Area | Retained implementation and evidence |
|---|---|
| ECU boundaries, readiness and checked measurements | #5, #6, #7, #12, #38 and #45. Use the canonical modules under `backend/core/src`. The legacy live Mode 02 redirect was removed by `983862dc`. |
| Disabled clear and session ownership | #41, #68 and #70. Check each service and publication. Preserve one accepted result through late IPC completion. |
| Graphs, readiness, literal rendering, file dialogs | #10, #47, #48 and #70. The export tests serialize automatic and manual writes to the same destination. Preserve the template regression alongside the rendering tests. |
| Remaining mitigation | #8. Test no I/O, unchanged scripted replies, continued read access and rejected custom entries through the actual dispatch paths. |

Activation remains blocked under #22. It requires separate authorization, review and operator evidence.

## PT-PT · Envio restrito a leituras

Desativar o botão e o evento protege apenas uma das entradas. A última verificação comum antecede a reprodução, o registo e a comunicação com o adaptador. Um pedido recusado deixa intactas a sessão e a resposta seguinte. O método anterior devolve `CommandDisabled`. A limpeza de avarias continua indisponível.

O editor aceita o modo 01 com um PID de dois algarismos hexadecimais e o modo 22 com um DID de quatro. São os dois formatos que o avaliador consegue interpretar. Quando aplicável, volte a introduzir as outras definições como leituras suportadas. Pode acompanhar até 32 nomes em simultâneo. Remova uma linha para libertar uma posição. Os dados guardados permanecem inalterados. Uma linha demasiado longa encerra a leitura da consola para impedir o envio de fragmentos.

A revisão de #8 preserva as implementações indicadas na tabela, incluindo a associação à centralina e à sessão, a validade das medições e a escrita sequencial das exportações no mesmo ficheiro. A versão anterior fica no histórico do pedido. A ativação continua bloqueada em #22 e exige autorização, revisão e validação física pelo operador.
