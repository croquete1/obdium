# F04.02 / F22.05–06 — Notas de circuitos EVAP

**Estado da fatia:** Integrada por [#475](https://github.com/croquete1/obdium/pull/475) em `8b74f15b1e9e0b27fce59f0dda945ebb54e63140` · issue [#358](https://github.com/croquete1/obdium/issues/358) permanece IN_PROGRESS

## Alteração

Acrescenta notas próprias em PT-PT para P0443, P0446 e P0447, após a pesquisa local confirmar uma entrada genérica. A descrição em inglês do catálogo continua visível; ao mudar para inglês, a nota suplementar desaparece. Não se alteram os resultados lidos, a base SQLite, a impressão digital, nem o tráfego OBD.

As chaves foram verificadas no catálogo já instalado. O relatório final de agosto de 2026 da [Texas Commission on Environmental Quality, Appendix B, Table B-1](https://www.tceq.texas.gov/downloads/air-quality/mobile-source/2026-im-program-eval.pdf#page=139) agrupa estes códigos como evaporação/purga/ventilação. Foi usado para conferir o âmbito dos rótulos, não como texto de tradução ou prova de uma causa, componente ou reparação específica.

## Regressão e validação local

- A consulta exaustiva P0 passa a exigir 126 notas verificadas e mantém os códigos sem nota sem explicação suplementar.
- O teste Slint sem janela confirma a alternância PT-PT/inglês nas três novas notas e conserva a descrição inglesa original.
- `cargo test --manifest-path experiments/slint-preview/Cargo.toml --locked --features test-support` — 215 passaram.
- `cargo clippy --manifest-path experiments/slint-preview/Cargo.toml --locked --all-targets --features test-support -- -D warnings` — passou.
- `cargo build --manifest-path experiments/slint-preview/Cargo.toml --release --locked` — passou.
- `cargo run --manifest-path experiments/slint-preview/Cargo.toml --release --locked -- --smoke-test` — passou; a janela sintética confirmou as verificações de pesquisa DTC integradas.
- Os dois `cargo fmt --check`, o verificador estrutural House Rules e `git diff --check` passaram.

## Limites

CI alojada passou no head exato da PR: CI `52098670133`, Slint Windows/Linux `52098670093`, Governance `52098670096` e Rust format preflight `52098670092`. No SHA exato da `main` após a integração, passaram CI `52099845915`, Slint preview `52099845815`, House Rules `52099845812` e Rust format preflight `52099845821`. O core probe e a instalação Linux não foram acionados pelos filtros de caminhos, pois a fatia alterou apenas a pré-visualização Slint e documentação. Continuam abertos a proveniência e os direitos de redistribuição do catálogo, a revisão técnica editorial independente e a aplicabilidade por veículo. Não se usou adaptador nem veículo. F22.09 permanece incompleto.
