# F22.05 — Monitorização temporária de PIDs personalizados

**Estado:** IN_PROGRESS · [issue #26](https://github.com/croquete1/obdium/issues/26) · [PR #473](https://github.com/croquete1/obdium/pull/473) (rascunho) · sem validação física

## Âmbito

Na base `8c3468ced53b09e718032ebcbdf45652ba196cf5`, o Slint só oferecia uma leitura Mode 22 por clique. O rascunho `#473` (`9fbabb8c`) acrescenta uma lista temporária até 32 definições validadas, rejeita nomes repetidos e percorre a lista por ordem. O operador tem de iniciar a monitorização. O programa mantém no máximo um pedido em curso e separa os inícios dos pedidos por pelo menos um segundo. Com 32 definições, cada uma só volta a ser consultada depois das restantes e da resposta atual; não se promete a cadência de um segundo por definição do Tauri.

O caminho de sessão do monitor limpa apenas o resultado personalizado anterior e preserva a restante evidência da sessão. Cada entrada apresenta estado, dados e idade; uma leitura falhada assinala resultados anteriores como desatualizados. Parar impede novos pedidos e permite a conclusão de um pedido já iniciado. Desligar termina a monitorização e remove os resultados observados. As definições permanecem apenas em memória. O código usa `CustomPidDefinition` e `DiagnosticSession`; não cria comandos arbitrários nem presume suporte OEM.

## Regressões preparadas

- Limite de 32, nomes repetidos e remoção bloqueada durante o pedido dessa definição.
- Uma só leitura em curso, espera por sessão ligada e intervalo mínimo entre inícios, também após parar e reiniciar.
- Paragem, desconexão e supressão de resultados atrasados após cancelamento.
- Timeout de resposta encerra a sessão sem repetição automática.
- Leitura monitorizada preserva evidência de identidade do adaptador.

Os testes Rust não foram executados localmente. A primeira execução alojada da House Rules no HEAD `b81e8b9083f116f1cb4ad161c272da336d9bfdcc` executou 417 testes: 416 passaram e um falhou porque `test_slint_result_presentation.py` ainda esperava 26 cartões. O novo cartão de monitorização eleva o total para 27; o teste agora verifica também o padrão específico `for entry in root.custom-pid-monitor-entries`, e a House Rules passou no HEAD `0ec9d79f67a39cc7a3688b5d54c25a0ab162dc67`. Nesse HEAD, os testes de Slint falharam em cinco casos por a fixture usar a unidade inválida `rpm`; a definição real aceita `RPM`. A fixture foi corrigida para `RPM`; a CI do novo HEAD ainda tem de confirmar a correção. `cargo fmt --manifest-path backend/Cargo.toml --all -- --check`, `cargo fmt --manifest-path experiments/slint-preview/Cargo.toml --all -- --check` e `git diff --check` passaram localmente antes desta correção à fixture.

## Limites e próximos gates

A CI da PR #473 para a fixture corrigida continua pendente. O commit de implementação é `9fbabb8c`. A fatia não implementa monitorização de PIDs personalizados Mode 01 e não fecha F22.05. A revisão final, a matriz de instalação e reversão aplicável, a aceitação independente e a migração de produção F22.09 continuam abertas. Nenhum adaptador ou veículo foi usado; a validação física fica para o fim.
