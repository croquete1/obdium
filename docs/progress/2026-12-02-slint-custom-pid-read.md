# F22.05 — leitura Mode 22 definida pelo utilizador

[English](2026-12-02-slint-custom-pid-read.en.md)

**Estado:** `IN_PROGRESS (PR draft #156)`
**Branch:** `codex/slint-custom-pid-read`
**Base #122:** `c26724803bc8d517cc03ed9ac46956fe0597eac2`
**Commit de código:** `818eb18c37f2a0e64acda2f8f9766b2bc9d1c56f`
**Plataforma validada localmente:** Windows

## Alterações

- A Slint permite preencher nome, DID, comprimento de 1–5 bytes, fórmula `A`–`E`, unidade allowlist e referência textual. A definição fica apenas na memória durante a leitura.
- O core cria apenas um pedido tipado `0x22` com DID de 16 bits. A sessão exige sondagem classic CAN atual e pelo menos uma ECU observada; a leitura usa as fontes dessa mesma sessão.
- O decoder valida framing ISO-TP/CAN, serviço `0x62`, DID, comprimento exato, código de resposta negativa `0x7F 0x22 NRC`, origem ECU e fórmulas limitadas a `+ - * /` e parênteses. Valores por ECU, zero, payload, NRC e ECUs sem resposta permanecem distintos.
- Resposta vazia, `NO DATA`, resposta negativa e resposta pendente `0x78` não viram valores. O caminho não repete o pedido nem apresenta `0x78` como rejeição final.
- O ecrã avisa que a definição e o suporte OEM não foram verificados, inclui rótulos PT-PT/inglês e nomes acessíveis para os controlos.

