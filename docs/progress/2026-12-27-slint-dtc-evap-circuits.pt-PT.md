# F04.02 / F22.05–06 — Notas de circuitos EVAP

**Estado:** IN_PROGRESS · issue [#358](https://github.com/croquete1/obdium/issues/358) · branch `batch/slint-dtc-evap-2712` · base `d29a93bb0860889f3f29b5ce1998a29efded9e59`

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

CI alojada do novo HEAD ainda não foi executada. Continuam abertos a proveniência e os direitos de redistribuição do catálogo, a revisão técnica editorial e a aplicabilidade por veículo. Não se usou adaptador nem veículo. F22.09 permanece incompleto.
