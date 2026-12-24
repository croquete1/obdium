# AUTO-029 — descodificação de torque no core partilhado

[English](2026-12-03-auto-029-native-torque.en.md)

## Âmbito e estado

F22.03/F22.05 continuam **IN_PROGRESS**. Esta branch transporta os descodificadores existentes de torque AUTO-029 para o core Rust partilhado durante a extração para Slint. Não acrescenta dispatch na UI, polling, tentativas automáticas, comandos, dependências ou alterações de transporte; também não calcula torque derivado nem afirma medir torque nas rodas. A aplicação Tauri continua a ser a aplicação em execução.

A branch `codex/slint-engine-torque-read`, commit de código `1365b91136c3df2f3595b4041b8ae6426eff96d1`, está na PR draft [#143](https://github.com/croquete1/obdium/pull/143), empilhada sobre a PR draft [#133](https://github.com/croquete1/obdium/pull/133) na base exata `e33eb55d4386abf57ce485c70feeb7e8f1809c67`. A implementação limita-se a `backend/core/src/pid/engine.rs`.

## Contrato dos descodificadores

- Mode 01 PID 61/62 exigem exatamente `41 61/62 A`; a percentagem é o resultado aritmético com sinal `A - 125`, incluindo zero e valores negativos.
- PID 63 exige exatamente `41 63 A B`; o torque de referência é a palavra unsigned big-endian em newton-metros.
- PID 64 exige exatamente `41 64 A B C D E`; os cinco pontos de motor, pela ordem recebida, são descodificados em conjunto ou rejeitados.
- Os helpers tipados preservam os erros de resposta ausente, hex inválido, serviço/PID inesperado e comprimento incorreto. Os métodos existentes da fachada `OBD` mantêm o tipo de retorno e convertem payloads inválidos em `Scalar::no_data()` por compatibilidade. O serviço Slint ainda não consome estes helpers.

Os exemplos sintéticos vêm da discussão AUTO-029 na [issue #33](https://github.com/croquete1/obdium/issues/33#issuecomment-7375039098). Não havia uma edição licenciada e atual de SAE J1979-DA/ISO 15031-5 disponível para esta alteração. Os testes cobrem apenas a aritmética dos bytes documentados e as regras de rejeição; não demonstram validade de valores reservados nem suporte universal de veículos. Não combinar percentagem e torque de referência para calcular Nm sem verificar aplicabilidade e correlação da mesma ECU e sessão.

## Verificação local

- `cargo test --manifest-path backend/core/Cargo.toml --locked pid::engine::torque_decoding_tests`: passaram 3 regressões focadas.
- `cargo test --manifest-path backend/core/Cargo.toml --locked`: passaram 324 testes da biblioteca e 2 headless.
- `cargo clippy --manifest-path backend/core/Cargo.toml --all-targets --locked -- -D warnings`: passou; os avisos preexistentes de dependências não usadas continuam visíveis.
- `cargo fmt --manifest-path backend/Cargo.toml --all -- --check`: passou.
- `python3 -m unittest discover -s scripts/tests -p 'test_*.py' -v`: passaram 13 testes; `python3 scripts/check_house_rules.py` e `git diff --check` passaram.

O teste/build completo do pacote Tauri e a execução Linux não foram feitos localmente nesta branch. Não foi usado adaptador nem veículo físico. No HEAD `d8b99a6910c227f8f386e1d5eda75ff6cd3cb5f1`, passaram os checks hospedados de CI Rust/frontend [47088830232](https://github.com/croquete1/obdium/actions/runs/47088830232), Slint preview [47088700077](https://github.com/croquete1/obdium/actions/runs/47088700077), core probe [47088700106](https://github.com/croquete1/obdium/actions/runs/47088700106), preflight Rust [47088829835](https://github.com/croquete1/obdium/actions/runs/47088829835) e governance [47088700253](https://github.com/croquete1/obdium/actions/runs/47088700253), incluindo Linux e Windows onde aplicável. Este registo cria um novo commit documental, que altera o HEAD e requer nova verificação; a revisão independente permanece pendente. Os checks da base #133 no HEAD `e33eb55d4386abf57ce485c70feeb7e8f1809c67` também passaram, mas não substituem a validação desta branch.

## Trabalho restante

O serviço e a UI nativos ainda precisam de dispatch explícito e seguro, propriedade da ECU/sessão, controlo de atualidade, apresentação localizada e acessível, e regressões antes de exporem qualquer valor de torque. A correlação do torque de referência não está implementada. Mode 02 continua bloqueado até existirem especificações autorizadas ou fixtures verificadas. Esta fatia não faz cutover, não remove Tauri e não representa aceitação física nem conclusão da migração.

## Reprodução em 24 de dezembro de 2026

A validação dos PID 61–64 começa antes da conversão. O leitor de resposta única rejeita fragmentos de várias ECU, comprimentos incorretos e identificadores divergentes. Uma recusa mantém a origem e o NRC. As regressões torque_replay usam apenas dados sintéticos e verificam a leitura seguinte. Sem novos pedidos ao veículo. As limitações de compatibilidade e das escalas originais mantêm-se.
