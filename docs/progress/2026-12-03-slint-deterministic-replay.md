# Replay cronológico determinístico — F22.04 (03/12/2026)

[English](2026-12-03-slint-deterministic-replay.en.md)

## 24/12/2026 · F22.04 / F08 · #133

A reprodução de um PID mantém a posição original da entrada e cada resposta CAN em separado. Uma medição, uma recusa da centralina, um registo vazio e a indicação explícita de ausência de dados são estados distintos. Um único conjunto de bytes sem cabeçalho conserva a origem desconhecida. MAP e MAF exigem provas da escala aplicável e mantêm os bytes sem inventar uma medição. O resumo de uma gravação truncada continua a avisar da última entrada incompleta.

Uma resposta inválida consome apenas a entrada correspondente. A leitura seguinte do mesmo pedido continua disponível. A via de compatibilidade para uma única resposta recusa lotes com várias centralinas. A interface Slint passa a usar a lista completa em #154. Não há cronologia global, acesso a equipamento ou escrita na gravação.

- **Estado:** IN_PROGRESS (PR draft [#133](https://github.com/croquete1/obdium/pull/133))
- **Branch:** codex/slint-deterministic-replay
- **Base:** c26724803bc8d517cc03ed9ac46956fe0597eac2; origin/main observado em b661da9930f1db7d139c3de1d0a53bee8aa0ff92, antecessor da stack.
- **Claim:** [issue #26](https://github.com/croquete1/obdium/issues/26#issuecomment-7362478700), subitem de replay determinístico.
- **Publicação:** código no commit `b1c45092dcb82300a2e6fe4eb332e014e262cb6e`, push normal para o ramo dedicado e PR draft #133 empilhado sobre #122; sem merge.

## Alteração

`get_recorded_response` selecionava respostas aleatórias para pedidos repetidos. `replay_requests_per_request_in_recorded_order` acrescenta seleção opt-in pela ordem gravada de cada payload/tipo, com cursores independentes; não representa cronologia global nem tempo do veículo. `replay_requests` e “DEMO MODE” mantêm a seleção aleatória existente. O formato limitado (16 MiB) e a dependência `rand` permanecem.

## Correções após a revisão de 345f496

No commit de código `c2dddeed48accd1fce644c99616bdc937d41f669`, o core lê e valida um snapshot limitado a 16 MiB uma vez por geração de replay. Substituir o ficheiro não altera a sequência já carregada; ativar/desativar replay ou ligar de novo reinicia o snapshot. O índice por pedido reduz varreduras de entradas não relacionadas, mas não foi feito benchmark nem se alega ganho de tempo.

A leitura distingue I/O, JSON inválido, esquema inválido, payload não gravado, tipo incompatível, fim da sequência e uma resposta real `NO DATA`. Entradas legadas sem `request_type` usam o tipo do pedido validado para selecionar o parser PID; tipos explícitos incompatíveis continuam rejeitados. A gravação é recusada durante replay, incluindo DEMO, para não alterar acidentalmente o registo em uso. A regra de descodificação legada AUTO-023 foi portada para o core nativo em coordenação com a correção main-side [#138](https://github.com/croquete1/obdium/pull/138); não foi alterada essa branch nem duplicada a alteração no backend Tauri.

Vinte e uma regressões sintéticas cobrem snapshot/substituição, pedidos intercalados, fim/tipo/payload distintos, `NO DATA`, erros de ficheiro e JSON, PID legado por `OBD::rpm()` (1726 rpm), estado da gravação e modo DEMO. Sem dados de veículo nem comandos físicos.

## Verificação local — commit de código `c2dddeed48accd1fce644c99616bdc937d41f669`

- `cargo test --manifest-path backend/core/Cargo.toml --locked`: 321 testes da biblioteca + 2 headless, passou.
- `cargo test --manifest-path experiments/slint-preview/Cargo.toml --locked`: 76 testes, passou.
- `cargo clippy --manifest-path backend/core/Cargo.toml --all-targets --locked -- -D warnings`: passou; os avisos existentes de dependências não usadas (`once_cell`, `regex`, `tokio`) permaneceram visíveis.
- `cargo fmt --manifest-path backend/Cargo.toml --all -- --check` e `git diff --check`: passaram.
- `cargo test --manifest-path backend/Cargo.toml --locked` não foi repetido: C: tinha 1,88 GiB livres e a tentativa anterior, nesta worktree, terminou com erro 112 ao reconstruir Tauri. O gate integral fica pendente de CI hospedada no HEAD final.
- CI hospedada deste novo HEAD e reavaliação independente continuam pendentes; PR #133 mantém-se draft, e os comentários da revisão anterior não foram resolvidos por nós.

## Verificação Windows — candidata inicial

- cargo test --manifest-path backend/core/Cargo.toml --locked — 309 testes da biblioteca + 2 headless, passou.
- cargo test --manifest-path backend/Cargo.toml --locked — 309 core + 9 bridge, passou.
- cargo test --manifest-path experiments/slint-preview/Cargo.toml --offline — 76 testes, passou; atualizou o lockfile do preview para refletir a dependência removida.
- Clippy estrito (--all-targets --locked -- -D warnings) do backend e do preview — passou.
- Rustfmt --check do backend e preview — passou.
- python -m unittest discover -s scripts/tests -p 'test_*.py' -v — 13 testes; checker House Rules e git diff --check — passaram antes desta nota.
- cargo build --manifest-path backend/Cargo.toml --release --locked — passou após limpar somente os três diretórios target deste worktree. O primeiro build encontrou o disco sem espaço.

## Verificação Linux — tentativa anterior

Executada com scripts/docker/validate-linux.ps1 do worktree de tooling codex/docker-linux-dev-env (HEAD f27cf66cc7f15d3c55c7ee283a4e2be53bc6f9fb), apontado para este worktree. O snapshot filtrado incluiu 200 ficheiros; o bind mount era read-only e a fase de validação corria sem rede. Clippy backend e 310 testes core + 9 bridge passaram. O build release foi interrompido por SIGBUS; o Docker Desktop deixou de arrancar e não foi possível continuar para preview Slint, fronteira de dependências ou smoke Xvfb. Na mesma altura o disco C: estava sem espaço. Após libertar 6,47 GiB dos target criados neste worktree, o daemon continuou indisponível. Não declarar aceitação Linux completa.

## Verificação adicional — candidata antes da separação do modo DEMO

Windows: `cargo test --manifest-path backend/Cargo.toml --locked` passou com 309 testes core + 9 bridge; o preview passou 76 testes. Clippy estrito passou no backend. O preview Clippy encontrou duas vezes `LNK1318` ao ligar o PDB do build script Slint; sem processo `mspdbsrv.exe` ativo, `cargo clean --manifest-path experiments/slint-preview/Cargo.toml -p obdium-slint-preview` removeu apenas artefactos do pacote e o Clippy serial passou. Rustfmt dos dois manifests, 13 testes Python, checker House Rules e `git diff --check` passaram.

Linux: `scripts/docker/validate-linux.ps1 -WorkspacePath C:\Users\andre\Documents\GitHub\obdium-slnt-replay`, usando o tooling #127 em `06cbd743d62689b7368ddfa36fd8293644cfc79f`. O snapshot incluiu 201 ficheiros e excluiu 3 entradas, com SHA-256 `4f3fa5782acae8772bc7395ab0950699df5b4fba46365452a5fc589397f5c1cf`. Dentro do container passaram Clippy, 310 core + 9 bridge, 76 Slint, build release, fronteiras de dependências, smoke X11/Xvfb e 13 testes Python/House Rules; `experiments/core-probe/Cargo.toml` estava ausente e foi `SKIP`. Houve avisos de dep-graph incremental e D-Bus, sem falhar os comandos internos. O wrapper terminou com código 1 quando o Docker Desktop falhou a espera do container: `containerd` não conseguiu escrever `meta.db` por o filesystem estar read-only. Portanto o gate Linux global é **NOT PASS**, e estes resultados não cobrem a versão final opt-in. A verificação manual posterior confirmou HEAD, estado Git e fingerprint iguais aos valores anteriores ao Docker.

## Verificação final — API cronológica opt-in

Windows, após preservar o modo DEMO aleatório: `cargo test --manifest-path backend/core/Cargo.toml --locked` passou com 311 testes da biblioteca + 2 headless; `cargo test --manifest-path experiments/slint-preview/Cargo.toml --locked` passou com 76 testes. Clippy estrito passou no core e preview; Rustfmt dos dois manifests, 13 testes Python, checker House Rules e `git diff --check` passaram. O Clippy do core deixou visíveis avisos preexistentes de dependências não usadas (`once_cell`, `regex`, `tokio`), sem os suprimir.

`cargo test --manifest-path backend/Cargo.toml --locked` não concluiu localmente nesta versão: C: ficou sem espaço ao reconstruir Tauri (`error 112`, sem espaço). Foram limpos apenas os targets desta worktree, libertando 5,6 GiB; os testes core/preview e Clippy acima passaram depois disso. A matriz Windows/Linux no commit funcional `b1c45092dcb82300a2e6fe4eb332e014e262cb6e` passou conforme a secção seguinte; o commit documental que atualiza este registo requer checks frescos.

## Verificação hospedada — commit de código

No SHA funcional exato `b1c45092dcb82300a2e6fe4eb332e014e262cb6e`, todos os workflows do pull request passaram: CI Windows/Linux e frontend [47071522604](https://github.com/croquete1/obdium/actions/runs/47071522604), Slint preview com formatação e builds Windows/Linux [47071522595](https://github.com/croquete1/obdium/actions/runs/47071522595), core probe com formatação e builds Windows/Linux [47071522672](https://github.com/croquete1/obdium/actions/runs/47071522672), preflight Rust [47071522708](https://github.com/croquete1/obdium/actions/runs/47071522708) e House Rules [47071522837](https://github.com/croquete1/obdium/actions/runs/47071522837). O commit documental que regista estes resultados terá checks próprios; manter o PR draft até validar esse HEAD e obter revisão independente.

## Limites

O replay por pedido é opt-in e não reproduz cronologia global; seed e relógio virtual ainda não existem, pelo que BUG-020 permanece parcial. O replay ainda não está integrado na UI Slint; isto não conclui F22.04/F22.05, não cobre por si só callbacks obsoletos e não altera o gate de paridade/cutover. Checks hospedados no HEAD final e reavaliação da revisão independente estão pendentes; Tauri continua operacional. Mode 02 continua pendente por falta de fixtures SAE/ISO autorizadas.
