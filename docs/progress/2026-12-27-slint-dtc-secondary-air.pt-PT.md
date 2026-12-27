# F04.02 / F22.05–06 — Notas de injeção de ar secundário

**Estado:** IN_PROGRESS · [PR #476](https://github.com/croquete1/obdium/pull/476) em rascunho · issue [#358](https://github.com/croquete1/obdium/issues/358) · branch `batch/slint-dtc-secondary-air-2712` · base `8b74f15b1e9e0b27fce59f0dda945ebb54e63140`

## Alteração

Acrescenta notas próprias PT-PT para 34 entradas genéricas do grupo de injeção de ar secundário: P0410–P0419, P0491–P0492, P2257–P2260 e P2430–P2447. As 34 chaves existem no catálogo instalado e passam pela pesquisa local como referências genéricas. A descrição original em inglês permanece disponível. As notas não concluem que uma peça está avariada nem atribuem causa ou reparação.

A Table B-5 do relatório final de agosto de 2026 da [Texas Commission on Environmental Quality](https://www.tceq.texas.gov/downloads/air-quality/mobile-source/2026-im-program-eval.pdf#page=143) foi usada apenas para confirmar o agrupamento genérico de códigos. Não foi usada como texto de tradução ou como afirmação de aplicabilidade por veículo.

## Regressão e validação local

- Um teste percorre as 34 entradas nos dois idiomas e confirma que a descrição original do catálogo se mantém.
- A cobertura P0 exaustiva passou de 126 para 138 notas; 22 notas P2 adicionais ficam cobertas pela regressão própria.
- `cargo test --manifest-path experiments/slint-preview/Cargo.toml --locked --features test-support` — 216 passaram.
- `cargo clippy --manifest-path experiments/slint-preview/Cargo.toml --locked --all-targets --features test-support -- -D warnings` — passou.
- `cargo build --manifest-path experiments/slint-preview/Cargo.toml --release --locked` — passou.
- `cargo run --manifest-path experiments/slint-preview/Cargo.toml --release --locked -- --smoke-test` — passou com janela sintética.
- Formato Slint e core, 13 testes de traduções PT-PT, House Rules estrutural e `git diff --check` — passaram.

## Limites

Os checks alojados desta revisão ainda estão pendentes. Proveniência e direitos de redistribuição do catálogo, revisão editorial técnica independente e aplicabilidade por fabricante/veículo continuam abertos. Sem adaptador, veículo ou comandos OBD. F22.09 permanece incompleto.
