# AUTO-031 — Transposição do descodificador nativo de combustível

[English](2026-12-03-auto-031-native-fuel.md)

2026-12-03. IN_PROGRESS (PR #147 em rascunho). F22.03/F22.05, #26/#33. Branch `codex/slint-fuel-integrity`, base #143 no HEAD `661b7d12a90de1a3baea60d7e81c6a683b0edbe1`. Commit funcional `81ff40ecd082dfb0c469bfef17037df735409abb`. PR em rascunho https://github.com/croquete1/obdium/pull/147. aberto em `20af87750818f792c99ae6dd687296e807e4b5a9`. A atualização documental da ligação passou a validação alojada no HEAD exato `2d6ed52ed2574e49d19d0e1aeb7da1d2ac514933`.

Transpõe o contrato de descodificação com limites da candidata anterior #145 para `backend/core/src/pid/fuel.rs`. Os PID 06–09 aceitam os formatos históricos de um ou dois bytes de dados, validam cada byte e expõem apenas a correção principal sem inferir os bancos 3/4. Os PID 51, 52, 5D, 2E e A2 têm descodificadores públicos tipados no núcleo com validação exata da resposta positiva, PID e comprimento. PID 52 indica teor de álcool, PID 5D o início da injeção relativamente ao ponto morto superior, PID 2E a purga comandada e PID A2 a massa por cilindro e por curso. Os métodos OBD anteriores preservam pedido e API e convertem dados malformados ou indisponíveis em `NoData` nessa fronteira de compatibilidade. Códigos de combustível desconhecidos distinguem-se de respostas malformadas. Sem novos pedidos, consultas periódicas, dependências, inferência de bancos ou ativação na interface.

Seis regressões cobrem formatos e bancos suportados, extremos com sinal incluindo `FF`, bytes opcionais malformados, tipo de combustível desconhecido ou indisponível, extremos de álcool e purga, sinais do instante de injeção, resolução da massa por cilindro, cabeçalhos incorretos e falhas de comprimento exato. As fontes AUTO-031 são referências secundárias e históricas de perfis. Não comprovam aceitação normativa ou universal em veículos.

Validação local em Windows nesta branch

- `cargo test --manifest-path backend/core/Cargo.toml --locked` passou 330 testes unitários e 2 sem interface.
- `cargo clippy --manifest-path backend/core/Cargo.toml --all-targets --locked -- -D warnings` passou com os avisos anteriores de dependências inutilizadas `once_cell`, `regex` e `tokio` visíveis.
- `cargo fmt --manifest-path backend/core/Cargo.toml --all -- --check` passou.
- `git diff --check` passou.
- `python -B -m unittest discover -s scripts/tests -p 'test_*.py' -v` passou 13 testes e `python -B scripts/check_house_rules.py` passou.

No HEAD exato `2d6ed52ed2574e49d19d0e1aeb7da1d2ac514933` passaram a CI `47099317501` (Rust Windows/Linux e frontend), pré-visualização Slint `47099317180` (Windows/Linux), verificação do núcleo sem interface `47099317435` (Windows/Linux), verificação prévia de formatação Rust `47099317579` e House Rules `47099317346`. Faltam revisão independente, encaminhamento de pedidos na interface Slint, leitor de ecrã, testes com adaptador físico, migração de dados e transição final. O Tauri continua operacional. Sem integração ou ensaio físico.

## Reprodução em 24 de dezembro de 2026

Os nove PID de combustível deste âmbito passam pela validação de origem única na reprodução. Os ajustes aceitam um ou dois bytes. Os restantes campos mantêm o comprimento fixado pelo descodificador. Dois testes falharam antes da correção e passaram depois. Não se atribui o segundo byte a outro banco nem se ativa qualquer pedido ao veículo.
