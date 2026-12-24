# Lições de engenharia

[English](README.md) · [Documentação](../README.pt-PT.md) · [Plano](../ROADMAP.md)

## 2026-12-16

- [Correlação entre pedidos de DTC e sessões — 2026-12-16](2026-12-16-dtc-session-correlation.pt-PT.md)

## 2026-12-10

- [Transferência do trabalho bloqueante da sessão para fora do executor assíncrono — 2026-12-10](2026-12-10-blocking-io-off-executor.pt-PT.md)
- [Agrupamento de pedidos de leitura idempotentes — 2026-12-10](2026-12-10-coalesce-read-requests.pt-PT.md)
- [Um único agendador de leituras em tempo real por sessão — 2026-12-10](2026-12-10-single-live-poll-scheduler.pt-PT.md)

## 2026-12-09

- [Resultados da leitura de DTC por serviço na interface anterior — 2026-12-09](2026-12-09-dtc-scan-outcomes.pt-PT.md)
- [Leitura de DTC com o descodificador tipado por ECU na interface anterior — 2026-12-09](2026-12-09-legacy-dtc-typed-path.pt-PT.md)
- [Tarefas de leitura em tempo real associadas à sessão ativa — 2026-12-09](2026-12-09-live-polling-ownership.pt-PT.md)
- [Registo único dos recetores de pedidos de sessão — 2026-12-09](2026-12-09-session-listeners-once.pt-PT.md)

## 2026-12-05

- [Preservar a falha de diagnóstico durante o encerramento](2026-12-05-session-primary-failure.pt-PT.md)

- [Evidência da repetição de leituras com AT-SPI](2026-12-05-atspi-repeat-sample-evidence.pt-PT.md)
- [Inicialização nativa e controlo da atualidade dos dados do processo de trabalho](2026-12-05-native-reset-and-worker-bound.pt-PT.md)

## 2026-12-03

- [Legendas calibradas do gráfico — 2026-12-03](2026-12-03-calibrated-chart-labels.pt-PT.md)
- [Disposição compacta da bancada — 2026-12-03](2026-12-03-compact-workbench-layout.pt-PT.md)
- [Legendas fiéis e resultados de diagnóstico coerentes — 2026-12-03](2026-12-03-diagnostic-presentation.pt-PT.md)
- [Evidência visual nativa — 2026-12-03](2026-12-03-native-visual-evidence.pt-PT.md)
- [Adaptação da bancada ao tamanho da janela — 2026-12-03](2026-12-03-responsive-workbench.pt-PT.md)
- [Apresentação dos resultados e contraste do gráfico — 2026-12-03](2026-12-03-result-presentation.pt-PT.md)
- [Navegação, campos e gráfico partilhados da bancada — 2026-12-03](2026-12-03-shared-workbench.pt-PT.md)
- [Foco da navegação na bancada — 2026-12-03](2026-12-03-workbench-navigation-focus.pt-PT.md)
- [AUTO-021 — Caudal mássico de combustível, significado do tempo de funcionamento e precisão dos contadores](2026-12-03-engine-rate-counter-integrity.pt-PT.md)
- [AUTO-022 — Proveniência dos DID do fabricante e leituras incorretas da vida útil do óleo](2026-12-03-oem-did-provenance.pt-PT.md)
- [AUTO-020 — Distinção entre valores de PID válidos, campos indisponíveis e respostas em falta](2026-12-03-pid-value-state-integrity.pt-PT.md)

## 2026-12-02

- [AUTO-019 — PID 74, rotação do turbocompressor e suporte dos campos](2026-12-02-turbocharger-rpm-pid74.pt-PT.md)

## 2026-12-01

- [Identificação após reinicialização do adaptador — 2026-12-01](2026-12-01-adapter-reset-identification.pt-PT.md)
- [Integridade das leituras de sobrealimentação e escape — 2026-12-01](2026-12-01-boost-exhaust-reading-integrity.pt-PT.md)
- [Política de preenchimento na receção ISO-TP — 2026-12-01](2026-12-01-isotp-receive-padding-policy.pt-PT.md)
- [Registos de monitorização em CAN bruto no modo 06 — 2026-12-01](2026-12-01-mode06-raw-monitor-records.pt-PT.md)
- [Evidência de calibração CAN no modo 09 — 2026-12-01](2026-12-01-mode09-calibration-evidence.pt-PT.md)
- [AUTO-013 — Escalas dos sensores na aplicação nativa e identificação da ECU de origem](2026-12-01-native-sensor-scale-provenance.pt-PT.md)
- [AUTO-013 — Escalas dos sensores por ECU](2026-12-01-configured-sensor-scaling.pt-PT.md)
- [Integridade da configuração dos sensores e das leituras dos pedais — 2026-12-01](2026-12-01-sensor-configuration-integrity.pt-PT.md)
- [Leituras de sondas de oxigénio de banda estreita — 2026-12-19](2026-12-01-validated-oxygen-evap-readings.pt-PT.md)

