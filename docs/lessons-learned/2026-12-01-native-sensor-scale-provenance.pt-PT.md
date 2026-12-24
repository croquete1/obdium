# AUTO-013 — Escalas dos sensores na aplicação nativa e identificação da ECU de origem

[English](2026-12-01-native-sensor-scale-provenance.md)

Data de 2026-12-01. Prioridade P0 para publicar medições MAP/MAF fiáveis. Estado IN_PROGRESS — problema de integração documentado. Falta validar a mitigação na aplicação e a integração completa com a sessão. Relacionado com F03.08, F05.01, F22.05, [#21](https://github.com/croquete1/obdium/issues/21), [#26](https://github.com/croquete1/obdium/issues/26), [#33](https://github.com/croquete1/obdium/issues/33).

## Evidência e âmbito

- Main analisada em `4ba62051fd3014df2704b3db1517ff71dba164b1`.
- Proposta nativa [#106](https://github.com/croquete1/obdium/pull/106), revisão `0ef1973958c5f5e2787594471ff7e373d555d2c0`. `backend/core/src/live_data.rs::LivePid::decode_data` usa as escalas predefinidas de MAP/MAF. `adapter_connection.rs::read_live` pede uma medição sem evidência de configuração da mesma sessão. O suporte de 0B/10 não determina a escala aplicável.

- O descodificador configurado isolado [#104](https://github.com/croquete1/obdium/pull/104), revisão `7db9e7e68c710671bb10c583979a135b93460758`, fornece os cálculos do perfil histórico e a correspondência por ECU. Falta comprovar a proveniência na sessão em tempo real. O precursor [#103](https://github.com/croquete1/obdium/pull/103) valida os dados de configuração. As propostas aguardam integração e aceitação.

- Fontes técnicas anteriores registadas em #33 — SAE J1979 MAY2007, tabelas B60/B61 ([historical copy](https://www.autonerdz.com/yabbfiles/Attachments/1979v3.pdf#page=145)). [ISO 15031-5:2006 text](https://studylib.net/doc/27478766/iso-15031-5%255b1%255d) confirma a relação MAP/MAF. Estas referências históricas não comprovam conformidade atual com J1979-DA. Verificar a edição aplicável e os direitos de redistribuição antes de ampliar o suporte. Não se importaram código de terceiros nem tabelas de especificações.

## Contrato de prevenção

1. Reutilizar `backend/core/src/pid_support.rs::PidInventory` ou a respetiva interface CAN para descoberta sequencial 00, 20, 40. Seguir os indicadores de continuação de cada ECU separadamente, sem os agregar. Rejeitar respostas em falta, duplicadas, inesperadas, malformadas ou de serviço incorreto.

2. Preservar o estado Unknown do inventário existente para intervalos por consultar. Qualquer inferência a partir de uma cadeia de continuação terminada exige contrato justificado e regressão próprios. Não classificar silenciosamente um PID desconhecido como sem suporte.

3. No perfil histórico aplicável, 4F fornece os máximos configuráveis de MAP e de oxigénio de banda larga e razão de equivalência. 50 fornece o máximo de MAF. Distinguir zero explícito ou valor predefinido verificado, falta de suporte comprovada, configuração suportada, suporte desconhecido e configuração falhada, ausente ou malformada.

4. Associar a configuração à ECU exata (incluindo a largura do identificador CAN), veículo, protocolo, geração da sessão e perfil aplicável. Limpar a configuração e os históricos associados ao reinicializar, restabelecer a ligação, repetir a deteção, desligar ou substituir a sessão. Rejeitar respostas tardias.

5. Reutilizar o descodificador validado de #104 quando compatível. Evitar duplicar fórmulas de escala em Slint. Conservar dados originais, evidência de configuração, unidades canónicas e origem. Enquanto a escala aplicável estiver por determinar, impedir a publicação de números, pontos de gráfico e indicações falsas de sucesso.

6. Como mitigação imediata, rejeitar a aquisição nativa de 0B/10 antes do envio com erro tipado de escala por determinar. Explicar a limitação na seleção e na interface de sessão. Preservar os seis PID da proposta não afetados e os testes unitários dos cálculos predefinidos. Não ocultar a falha nem classificar os sensores como sem suporte do veículo.

7. Sem repetições automáticas, comandos de escrita, dependências adicionais ou serviços em linha obrigatórios. Qualquer consulta adicional de capacidades ou configuração deve ser explícita, limitada, apenas de leitura e associada à sessão.

## Matriz de regressão sintética proposta, sem execução nesta fase

| Caso | Contrato esperado |
| --- | --- |
| 7E8: MAP 41 0B 7F, 41 4F 00 00 00 4D | Valor configurado histórico de 383,490196 kPa em vez dos 127 kPa predefinidos |
| 7E8: MAF 41 10 E2 90, 41 50 64 00 00 00 | Valor configurado histórico de 885,023270 g/s em vez dos 580 g/s predefinidos |
| Configuração explicitamente a zero | Escala original do PID apenas com evidência válida e verificada da mesma sessão |
| Configuração ausente ou suporte desconhecido | Escala por determinar, sem publicação numérica ou inserção no histórico |
| 41 40 00 03 00 00 | Bits de suporte dos PID 4F e 50 ativos para a ECU que respondeu |
| 41 40 00 02 00 00 | Bit do PID 4F ativo e do PID 50 inativo para a ECU que respondeu |
| Falha de continuação, origem duplicada, serviço ou PID errado | Rejeitar sem inferir a configuração predefinida |
| 7E8 e 7E9 comunicam máximos distintos | Cada medição usa os dados da sua ECU |
| Identificador CAN normal e alargado com o mesmo valor numérico | Não associar endereços de larguras diferentes |
| Reinicialização, nova ligação ou deteção e resposta de configuração antiga | Invalidar a evidência anterior e nunca publicar na sessão nova |
| Proteção temporária para 0B e 10 | Sem pedido ao transporte, erro tipado e sem ponto no gráfico |
| Seis PID em tempo real não afetados | Manter disponíveis o envio explícito existente e a escala correta |

Todos os dados anteriores são sintéticos. Usar delimitação de tramas correta nos testes de transporte. Testar a aquisição em produção, a seleção e o histórico além do descodificador isolado. Comparar RED/GREEN quando viável e executar rustfmt oficial na versão fixada, Clippy estrito, testes do núcleo e da pré-visualização e CI Windows/Linux na revisão efetiva de integração. A validação física continua separada.

## Outra observação preventiva

O descodificador nativo em tempo real reconhece apenas NO DATA/NODATA em maiúsculas, enquanto a prontidão usa comparação ASCII sem distinguir maiúsculas de minúsculas. Verificar a normalização efetiva no transporte antes de uniformizar a classificação de erros. Testar texto exato, mistura de maiúsculas e minúsculas e texto malformado. Nunca equiparar dados malformados arbitrários a NO DATA explícito. Trata-se de uma proposta de regressão separada.

## Coordenação e verificação

Ver [initial finding](https://github.com/croquete1/obdium/pull/106#issuecomment-7329622168) e [proposed mitigation](https://github.com/croquete1/obdium/pull/106#issuecomment-7329673632). Esta alteração documental preserva as reservas de trabalho ativas em protocolos e Slint. Não se reivindicam alterações na aplicação, compilações, testes de hardware, revisão independente ou integração. Os resultados da proposta não se transferem para uma futura revisão de integração. A correção completa continua em aberto.
