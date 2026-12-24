# Integridade das leituras de sobrealimentação e escape — 2026-12-01

[English](2026-12-01-boost-exhaust-reading-integrity.md)

Parte de #21/#33, F03.08/F05.01. Base 4ba62051. Correção independente apenas de leitura, em paralelo com #95.

- O cálculo da pressão relativa de sobrealimentação subtraía a pressão barométrica mesmo quando indisponível (NoData tem valor numérico zero). A conversão de PSI para a mesma unidade devolvia None. Exigir duas medições válidas de pressão absoluta. Normalizar kPa, Pa e PSI separadamente. Preservar depressão, zero real e saída existente em PSI. Não presumir que as leituras são recentes ou provêm da mesma ECU.
- Os PID 2C/2D de EGR e 3C–3F de temperatura do catalisador usavam métodos anteriores de acesso sem validação. Preservar as fórmulas, exigir serviço positivo, PID e comprimento exatos e devolver NoData para dados malformados ou ausentes. Manter as preferências de temperatura.
- Sete novas funções de regressão cobrem pressão ausente ou inválida, depressão, zero e sobrealimentação, unidades diferentes, limites de EGR, entradas EGR malformadas, todas as posições de catalisador e controlos e truncagem no analisador. Apenas dados sintéticos.
- Sem novas dependências, comandos de escrita nem alterações ao transporte ou à interface. rustfmt/cargo/rustc indisponíveis localmente. Faltam RED/GREEN compilados, formatação com a versão fixada, CI Windows/Linux, revisão independente e aceitação em veículo. A identidade da ECU e da sessão continua em #21. Sem alegações de suporte de temperatura dos gases de escape ou rotação do turbo.
