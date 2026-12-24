# Registo único dos recetores de pedidos de sessão — 2026-12-09

[English](2026-12-09-session-listeners-once.md)

F03.03, BUG-014 parcial. Depois de #68 transferir `get-dtcs` para um recetor ao nível da janela, seis outros pedidos de sessão (`get-readiness-tests`, `disconnect-elm`, `settings-changed`, `set-unit-preferences`, `get-connection-status`, `terminal-command`) continuavam a ser registados dentro de `connect-elm`. Quatro capturavam o `Arc` da ligação e nunca eram removidos. Os outros dois só eram removidos ao desligar explicitamente, permanecendo quando o temporizador de vigilância interrompia a ligação. Cada nova ligação acumulava recetores. `get-connection-status` respondia uma vez por sessão anterior, pelo que apareciam sessões antigas desligadas ao lado da atual. Alterações às definições aplicavam-se a sessões inativas retidas em memória e as preferências enviadas logo após a indicação de ligação podiam chegar antes de existir um recetor.

Instalar todos os recetores uma única vez junto de `get-dtcs` e determinar a sessão ativa em cada pedido através de `read_active_session`. Deixam de ser necessárias as posições `EventId` e `unlisten_events`. Não há novos pedidos ao veículo. O comportamento do terminal e da prontidão mantém-se para a sessão atual.

A regressão `frontend/tests/session-listeners.test.mjs` (estrutural, com a mesma abordagem de `dtc-clear-safety.test.mjs`) falha na versão anterior de `events.rs` (recetores dentro de `connect-elm` e funções recetoras que recebem `Arc<Mutex<OBD>>`) e passa agora. Verifica a estrutura do código. O encaminhamento pelo Tauri ainda exige um teste de ponta a ponta de restabelecimento da ligação na WebView.
