# AUTO-032 — Descodificador EGT no núcleo Slint

[English](2026-12-03-auto-032-slint-core.md)

2026-12-03. IN_PROGRESS (PR #150 em rascunho). F22.03/F22.05, #26/#33.

Branch `codex/slint-egt-core`, base PR #147 em `90e7863a801407747ba13e4d1eedc512976df9bb`. Commit funcional `27d32e12742d814690bc8447ad2dff31d3574174`. PR em rascunho https://github.com/croquete1/obdium/pull/150.

Acrescenta o módulo público `exhaust_temperature` ao núcleo para uma única transação recolhida de modo 01 PID 78 ou 79. Reutiliza o analisador ISO-TP com limites, preserva cada `CanId` de 11/29 bits, PID e nove bytes de dados em bruto e apresenta sensores suportados em décimos de grau Celsius com sinal. As verificações exatas de serviço, PID e comprimento distinguem `NO DATA`, ausência de tramas, respostas negativas ou malformadas, PID não suportado, bits de suporte reservados e falhas de transporte. Uma resposta malformada de uma ECU invalida todo o lote. Sem novos comandos de adaptador, pedidos da interface, aquisição automática ou alteração do transporte. O método anterior de ausência de dados mantém-se.

As fontes registadas em [#33](https://github.com/croquete1/obdium/issues/33#issuecomment-7377529041) incluem referências públicas secundárias dos perfis PID 78/79, entre elas [PID 78](https://obd2pid.com/pids/01-78), [PID 79](https://obd2pid.com/pids/01-79) e [referência de PID da preOBD](https://github.com/preobd/preOBD/blob/main/docs/reference/OBD2_PID_REFERENCE.md). Não se importou código ou tabelas. Estas referências não constituem documentação SAE autorizada nem evidência universal de aceitação em veículos. O descodificador permanece inativo na interface de ligação ao veículo.

Validação local em Windows

- `cargo test --manifest-path backend/core/Cargo.toml --locked` passou 334 testes unitários, 1 de integração da API pública e 2 sem interface.
- `cargo clippy --manifest-path backend/core/Cargo.toml --all-targets --locked -- -D warnings` passou com os avisos existentes de dependências inutilizadas `once_cell`, `regex` e `tokio` visíveis.
- `cargo fmt --manifest-path backend/core/Cargo.toml --all -- --check` e `cargo fmt --manifest-path backend/Cargo.toml --all -- --check` passaram.
- `git diff --cached --check` passou.

Continuam pendentes as verificações alojadas, revisão independente, integração da interface, sessão e capacidades, leitor de ecrã, ensaios com adaptador físico, migração de dados e transição final. O Tauri mantém-se operacional. Sem integração ou testes físicos.