## 2026-11-30

- [Prevenção de compilações duplicadas ao marcar um PR como pronto — 2026-11-30](2026-11-30-ci-ready-duplicate-builds.pt-PT.md)
- [Avaliação da formatação como pré-requisito da matriz de CI da aplicação de computador (F01.03)](2026-11-30-desktop-format-first-candidate.pt-PT.md)
- [Responsabilidade pelo recetor de pedidos de leitura de DTC — 2026-11-30](2026-11-30-dtc-read-listener-ownership.pt-PT.md)
- [Separação entre capacidades registadas e leituras em tempo real (F22.05)](2026-11-30-native-capability-presentation.pt-PT.md)
- [Preservação das capacidades por ECU na interface nativa (F22.05)](2026-11-30-native-capability-snapshot.pt-PT.md)
- [Filtragem dos sensores disponíveis com base nas capacidades registadas da ECU (F22.05)](2026-11-30-native-offline-sensor-selection.pt-PT.md)
- [Verificação local do VIN em Slint (F22.06)](2026-11-30-native-offline-vin.pt-PT.md)
- [Nova verificação do prazo no momento da receção (F22.05)](2026-11-30-native-worker-receipt-deadline.pt-PT.md)
- [Apresentação idempotente do catálogo de PID — 2026-11-30](2026-11-30-pid-catalog-idempotent-render.pt-PT.md)
- [Publicação do estado de disponibilidade do catálogo de PID — 2026-11-30](2026-11-30-pid-catalog-ready-publication.pt-PT.md)
- [Ciclo de apresentação do catálogo de PID — 2026-11-30](2026-11-30-pid-catalog-rendering.pt-PT.md)
- [Independência entre a seleção da aplicação e os valores predefinidos dos controlos (F22.05)](2026-11-30-slint-selection-ownership.pt-PT.md)
- [Verificação da ascendência real dos ramos encadeados antes de iniciar trabalho dependente](2026-11-30-stacked-base-preflight.pt-PT.md)
- [Utilização de uma única marca temporal na admissão de tarefas pelo processo nativo](2026-11-30-worker-admission-timestamp.pt-PT.md)

## 2026-11-29

- [Conhecimentos de engenharia de diagnóstico automóvel — 2026-11-29](2026-11-29-automotive-diagnostic-knowledge.pt-PT.md)
- [Intervalos sequenciais de capacidades CAN — 2026-11-29](2026-11-29-can-pid-range-chain.pt-PT.md)
- [Evidência de capacidades do PID 20 em CAN — 2026-11-29](2026-11-29-can-pid20-capability.pt-PT.md)
- [Relatório de capacidades por ECU — 2026-11-29](2026-11-29-capability-report.pt-PT.md)
- [Registo inicial das capacidades associado à ligação — 2026-11-29](2026-11-29-connection-pid00-checkpoint.pt-PT.md)
- [Inventário do PID 00 do modo 01 por ECU — 2026-11-29](2026-11-29-ecu-pid00-inventory.pt-PT.md)
- [Recolha explícita e limitada de capacidades — 2026-11-29](2026-11-29-explicit-pid-collection.pt-PT.md)
- [Conhecimentos de engenharia de fontes externas — 2026-11-29](2026-11-29-external-engineering-knowledge.pt-PT.md)
- [Divergência nas declarações de dependências do núcleo sem interface — 2026-11-29](2026-11-29-headless-manifest-drift.pt-PT.md)
- [Continuação dos intervalos de capacidades em protocolos anteriores — 2026-11-29](2026-11-29-legacy-pid-range-chain.pt-PT.md)
- [Consulta limitada dos resultados de envio para a main — 2026-11-29](2026-11-29-main-push-evidence-polling.pt-PT.md)
- [Responsabilidade pelo recetor do catálogo de PID — 2026-11-29](2026-11-29-pid-listener-ownership.pt-PT.md)
- [Descodificação da prontidão dos monitores a partir de uma única resposta — 2026-11-29](2026-11-29-readiness-single-can-snapshot.pt-PT.md)
- [Apresentação da prontidão e registo tipado do estado — 2026-11-29](2026-11-29-readiness-typed-presentation.pt-PT.md)
- [Associação do temporizador de vigilância à sessão — 2026-11-29](2026-11-29-watchdog-session-ownership.pt-PT.md)

## 2026-11-26

- [2026-11-26 — Configuração inicial da CI, formatação e valores provisórios de diagnóstico](2026-11-26-bootstrap-ci.pt-PT.md)
- [Medições de PID com validação](2026-11-26-checked-pid-values.pt-PT.md)
- [Segurança na apresentação dos dados de freeze frame](2026-11-26-freeze-frame-safety.pt-PT.md)
- [Prazo absoluto de receção do adaptador](2026-11-26-serial-receive-deadline.pt-PT.md)

- [Lições sobre o catálogo e a identificação F23 — 2026-12-09](2026-12-09-f23-catalogue-lessons.pt-PT.md)
