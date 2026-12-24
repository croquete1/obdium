# Replay offline na UI Slint — F22.05 (03/12/2026)

[English](2026-12-03-slint-replay-ui.en.md)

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

## CI hospedada — revisão funcional

No HEAD funcional exato `0199d6858edf22b0036d2be3d1c487f21b1548f5`, passaram todos os checks do PR #154:

- [Headless core probe, run 47123647508](https://github.com/croquete1/obdium/actions/runs/47123647508): formato, Linux e Windows.
- [CI, run 47123647512](https://github.com/croquete1/obdium/actions/runs/47123647512): formato, sintaxe JavaScript e Rust Linux/Windows.
- [Slint preview, run 47123647525](https://github.com/croquete1/obdium/actions/runs/47123647525): formato, Linux e Windows; o Linux executou o smoke da janela X11.
- [Rust format preflight, run 47123647531](https://github.com/croquete1/obdium/actions/runs/47123647531) e [House Rules, run 47123647819](https://github.com/croquete1/obdium/actions/runs/47123647819).

A primeira execução, no HEAD `fd98c788837352d9000f765881558f10dfcf4c46` ([run 47120652442](https://github.com/croquete1/obdium/actions/runs/47120652442)), falhou no smoke X11 porque a expectativa inglesa ainda descrevia a UI antiga de resumo sem replay. O commit `0199d68` atualizou o smoke para os estados do replay e re-localiza o PID atualmente apresentado quando muda o idioma. A execução seguinte passou em Linux e Windows.

## Pendências e limites

O PR #154 permanece draft: ainda falta revisão independente. Não houve smoke visual/manual, inspeção de teclado/árvore de acessibilidade, validação de leitor de ecrã nem execução Linux local. A CI Linux e Windows hospedada passou, mas isto não demonstra paridade global, migração de dados, instalação/rollback ou aceitação final F22.

O replay é por PID e sem cronologia global, timestamp virtual ou seed; BUG-020 e F22.04/F22.05 permanecem parciais. Mode 02 permanece pendente porque não há fixtures SAE/ISO autorizadas. Não houve ligação a adaptador nem uso de veículo. Tauri continua operacional; sem cutover ou remoção do legado.

## Atualização de 24 de dezembro de 2026

O #154 usa os resultados do #133 para mostrar a posição no ficheiro, a origem CAN, o valor e os bytes por resposta. Uma resposta negativa mantém o NRC. A interface distingue uma entrada vazia de NO DATA e identifica uma origem ausente. As unidades e o idioma podem mudar sem reler o ficheiro. A seleção continua limitada aos seis PID com escala conhecida. O teste Windows cobre a mudança de idioma com duas ECU e a remoção dos resultados ao fechar a gravação. A validação física continua pendente.
