# AUTO-030 — Integridade das medições compostas de temperatura

[English](2026-12-03-auto-030-coolant-integrity.md)

2026-12-03. IN_PROGRESS. F03.08/F05.01, #21/#26/#33. Base b661da9930f1db7d139c3de1d0a53bee8aa0ff92.

PID 67, temperatura do líquido de refrigeração — três bytes de dados da aplicação, bits de suporte 0 e 1, temperaturas B e C independentes com desvio de -40. Os métodos anteriores podiam produzir -40 °C a partir de um componente ausente. Exigir SID, PID e comprimento exatos, rejeitar indicadores de suporte desconhecidos neste perfil documentado e preservar zero válido, -40, 215 e a ausência independente de suporte por sensor. Mantêm-se o método e a API anteriores e o pedido existente. Sem recurso à temperatura do óleo nem novos comandos ao veículo. Três regressões criadas cobrem suporte, posições independentes, limites, dados malformados e conversão para Fahrenheit de dados disponíveis. Mantém-se a regressão da origem do óleo. Sem execução local.

Comparação das fontes
- https://www.dashlogic.com/docs/technical/obdii_pids enumera C como sensor 2 do PID 67 mas repete B na fórmula. A fonte é internamente incoerente. Não copiar a expressão.

- https://pelican.clutch.engineering/cars/saej1979/parameters indica que ECT_2 ocupa os bits 16–23 dos dados.

- https://phprell.github.io/obd-diag/en/technik/pids.html especifica de forma independente C - 40 para o sensor 2. O PID 68 tem seis posições IAT, três por bancada de cilindros, com bits de suporte 0..5 e dados B..G.

- https://obd2pid.com/pids descreve o PID 68 como sensor duplo igual ao 67. Esta simplificação contraditória não fundamenta um descodificador universal.

- https://www.csselectronics.com/pages/obd2-pid-table-on-board-diagnostics-j1979 permite comparar as posições independentes dos bytes.

Suporte futuro explícito por perfil — 68 com sete bytes de dados, 77 com quatro temperaturas do arrefecedor de ar de sobrealimentação e indicadores, 78/79 com quatro campos EGT independentes de 16 bits por bancada e máscara de suporte, nove bytes de dados cada. São descrições de perfis de fontes secundárias, sem aceitação normativa ou em hardware. Em particular, 68 e 78/79 exigem remontagem completa pelo transporte. Não truncar a uma trama CAN. Distinguir IAT, ECT, EOT, CACT e EGT sem inferir a posição dos sensores pelos valores. Sem ativação automática ou sondagens adicionais nesta correção.

Regra 22 — Rust/rustfmt fixados e Docker indisponíveis localmente. Exigir verificação prévia remota alternativa e CI completa. Manter o rascunho. Sem RED/GREEN local, teste físico ou integração. Coordenar engine.rs com #135/#136/#142, a versão nativa #143 e a proveniência do óleo #80 sem alterar revisões ativas. Para reverter, desfazer o commit.
