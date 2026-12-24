# AUTO-027 — preferência Fahrenheit na linha IAT Slint

[English](2026-12-03-auto-027-iat-fahrenheit.en.md)

## Âmbito e estado

F22.05 continua **IN_PROGRESS**. A PR draft [#146](https://github.com/croquete1/obdium/pull/146), código `d4adddd613a34cbd3275b1989a831f54f1f5376d`, está empilhada sobre #143 no HEAD exato `661b7d12a90de1a3baea60d7e81c6a683b0edbe1`. Claim [#26](https://github.com/croquete1/obdium/issues/26#issuecomment-7376483713). O trabalho limita-se a `experiments/slint-preview/src/diagnostic_view.rs`.

## Defeito e correção

`preferred_live_unit` aplicava a preferência Fahrenheit a `CoolantTemperature`, mas para `IntakeAirTemperature` devolvia sempre a unidade canónica Celsius. A conversão feita por `Scalar::new` produzia o valor correto em Fahrenheit, mas a linha rejeitava esse valor por esperar Celsius; o gráfico já apresentava Fahrenheit.

Coolant e IAT passam a usar a preferência térmica. As regressões confirmam 20 °C → 68 °F e 0 °C → 32 °F na linha, sem alterar amostras canónicas Celsius. O gráfico mantém o histórico em Celsius e apresenta limites/latest em Fahrenheit. A resposta em falta da ECU continua visível; uma leitura IAT que já chega rotulada como Fahrenheit continua a ser rejeitada como unidade canónica incorreta.

Não altera o fator de milhas, outras conversões, PIDs, comandos, queries, transporte ou hardware. O âmbito de correção dos fatores de conversão permanece separado.

## Verificação local

- RED antes da alteração: `diagnostic_view::tests::intake_air_temperature_honors_fahrenheit_rows_and_chart` falhou com `InvalidMeasurement` em vez de `Value` para 20 °C com preferência Fahrenheit.
- GREEN: `cargo test --manifest-path experiments/slint-preview/Cargo.toml --locked`: 77 testes passaram.
- `cargo clippy --manifest-path experiments/slint-preview/Cargo.toml --all-targets --locked -- -D warnings`: passou.
- `cargo fmt --manifest-path experiments/slint-preview/Cargo.toml --all -- --check` e `git diff --check`: passaram.

A primeira compilação completa nesta worktree falhou antes dos testes por falta de espaço no disco (`error 112`) e deixou zero espaço livre. Foi limpo apenas o target parcial, criado por essa compilação nesta worktree (1,7 GiB); a regressão RED e os testes GREEN seguintes usaram o cache Slint existente de outra worktree. O código e os testes foram compilados a partir da branch AUTO-027.

No commit de código `d4adddd`, frontend, formato, governance e preflight estavam aprovados; CI Rust e preview Slint para Windows/Linux estavam pendentes na primeira consulta. Este commit documental atualiza o HEAD da PR e requer checks frescos. Revisão independente continua pendente; não houve ensaio físico nem hardware.

## Trabalho restante

A alteração corrige apenas a paridade da linha IAT/coolant com a preferência térmica. A migração de dados e preferências restantes, o leitor de ecrã, a paridade nativa restante, instalação/upgrade/rollback e aceitação global Slint continuam em aberto. Tauri permanece operacional; não há cutover.

## Verificação adicional em 24 de dezembro de 2026

A janela de produção em Windows confirmou a mudança de −1 °C para 30,2 °F em PT-PT nas leituras gravadas e nos quadros congelados de temperatura do ar de admissão. A versão inglesa mostrou 30.2 °F. A reposição de Celsius preservou o valor original. Dados sintéticos, sem ligação a um veículo.
