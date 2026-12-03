# Replay offline na UI Slint — F22.05 (03/12/2026)

- **Estado:** IN_PROGRESS (PR draft #154).
- **Claim:** [issue #26](https://github.com/croquete1/obdium/issues/26#issuecomment-7379658749).
- **Branch:** `codex/slint-replay-ui`.
- **Base:** PR #133, branch `codex/slint-deterministic-replay`, HEAD `e33eb55d4386abf57ce485c70feeb7e8f1809c67`; `origin/main` consultada em `b661da9930f1db7d139c3de1d0a53bee8aa0ff92` e antecessora da stack.
- **Commit de código:** `28a940c184fd80d5983d34c73d6f7443980b0b77`.
- **PR:** [#154](https://github.com/croquete1/obdium/pull/154), draft na branch dedicada, empilhado sobre #133; CI deste PR pendente.
- **Âmbito:** replay offline por pedido, integrado na página Slint de gravações, sem alterar a UI Tauri.

## Implementação

O core expõe `OBD::start_ordered_replay_from` para ler um ficheiro regular escolhido pelo utilizador, usando o parser existente com limites de 16 MiB e 100.000 entradas. A operação recusa sessões físicas, DEMO, gravação ou replay já ativos, não abre transportes e não modifica a gravação. `OBD::next_ordered_live_response` serve apenas os `LivePid` tipados já existentes, com cursores independentes por PID.

A página Slint escolhe entre seis PIDs existentes com escalas conhecidas. Um worker local tem canais de capacidade um e no máximo uma leitura pendente; apresenta só resposta hexadecimal simples limitada a 512 bytes ou `NO DATA`, com erros genéricos. O texto informa que as ordens por PID são independentes e não representam cronologia global. A remoção do parser antigo da preview elimina a leitura/parsing duplicados. Uma resposta malformada não ASCII que antes podia colapsar para menos de dois bytes agora retorna erro de resposta inválida, coberto pela regressão do replay.

Sem novos pedidos ao veículo, comandos brutos, dispatch de transporte, polling automático, serviço de escrita, dependências ou alterações de lockfile. Sem fixtures de veículo.

## Verificação local — Windows

- `cargo test --manifest-path backend/core/Cargo.toml --locked`: 327 testes da biblioteca e 2 headless passaram.
- `cargo test --manifest-path experiments/slint-preview/Cargo.toml --locked`: 70 testes passaram.
- Clippy estrito (`--all-targets --locked -- -D warnings`) passou no core e na preview. Os avisos existentes de dependências não usadas `once_cell`, `regex` e `tokio` permaneceram visíveis no core.
- Rustfmt `--check` passou para `backend/Cargo.toml` e `experiments/slint-preview/Cargo.toml`.
- `python -m unittest discover -s scripts/tests -p 'test_*.py' -v`: 13 testes passaram; `python scripts/check_house_rules.py`: passou.
- `git diff --check`: passou; o Git avisou que algumas linhas LF serão convertidas para CRLF no checkout Windows.

## Pendências e limites

Não foi executado build/teste integral do alvo Tauri, smoke visual da janela, inspeção de foco/árvore de acessibilidade nem execução Linux para este candidato. Os checks hospedados deste HEAD final e revisão independente estão pendentes; abrir e manter o PR como draft. Não alegar paridade de UI, acessibilidade, migração de dados, instalação/rollback ou aceitação Windows/Linux completa.

O replay é por PID e sem cronologia global, timestamp virtual ou seed; BUG-020 e F22.04/F22.05 permanecem parciais. Mode 02 permanece pendente porque não há fixtures SAE/ISO autorizadas. Não houve ligação a adaptador nem uso de veículo. Tauri continua operacional; sem cutover ou remoção do legado.
