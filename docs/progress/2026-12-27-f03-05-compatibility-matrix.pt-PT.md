# F03.05.11 — Matriz de compatibilidade por protocolo

Data: 2026-12-27 · Estado: IN_PROGRESS · Issue: [#23](https://github.com/croquete1/obdium/issues/23) · Base observada: `37a70052468af6bf4869417f2d8451f5c23e35b4`.

Esta matriz resume evidência existente. `SIM` significa teste determinístico com transporte ou resposta simulados. `CI` significa que os testes indicados passaram em CI para Windows e Ubuntu/Linux. `DEC` significa descodificação offline de respostas já recolhidas, sem provar aquisição. `NÃO TESTADO` indica falta de evidência específica; não significa que o protocolo proíba o serviço. `NÃO SUPORTADO` só é usado quando o código declara esse limite. `HARDWARE: NOT_RUN` significa que não houve validação em adaptador, veículo ou bancada física.

## Seleção, protocolo e plataforma

| Seleção | Protocolo | Evidência automatizada | Adaptador e firmware | SO | Física |
| --- | --- | --- | --- | --- | --- |
| 1 | SAE J1850 PWM | SIM + CI; leituras Mode 01 e prontidão, [#386](https://github.com/croquete1/obdium/pull/386), [#387](https://github.com/croquete1/obdium/pull/387) | Porta série simulada; modelo/firmware ELM/STN desconhecido | Windows + Linux | NOT_RUN |
| 2 | SAE J1850 VPW | SIM + CI; leituras Mode 01 e prontidão, [#386](https://github.com/croquete1/obdium/pull/386), [#387](https://github.com/croquete1/obdium/pull/387) | Porta série simulada; modelo/firmware ELM/STN desconhecido | Windows + Linux | NOT_RUN |
| 3 | ISO 9141-2 | SIM + CI; leituras Mode 01 e prontidão, [#386](https://github.com/croquete1/obdium/pull/386), [#387](https://github.com/croquete1/obdium/pull/387) | Porta série simulada; temporização física não validada | Windows + Linux | NOT_RUN |
| 4 | ISO 14230-4 KWP, slow init | SIM + CI; leituras Mode 01 e prontidão, [#386](https://github.com/croquete1/obdium/pull/386), [#387](https://github.com/croquete1/obdium/pull/387) | Porta série simulada; temporização física não validada | Windows + Linux | NOT_RUN |
| 5 | ISO 14230-4 KWP, fast init | SIM + CI; leituras Mode 01 e prontidão, [#386](https://github.com/croquete1/obdium/pull/386), [#387](https://github.com/croquete1/obdium/pull/387) | Porta série simulada; temporização física não validada | Windows + Linux | NOT_RUN |
| 6 | ISO 15765-4 CAN 11-bit, 500 kbit/s | SIM + CI; seleção e parsing CAN. O bitrate físico não foi medido. | Respostas ELM simuladas; modelo/firmware desconhecido | Windows + Linux | NOT_RUN |
| 7 | ISO 15765-4 CAN 29-bit, 500 kbit/s | SIM + CI; cabeçalhos 29-bit correlacionados com a sessão, [#370](https://github.com/croquete1/obdium/pull/370). O bitrate físico não foi medido. | Respostas ELM simuladas; modelo/firmware desconhecido | Windows + Linux | NOT_RUN |
| 8 | ISO 15765-4 CAN 11-bit, 250 kbit/s | SIM + CI; seleção e parsing CAN. O bitrate físico não foi medido. | Respostas ELM simuladas; modelo/firmware desconhecido | Windows + Linux | NOT_RUN |
| 9 | ISO 15765-4 CAN 29-bit, 250 kbit/s | SIM + CI; cabeçalhos 29-bit correlacionados com a sessão, [#370](https://github.com/croquete1/obdium/pull/370). O bitrate físico não foi medido. | Respostas ELM simuladas; modelo/firmware desconhecido | Windows + Linux | NOT_RUN |

As seleções 0–9 e os relatórios manual/automático têm testes de tipos e confirmação em [#11](https://github.com/croquete1/obdium/pull/11). Os ensaios de 29-bit não provam suporte físico nem todos os bitrates. As PRs #386, #387, #389 e #390 registam 22 verificações de PR e seis fluxos de pós-integração cada; os resultados e limites estão nos comentários de integração de [#23](https://github.com/croquete1/obdium/issues/23#issuecomment-8083426560), [#23](https://github.com/croquete1/obdium/issues/23#issuecomment-8083596648), [#23](https://github.com/croquete1/obdium/issues/23#issuecomment-8084023359) e [#23](https://github.com/croquete1/obdium/issues/23#issuecomment-8084203999).

## Cobertura de serviços

| Protocolos | 01 | 02 | 03 | 04 | 06 | 07 | 09 | 0A |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1–5 | SIM + CI: medições e prontidão, [#386](https://github.com/croquete1/obdium/pull/386), [#387](https://github.com/croquete1/obdium/pull/387) | NÃO TESTADO por protocolo | SIM + CI: DTC confirmados, [#389](https://github.com/croquete1/obdium/pull/389) | NÃO TESTADO; operação sensível segue F04/F11 | NÃO TESTADO por protocolo | SIM + CI: DTC pendentes, [#389](https://github.com/croquete1/obdium/pull/389) | SIM + CI: leitura VIN 0902, [#390](https://github.com/croquete1/obdium/pull/390); outros InfoTypes não provados | NÃO SUPORTADO: aplicação limita 0A a CAN, [#389](https://github.com/croquete1/obdium/pull/389) |
| 6–9, CAN clássico | SIM + CI: sondagem/inventário por ECU, [#370](https://github.com/croquete1/obdium/pull/370), [#381](https://github.com/croquete1/obdium/pull/381) | SIM + CI: quadro congelado 00 apenas, [#444](https://github.com/croquete1/obdium/pull/444) | SIM + CI: leitura DTC por ECU, [#195](https://github.com/croquete1/obdium/pull/195) | NÃO TESTADO por protocolo; exige gates de operação sensível | DEC + CI: correlação de resultados, sem aquisição, [#242](https://github.com/croquete1/obdium/pull/242) | SIM + CI: leitura DTC por ECU, [#195](https://github.com/croquete1/obdium/pull/195) | DEC + CI: respostas CAN já recolhidas, [#238](https://github.com/croquete1/obdium/pull/238), [#240](https://github.com/croquete1/obdium/pull/240) | SIM + CI: leitura DTC por ECU, [#195](https://github.com/croquete1/obdium/pull/195) |

A cobertura CAN indicada é da família de tramas CAN clássicas; não separa validação física por bitrate. A cobertura Mode 06 e parte de Mode 09 prova descodificação de respostas, não descoberta ou aquisição em veículo. Mode 02 refere-se somente ao quadro 00 validado. Não existe evidência por modelo ou firmware de adaptador.

## Lacunas para fechar a matriz

- Identificar modelos e firmware ELM/STN exatos e validar as capacidades observadas sem inferi-las da versão anunciada.
- Completar a cobertura de serviços não testados por protocolo, sem ativar operações sensíveis automaticamente.
- Repetir os casos aplicáveis em adaptadores físicos e registar resultados por Windows/Linux, protocolo, serviço e firmware.
- F03.05.12 permanece BLOCKED até validação humana autorizada dos nove protocolos em veículo ou bancada apropriada. A matriz não converte simulação ou CI em compatibilidade física.

## Procedimento para validação física autorizada

Este procedimento prepara a recolha; não autoriza operações nem substitui um procedimento de segurança do veículo ou da bancada. O ensaio deve ser feito por uma pessoa autorizada, com o veículo imobilizado em condições seguras ou numa bancada apropriada, e apenas com leituras. Não executar Mode 04, Mode 08, rotinas UDS, codificação, resets ou outros comandos que alterem o estado.

1. Registar versão exata da aplicação, SO e versão/build, adaptador, firmware anunciado, transporte e protocolo configurado. Não registar VIN, matrícula, nome de cliente nem captura identificável.
2. Verificar que ignição, alimentação, ligação e condições da bancada são as previstas pelo procedimento do responsável. Confirmar que não há tarefas de escrita na fila. Se houver dúvida, cancelar.
3. Para cada protocolo 1–9 suportado pelo veículo ou bancada, fazer uma execução manual isolada. Registar seleção pedida, `AT DPN`, resultado de PID 00, ECUs e identificadores de origem, tempo monotónico observado e estado final. Não inferir confirmação a partir apenas de `AT DPN`.
4. Repetir uma ligação com seleção automática. Registar cada protocolo tentado, resultado e origem; confirmar que a aplicação não envia comandos de escrita nem transforma ausência de resposta em sucesso.
5. Para cada serviço aplicável da tabela, executar apenas leitura explícita. Registar resposta positiva, NRC/negativa, sem dados, timeout ou erro de trama como estados distintos. Testar serviços e modos não disponíveis apenas com simulador, nunca os forçar no veículo.
6. Desligar e voltar a ligar uma vez, e executar uma leitura após a reconexão. Confirmar que nenhuma resposta ou ECU da sessão anterior aparece na sessão nova.
7. Repetir cada combinação protocolo/adaptador/SO três vezes. Se os resultados divergirem, marcar `INCONCLUSIVE` e preservar evidência anonimizada suficiente para reproduzir, sem aumentar prazos nem repetir comandos sensíveis.
8. Submeter a matriz atualizada com uma linha por combinação: protocolo, serviço, adaptador/modelo, firmware, SO/build, seleção manual/automática, resultado, repetição, tempo, origem ECU, tipo de erro e link para registo redigido. Marcar `HARDWARE_VALIDATED` apenas para a combinação observada e identificada.

Resultados possíveis: `PASS_READ_ONLY`, `UNSUPPORTED_CONFIRMED`, `NO_RESPONSE`, `TIMEOUT`, `NEGATIVE_RESPONSE`, `MALFORMED`, `DISCONNECTED` ou `INCONCLUSIVE`. A ausência de resposta não confirma incompatibilidade; uma falha de aquisição não equivale a zero nem a ausência de ECU. O proprietário deve rever os dados redigidos e confirmar as condições antes de fechar F03.05.12 ou #28.
