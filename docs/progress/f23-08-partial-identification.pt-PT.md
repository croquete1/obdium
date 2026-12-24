# F23.08 — Identificação parcial do veículo

[English](f23-08-partial-identification.md)

IN_PROGRESS · [#161](https://github.com/croquete1/obdium/issues/161) · [#168](https://github.com/croquete1/obdium/pull/168)

Uma análise pode terminar sem a leitura de prontidão prevista após uma nova verificação das capacidades. O simulador retirou a indicação de suporte antes da leitura de prontidão e ainda devolveu duas medições em tempo real. A classificação anterior indicava um resultado completo.

O ScanReport regista agora as leituras omitidas ou indisponíveis e considera também as respostas em falta das ECU. A interface Slint só aplica esta classificação no fim da análise. A ordem dos pedidos, os limites de tempo e o tratamento das interrupções mantêm-se.

O teste skipped_readiness_after_reprobe_keeps_later_measurements_partial falhou antes da correção e passou depois. Passaram os testes do núcleo em Linux sem rede, o Clippy do núcleo com avisos tratados como erros, 88 testes Slint e o teste de arranque da janela em Xvfb. O contentor não dispunha do serviço de definições XDG. Os resultados dos executores Windows e Linux devem constar do PR. A validação física continua pendente no #28.
