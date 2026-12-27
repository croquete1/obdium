# F04.02 / F22.05–06 — Notas de DTC genéricos do catalisador

**Estado:** IN_PROGRESS · issue [#358](https://github.com/croquete1/obdium/issues/358) · [PR #472](https://github.com/croquete1/obdium/pull/472) em rascunho · base 8b53d15016c89b698528bf074b5ce4e7a386235d · implementação a74fc40fca760bf1165ac5a8edc4b2a03cdb69b2

## Alteração

O catálogo local verificado contém entradas genéricas para P0421, P0422, P0431 e P0432. Após uma consulta local bem-sucedida, o Slint apresenta uma nota PT-PT escrita de forma independente. P0421/P0431 partilham a nota de eficiência do catalisador de aquecimento; P0422/P0432 partilham a nota do catalisador principal. A descrição inglesa original, o idioma e a revisão do recurso continuam visíveis. A base de dados e as impressões digitais não foram alteradas.

Os rótulos foram conferidos no relatório da Texas Commission on Environmental Quality (TCEQ), *Evaluation of the Texas Vehicle Emissions Inspection and Maintenance Program*, versão final de junho de 2024, tabela B-2 ([relatório, página 152](https://www.tceq.texas.gov/downloads/air-quality/mobile-source/2024-im-program-eval.pdf#page=152)). A tabela fornece categorias genéricas de catalisador de aquecimento e catalisador principal. Não comprova banco, causa, componente avariado ou reparação num veículo específico; a nota não faz essas afirmações.

## Regressão e validação local

- A consulta exaustiva P0 espera agora 123 notas verificadas e confirma cada resumo PT-PT novo perante a entrada inglesa preservada.
- Uma regressão Slint sem janela confirma a alternância entre PT-PT e inglês para as quatro entradas verificadas.
- cargo fmt --manifest-path experiments/slint-preview/Cargo.toml --all -- --check — passou.
- cargo test --manifest-path experiments/slint-preview/Cargo.toml --locked --features test-support — 207 passaram.
- cargo clippy --manifest-path experiments/slint-preview/Cargo.toml --locked --all-targets --features test-support -- -D warnings — passou.
- cargo build --manifest-path experiments/slint-preview/Cargo.toml --release --locked — passou.
- git diff --check — passou.
- python3 scripts/check_house_rules.py — passou.
- python3 -m unittest discover -s scripts/tests -p test_*.py -v — tentativa de 416 testes: 178 falhas, 62 erros e 5 ignorados. O WSL indica que falta /bin/bash neste anfitrião Windows; a suite geral de scripts não pôde terminar aqui. Os caminhos Slint alterados e o verificador estrutural House Rules passaram.

## Limites

Faltam os checks alojados Windows/Linux da revisão final da PR. A proveniência completa e os direitos de redistribuição do catálogo, a revisão técnica da tradução e a aplicabilidade por veículo continuam em aberto no #358. Não se usou adaptador nem veículo. Esta alteração não faz o corte para produção: o Tauri continua operacional e o F22.09 permanece incompleto.

## Atualização — P0420/P0430 (27-12-2026)

Depois da integração do #472, a `main` recebeu também as 34 notas de ar secundário do #476 em `64de87f9f9fcb2d46d563da157b19a28df9f03e0`. Esta revisão mantém a cobertura existente e melhora apenas a nota de P0420/P0430: indica que a eficiência do sistema catalítico está abaixo do limiar no banco assinalado, sem atribuir causa ou confirmar que o catalisador esteja avariado. A descrição genérica inglesa do catálogo continua preservada e visível. A tabela IV-5 do [relatório TCEQ de junho de 2024](https://www.tceq.texas.gov/downloads/air-quality/mobile-source/2024-im-program-eval.pdf#page=50) identifica P0420/P0430 por banco e distribui as intervenções por várias categorias; não sustenta uma conclusão sobre um veículo específico.

- `cargo test --manifest-path experiments/slint-preview/Cargo.toml --locked --features test-support` — 216 testes passaram.
- `cargo clippy --manifest-path experiments/slint-preview/Cargo.toml --all-targets --locked --features test-support -- -D warnings` — passou.
- `cargo fmt --manifest-path experiments/slint-preview/Cargo.toml --all -- --check` — passou.
- `cargo build --manifest-path experiments/slint-preview/Cargo.toml --release --locked` — passou.
- `python -B -m unittest discover -s scripts/tests -p test_slint_package.py` — 24 testes passaram.
- `obdium-slint-preview.exe --smoke-test` — passou com transporte sintético e sem ligação física.
- `python -B scripts/check_house_rules.py` e `git diff --check` — passaram.

A revisão editorial técnica independente, a proveniência/licença completa do catálogo e a aplicabilidade por veículo continuam em aberto no #358. Sem adaptador, veículo ou comandos OBD; F22.09 permanece incompleto.