O contrato de serviço foi comparado com a documentação pública de [Eclipse OpenBSW](https://eclipse-openbsw.github.io/openbsw/sphinx_docs/doc/dev/learning/uds/index.html), que exemplifica o pedido ReadDataByIdentifier `0x22`, o DID e a resposta positiva `0x62`; a [página oficial da ISO 14229-1:2026](https://committee.iso.org/cms/live/live/en/sites/isoorg/contents/data/standard/08/79/87962.html?browse=ics) identifica o âmbito UDS da camada de aplicação. Isto não valida nenhum DID, fórmula, comprimento ou escala OEM. A [SAE J1979 Digital Annex](https://saemobilus.sae.org/topics/electrical-electronics-and-avionics/on-board-diagnostics-obd) mantém o registo de dados OBD regulados; não foi usada para inventar definições OEM.

## Verificação local inicial — 02/12/2026

- `cargo test --manifest-path backend/Cargo.toml --locked` — 317 testes do core e 9 da bridge passaram.
- `cargo test --manifest-path experiments/slint-preview/Cargo.toml --locked` — 77 testes passaram.
- Duas regressões adicionais confirmam o limite de conversão para o `Scalar` (`f32`) e a reassemblagem ISO-TP de uma resposta com cinco bytes de dados; a segunda verifica exatamente `62 F4 0D 01 02 03 04 05` e o resultado `54321` com fixture sintético.
- `cargo clippy --manifest-path backend/Cargo.toml --all-targets --locked -- -D warnings` — passou.
- `cargo clippy --manifest-path backend/core/Cargo.toml --all-targets --locked -- -D warnings` — passou; o manifesto do core continua a avisar sobre dependências preexistentes não usadas (`once_cell`, `regex`, `tokio`).
- `cargo clippy --manifest-path experiments/slint-preview/Cargo.toml --all-targets --locked -- -D warnings` — passou.
- `cargo run --manifest-path experiments/slint-preview/Cargo.toml --release --locked -- --smoke-test` — janela nativa iniciou, verificou estado offline e encerrou com sucesso.
- Rustfmt do backend, core e preview, 13 testes Python, checker House Rules e `git diff --check` — passaram.

## Limitações no registo inicial — 02/12/2026

- À data deste registo inicial, não tinham sido executados checks hospedados Linux/Windows, revisão independente, ensaio físico, inspeção por leitor de ecrã ou validação visual detalhada.
- Ainda não tinha sido feito build release/instalador Tauri; os testes e Clippy do pacote Tauri passaram.
- Definições personalizadas não são migradas nem guardadas. Não há catálogo de DID OEM, cobertura universal ou garantia de suporte.
- Mode 02 continua pendente até haver especificação SAE/ISO autorizada ou fixtures verificadas para número de frame e payload.
- F22.05, F22.06, F22.08 e F22.09 continuam incompletas. Tauri permanece operativo; não houve merge, cutover, publicação ou acesso a veículo.

## Revalidação local — 03/12/2026

Na árvore de trabalho da branch `codex/slint-custom-pid-read`, sobre o HEAD base `c26724803bc8d517cc03ed9ac46956fe0597eac2`, repetiram-se os gates Windows para o estado atual do código:

- Rustfmt do backend, core e preview Slint — passou.
- `cargo test --manifest-path backend/Cargo.toml --locked` — 317 core + 9 bridge passaram; `cargo test --manifest-path backend/core/Cargo.toml --locked` — 317 core + 2 headless passaram; `cargo test --manifest-path experiments/slint-preview/Cargo.toml --locked` — 77 passaram.
- Clippy estrito (`--all-targets --locked -- -D warnings`) no backend, core e preview — passou. O manifesto do core continua a emitir os três avisos preexistentes de dependências não usadas (`once_cell`, `regex`, `tokio`).
- `cargo build --manifest-path backend/Cargo.toml --release --locked` — passou, mantendo o host Tauri compilável.
- `cargo run --manifest-path experiments/slint-preview/Cargo.toml --release --locked -- --smoke-test` — passou; a janela nativa iniciou e encerrou no fluxo sintético offline.
- `python -m unittest discover -s scripts/tests -p 'test_*.py' -v` — 13 passaram; `python scripts/check_house_rules.py` e `git diff --check` passaram.

Estes resultados são locais em Windows. À data dessa validação local, a CI hospedada do commit de código ainda não tinha terminado; os resultados Linux/Windows ficam registados na secção seguinte. Revisão independente, inspeção visual/teclado/leitor de ecrã e aceitação por hardware continuam pendentes. O smoke é sintético; não houve acesso a adaptador ou veículo. O build Tauri é de desenvolvimento, não é instalador nem prova de upgrade/rollback. Tauri permanece operativo; sem merge, cutover ou remoção do legado.

## CI hospedada — 03/12/2026

PR draft [#156](https://github.com/croquete1/obdium/pull/156), código no HEAD `818eb18c37f2a0e64acda2f8f9766b2bc9d1c56f`, base #122 `c26724803bc8d517cc03ed9ac46956fe0597eac2`. Todos os checks aplicáveis passaram nesse HEAD:

- Rust Windows/Linux e frontend: [47133132042](https://github.com/croquete1/obdium/actions/runs/47133132042).
- Core probe Windows/Linux: [47133132363](https://github.com/croquete1/obdium/actions/runs/47133132363).
- Preview Slint Windows/Linux, incluindo smoke X11: [47133132555](https://github.com/croquete1/obdium/actions/runs/47133132555).
- Rust format preflight: [47133132084](https://github.com/croquete1/obdium/actions/runs/47133132084); House Rules: [47133132098](https://github.com/croquete1/obdium/actions/runs/47133132098).

O PR permanece draft e sem revisão independente. A inspeção visual/teclado/leitor de ecrã, instaladores, upgrade/rollback e validação física não foram executados. F22.05 e a migração completa continuam em progresso; Tauri continua operativo, sem merge ou cutover.

## Sincronização da bancada — 2026-12-03

Candidato reconciliado com #122 `fb344ae8fd23ca629a9a3a40ce110bdb23398864`: sete ficheiros próprios do núcleo e README preservados byte a byte; os hunks Rust originais de apresentação e registo do callback foram reaplicados sem nova lógica. Os seis campos usam componentes comuns e disposição vertical, com aviso explícito e cartão de resultados; condição original de ativação e callback único preservados. Reutilizada tradução idêntica de ausência de resposta; verificação estática de todas as chaves PT-PT sem duplicados. Atualizado teste de inventário de cartões. Verificações estruturais em JavaScript sobre a fonte integral preservaram controlos e propriedades anteriores. Python, Rustfmt, compilação e testes nativos desta combinação não executados localmente. CI exato, revisão independente e aceitação física continuam pendentes; sem alterações a comandos, retry, persistência ou main.

### Correção da regressão de layout

No HEAD `60dec71` os workflows CI, Rustfmt, Headless core probe e Slint preview passaram. House Rules (47202246094, job 144596752415) falhou um de 45 testes: o seletor de unidade não usava a altura comum, 28 controlos contra 27 dimensionados. Corrigida a causa real no seletor e nos cinco campos LineEdit; não reduzido o requisito de cobertura. Acrescentado teste específico de altura e condição de leitura. Verificação equivalente em JavaScript sobre fonte integral: 28/27 antes, 28/28 depois, cinco campos dimensionados e todos os callbacks, condições, modelos, ligações e acessibilidade preservados. Python e renderização deste novo commit ainda não executados localmente. Nova CI obrigatória.
