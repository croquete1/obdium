# Evidência de calibração CAN no modo 09 — 2026-12-01

[English](2026-12-01-mode09-calibration-evidence.md)

AUTO-016 / F05.05, parte de #33. Base 4ba62051.
Referências — [obd-diag services](https://phprell.github.io/obd-diag/en/technik/dienste.html), [I CAN Hack OBD-II](https://icanhack.nl/knowledge-base/diagnostics/obd-ii/), [py-obdii Mode 09](https://py-obdii.readthedocs.io/en/latest/api/modes/mode_09.html).

- No modo 09 em CAN, os InfoType 04 e 06 usam serviço positivo 49, contagem e registos fixos CALID de 16 bytes ou palavras CVN de 4 bytes. Validar contagem e comprimento exatos. Preservar ECU de origem, ordem dos registos, palavras duplicadas e zeros iniciais. Rejeitar respostas negativas, de tipo incorreto ou incompletas sem aceitar sucesso parcial.
- Conservar os bytes CALID originais sem presumir convenções de preenchimento ou texto. Apresentar o CVN hexadecimal com oito algarismos. Um CVN comunicado não constitui assinatura fidedigna nem comprova autenticidade da calibração.
- Cinco funções de regressão sintéticas cobrem remontagem, contagem, comprimento, zeros iniciais, separação de ECU, resposta incorreta e transações incompletas ou negativas. Sem novas dependências ou E/S.
- Falta verificar a origem na mesma sessão entre transações, a associação CALID/CVN e a coerência das contagens, os formatos anteriores, a apresentação e a aquisição em tempo real. Sem emparelhamento automático ou alegação de autenticidade. Pendentes formatação com versão fixada, CI, revisão e aceitação física.

## Seguimento — coerência entre respostas

- Acrescentar uma comparação isolada de duas respostas CAN recolhidas. Exigir conjuntos iguais de respondentes (incluindo a largura do identificador CAN) e igual número de registos por ECU. Preservar separadamente ambas as listas ordenadas. Nunca inferir autenticidade ou correspondência por posição. Cabe ao chamador garantir o mesmo veículo, sessão e perfil de endereçamento. A função não comprova estas condições.
- Cinco funções de regressão sintéticas adicionais cobrem respondentes em ordem diferente, ECU em falta ou adicionais, contagens divergentes, identidade de 11/29 bits e origem tipada da falha. Total de dez novas funções de regressão. Continuam pendentes a aquisição em tempo real, a associação à sessão e a validação física.
