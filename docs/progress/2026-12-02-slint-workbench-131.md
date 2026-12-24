# Bancada Slint nativa (#131) — 2026-12-02

[English](2026-12-02-slint-workbench-131.en.md)

- **Estado:** IN_PROGRESS (candidata F22.06)
- **PR draft:** [#131](https://github.com/croquete1/obdium/pull/131)
- **Claim:** [issue #26](https://github.com/croquete1/obdium/issues/26#issuecomment-7344516825)
- **Base empilhada:** PR #128, HEAD `196f8d5d03c86ff8b6be8708e31338df1b0a512d`
- **Commit de código validado:** `541579b8a2a0048ae6a6d8e04e9a4264c230b3d9`
- **Push da PR:** fast-forward para a branch remota `feat/slint-professional-workbench`; base confirmada `196f8d5d03c86ff8b6be8708e31338df1b0a512d`.
- **Main observado:** `b661da9930f1db7d139c3de1d0a53bee8aa0ff92`, antecessor da stack.

## Alteração

A PR #131 organiza a apresentação nativa Slint em seis páginas, mantém o painel de ligação colapsável, o estado da sessão e os controlos de segurança visíveis. A alteração de sincronização remove `min-width` e `max-width` duplicados no painel de ligação, conservando a largura dinâmica. O compilador Slint rejeitava a combinação com `width`; o checker de traduções passou também a proteger esta regra de layout.

## Verificação Windows

Executada no worktree candidato, commit de código acima:

- `cargo test --manifest-path backend/Cargo.toml --locked` — 301 core + 9 bridge, passou.
- `cargo test --manifest-path experiments/slint-preview/Cargo.toml --locked` — 75 testes, passou.
- Clippy estrito para backend e preview — passou.
- Rustfmt `--check` para backend e preview — passou.
- `python3 -m unittest discover -s scripts/tests -p 'test_*.py' -v` — 13 testes, passou.
- `python3 scripts/check_house_rules.py` e `git diff --check` — passaram.
- `cargo run --manifest-path experiments/slint-preview/Cargo.toml --release --locked -- --smoke-test` — passou: desconexão, guardas de leitura, arranque, repetição, cancelamento, reinício, dados obsoletos e encerramento.

## Verificação Linux

Executada através do tooling Docker do PR #127, checkout `codex/docker-linux-dev-env` no HEAD `94e166285f495c9251e98a59ed7eca2fb73862c5`:

`.\scripts\docker\validate-linux.ps1 -WorkspacePath C:\Users\andre\Documents\GitHub\obdium-slnt-workbench-sync2`

O snapshot filtrado teve 195 ficheiros e 3 exclusões; foi montado read-only. A validação correu sem rede e confirmou que o worktree anfitrião ficou inalterado. Backend: 302 core + 9 bridge; preview: 75 testes. Clippy, Rustfmt, builds release, limites de dependências, X11/Xvfb smoke e 13 testes Python/House Rules passaram. `experiments/core-probe` foi `SKIP` porque o manifest não existe nesta stack. O Xvfb reportou que não há barramento D-Bus de sessão, mas o smoke nativo terminou com sucesso.

## Inspeção da janela Windows

Foi usada uma pasta `APPDATA` temporária e removido o ficheiro de preferência criado. A sessão manteve-se desligada. As capturas nativas mostraram o workbench em 1440×880 e 1120×600; navegação, painel de ligação, controlos desligados e barra de segurança permaneceram visíveis. Tab mostrou foco visível. O idioma foi mudado de inglês para Português (Portugal), com os rótulos e mensagens atualizados. Não foram listadas portas, iniciado demo/replay, importados ficheiros ou enviados comandos ao veículo.

O leitor de ecrã, variantes de tema, seleção de importação/restauro, DPI, Wayland e fluxos reais de dados não foram validados. Esta inspeção é parcial e não é aceitação integral de acessibilidade.

## Pendências

- `gh pr checks 131 --repo croquete1/obdium` reporta que não há checks para a branch. Não há CI hospedado que possa ser declarado aprovado; manter a PR draft.
- Obter revisão independente das alterações funcionais.
- Continuar paridade de diagnóstico e migração de dados existentes, incluindo histórico SQLite/VIN e PIDs personalizados.
- Validar teclado/leitor de ecrã, recursos instalados, instalação limpa, upgrade e rollback em Windows e Linux.
- Manter Tauri operacional até os critérios F22.05–F22.09 estarem satisfeitos; sem testes físicos, cutover ou remoção do legado.
