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

Os testes Rust não foram executados localmente. A House Rules no HEAD `b81e8b9083f116f1cb4ad161c272da336d9bfdcc` executou 417 testes: 416 passaram e um falhou porque `test_slint_result_presentation.py` ainda esperava 26 cartões. O novo cartão eleva o total para 27; a regressão verifica agora o padrão `for entry in root.custom-pid-monitor-entries`. A House Rules passou no HEAD `0ec9d79f67a39cc7a3688b5d54c25a0ab162dc67`. Nesse mesmo HEAD, cinco testes Slint falharam porque a fixture usava `rpm`, unidade rejeitada pelo validador real; o commit [80626c2b](https://github.com/croquete1/obdium/commit/80626c2bc52829a36e72bab27e9c361ebe83461c) corrigiu-a para `RPM`. No HEAD exato `80626c2bc52829a36e72bab27e9c361ebe83461c`, passaram a [CI Rust](https://github.com/croquete1/obdium/actions/runs/52081540704), a [CI Slint](https://github.com/croquete1/obdium/actions/runs/52081540737), a [compilação e instalação DEB/RPM](https://github.com/croquete1/obdium/actions/runs/52081540696), o [probe headless](https://github.com/croquete1/obdium/actions/runs/52081540782), as [House Rules](https://github.com/croquete1/obdium/actions/runs/52081540722), a [formatação](https://github.com/croquete1/obdium/actions/runs/52081540758) e a [evidência da base](https://github.com/croquete1/obdium/actions/runs/52081540716). O job Slint executou os smoke tests de janela, a árvore de acessibilidade e a recuperação de pacotes nos dois sistemas. O novo HEAD desta atualização documental ainda precisa de CI. `git diff --check` passou localmente no commit `80626c2b`; os gates oficiais de formatação passaram na CI.

## Limites e próximos gates

A PR #473 continua em rascunho até à auditoria final e integração. O commit de implementação é `9fbabb8c`; a correção da fixture é `80626c2b`. A fatia não implementa monitorização de PIDs personalizados Mode 01 e não fecha F22.05. Aceitação independente e migração de produção F22.09 continuam abertas. Nenhum adaptador ou veículo foi usado; a validação física fica para o fim.
