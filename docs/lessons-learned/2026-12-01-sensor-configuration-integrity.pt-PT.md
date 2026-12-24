# Integridade da configuração dos sensores e das leituras dos pedais — 2026-12-01

[English](2026-12-01-sensor-configuration-integrity.md)

Parte de #21/#33, precursor de AUTO-013, F03.08/F05.01. Base 4ba62051.
- Os máximos comunicados pelo PID 4F e as posições da borboleta e do pedal nos PID 47–4B usavam métodos de acesso sem validação. Exigir serviço positivo, PID e comprimento exatos. Preservar fórmulas e unidades. Uma configuração a zero é um dado comunicado, distinto de uma ausência ou de uma escala efetiva.
- Cinco funções de regressão sintéticas cobrem unidades dos campos de configuração, respostas malformadas, truncadas, excessivas ou incorretas, limites das posições e integração do analisador. Sem alterações de dependências, comandos do veículo ou transporte.
- A aplicação dinâmica de escalas requer evidência verificada por ECU e sessão e fórmulas próprias da edição. Esta alteração não implementa essa aplicação nem comprova a proveniência no analisador anterior. Sem aceitação física ou alegação de suporte de freeze frame. Pendentes formatação oficial fixada, compilação, CI e revisão.

## Seguimento — evidência de configuração por ECU

- Acrescentar um descodificador isolado do PID 4F em CAN clássico com o analisador ISO-TP existente, preservando os quatro bytes de configuração e o identificador de origem de 11/29 bits. Rejeitar atomicamente respostas malformadas, inesperadas, negativas ou duplicadas. Nunca presumir a configuração predefinida após uma transação falhada. Quatro regressões adicionais, nove no total do PR. O método escalar anterior mantém-se como ficou após a correção precedente. Sem nova aquisição em tempo real, aplicação de escala ou correlação com a sessão. Exigir nova CI no HEAD exato e revisão independente.
