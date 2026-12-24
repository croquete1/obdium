# Landmarks acessíveis Slint — iniciado em 2026-12-02, atualizado em 2026-12-03

[English](2026-12-02-slint-accessibility-landmarks.en.md)

- **Estado:** IN_PROGRESS (candidata F22.06)
- **Claim:** [issue #26](https://github.com/croquete1/obdium/issues/26#issuecomment-7360554043)
- **Branch:** `codex/slint-accessibility-landmarks`
- **PR draft:** [#141](https://github.com/croquete1/obdium/pull/141)
- **Commit funcional:** `af21f1d8654374c7f8f9115f1b0005a072de882e`
- **Base empilhada:** PR #131, HEAD `e5b9c36ea24d518e5dae11b419f2ccf4ccc8dcfc`
- **Main observado:** `b661da9930f1db7d139c3de1d0a53bee8aa0ff92`, antecessor da base

## Alteração

A bancada Slint expõe landmarks nomeados para navegação e conteúdo principal, ambos com IDs estáveis. O estado da sessão está configurado como região viva `polite`; os novos nomes usam o catálogo PT-PT com fallback inglês. Não foram alterados callbacks, lógica da sessão, transporte, protocolo, persistência ou comandos automóveis. Não há dependências novas nem lockfile alterado.

## Validação Windows local

- `cargo fmt --manifest-path experiments/slint-preview/Cargo.toml --all -- --check` — passou.
- `cargo test --manifest-path experiments/slint-preview/Cargo.toml --locked` — 75 testes passaram.
- `cargo clippy --manifest-path experiments/slint-preview/Cargo.toml --all-targets --locked -- -D warnings` — passou.
- `cargo run --manifest-path experiments/slint-preview/Cargo.toml --release --locked -- --smoke-test` — passou; startup, repetição, cancelamento, restart, staleness e shutdown.
- `python3 -m unittest discover -s scripts/tests -p 'test_*.py' -v` — 15 testes passaram, incluindo regressões dos landmarks e região viva.
- `python3 scripts/check_house_rules.py` e `git diff --check` — passaram.
- Inspeção nativa: árvore UIA expôs `Navegação principal` (`navigation`), `Conteúdo principal` (`main`) e o ID `native-session-status`; Tab/Enter abriu Diagnóstico com sessão desligada.

## Revalidação Windows — 2026-12-03

- Rustfmt, os 75 testes Slint, Clippy estrito, 15 testes Python, House Rules, `git diff --check`, build release e `--smoke-test` passaram nesta árvore.
- UIA confirmou os landmarks PT-PT e o estado de sessão; Tab chegou à navegação, e Tab/Enter abriu Diagnóstico sem ligar um adaptador.
- A árvore UIA não comprova anúncio falado. Leitor de ecrã, Linux e CI hospedada continuam pendentes.

## Limites e rollback

A inspeção foi feita em Windows sem Narrador ou outro leitor de ecrã. Não prova anúncio falado, validação Linux, CI hospedada, revisão independente ou aceitação total F22.06. A implementação não ligou adaptador nem fez alterações aos dados do utilizador. O rollback é reverter a alteração de apresentação, catálogo, regressão e registo de progresso; Tauri permanece operativo.

## Sincronização da bancada — 2026-12-03

Reconciliada a apresentação sobre #131 `9446666c31c3fcc9acfef98ff4685f8bbc62cab6`, preservando a navegação recolhível, foco, atalhos, escalas, capturas e controlos existentes. Mantidos os dois landmarks localizados e a região viva `polite`, bem como as duas regressões originais; adaptado o teste da separação das barras à estrutura multiline. Verificação estrutural em JavaScript sobre o código integral: os três novos identificadores e a região viva presentes, catálogo completo para as chaves estáticas, condições e callbacks existentes inalterados. Python e compilação nativa deste merge ainda não executados localmente; CI exato, leitor de ecrã e aceitação da nova árvore continuam pendentes. Sem merge na main.
