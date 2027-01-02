# OBDium — Roadmap de desenvolvimento e auditoria técnica

[English](ROADMAP.en.md)

[Plano operacional](#6-roadmap-operacional) · [Migração Slint](#f22--migração-nativa-slint) · [Entregas](#7-entregas-e-gates) · [Histórico](roadmap-history.md)

**Baseline:** 2026-11-25 · **Repositório:** `croquete1/obdium` · **Licença:** GPL-3.0  
**Upstream:** https://github.com/provrb/obdium · **SHA auditado:** `fdaef0a3bdc293b1621e1b2f96b482fba7e4ee69`  
**Estado:** planeado; nenhum item de implementação está concluído por efeito deste documento.  
**Objetivo:** alternativa open-source ao OBD Auto Doctor Premium, começando por diagnóstico OBD-II/EOBD normalizado fiável e evoluindo para funções de oficina. Não implica equivalência universal a equipamentos de diagnóstico OEM.

## 1. Princípios e limites

- Manter Rust, Tauri 2, SQLite, VIN offline, PIDs personalizados, modo demo e licença GPL-3.0. Plataformas ativas: Windows e Linux. Desde 01/12/2026, macOS Intel/ARM fica temporariamente **BLOCKED (âmbito suspenso)**; preservar código e evidência histórica, sem novos testes obrigatórios, desenvolvimento específico ou distribuição macOS. A retoma exige decisão revista e nova aceitação por plataforma. Preservar autoria e histórico do upstream; cumprir licenças de dependências e dados distribuídos.
- Melhorar incrementalmente, sem reescrita total. TypeScript/Vite e React são propostas a validar por decisão arquitetural, não pré-requisitos para corrigir o motor.
- Offline por defeito; sem conta, telemetria obrigatória, IA obrigatória ou subscrição. Dados pertencem ao utilizador. Sem ativação de serviços pagos sem autorização explícita.
- Separar capacidades OBD genéricas de funções OEM/UDS. Disponibilidade depende do veículo, ECU, protocolo, adaptador e plataforma. Nunca apresentar um PID/ECU como suportado sem evidência.
- Operações de leitura por defeito. Escritas e ativações exigem confirmação explícita, precondições documentadas, política de autorização no backend, exclusão mútua, auditoria e testes físicos. Não implementar manipulação de odómetros, contorno de imobilizadores/gateways, desativação de sistemas de emissões ou programação indiscriminada.
- Uma falha, timeout ou ausência de dados nunca é equivalente a zero ou a uma aprovação. DTC não prova que uma peça está avariada. Alertas não substituem avaliação técnica.
- Dados OEM e normas: obter informação de fontes legítimas/licenciadas; não copiar bases, código, textos ou interface proprietários do produto de referência.

## 2. Baseline verificada

- Última release identificada: [v1.5.1](https://github.com/provrb/obdium/releases/tag/v1.5.1), publicada em 09/06/2026; ativos macOS atualizados em setembro segundo [autor](https://github.com/provrb/obdium/issues/37#issuecomment-5622965294).
- Último commit main consultado: [10/09/2026](https://github.com/provrb/obdium/commit/fdaef0a3bdc293b1621e1b2f96b482fba7e4ee69). Último comentário do autor entre os consultados: [10/10/2026](https://github.com/provrb/obdium/issues/41#issuecomment-6103409841). O projeto não estava arquivado; atividade recente sobretudo da comunidade. Não assumir abandono definitivo.
- Três últimas execuções observadas falharam: [run 34507299894](https://github.com/provrb/obdium/actions/runs/34507299894), [run 34505664605](https://github.com/provrb/obdium/actions/runs/34505664605), [run 34505066945](https://github.com/provrb/obdium/actions/runs/34505066945). Causas exatas dos jobs ainda por diagnosticar.
- Estrutura atual: `backend/src` (motor, PID, bridge, replay, VIN), `frontend/` (HTML/CSS/JS), `.github/workflows/publish.yml`, bases SQLite e dados demo. Sem workflow dedicado de PR nem diretório de testes identificado na árvore auditada; inventariar testes inline antes de concluir que não existem.
- PRs upstream [#42](https://github.com/provrb/obdium/pull/42) e [#43](https://github.com/provrb/obdium/pull/43) abertas no momento da auditoria. O autor da PR #42 relata testes BMW F30/OBDLink EX; não são testes independentes nossos. Rever patches efetivos (não apenas descrições), preservar autoria e adicionar regressões. Não integrar automaticamente comandos UDS de escrita.

## 3. Comparativo de funcionalidades

Legenda: **E** = implementação identificada/documentada, sem certificação física; **P** = parcial, defeituosa ou cobertura por validar; **N** = não identificada na auditoria; **?** = informação insuficiente. Auto Doctor: **F/P** = Free e Premium; **P** = Premium; **L/P** = Free limitado e Premium; **?** = não confirmado pelas fontes. Funcionalidades podem variar por plataforma/veículo. IDs Fxx remetem para as fases abaixo.

| Funcionalidade | OBDium atual | OBD Auto Doctor | Fase |
|---|---|---|---|
| DTC confirmados (03) | P | F/P | F04 |
| DTC pendentes (07) | N | F/P | F04 |
| DTC permanentes (0A) | P | F/P | F04 |
| Apagar DTC/MIL (04) | P | P | F04 |
| Freeze Frame (02) | P | P | F04 |
| Partilha/exportação de diagnóstico | E (JSON) | F/P | F08 |
| Pesquisa de DTC | P (base de descrições; pesquisa global a verificar) | F/P | F04 |
| DTC específicos de fabricante | P (cobertura por validar) | P | F10 |
| Readiness desde reset | P | F/P | F05 |
| Readiness ciclo atual | N | F/P | F05 |
| Testes de oxigénio (05, quando aplicável) | N | P | F05 |
| Resultados monitores internos (06) | N (stubs) | P | F05 |
| Ativação de serviços (08) | N | P | F11 |
| Contadores IUPR (09) | N | P | F05 |
| Sensores em tempo real (01) | E/P (cobertura a medir) | L/P | F03/F05 |
| Gráficos em tempo real | E | L/P | F07/F08 |
| Grelha de gráficos | P | P | F08 |
| Histogramas | N | P | F08 |
| Exportar gráficos como imagem | N | P | F08 |
| Registar sensores com timestamps e CSV | N | P | F08 |
| Protocolo e requisitos OBD | E/P | F/P | F05 |
| Nome/descrição por ECU | P | F/P | F03/F05 |
| VIN (09) | P (parsing a corrigir) | P | F05 |
| CALID (09) | N | P | F05 |
| CVN (09) | N | P | F05 |
| Número de série de motor | N | P | F05 |
| Homologação/norma de emissões | N | P | F05 |
| Múltiplas ECUs OBD normalizadas | P | F/P | F03 |
| Gasolina/diesel | E/P | F/P | F05 |
| Unidades métricas/imperiais | E | F/P | F07 |
| Consola técnica | E (restringir escritas) | P | F06/F11 |
| Log de dados/comunicação | E (replay JSON) | P | F08 |
| USB/serial | E/P | Sim | F06 |
| Bluetooth Classic via COM virtual | P (problemas reportados) | Sim | F06 |
| Bluetooth Classic nativo | N | Sim, conforme SO | F06 |
| BLE | N | Sim, conforme SO/adaptador | F06 |
| Wi-Fi/TCP | N | Sim | F06 |
| Windows | E/P | Sim | F01/F12 |
| macOS Intel/ARM | E/P | BLOCKED — suspenso temporariamente | F01/F12 |
| Linux | E/P | Sim — plataforma ativa | F01/F12 |
| Android/iOS | N | Sim (funcionalidades variam) | F13 |
| PT-PT e internacionalização | N | Idiomas por confirmar | F07 |
| VIN detalhado offline (vPIC) | E/P | ? | F09 |
| PIDs personalizados/Mode 22 | E/P | ? | F10 |
| Reprodução offline determinística | P (aleatória) | ? | F02/F08 |
| Código aberto | GPL-3.0 | Comercial/proprietário | Todas |
| Histórico por veículo e relatórios PDF de oficina | N | ? | F09 |
| Comparação de sessões antes/depois | N | ? | F09 |
| Alertas, estatísticas e perfis de painel | N/P | ? | F08 |
| API/CLI e plugins | N | ? | F12 |

Fontes do comparativo consultadas em 25/11/2026: [planos atuais](https://www.obdautodoctor.com/pricing/), [funcionalidades](https://www.obdautodoctor.com/features/), [parâmetros suportados](https://www.obdautodoctor.com/help/articles/supported-obd-parameters/), [protocolos](https://www.obdautodoctor.com/help/articles/supported-obd-protocols/), [adaptadores](https://www.obdautodoctor.com/help/articles/supported-obd-adapters/), [requisitos de sistema](https://www.obdautodoctor.com/help/articles/system-requirements/), [histórico Linux](https://www.obdautodoctor.com/release-notes/linux/), [contadores IUPR](https://www.obdautodoctor.com/tutorials/understanding-in-use-performance-tracking-counters/). O produto documenta mais de 126 parâmetros powertrain (não um objetivo de contagem cega), até seis séries sobrepostas e até quatro gráficos independentes; validar cobertura, qualidade e desempenho. A coluna '?' não equivale a ausência de funcionalidade.

## 4. Registo de erros e riscos

Estado de base em 25/11/2026: todos abertos; o estado atual está na tabela a seguir. **C** = confirmado por inspeção do código; **R** = risco a reproduzir; **U** = reportado por upstream/comunidade. P0 bloqueia release fiável, P1 importante, P2 evolução. Links relativos ao SHA baseline, não à main mutável. Cada item exige teste que falha antes da correção e passa depois, quando aplicável.

| ID | Prioridade/evidência | Problema e localização | Correção e aceitação |
|---|---|---|---|
| BUG-001 | P0 C/U | [`obd.rs:655-701`](https://github.com/provrb/obdium/blob/fdaef0a3bdc293b1621e1b2f96b482fba7e4ee69/backend/src/obd.rs#L655-L701): limpeza de RX após envio descarta resposta rápida (#42). | Limpar apenas antes de nova transação quando adequado; teste fake transport com resposta imediata, tardia e parcial. |
| BUG-002 | P0 C/U | [`diagnostics.rs:424-529`](https://github.com/provrb/obdium/blob/fdaef0a3bdc293b1621e1b2f96b482fba7e4ee69/backend/src/pid/diagnostics.rs#L424-L529): split textual de 43/4A, trimming e concatenação incorretos. P143C reportado como C0A01 (#43). | Parser binário por protocolo/ECU/serviço, contagem e padding validados; fixtures com 43 no payload, vários DTC/ECU, zeros legítimos e frames incompletos. |
| BUG-003 | P0 C | `bridge/events.rs:339-363` só consulta 03/0A; `frontend/scripts/events.js:281-329` chama aos restantes pendentes. | Tipos Confirmed/Pending/Permanent; consultar 07 separadamente, preservar status e ECU; teste com mesmo DTC nos três estados. |
| BUG-004 | P0 C | `frontend/scripts/features.js:15-33` anuncia limpeza antes da resposta; `bridge/events.rs:365-371` ignora resultado. | Confirmação explícita, aguardar ACK válido por ECU; falha/timeout/parcial visíveis, reler; nenhum falso sucesso ou limpeza de UI antecipada. |
| BUG-005 | P0 C/R | `response.rs` descarta respostas subsequentes para extrair payload e agrega informação ECU. | Frames estruturados por endereço, serviço, PID, timestamp e qualidade; preservar ECU em cada amostra e DTC. |
| BUG-006 | P0 C | `response.rs:get_component` devolve 0 para byte ausente, panics em hex inválido. | Result/Option tipado; limites e erros explícitos; fuzzing de bytes, ausência != 0. |
| BUG-007 | P1 C | `mid.rs` contém vários `todo!()` em Mode 06. | Implementar leitura/decodificação ou devolver Unsupported sem panic; limites e escalas validados. |
| BUG-008 | P0 C | `tauri.conf.json`: CSP null e schema v1 com Tauri 2; HTML dinâmico em scripts. | CSP restritiva, schema correto, remover sinks perigosos/sanitizar dados e testes de injeção. |
| BUG-009 | P1 C/U | `obd.rs` acoplado a SerialPort; Bluetooth falha (#19/#39/#45), portas virtuais (#38). | Abstração Transport, deteção manual/automática, diagnóstico de permissões; testar USB, SPP, BLE e TCP. |
| BUG-010 | P0 R | `stats.rs` múltiplos loops e mutex partilhado, I/O síncrono em tarefas; contenção/cancelamento por validar. | Worker único por sessão com fila, prioridades, deadlines, backpressure; nenhuma starvation; testar stress/desligar. |
| BUG-011 | P0 C | `.github/workflows/publish.yml` actions antigas, upload/download v3 e publish dependente de release; CI observado vermelho. | Actions mantidas e SHA pinning, dependências Tauri 2 por SO, logs e builds verificados; determinar causa real antes de corrigir. |
| BUG-012 | P0 C | Sem workflow PR dedicado identificado na árvore. | PR/push CI fmt/clippy/test/build, frontend lint/test, security audit; não permitir merge de código sem validação. |
| BUG-013 | P1 C | README 1.5.1 vs Cargo/tauri.conf 1.5.0. | Fonte única e verificação de consistência, tag/manifestos sincronizados. |
| BUG-014 | P0 R | `bridge/events.rs:206-338`, `bridge/mod.rs`: listeners criados a cada ligação e só dois explicitamente removidos; risco de sessões antigas. | Lifecycle único, geração de sessão e cleanup RAII; 100 ciclos conectar/desconectar, sem callbacks duplicados nem comandos para sessão antiga. |
| BUG-015 | P0 C | `obd.rs:655-701` read_until interrompe em erro e pode retornar Ok parcial sem prompt. | Deadline global, tamanho máximo, distinguir timeout/desligado/mensagem truncada; testes de stream incompleto e read zero. |
| BUG-016 | P0 C/R | `obd.rs:813-846` redireciona 01 a 02; `response.rs:get_payload_components` aceita 41/62 mas não 42; frame index ausente no caminho observado. | Mode 02 explícito por ECU e frame, parsing 42 e PID 02 conforme protocolo; não confundir dados live e snapshot. |
| BUG-017 | P0 C | `backend/capabilities/migrated.json`: allow-write-file/remove com scope */**. | Privilégio mínimo, paths selecionados/autorizados e app-data, não permitir remoção arbitrária; testes negativos. |
| BUG-018 | P1 C | `replay.rs:save_request` lê, desserializa e reescreve JSON completo por pedido. | Writer em lote append-only/SQLite, quotas e flush, desempenho não quadrático. |
| BUG-019 | P1 C | `replay.rs` usa expect e converte JSON inválido em vetor vazio, podendo sobrescrever ficheiro. | Preservar original, escrita atómica, recuperação, erros tipados; testes disco cheio, permissões e JSON corrompido. |
| BUG-020 | P1 C | `replay.rs:get_recorded_response` escolhe resposta aleatória por comando. | Replay cronológico determinístico com seed opcional, tempo virtual e fixtures; manter demo aleatória como modo separado se útil. |
| BUG-021 | P2 C | `main.rs:try_load_vpic_database` exige ~1,45 GB descomprimidos. | Medir espaço e startup, carga opcional/lazy, informar requisitos, compressão/shards e migração sem perder dados. |
| BUG-022 | P1 C | `main.rs:try_load_vpic_database` valida tamanho, escreve direto e retorna Ok após falha de copy. | Hash/versão e verificação SQLite, espaço livre, ficheiro temporário + rename atómico, erro real e recuperação após interrupção. |
| BUG-023 | P0 C/R | `diagnostics.rs:408-422` ignora Mode 03 se PID 0101 indicar zero; próprio comentário alerta para >3 DTC. | Consultar por serviço/ECU sem atalho indevido, diferenciar zero e indisponível; regressão com múltiplas ECUs e >3 códigos. |
| BUG-024 | P0 U/R | #42: filtragem de ECU, inicialização STN, STOPPED e montagem ISO-TP/VIN. | Validar patches independentes, 11/29-bit CAN, sequência/length/timeout; comparar com captura conhecida e hardware. |
| BUG-025 | P1 C | `frontend/scripts/events.js:384-389` disponibilidade de monitor apresentada como COMPLETE/NOT COMPLETE. | Distinguir não suportado, incompleto, completo e desconhecido; readiness correto para gasolina/diesel. |
| BUG-026 | P1 R | `lib.rs`: caminhos relativos para bases DTC/Mode22; bundles resolvem recursos de forma distinta. | Resolver através de recursos Tauri/app-data; teste instalado com CWD arbitrário em três SO. |
| BUG-027 | P1 R | `obd.rs:get_vin` usa expect no parse de hex. | Validar mensagem e VIN, nunca panic com resposta externa; testar VIN inválido/parcial/múltiplas ECUs. |
| BUG-028 | P1 R | Base DTC e PIDs específicos podem não distinguir fabricante/motor; [#21](https://github.com/provrb/obdium/issues/21). | Resolver por contexto e proveniência; desconhecido se ambíguo, sem inventar descrição. |
| BUG-029 | P1 U | [#46](https://github.com/provrb/obdium/issues/46) Fedora AppImage; [#16](https://github.com/provrb/obdium/issues/16) incompatibilidade libgcrypt. | Reproduzir em distro suportada, corrigir bundling, validar instalação/arranque e documentar limites. |
| BUG-030 | P1 U | [#41](https://github.com/provrb/obdium/issues/41) documentação incompleta. | Manual e matriz de compatibilidade baseados em testes reais. |

### Estado verificado em 25/12/2026

Verificado contra a `main` `070336a5` e os PRs integrados. PARCIAL e INTEGRADO não equivalem a DONE: os critérios de aceitação da tabela acima, incluindo a validação física, continuam a aplicar-se.

| ID | Estado | Evidência e o que falta |
|---|---|---|
| BUG-001 | PARCIAL | [#4](https://github.com/croquete1/obdium/pull/4) preserva respostas imediatas e rejeita leituras série incompletas. Falta validação com adaptador real. |
| BUG-002 | PARCIAL | [#5](https://github.com/croquete1/obdium/pull/5) e [#195](https://github.com/croquete1/obdium/pull/195) descodificam DTC por ECU sem parser textual (P143C com RED/GREEN). Só CAN clássico com cabeçalhos; outros protocolos por validar. |
| BUG-003 | PARCIAL | [#195](https://github.com/croquete1/obdium/pull/195) e [#196](https://github.com/croquete1/obdium/pull/196) leem 03, 07 e 0A em separado, com estado e ECU por código, na UI Tauri. |
| BUG-004 | MITIGADO | A limpeza legada não está registada nem é enviada (`frontend/tests/dtc-clear-safety.test.mjs`). O Mode 04 com confirmação e ACK por ECU continua em F04.04. |
| BUG-005 | PARCIAL | [#6](https://github.com/croquete1/obdium/pull/6) monta ISO-TP CAN clássico por ECU. Endereçamento não normal e CAN FD excluídos. |
| BUG-006 | PARCIAL | [#169](https://github.com/croquete1/obdium/pull/169) retira o panic de `get_component`. [#348](https://github.com/croquete1/obdium/pull/348) migra os PIDs categóricos 01 1C, 1E e 12 para `checked_pid_data` (ausência é erro, não zero). Falta fuzzing de bytes. |
| BUG-007 | PARCIAL | `mid.rs` já não tem `todo!()`. A apresentação Mode 06 no Slint está IN_PROGRESS (F05.04). |
| BUG-008 | PARCIAL | Schema Tauri 2 e CSP ativa ([#217](https://github.com/croquete1/obdium/pull/217)). Limpeza de gráficos e validação em WebView Windows/Linux por fazer. |
| BUG-009 | ABERTO | Só existe o protótipo DoIP por TCP (`doip.rs`); sem transporte Bluetooth ou TCP/ELM validado. |
| BUG-010 | PARCIAL | [#200](https://github.com/croquete1/obdium/pull/200) termina ciclos de sessões antigas; [#202](https://github.com/croquete1/obdium/pull/202) tira o I/O bloqueante do executor assíncrono; [#203](https://github.com/croquete1/obdium/pull/203) usa um agendador de polling por sessão; [#204](https://github.com/croquete1/obdium/pull/204) agrupa pedidos de leitura repetidos. A coordenação `PAUSE_OBD_COUNT` + espera de 50 ms fica **BLOCKED** até teste em bancada (decisão do proprietário, 25/12/2026). |
| BUG-011 | PARCIAL | `publish.yml` usa actions atuais fixadas por SHA. Nenhuma release candidata publicada e verificada. |
| BUG-012 | PARCIAL | `ci.yml` corre fmt, clippy, testes, build e testes frontend em PR e push. Auditoria de dependências e licenças (F01.05) em falta. |
| BUG-013 | PARCIAL | [#346](https://github.com/croquete1/obdium/pull/346) falha o CI se `tauri.conf.json` e `Cargo.toml` divergirem; [#357](https://github.com/croquete1/obdium/pull/357) recusa uma tag de release diferente dessas versões. Falta fonte única. |
| BUG-014 | PARCIAL | [#68](https://github.com/croquete1/obdium/pull/68), [#198](https://github.com/croquete1/obdium/pull/198) e [#215](https://github.com/croquete1/obdium/pull/215): listeners registados uma vez por janela e desconexão ligada à geração da sessão. Falta o ensaio de 100 ciclos. |
| BUG-015 | PARCIAL | [#4](https://github.com/croquete1/obdium/pull/4), [#214](https://github.com/croquete1/obdium/pull/214), [#341](https://github.com/croquete1/obdium/pull/341) e [#342](https://github.com/croquete1/obdium/pull/342): prazos e cancelamento na escrita e preparação série. Validação física pendente. |
| BUG-016 | PARCIAL | [#197](https://github.com/croquete1/obdium/pull/197) remove o redirecionamento 01→02. Mode 02 explícito por frame e ECU continua em F04.03. |
| BUG-017 | RESOLVIDO (âmbito) | [#48](https://github.com/croquete1/obdium/pull/48): escrita limitada a `$APPDATA/dtc_log.json` e a ficheiros escolhidos pelo utilizador; sem remoção. |
| BUG-018 | INTEGRADO | [#173](https://github.com/croquete1/obdium/pull/173): gravação JSON Lines append-only. Desempenho em sessões longas por medir. |
| BUG-019 | INTEGRADO | [#170](https://github.com/croquete1/obdium/pull/170) e [#173](https://github.com/croquete1/obdium/pull/173): sem panic, escrita atómica e gravação corrompida preservada. |
| BUG-020 | PARCIAL | `ReplayMode::OrderedByRequest` dá replay determinístico ([#133](https://github.com/croquete1/obdium/pull/133)); a escolha aleatória ficou como modo de demonstração separado (`ReplayMode::RandomDemo`). Tempo virtual e seek por fazer. |
| BUG-021 | ABERTO | Base vPIC continua a exigir ~1,45 GB descomprimidos. |
| BUG-022 | PARCIAL | `prepare_vpic_database` não deixa bases parciais. Hash e versão da base por verificar. |
| BUG-023 | RESOLVIDO | A leitura explícita de DTC já não é omitida pela contagem do PID 0101; a contagem inválida é erro, não zero (testes em `obd.rs`). |
| BUG-024 | ABERTO | Depende de validação com hardware (#42). |
| BUG-025 | PARCIAL | Apresentação tipada da prontidão (`frontend/tests/readiness-state.test.mjs`); diesel por validar. |
| BUG-026 | PARCIAL | A app Tauri resolve recursos e dados através de `RuntimePaths` ([#112](https://github.com/croquete1/obdium/pull/112)). `OBD::new()` sem `RuntimePaths` ainda recorre a `./data/` (`lib.rs`). Falta o teste instalado com diretório de trabalho arbitrário. |
| BUG-027 | RESOLVIDO | `get_vin_checked` sem `expect` em resposta externa. |
| BUG-028 | ABERTO | — |
| BUG-029 | ABERTO | — |
| BUG-030 | PARCIAL | Existe `docs/compatibility.md`; manual completo por fazer. |

## 5. Arquitetura-alvo (incremental)

```text
Desktop Tauri 2 (UI tipada, i18n, gráficos)
  -> API interna tipada (comandos/respostas/eventos com session_id)
     -> Session manager / scheduler / safety policy
        -> Protocol core: OBD-II, ELM/STN, ISO-TP, extensões UDS restritas
           -> Transport: Serial/USB, SPP, BLE, TCP, Mock/Replay
        -> Diagnostics: DTC, readiness, MID, VIN, PID registry
        -> Storage: SQLite, migrações, sessões, amostras, relatórios
        -> Rules: alertas explicáveis, sem diagnóstico inventado
```

Possível workspace Rust: `obd-core`, `obd-protocols`, `obd-transport`, `obd-diagnostics`, `obd-storage`, `obd-simulator`, `obd-reports`; `apps/desktop`, `packages/ui`, `packages/shared-types`, `tests/{fixtures,integration,hardware,regression}`. Não criar crates vazias sem benefício; extrair após contratos e testes. Modelos: `Session`, `AdapterCapabilities`, `EcuId`, `Request`, `Frame`, `DiagnosticResult<T>`, `Measurement{timestamp,ecu,pid,value,unit,quality}`, `Dtc{service,status,ecu,code,description,source}`, `Vehicle`, `DiagnosticSession`, `FreezeFrame`, `MonitorResult`. IDs estáveis, erros tipados e unidades canónicas.

## 6. Roadmap operacional

**Estados:** TODO / IN_PROGRESS / REVIEW / BLOCKED / DONE. As caixas por marcar não significam ausência de trabalho: o progresso parcial está nas notas de cada item, no estado dos erros (secção 4) e nos [registos por entrega](progress/). P0 primeiro; P1 após motor fiável; P2 extensões. Um item só fecha com critérios de aceitação, PR e evidências. IDs estáveis para futuras issues; dependências entre fases indicadas.

### Caruspex — prioridades e critérios de aceitação

[Issue #260](https://github.com/croquete1/obdium/issues/260) · Referência fixa [Caruspex 97115b6a](https://github.com/SenseiIssei/Caruspex/tree/97115b6ab43f94383686fbc4d403c981ad47bf1c). **TODO** para os incrementos abaixo. A ordem indica o que avaliar primeiro dentro de cada prioridade. O trabalho e a evidência ficam nos IDs indicados. Mantêm-se os estados, dependências e prioridades originais, incluindo F01 e F22. Não se cria outro catálogo, motor de diagnóstico ou fila de implementação.

**Antes de reutilizar qualquer recurso (F01.05, F10.02).** Consultar a [licença do projeto](https://github.com/SenseiIssei/Caruspex/blob/97115b6ab43f94383686fbc4d403c981ad47bf1c/LICENSE) e os [avisos de terceiros](https://github.com/SenseiIssei/Caruspex/blob/97115b6ab43f94383686fbc4d403c981ad47bf1c/THIRD_PARTY_NOTICES.md). Registar por ficheiro ou conjunto homogéneo a origem primária, revisão, hash, autoria, transformações, licença, compatibilidade com GPL-3.0 e condições de distribuição. Documentar a decisão e a revisão.

- Código e testes MIT confirmados individualmente podem ser candidatos com preservação dos avisos e da licença. Preferir casos sintéticos próprios e validar resultados por fontes independentes.
- Avaliar separadamente OBDb e adaptações CC BY-SA 4.0, incluindo atribuição, indicação de alterações e partilha nos mesmos termos. Verificar também cada contribuição OVMS, evDash, opendbc, DBC, texto DTC, tradução, fonte, imagem e dado OEM. **BLOCKED** para inclusão enquanto faltarem direitos ou obrigações por resolver. Usar alternativas originais quando necessário.
- Reconciliar dados e descodificadores com [#13](https://github.com/croquete1/obdium/pull/13) e descoberta com [#161](https://github.com/croquete1/obdium/issues/161) e [#162](https://github.com/croquete1/obdium/pull/162). O #13 foi integrado em 24/12/2026 só com a descodificação DBC passiva; F14–F21 não estão no roadmap. F23 está em curso. Confirmar o diff integrado antes de reclamar lacunas. As referências a PRs indicam sobreposição, sem presumir aceitação.

#### P0 — provar a fiabilidade antes de otimizar

| Ordem e destino | Incremento | Evidência para aceitar |
| --- | --- | --- |
| 1 · F02.02–04 | Estender o transporte simulado com relógio virtual, ELM/STN, custo por byte e baud rate, reset, atrasos por ECU, intervalos ISO-TP e prompt. Reutilizar o replay de #133 e #154 quando disponível. | Repetir a mesma sequência com respostas imediatas, tardias, truncadas, NO DATA, saturação e quebra de ligação. Comparar comandos, tempos virtuais e eventos publicados. Zero dados da sessão anterior após reconexão. |
| 2 · F03.01–03, F03.05, F03.07 | Separar firmware anunciado, comportamento observado, protocolo confirmado e inventário por ECU no núcleo Rust de #99. Correlacionar erros com #118–122 e #125. | Simular versões contraditórias, resposta negativa, eco e várias origens. Conservar resultados parciais por serviço, origem e instante. Não inferir autenticidade nem ausência de módulo por silêncio. |
| 3 · F03.04, F08.03, F01.03 | Medir pedidos individuais antes de avaliar agrupamento, frequência por PID e contagem aprendida de respostas em leituras suportadas. Invalidar a aprendizagem ao mudar configuração ou sessão. | Comparar pedidos, latência mediana e p95, amostras válidas por segundo, CPU e memória com a mesma carga. Injetar uma ECU tardia ou adicional e adaptadores que rejeitam ou truncam pedidos. Exigir equivalência de origens, valores e erros. Desativar a otimização se não for possível garantir completude. |

Referências para os ensaios — [simulação série](https://github.com/SenseiIssei/Caruspex/blob/97115b6ab43f94383686fbc4d403c981ad47bf1c/crates/caruspex-demo/src/serial_sim.rs), [testes de contagem](https://github.com/SenseiIssei/Caruspex/blob/97115b6ab43f94383686fbc4d403c981ad47bf1c/crates/caruspex-link/tests/count_hint.rs) e [medições reproduzíveis](https://github.com/SenseiIssei/Caruspex/blob/97115b6ab43f94383686fbc4d403c981ad47bf1c/docs/performance.md).

#### P1 — tornar os resultados úteis e verificáveis

| Ordem e destino | Incremento | Evidência para aceitar |
| --- | --- | --- |
| 4 · F03.05.09–11, F06.01–05 | Assistente Slint com capacidades observadas, latência, estabilidade e modo compatível para ELM/STN, USB, SPP, BLE e TCP. | Mostrar o que foi testado, desconhecido ou recusado. Medir sucesso sobre total de tentativas. Confirmar cancelamento e recuperação sem alterações persistentes no adaptador. |
| 5 · F09.01–03, F12.02 | Relacionar VIN/vPIC, geração, ano, motor, transmissão, ficha OBD e dimensões com o catálogo local. Gerar um relatório de cobertura por região, fonte e versão. | Publicar denominadores, lacunas e conflitos. Distinguir presença no catálogo, descodificação simulada e compatibilidade física. Com VIN ambíguo manter diagnóstico genérico (#113, #168). |
| 6 · F04.01–05, F05.02–06, F08.07 | Regras offline explicáveis para DTC, Freeze Frame (#258/#259), readiness (#102), ciclos de condução, Mode 06 e séries temporais. Correlacionar falhas de combustão, correções por banco, lambda, catalisador, MAF/MAP, refrigeração e tensão de 12 V. | Cada hipótese mostra fontes, condições, unidades, instante, limitações e próxima verificação. Testar dados contraditórios, expirados e ausentes. Abster-se quando insuficientes. Nenhuma conclusão automática sobre peça avariada, circulação segura ou aprovação legal. |
| 7 · F09.04–06 | Inspeção de usados e relatório de oficina antes/depois. Confrontar VIN, quilometragens, distância e ciclos desde limpeza, permanentes, monitores, bateria e módulos não lidos. | PDF local PT-PT/EN com Unicode, paginação, gráficos, observações, âmbito e anonimização verificável. Testar módulos substituídos e fontes ausentes. Divergência não prova fraude ou limpeza intencional. |
| 8 · F08.04–07, F12.01 | Analisar viagens, ralenti, consumo, custo estimado, eficiência e tendências sobre as mesmas gravações limitadas de #253. Partilhar cálculos entre UI, exportação e CLI. | Reproduzir perdas de amostras e mudanças de unidades. Excluir intervalos inválidos, explicitar preço e pressupostos e comparar totais em replay, JSON e CSV. |

#### P2 — extensões condicionadas à cobertura comprovada

| Ordem e destino | Incremento | Evidência para aceitar |
| --- | --- | --- |
| 9 · F10.01–04, F10.06 | Associar perfis OBDb, ODX e DDT ao registo existente (#156, #160, #166, #167). Inventariar módulos por perfil exato. Avaliar OBDonUDS separadamente. | Rejeitar fórmulas sem limites, perfis incompatíveis e endereços ambíguos. Testar primeiro gravações sintéticas. Nenhum perfil importado autoriza tráfego por si só. |
| 10 · F10.05, F09.04 | Diesel e híbridos/EV. Correlacionar DPF, EGR, SCR, turbo e EGT com #150/#151. Apresentar SoC, SoH reportado, capacidade, potência, temperaturas, tensões e dispersão por célula, contadores e evolução da bateria. | Validar escala, sinal, unidade e condições por variante. Separar medições, estimativas e valores do BMS. Com células em falta indicar cobertura parcial e impedir conclusões globais indevidas. |
| 11 · F06, F10.03, F12.04 | Avaliar DoIP com #165, SocketCAN, SLCAN, BMW ENET, KKL/KWP1281, VAG TP 2.0 e J2534. Para drivers Windows de 32 bits avaliar processo isolado, origem verificada e IPC restrito. | Matriz por transporte, protocolo, serviço, adaptador, firmware e SO. Testar falhas do driver, limites e desconexão. Exigir revisão específica antes de carregar código nativo externo. |
| 12 · F08.06, F10.01–02 | Descodificar sinais CAN passivos em gravações com DBC autorizados, incluindo perfis EV. | Validar identificadores 11/29 bits, multiplexagem, ordem dos bytes, limites e sobreposições. Demonstrar reprodução sem abrir transporte físico nem transmitir. |
| 13 · F07, F22.05–06 | Vista Slint original da topologia, ficha e localização aproximada dos módulos, com acesso ao diagnóstico por ECU. | Distinguir localização documentada de ilustração. Oferecer lista equivalente, teclado, leitor de ecrã, texto PT-PT/EN e estados independentes da cor. |
| 14 · F10.04, F12.04 | Estudar pesados J1939 em âmbito próprio, com DM1/DM2, SPN/FMI, origem, transporte multipacote e histórico de frota. | Começar com replay passivo de várias origens e pacotes incompletos. Exigir decisão de âmbito e validação específica antes de suporte físico. |

**Última prioridade, fora do compromisso de entrega** — avaliar em F08.06 se há valor num simulador mecânico educativo para comparar gravações com um modelo documentado. Exigir decisão de âmbito, pressupostos, erro medido e execução offline sem acesso ao transporte, escrita ou mapas de ECU.

**Aceitação transversal** — usar os contratos de sessão e cancelamento do núcleo Rust. Limitar a descoberta a leituras autorizadas, com lista explícita de serviços, destinos e parâmetros, prazos e limites de recursos. Excluir comandos sensíveis de descoberta, repetição e recuperação. Preservar F11 separado. Testar com dados sintéticos e negativos em Windows/Linux. Qualquer validação física exigida por F03.05.12 ou F12.04 fica **BLOCKED** até evidência humana autorizada em condições seguras. Não publicar identificadores ou capturas pessoais.

### F01 — Fundação, CI/CD e segurança (P0)
Dependências: nenhuma. Erros 008,011–013,017,026,029.
- [ ] F01.01 Registar upstream SHA, fork completo, remotes, licença e estratégia de sincronização; não reescrever histórico.
- [ ] F01.02 Reproduzir build local e CI, diagnosticar os três runs falhados; corrigir dependências de sistema/GTK/WebKit e packaging com Tauri 2; toolchain Rust fixada e lockfile respeitado.
- [ ] F01.03 CI para PR e push: fmt, clippy, cargo test --locked, build release; matriz ativa Windows x64/Linux x64 (Fedora/Ubuntu instalação); macOS Intel+ARM BLOCKED até retoma do âmbito; checks de frontend e lint Markdown.
- [ ] F01.04 Atualizar actions suportadas, permissões mínimas, pinning por SHA, secrets protegidos; proteger main e evitar execuções de código não confiável com tokens de escrita.
- [ ] F01.05 Auditoria Rust/dependências e licenças (cargo audit/deny), dependabot ou equivalente, SBOM, checksums e pipeline de release com tags; sem assinatura fictícia.
- [ ] F01.06 Corrigir CSP, IPC/HTML e capability scopes; validação de paths, importações, parâmetros e comandos.
- [ ] F01.07 Unificar versão; recursos resolvidos com app-data, instalação limpa e upgrade; rollback documentado.
- [ ] F01.08 Configurar revisão CodeRabbit OSS apenas se gratuita e elegível; sem pagamento nem consumo adicional. Alternativa: revisão manual/CI. Não depender da ferramenta como prova de correção.
- [ ] F01.09 Criar templates PR/issues, CONTRIBUTING, política de segurança e ADRs, regras de publicação, matriz de compatibilidade.
**Aceitação:** CI verde nos SO alvo; instalação/arranque de release candidata verificados; testes negativos de IPC/filesystem; nenhuma despesa autorizada implicitamente; documentação e baseline reproduzíveis.

### F02 — Revisão upstream, testes e simulador (P0; após F01.01)
- [ ] F02.01 Rever patches reais #42/#43, divergências e risco de comandos de escrita; repartir alterações, preservar autoria, testes antes de integrar; não enviar PR upstream sem escopo claro.
- [ ] F02.02 Criar golden fixtures de ELM/STN, eco on/off, headers, prompt, NO DATA, STOPPED, erros, respostas rápidas/lentas, várias ECUs, 11/29-bit CAN e protocolos legados.
- [ ] F02.03 Mock Transport e relógio virtual; replay por timestamp e ordem, cenários reproduzíveis, seed opcional; testar disconnect, latência, perda de frames e corrupção.
- [ ] F02.04 Testes unitários, integração, property/fuzz tests e regressão; fixtures anonimizadas (VIN e identificadores removidos), sem partilha automática.
- [ ] F02.05 Testar regressões DTC P143C, multi-frame VIN, resposta imediata e confirmação de limpeza sem veículo real. Implementar runner hardware opt-in separado de CI.
**Aceitação:** testes determinísticos reproduzem os bugs; qualquer sequência de bytes inválida produz erro tipado, nunca panic; modo demo continua funcional.

### F03 — Motor de comunicação e sessão (P0; F01/F02)

**IN_PROGRESS** · F03.01–02 · [#19](https://github.com/croquete1/obdium/issues/19). A porta série mantém um único pedido pendente. A reinicialização preserva a resposta por ler e o prazo original. A sessão distingue falhas na configuração, no envio e na espera da resposta. O [#351](https://github.com/croquete1/obdium/pull/351) entrou em [102d24fe](https://github.com/croquete1/obdium/commit/102d24fe3134677836bc11c5ed48d6f9805443b4) com [18 verificações de CI aprovadas na main](https://github.com/croquete1/obdium/pull/351#issuecomment-8077210605). Falta validar os tempos dos controladores com adaptadores físicos.

- [ ] F03.01 Interface Transport com open/read/write/close, cancelamento, deadlines, limites de buffer e classificação de erros; preservar backend serial existente.
- [ ] F03.02 Corrigir RX clear e parsing de prompt; transações completas, timeout absoluto, retries limitados apenas para operações idempotentes; distinguir adaptador conectado de ECU comunicante.
- [ ] F03.03 Sessão única com estados disconnected/connecting/ready/degraded/disconnecting; cancelar filas e listeners, rejeitar eventos antigos por session_id; reconectar sem repetir escritas.
  - **IN_PROGRESS** · [#356](https://github.com/croquete1/obdium/pull/356) · [9de87106](https://github.com/croquete1/obdium/commit/9de87106f2501d32e99043ea4426bb4f03d0fe59) · [CI 18/18](https://github.com/croquete1/obdium/pull/356#issuecomment-8078573489). A vista Tauri limpa o VIN, a marca e o modelo ao mudar de ligação. Rejeita eventos de outra sessão e aplica a preferência de privacidade de imediato. Se a alteração não ficar guardada, o VIN permanece parcialmente oculto nessa sessão.
  - **IN_PROGRESS** · [#377](https://github.com/croquete1/obdium/pull/377) · [42e318e3](https://github.com/croquete1/obdium/commit/42e318e3f2ee0f3463a2d73491f1c670e2100636) · [CI 18/18](https://github.com/croquete1/obdium/pull/377#issuecomment-8082169076). Ao voltar a ligar, a vista Tauri rejeita eventos antigos de cartões, gráficos e suporte de PID. Quatro gráficos libertaram os 9 600 recetores em 1 200 ciclos simulados.
- [ ] F03.04 Scheduler único com prioridade, fairness, frequência por PID, batches quando suportados, backpressure e métricas de latência; não bloquear UI.
- [ ] F03.05 Negociação de protocolos, autodeteção/manual, inicialização ELM/STN e quirks de firmware; distinguir respostas 11-bit/29-bit, ISO 9141-2, ISO 14230-4, SAE J1850 e ISO 15765-4 conforme capacidade.
  - [ ] F03.05.01 (P0) Modelar seleção 0 (automática) e protocolos 1–9 com tipos Rust, validar confirmação AT SP, limpar sessão após falha; primeiro módulo e testes em desenvolvimento.
  - [ ] F03.05.02 (P0) Consultar AT DPN depois de resposta OBD positiva e distinguir pedido, configuração reportada e comunicação ECU verificada; rejeitar protocolo manual divergente, não inventar fallback.
  - [ ] F03.05.03 (P1) SAE J1850 PWM 41,6 kbit/s e VPW 10,4 kbit/s: parsing por origem, integridade e serviços aplicáveis.
  - [ ] F03.05.04 (P1) ISO 9141-2, inicialização 5 baud, 10,4 kbit/s: respostas e timings reais.
  - [ ] F03.05.05 (P1) ISO 14230-4 KWP, slow/fast init, 10,4 kbit/s: formato, comprimento, origem e erros.
  - [ ] F03.05.06 (P0) ISO 15765-4, CAN 11/29 bits a 500 kbit/s: integrar F03.06 e PRs existentes.
  - [ ] F03.05.07 (P0) ISO 15765-4, CAN 11/29 bits a 250 kbit/s: mesmas garantias sem assumir velocidade do host.
  - [ ] F03.05.08 (P0) Fixtures determinísticas para nove protocolos e modo auto, falhas de inicialização, timeout, ausência de dados, respostas negativas e múltiplas ECUs.
    - **REVIEW** · [#23](https://github.com/croquete1/obdium/issues/23#issuecomment-8078841476) · F03.05.06–08 / F03.06–07. Com CAN de 29 bits confirmado na sessão, as leituras nativas aceitam o identificador em quatro bytes separados. A porta simulada cobre dados em tempo real, DTC, monitores, PID personalizados e blocos de PID anunciados pelas ECU. Os débitos de 250 e 500 kbit/s são os indicados pelo adaptador simulado. A validação física continua pendente.
  - [ ] F03.05.09 (P1) Capacidades ELM/STN por evidência, não por versão anunciada; separar adaptador, transporte e barramento.
  - [ ] F03.05.10 (P1) Painel de ligação com seleção, protocolo reportado, confirmação ECU, latência medida e erros; dados desconhecidos explícitos.
  - [ ] F03.05.11 (P1) Matriz por protocolo/adaptador/SO/serviço (01/02/03/04/06/07/09/0A quando aplicável); distinguir não suportado, simulado, CI e hardware.
  - [ ] F03.05.12 (P0) Validação física dos nove protocolos com veículos ou bancada apropriada; só leitura por defeito, sem novos comandos de escrita; Mode 04 sujeito à política F04/F11.
  - Referência técnica: [ELM327DSL](https://elmelectronics.com/wp-content/uploads/2020/05/ELM327DSL.pdf), AT SP, AT DP/DPN; configuração reportada não prova ligação ECU. J1939, UDS/OBDonUDS, DoIP, CAN FD, J2534 e KWP1281 ficam como extensões futuras separadas, não como opções ELM equivalentes.
- [ ] F03.06 Parser binário com ISO-TP, sequência, length, timeout e ECU de origem; não misturar frames. Distinguir erros de transporte, resposta negativa, não suportado, indisponível e malformed.
  - **IN_PROGRESS** · [#354](https://github.com/croquete1/obdium/pull/354) · [aaac60e3](https://github.com/croquete1/obdium/commit/aaac60e37bbd76c98b76313075829525ce6e3f59) · [CI 18/18](https://github.com/croquete1/obdium/pull/354#issuecomment-8078388175). O núcleo verifica a origem, a sequência, o comprimento e o conteúdo antes de devolver um VIN único. Em 100 ciclos simulados com CAN de 11 e 29 bits, aceitou as 50 respostas válidas e rejeitou as 50 com sequência incorreta. Cada ciclo enviou um pedido de VIN. Falta validar a abertura da porta no sistema operativo e a ligação USB.
- [ ] F03.07 Descobrir ECUs OBD normalizadas e PIDs suportados por ECU; cache por sessão, sem sondagem OEM indiscriminada.
  - **IN_PROGRESS** · [#360](https://github.com/croquete1/obdium/pull/360) · [57297630](https://github.com/croquete1/obdium/commit/57297630bcefdca7fe27d70ec042027712980f49) · [CI 18/18](https://github.com/croquete1/obdium/pull/360#issuecomment-8078747522). O adaptador nativo exige uma nova sondagem PID 00 após perder a ligação ou falhar a atualização do inventário. Nos 100 ciclos simulados com o mesmo endereço de ECU, nenhum pedido de leitura usou o inventário anterior.
- [ ] F03.08 Resolver valores ausentes/panics (BUG-005/006/010/014/015/024/027), testes de reconexão, stress e memória.
  - **REVIEW** · [#21](https://github.com/croquete1/obdium/issues/21#issuecomment-8095584242) · O leitor antigo de pressão EVAP (PID 32) exige dois bytes de uma única origem CAN válida. A validação do sinal e da escala continua dependente de uma amostra verificada ou de documentação normativa.
  - **IN_PROGRESS** · [#380](https://github.com/croquete1/obdium/pull/380) · [2dd87e21](https://github.com/croquete1/obdium/commit/2dd87e21e00e86daf9596112f7c12175223ec5d4) · [CI 18/18](https://github.com/croquete1/obdium/pull/380#issuecomment-8082276315). Os PID 24–2B exigem uma resposta completa antes de apresentar qualquer das duas séries. Os menus disponibilizam 121 séries. Faltam outros leitores antigos e a validação física.
  - **IN_PROGRESS** · [#388](https://github.com/croquete1/obdium/pull/388) · [d1e7cdff](https://github.com/croquete1/obdium/commit/d1e7cdffac595d74dc8258dedf5b749608f85e22) · [CI 18/18](https://github.com/croquete1/obdium/pull/388#issuecomment-8083073329) · Os PID 14–1B partilham a validação de origem e comprimento CAN. A reprodução ordenada preserva a tensão quando a correção de combustível está indisponível.
  - **IN_PROGRESS** · [#391](https://github.com/croquete1/obdium/pull/391) · [51096b9e](https://github.com/croquete1/obdium/commit/51096b9e971ea8d833810d63663e2ed958690229) · [CI 18/18](https://github.com/croquete1/obdium/pull/391#issuecomment-8084618867) · Os PID 10 e 66 do sensor de massa de ar validam a origem CAN e o comprimento dos dados antes de aplicar as escalas e a máscara de suporte existentes.
  - **IN_PROGRESS** · [#399](https://github.com/croquete1/obdium/pull/399) · [3b708c86](https://github.com/croquete1/obdium/commit/3b708c868a4f959b13c2c40e7e18ffead41068a3) · [CI](https://github.com/croquete1/obdium/actions/runs/51938275520) · O PID 50 exige uma configuração MAF completa. A escala de base deixa o máximo por especificar. O PID 10 mantém um zero medido.
  - **IN_PROGRESS** · [#438](https://github.com/croquete1/obdium/pull/438) · [2ef072eb](https://github.com/croquete1/obdium/commit/2ef072ebba33d0c9872d03498572f6d9ab545ebd) · [CI](https://github.com/croquete1/obdium/actions/runs/51943475354) · Os contadores de distância e tempo (PID 21, 31, 4D e 4E) exigem dois bytes de uma única origem CAN válida e preservam o zero medido.
  - **REVIEW** · [#21](https://github.com/croquete1/obdium/issues/21#issuecomment-8092102968) · O PID 42 exige dois bytes de uma única origem CAN válida antes de converter milivolts em volts. Um zero medido continua válido.
**Aceitação:** 100 ciclos de reconexão no simulador sem duplicação, nenhuma leitura incorreta de resposta rápida, isolamento das ECUs, filas limitadas e validação com USB ELM/STN antes de declarar suporte físico.

### F04 — DTC e Freeze Frame (P0; F03)
- [ ] F04.01 Decodificar 03/07/0A por serviço e ECU, preservar estados, timestamp, raw evidence; não usar contagem 0101 para omitir consulta.
  - **IN_PROGRESS** · [#20](https://github.com/croquete1/obdium/issues/20). O [#466](https://github.com/croquete1/obdium/pull/466) integrou `879ce817` em `688323735a9eb2a2106954ec8da01d746273389a`: o scan CAN pede 03 mesmo com contagem 0101 zero; a validação legada do #389 mantém-se e 07 continua independente. Uma resposta 03 completa sem códigos é zero observado. `NO DATA`, falhas e fontes ECU em falta permanecem distintos; 0A continua sem suporte em protocolos não CAN.
  - **Pós-merge:** os seis workflows de `push` passaram no SHA exato da `main`: [CI](https://github.com/croquete1/obdium/actions/runs/52040063404), [Slint](https://github.com/croquete1/obdium/actions/runs/52040063466), [instalação Linux](https://github.com/croquete1/obdium/actions/runs/52040063423), [core headless](https://github.com/croquete1/obdium/actions/runs/52040063452), [House Rules](https://github.com/croquete1/obdium/actions/runs/52040063406) e [formatação](https://github.com/croquete1/obdium/actions/runs/52040063459).
  - **Integrado:** [#467](https://github.com/croquete1/obdium/pull/467) em `8c3468ced53b09e718032ebcbdf45652ba196cf5`. O relatório conserva `DtcRead` por ECU, estados, payload, fontes em falta, timestamp de conclusão do worker e resultados tipados de falha/timeout, mantendo a projeção de códigos da UI. Cancelamento durante Mode 03 torna o relatório parcial; respostas rejeitadas ficam limitadas a 4.096 bytes em memória e assinalam truncagem. Os seis workflows de push passaram nesse SHA exato: [CI](https://github.com/croquete1/obdium/actions/runs/52075800682), [Slint](https://github.com/croquete1/obdium/actions/runs/52075800741), [instalação Linux](https://github.com/croquete1/obdium/actions/runs/52075800707), [core headless](https://github.com/croquete1/obdium/actions/runs/52075800694), [House Rules](https://github.com/croquete1/obdium/actions/runs/52075800708) e [formato](https://github.com/croquete1/obdium/actions/runs/52075800747). O job alojado de House Rules executou 417/417 testes Python e 72/72 testes de manutenção. A suite global Python local no Windows continua sem validação integral devido à ausência de `/bin/bash` e utilitários Linux; esse ensaio não é reportado como aprovado.
  - **Limite:** F04.01 permanece parcial; a matriz física controlada continua pendente em [#28](https://github.com/croquete1/obdium/issues/28). Evidência bruta fica limitada a 4.096 bytes por resposta DTC rejeitada e pode ser truncada; erros de transporte sem resposta não têm payload bruto.
- [ ] F04.02 Resolver descrições genéricas P/B/C/U, pesquisa local, separação de códigos específicos OEM com contexto, fonte/versão/idioma; não confundir código com diagnóstico conclusivo.
  - **IN_PROGRESS** · [#358](https://github.com/croquete1/obdium/issues/358) · [#468](https://github.com/croquete1/obdium/pull/468) · [#471](https://github.com/croquete1/obdium/pull/471) · [#472](https://github.com/croquete1/obdium/pull/472) · [#475](https://github.com/croquete1/obdium/pull/475) · [#476](https://github.com/croquete1/obdium/pull/476) · [notas de ar secundário](progress/2026-12-27-slint-dtc-secondary-air.pt-PT.md). As fatias integradas cobrem 24 códigos de sensores de oxigénio, quatro EGR, quatro de catalisador e três de EVAP. O novo lote acrescenta notas PT-PT próprias para 34 códigos de ar secundário: a verificação exaustiva P0 passa de 126 para 138 notas, e outras 22 entradas P2 são cobertas pela regressão dedicada. No Windows, 216 testes Slint, Clippy, rustfmt, compilação e smoke nativo sintético passaram; os checks alojados deste lote ainda estão pendentes. A tabela B-5 do relatório TCEQ de agosto de 2026 foi usada só para conferir o agrupamento genérico, sem copiar descrições. A origem/licença do catálogo, revisão editorial técnica independente e aplicabilidade por veículo continuam por validar; F04.02 permanece incompleta.
- [ ] F04.03 Mode 02 com frame index e ECU, DTC associado e dados originais; não substituir valores live por snapshots.
- [ ] F04.04 Mode 04: guardar diagnóstico e avisar perda de Freeze Frame/readiness; confirmação explícita, ACK por ECU, resultado parcial/erro, reler e nunca prometer apagar permanentes. Não repetir automaticamente.
- [ ] F04.05 UI de DTC com filtros, estado, descrição, ECU, contexto, exportação tipada e comparação; causas/sintomas e verificações apenas com fonte validada/licenciada.
**Aceitação:** fixtures de DTC com 43 interno, >3 códigos, vários módulos, duplicados e zeros válidos; Mode 07 distinto; Freeze Frame 42 validado; nenhuma mensagem de sucesso antes da confirmação; teste físico controlado para escrita.

### F05 — Paridade de diagnóstico normalizado (P1; F03/F04)
- [ ] F05.01 Inventariar PIDs SAE J1979/DA suportados e comparar com referência; metadados de serviço, bytes, unidades, scaling, limites e bitmaps; expandir catálogo sem duplicar. Gasolina/diesel e parâmetros adicionais conforme suporte.
- [ ] F05.02 Readiness desde reset e ciclo atual (01/01 e 01/41), diferenças spark/compression, MIL, distância/tempo desde reset, warmups; distinguir unsupported/incomplete/complete/unknown.
- [ ] F05.03 Mode 05 para protocolos aplicáveis; em CAN usar monitores pertinentes do Mode 06.
- [ ] F05.04 Mode 06: descoberta MID/TID, resultado/limites/unidade/scaling, sinal, testes de catalisador, misfire, sensores O2, EGR, EVAP, NOx, partículas etc. quando expostos; retirar stubs ou marcar explicitamente unsupported.
  - **IN_PROGRESS** · O Slint apresenta o índice de pedidos CAN, os dados originais por ECU e seis escalas suportadas. Ver o exemplo de [Mode 06 em gravações completas](progress/2026-12-25-slint-integration.pt-PT.md#mode-06-em-gravações-completas) ([#310](https://github.com/croquete1/obdium/pull/310#issuecomment-8056437606), [#314](https://github.com/croquete1/obdium/pull/314#issuecomment-8057159446), [#315](https://github.com/croquete1/obdium/pull/315#issuecomment-8057522243)).
- [ ] F05.05 Mode 09: VIN, ECU name, CALID, CVN, IUPR, restantes itens normalizados disponíveis (serial do motor/homologação quando suportados), protocolo e norma OBD; montar ISO-TP antes de descodificar.
- [ ] F05.06 Página de emissões e inspeção (sem certificar aprovação legal): monitores, contexto DPF/EGR/SCR/NOx e valores suportados, distinção OEM vs genérico.
**Aceitação:** cada serviço tem fixtures positivas, negativas, não suportadas e truncadas; escalas validadas com especificações autorizadas e medições de referência; matriz de cobertura e comparação publicada.

### F06 — Adaptadores e transportes (P1; F03)
- [ ] F06.01 USB/serial Windows COM e Linux tty/udev; macOS BLOCKED até retoma; seleção manual, baud rate, portas virtuais, permissões e diagnóstico (#19/#38/#45).
- [ ] F06.02 Bluetooth Classic SPP nativo ou porta virtual, descoberta e emparelhamento orientado; BLE GATT com perfis específicos por adaptador e MTU/fragmentação.
- [ ] F06.03 TCP/Wi-Fi com host/porta configuráveis, timeout e reconexão; descoberta opcional limitada, comunicação apenas com dispositivo escolhido.
- [ ] F06.04 ELM327, STN/OBDLink EX/MX+/CX, Vgate/vLinker e clones testados individualmente; identificar firmware/capacidades sem prometer universalidade.
- [ ] F06.05 Assistente de ligação, diagnóstico de erros, teste de latência, log redigido, perfis guardados e matriz adaptador/OS/protocolo.
  - F06.05 / #248: IN_PROGRESS no [#249](https://github.com/croquete1/obdium/pull/249). O arranque Tauri recupera preferências inválidas, valida a porta e a velocidade antes da autoligação e corrige a unidade kPa sem regravar no arranque. Testes frontend simulados em Windows. Validação física pendente.
**Aceitação:** testes fake por transporte; ensaios físicos por método e SO antes de rotular como suportado; desligar adaptador/ignição não deixa tarefas ou UI bloqueadas.

### F07 — Interface e acessibilidade (P1; contratos F03/F04)
- [ ] F07.01 Auditoria UX e design system próprio, navegação Connection/Dashboard/DTC/Readiness/Monitors/ECU/VIN/History/Reports/Settings; manter identidade e ações claras.
- [ ] F07.02 Migrar JS incrementalmente para TypeScript e Vite; decidir React ou alternativa por ADR, sem reescrever tudo. IPC tipado e testes de contrato.
- [ ] F07.03 Layout responsivo desktop, temas claro/escuro, teclado, foco visível, labels e contrastes; reduzir largura mínima atual; sem cor como único indicador de estado.
  - **IN_PROGRESS** · [#514](https://github.com/croquete1/obdium/issues/514) · [PR #517](https://github.com/croquete1/obdium/pull/517) · [59519cd6](https://github.com/croquete1/obdium/commit/59519cd6c8c1cfcdca3b76cc6e8cf96c91d82b7d) · O [monitor Slint](progress/2026-12-28-slint-monitor-ux.pt-PT.md) mostra as quatro leituras e o primeiro gráfico a 960 × 540. A comparação identifica cada série por número e o histograma assinala a posição selecionada. Passaram 243 testes Slint, 88 capturas sintéticas e a verificação de acessibilidade automatizada no Windows. Faltam CI completa, revisão e validação humana de acessibilidade.
  - **IN_PROGRESS** · [#514](https://github.com/croquete1/obdium/issues/514) · [PR #522](https://github.com/croquete1/obdium/pull/522) · [7e655741](https://github.com/croquete1/obdium/commit/7e6557412c9a929112892e2d3aa0251cab2a7d65) · Com um adaptador simulado, o [monitor Slint](progress/2026-12-28-slint-monitor-ux.pt-PT.md) mostra os seis parâmetros antes do arranque e permite alternar entre leituras e ligação. Em pausa, distingue a espera por uma resposta e mantém o cancelamento acessível. Passaram 268 testes Slint e 373 capturas no Windows e 273 testes Slint no Linux. Faltam CI completa, revisão, acessibilidade com utilizadores e validação física.
- [ ] F07.04 i18n PT-PT e inglês primeiro, unidades métricas/imperiais por categoria, formatos de data/número locais; outras traduções comunitárias.
- [ ] F07.05 Dashboard editável: cards, indicadores digitais/analógicos, seleção de PID por ECU, perfis guardados, full screen; distinguir qualidade e dados desatualizados.
- [ ] F07.06 Testes E2E em simulador: ligar, navegar, desconectar, DTC/readiness/exportação, acessibilidade e screenshots.
**Aceitação:** fluxos críticos funcionam sem rato, sem perda de funcionalidades existentes, 1024x768 alvo a validar, dados simulados claramente rotulados; revisão visual e testes E2E.

### F08 — Monitorização, gravações e análise (P1; F03/F07)
- [ ] F08.01 Gráficos em tempo real com pelo menos 6 séries sobrepostas e 4 painéis independentes como alvo de paridade; seleção por ECU, unidades/eixos, zoom, pausa e cursores.
  - **IN_PROGRESS** · [#509](https://github.com/croquete1/obdium/issues/509) · [PR #510](https://github.com/croquete1/obdium/pull/510) · [ee6cabbd](https://github.com/croquete1/obdium/commit/ee6cabbd5ef9c78e400bcde2c7fed0446abeb494) · O [monitor Slint](progress/2026-12-28-slint-live-monitor.pt-PT.md) acompanha leituras por ECU com intervalos configuráveis, quatro painéis, seis séries sobrepostas, cursor, pausa e histogramas. Preserva as escalas verificadas de MAP/MAF nos gráficos e na reprodução. Os testes cobrem 8 000 transações virtuais e a interface Windows. Faltam medições reais por adaptador, ensaio prolongado de memória e aceitação nas duas plataformas.
  - **IN_PROGRESS** · [#514](https://github.com/croquete1/obdium/issues/514) · [PR #527](https://github.com/croquete1/obdium/pull/527) · [83f91a7b](https://github.com/croquete1/obdium/commit/83f91a7bd0227a25b6ceb08d2eb8f6267fc3497b) · [Cursor partilhado na comparação](progress/2026-12-28-slint-comparison.pt-PT.md) do monitor e da cronologia Slint. Até seis séries com 60 amostras cada, correspondência pelo instante exato, lacunas distintas de zero e identificação da série isolada também no PNG. Em simulação local, passaram 282 testes Slint e 453 renderizações no Windows e 287 testes Slint no Linux. Ficam pendentes a CI completa, a revisão independente, a aceitação de acessibilidade e a validação física.
  - **IN_PROGRESS** · [#514](https://github.com/croquete1/obdium/issues/514) · [PR #528](https://github.com/croquete1/obdium/pull/528) · [604ceb7f](https://github.com/croquete1/obdium/commit/604ceb7fefd58db317c74669de7279c487dc8d01) · No [monitor Slint](progress/2026-12-28-slint-comparison.pt-PT.md), fechar os dois painéis a 960 × 540 mantém até seis séries identificadas sob o eixo temporal, com ECU, valor ou ausência de amostra, limites e lacunas. Sem cursor, a legenda inclui o estado e a idade da leitura. Em simulação local no Windows passaram 289 testes Slint, a automatização da interface e 725 renderizações. Ficam pendentes a CI completa, a revisão independente e a aceitação de acessibilidade e de equipamento real.
  - **IN_PROGRESS** · [#514](https://github.com/croquete1/obdium/issues/514) · [PR #529](https://github.com/croquete1/obdium/pull/529) · [2f7654b5](https://github.com/croquete1/obdium/commit/2f7654b592715e8bc95fa89397393cd90849cd34) · [Inspeção dos gráficos Slint](progress/2026-12-29-slint-chart-inspection.pt-PT.md) · No monitor e na reprodução, é possível comparar o mesmo PID em várias ECU, ampliar uma série sem perder a amostra e distinguir uma lacuna de um zero. Histogramas e exportações mostram limites e âmbito. Dados sintéticos locais, 301 testes em Windows e 306 em Linux, 389 capturas por sistema. Ficam pendentes a integração, a revisão, a CI e a validação em equipamento real.
  - **IN_PROGRESS** · [#531](https://github.com/croquete1/obdium/pull/531) · [bce00912](https://github.com/croquete1/obdium/commit/bce0091299a10c18dab52682d2583aa1503d98e0) · [e87ccb97](https://github.com/croquete1/obdium/commit/e87ccb9744862c8ae286db455846281732b61b83) · Os cartões permitem procurar, priorizar e fixar leituras por ECU em direto e em gravações. O mapa permite inspecionar lacunas e extremos sem deslocar a reprodução. O monitor de PID personalizados compara duas ECU e conserva as últimas 60 tentativas por definição, apenas em memória. Os testes usam respostas simuladas. A aceitação física e a revisão independente continuam pendentes.
  - **IN_PROGRESS** · [#531](https://github.com/croquete1/obdium/commit/daf22919e60d306aa8032424155d6d567494eeca) · [#530](https://github.com/croquete1/obdium/commit/36ca550c8aaf5770b20db16fbf8f9412d6feae75) · [#498](https://github.com/croquete1/obdium/issues/498) · A vista Diferença subtrai a segunda ECU à primeira no mesmo pedido. As lacunas indicam pares incompletos. Os seletores distinguem a pré-visualização da opção aplicada. A validação local usou dados simulados.
- [ ] F08.02 Histogramas e mínimo/média/máximo, percentis opcionais; amostras inválidas não entram em estatísticas, timestamp e intervalos claros.
  - **IN_PROGRESS** · [#26](https://github.com/croquete1/obdium/issues/26) · [#531](https://github.com/croquete1/obdium/commit/7b2bccb45c337d1410eb48595266ad2abf19e762) · [#530](https://github.com/croquete1/obdium/commit/6a7ecc3e5343ffe67bd4878cf801bef1569a3558) · [#498](https://github.com/croquete1/obdium/issues/498) · Gráficos com picos e intervalos por par de leituras. Avisos de gravação e OEM. ZIP Windows validado com perfil sintético em duas versões. A captura a 1440×810 passou de 8,90 para 9,65 ms incluindo atualização. A 960×540 passou de 4,34 para 4,70 ms. MSI e NSIS pendentes.
  - **IN_PROGRESS** · [#26](https://github.com/croquete1/obdium/issues/26) · [#531](https://github.com/croquete1/obdium/commit/05b57c76470981eee58fcde28df6c7454b5578b4) · [#530](https://github.com/croquete1/obdium/commit/2daf1d53fa6355a457f5163d65ad430e54e251aa) · [#498](https://github.com/croquete1/obdium/issues/498) · Escala comum nas variações de leituras consecutivas por PID e unidade, pico por centralina e aviso de substituições locais na importação de perfis. Validação local em Windows (514 testes Rust) e Linux (525 testes de scripts).
  - **IN_PROGRESS** · [#26](https://github.com/croquete1/obdium/issues/26) · [#531](https://github.com/croquete1/obdium/commit/8554a82d5060d9b544114b25959ce4016b0386b1) · [#530](https://github.com/croquete1/obdium/commit/8ce656f404622e002d55b1c2a3c775392d79a1e5) · [#498](https://github.com/croquete1/obdium/issues/498) · As séries do mesmo PID e unidade partilham a escala vertical. Transferência de unidades entre instalações Slint sem perfil Tauri e distinção dos erros de exportação. Validação local em Windows (513 testes Rust) e Linux (525 testes de scripts).
  - **IN_PROGRESS** · [#531](https://github.com/croquete1/obdium/commit/390336df36d81cac4829273dbc938969147680d5) · [#530](https://github.com/croquete1/obdium/commit/95559c5302bff72cb0a6c7f4d407648cbcbe7ef6) · [#498](https://github.com/croquete1/obdium/issues/498) · Os cartões mostram a escala de valores e o intervalo temporal. O monitor de PID próprios separa respostas parciais e falhas por definição. Validação local em Windows (511 testes Rust) e Linux (525 testes de scripts).
  - **IN_PROGRESS** · [#531](https://github.com/croquete1/obdium/commit/3959abf1c9203c3f25ac012759dbfbde6a8ea877) · [#530](https://github.com/croquete1/obdium/commit/63982a322de4ba505a9d6f26f2834c4c5c85f3cb) · [#498](https://github.com/croquete1/obdium/issues/498) · Nos cartões fixados do monitor e das gravações é possível explorar valores, tempos, extremos e lacunas. A pesquisa de DTC distingue falhas, avisos e descrições nos cinco pontos de consulta. Validação local em Windows (510 testes Rust) e Linux (525 testes de scripts).
  - **IN_PROGRESS** · [#531](https://github.com/croquete1/obdium/commit/7d6e7f8ef3e535f7929c309a0bcb3320da6dbf63) · [#530](https://github.com/croquete1/obdium/commit/4cf8a5b258c71579e0b50de71bb91ef79c01201e) · [#498](https://github.com/croquete1/obdium/issues/498) · As seis barras de secções distinguem foco e seleção com navegação por teclado. Os PNG apresentam subidas, descidas, valores iguais e pares incompletos por série. Validação local em Windows (509 testes Rust) e Linux (525 testes de scripts).
  - **IN_PROGRESS** · [#531](https://github.com/croquete1/obdium/commit/6be50eb48260d4a583302dddd113e3ad5344faf4) · [#530](https://github.com/croquete1/obdium/commit/e2771dffcf8d79333dddd6d615adfd27e673d3de) · [#26](https://github.com/croquete1/obdium/issues/26) · O PNG assinala a maior variação por série e o tempo decorrido. O perfil portátil inclui as seis unidades guardadas sem porta série nem ligação automática. Validação local em Windows (508 testes Rust) e Linux (525 testes de scripts).
  - **IN_PROGRESS** · [#531](https://github.com/croquete1/obdium/commit/0ffaf1b78c5734d793a079c0e9a30e04ed373975) · [#530](https://github.com/croquete1/obdium/commit/41398bd8dd262ac3c33dcf8cbf1367a39b1cba47) · [#498](https://github.com/croquete1/obdium/issues/498) · Os cartões fixados permitem inspecionar pares, intervalos e extremos. A identificação filtra os alertas por tipo sem ocultar resultados gerais. Validação local com dados simulados em Windows (504 testes Rust) e Linux (525 testes de scripts).
  - **IN_PROGRESS** · [#531](https://github.com/croquete1/obdium/commit/fb87193d31a82dcd753e78d6937b69ea2b74e75d) · [#530](https://github.com/croquete1/obdium/commit/4c20623cbdf66ffc37d41b07f72d0e3ad4e55d74) · [#498](https://github.com/croquete1/obdium/issues/498) · Os cartões mostram variações entre leituras consecutivas em direto e em gravações. Os dados congelados têm filtros por categoria de aviso e ECU. Validação local com dados simulados em Windows (503 testes Rust) e Linux (524 testes de scripts).
  - **IN_PROGRESS** · [#531](https://github.com/croquete1/obdium/commit/5f5412c242ee7c2949e86f0abc77bd2d008a82a3) · [#530](https://github.com/croquete1/obdium/commit/8f62e98532157d9c7d900ce7443c32cbf2d246b7) · [#498](https://github.com/croquete1/obdium/issues/498) · O monitor assinala lacunas por ordem de leitura nos três modos. As gravações mostram seis contagens por origem antes da pesquisa. Validação local com dados simulados em Windows (502 testes Rust) e Linux (524 testes de scripts).
  - **IN_PROGRESS** · [#531](https://github.com/croquete1/obdium/commit/88970b001ddd05c228536bde3e290eb366f0f393) · [#530](https://github.com/croquete1/obdium/commit/9022e774be3d489ef516fbe51c8101a6bb73f02e) · [#498](https://github.com/croquete1/obdium/issues/498) · O PNG do monitor inclui estatísticas e lacunas por PID e ECU na janela exportada. VIN, DTC, prontidão, suporte e leituras partilham indicadores por estado em larguras compactas e alargadas. Ensaios locais com dados simulados, 501 testes Rust em Windows e 524 testes de scripts em Linux.
  - **IN_PROGRESS** · [#531](https://github.com/croquete1/obdium/commit/d435d733eae3885149bd576666f3b98c9ba39389) · [#530](https://github.com/croquete1/obdium/commit/be2f926213b8bffec9f37c2da9b9fef0c1cded6b) · [#498](https://github.com/croquete1/obdium/issues/498) · Os histogramas por ECU e de diferenças mostram cada tentativa válida na respetiva faixa e permitem percorrer ocorrências sem sair do gráfico. A consola separa a resposta da sessão do código em preparação. Windows local com 500 testes Rust e Linux com 524 testes de scripts, sem veículo físico.
  - **IN_PROGRESS** · [#531](https://github.com/croquete1/obdium/commit/7b03a91379f0c46fc3f543a4e7f4cb28f643891a) · [#530](https://github.com/croquete1/obdium/commit/34b2d6418c22317dc22623280dd26bd288ac273d) · [#498](https://github.com/croquete1/obdium/issues/498) · Os gráficos de PID personalizados mostram os quartis observados por ECU e nas diferenças, com navegação até ao pedido. O catálogo permite recuperar de pesquisas sem resultados sem repetir a consulta. Windows local com dados simulados, 499 testes Rust, 72 capturas e UI Automation.
  - **IN_PROGRESS** · [#531](https://github.com/croquete1/obdium/commit/2ea3f8f436a49c3f65cf7827ece60eafd43ecdf9) · [#530](https://github.com/croquete1/obdium/commit/37bc327fdd173ae119da964bf42ece292942399f) · [#498](https://github.com/croquete1/obdium/issues/498) · O zoom entre A e o cursor mantém os mesmos pedidos nas duas ECU, nas estatísticas e nas lacunas. A gravação distingue os limites de trocas e de espaço em texto a partir de 90%. Windows local com dados simulados, 497 testes Rust, 96 capturas e UI Automation.
  - **IN_PROGRESS** · [#531](https://github.com/croquete1/obdium/commit/7758523ae3720b51c2bb2469b9fdb74d8f1d51e5) · [#530](https://github.com/croquete1/obdium/commit/85aafc55f45356702d958fd034023b5baa1517c4) · [#498](https://github.com/croquete1/obdium/issues/498) · A comparação temporal por ECU conserva a tentativa A durante a aquisição, distingue respostas em falta e assinala a expiração. Os botões partilhados ignoram a repetição automática de Enter e Espaço. Testes locais com dados simulados.
  - **IN_PROGRESS** · [#531](https://github.com/croquete1/obdium/commit/6d4e8083d81154653104acc0b76f380fcdee906f) · [#530](https://github.com/croquete1/obdium/commit/57f7d20883edfe5501a9bc380a2ad25cf6446b9b) · [#498](https://github.com/croquete1/obdium/issues/498) · Inspeção das lacunas por tentativa e ECU com saltos para leituras completas. Os campos vazios usam o contraste do tema em repouso. A pesquisa offline de DTC permite limpar o resultado e retomar a escrita. Validação local com dados simulados.
  - **IN_PROGRESS** · [#531](https://github.com/croquete1/obdium/commit/796d45833361d102f026504810576c4d842a0c8c) · [#530](https://github.com/croquete1/obdium/commit/30b027375237010ba32434e2d25a55ad3d7a1a9f) · [#498](https://github.com/croquete1/obdium/issues/498) · Histogramas de PID personalizados por ECU e por diferença. Cada contagem permite inspecionar a última leitura válida do intervalo. Os controlos de seleção distinguem foco e indisponibilidade nos dois temas. Validação local com dados simulados.
  - **IN_PROGRESS** · [#531](https://github.com/croquete1/obdium/commit/4c592349ffd9ff3cdb820e34085fffea3708632e) · [#530](https://github.com/croquete1/obdium/commit/a285a9e3bb648b5853440ed57dcc85ba09164dfd) · [#498](https://github.com/croquete1/obdium/issues/498) · A tabela de PID personalizados apresenta mínimos, médias e máximos por ECU e por par, com lacunas por pedido. Os seletores com pesquisa permitem limpar o filtro sem alterar a opção aplicada. A validação local usou dados simulados.
- [ ] F08.03 Frequência configurável por sensor, downsampling para visualização sem alterar dados brutos, buffer limitado e sessões longas; medir polling/latência por adaptador.
- [ ] F08.04 Logging persistente append-only/SQLite com lote, timestamp e qualidade; recuperação após falha, quotas e rotação; importar requests.json legado sem destruir original.
- [ ] F08.05 Exportar CSV de sensores, JSON estruturado, TXT log e PNG de gráficos, com unidades, ECU, timestamps e metadados; validar escaping/CSV injection e exportações grandes.
  - **IN_PROGRESS** · [#511](https://github.com/croquete1/obdium/issues/511) · [PR #512](https://github.com/croquete1/obdium/pull/512) · [dacba25c](https://github.com/croquete1/obdium/commit/dacba25c5f43d114ce0888b844641ae0dc15e4aa) · O [monitor Slint](progress/2026-12-28-slint-monitor-export.pt-PT.md) exporta históricos em CSV, JSON e TXT e desenha PNG da página atual. O histórico é limitado a 60 medições por série. No Windows passaram 1 120 testes do núcleo, 239 do Slint, automação da janela e instalação portátil. Faltam a validação completa em Linux, a integração e a revisão. A gravação persistente depende de F08.04.
- [ ] F08.06 Replay cronológico, velocidade/seek, comparação de séries, modo simulado sem transporte físico; anonimização antes de partilhar.
  - **IN_PROGRESS** · [#513](https://github.com/croquete1/obdium/issues/513) · [PR #520](https://github.com/croquete1/obdium/pull/520) · [acef8736](https://github.com/croquete1/obdium/commit/acef87365dfd268ebd099fe998ff357f5b7764f2) · [Cronologia Slint](progress/2026-12-28-slint-timed-playback.pt-PT.md) com pausa, velocidade ajustável, navegação por instante e comparação por ECU. A cópia separada conserva os tempos relativos e substitui endereços. Os padrões de condução continuam potencialmente identificáveis. Validação local em Windows e testes Rust em Linux com dados sintéticos. Faltam CI completa, revisão e validação física.
  - **IN_PROGRESS** · [#513](https://github.com/croquete1/obdium/issues/513) · [PR #528](https://github.com/croquete1/obdium/pull/528) · [dea2237e](https://github.com/croquete1/obdium/commit/dea2237ec753dc4a43b70e91094f7d14c0f4d997) · A 960 × 540, a cronologia apresenta as seis séries junto ao gráfico e distingue o instante da leitura, o cursor e a posição de reprodução. A barra do adaptador mantém o estado e o cancelamento. Verificação local com dados sintéticos em Windows, incluindo teclado e escalas de 125 % a 200 %. Resultados por plataforma no PR. Faltam CI completa, revisão e validação física.
- [ ] F08.07 Alertas configuráveis com histerese/debounce, regras explicáveis e contexto; estatísticas de viagens e consumo estimado apenas quando entradas válidas; indicar incerteza.
**Aceitação:** sessão longa (alvo 2h) sem crescimento de memória ilimitado; dados exportados correspondem às amostras originais; sessões corrompidas preservadas; demo reproduzível; benchmark por hardware publicado.

**Progresso parcial — issue #246 / PR #247 (19/12/2026):** `trackGraph()` limpa os valores ao selecionar outro sensor e atualiza imediatamente o eixo para a unidade esperada; uma unidade observada diferente substitui o título e limpa dados incompatíveis. `frontend/tests/graph-samples.test.mjs`: 11/11 PASS em Windows/Node 24.22.3 no commit funcional `895b0f6`. CI exato nesse SHA: [CI 50443766172](https://github.com/croquete1/obdium/actions/runs/50443766172), [pacotes Linux 50443766158](https://github.com/croquete1/obdium/actions/runs/50443766158), [formatação 50443766126](https://github.com/croquete1/obdium/actions/runs/50443766126), [House Rules 50443766169](https://github.com/croquete1/obdium/actions/runs/50443766169) e [evidência main 50443766167](https://github.com/croquete1/obdium/actions/runs/50443766167) passaram. A regressão usa o listener real com Chart simulado; teste manual de desktop NOT_RUN. F08.01 permanece aberta: esta correção não demonstra sessão de 2 h, paridade completa ou benchmark por hardware.

### F09 — Veículos, armazenamento e modo oficina (P1; F04/F08)
- [ ] F09.01 SQLite com migrações transacionais, índices e esquema Vehicle/Session/ECU/DTC/Sample/Report; backup/restore e exclusão/exportação de dados pelo utilizador.
- [ ] F09.02 Garagem local: VIN, marca/modelo/motor/ano, matrícula opcional, quilometragem manual ou suportada, notas e perfis; distinguir valores inferidos/manuais/ECU.
- [ ] F09.03 VIN offline vPIC: validar formato conforme região, cobertura EUA/Europa explicitada, fonte/versão, importação segura e lazy loading; hash, espaço, integridade e instalação atómica. Não impor dígito de controlo norte-americano a todos os VIN europeus.
- [ ] F09.04 Histórico por veículo com sessões, avarias, snapshots e observações técnicas; comparar antes/depois por ECU e timestamp sem confundir mudança de contexto.
- [ ] F09.05 Relatórios PDF próprios, personalizáveis com logótipo/dados da oficina, identificação, escopo do scan, DTC, readiness, sensores, gráficos, limitações, data e técnico; PDF legível em várias páginas, impressão A4, CSV/JSON complementares.
- [ ] F09.06 Modo oficina multi-veículo, pesquisa, filtros, arquivo e perfis; sem dados pessoais obrigatórios, retenção configurável.
**Aceitação:** criar/editar/arquivar veículo, duas sessões comparáveis, backup/restore íntegro, relatório multipágina validado e exportações sem envio externo automático.

### F10 — OEM, PIDs personalizados, diesel, híbridos/EV (P2; F03/F05)
- [ ] F10.01 Registry declarativo de PIDs e DIDs com fórmula segura limitada, tipos, endian, bytes, unidades e proveniência; validar expressão/limites, rejeitar comandos de escrita importados.
- [ ] F10.02 Importar/exportar perfis e biblioteca comunitária versionada, revisão, licenças, assinaturas/hashes e matriz de compatibilidade; sem distribuir informação proprietária não autorizada.
- [ ] F10.03 Suporte Mode 22/UDS de leitura por perfil documentado, endereçamento e descoberta permitidos; separar OBD genérico de diagnóstico OEM. Não assumir que 7E0–7E3 identificam todos os módulos.
- [ ] F10.04 Módulos adicionais (TCM, ABS, SRS, BCM, EPS, HVAC, BMS, TPMS, gateway) apenas quando documentação legítima, hardware e testes comprovam suporte; DPF é sistema, não necessariamente ECU autónoma.
- [ ] F10.05 Perfis diesel (DPF pressão diferencial/carga/estado de regeneração, EGR, SCR/AdBlue, NOx, turbo, combustível, EGT) e híbridos/EV (SoC, temperaturas, tensões e SoH se disponibilizado); rotular estimativas e limites.
- [ ] F10.06 Investigar OBDonUDS/J1979-2 e WWH-OBD/ISO 27145 como projeto separado e dependente de documentação/testes. Não anunciar cobertura universal.
**Aceitação:** pelo menos um perfil por família escolhida com fixtures licenciadas, veículo/adaptador validados, read-only por defeito, fallback unsupported e documentação do que não funciona.

### F11 — Serviços ativos e segurança operacional (P2; F04/F05/F10)
- [ ] F11.01 Mode 08: catálogo allowlist de operações normalizadas suportadas, confirmação específica e precondições documentadas; separar comando e resultado.
- [ ] F11.02 Modelo de risco, permissões, bloqueio de polling concorrente, sessão explícita, timeouts/cancelamento e auditoria por ECU; nunca repetir operação ativa sem consentimento.
- [ ] F11.03 Avaliar operações OEM apenas individualmente com documentação legal, ambiente controlado, avaliação de segurança e validação física. Regeneração DPF, adaptações e outras rotinas potencialmente perigosas ficam bloqueadas até avaliação específica; sem promessas de suporte.
- [ ] F11.04 Consola técnica: leitura permitida, validação e aviso de operações desconhecidas, escritas desativadas por defeito; nenhum bypass de política pelo terminal/IPC/plugin.
**Aceitação:** operação não autorizada/condição desconhecida é recusada, nenhuma execução em demo ou reconexão, auditoria preservada, teste físico aprovado para cada operação. Não declarar equivalência profissional sem validação.

### F12 — Ecossistema, documentação e lançamento (P1/P2; F01–F11 conforme escopo)
- [ ] F12.01 CLI read-only com saída JSON/CSV e simulação; API local opt-in autenticada e limitada se houver caso de uso. Plugins declarativos isolados sem acesso arbitrário a hardware/filesystem; ADR antes de SDK.
- [ ] F12.02 Manual PT-PT/EN, instalação, adaptadores, resolução de problemas, segurança e compatibilidade; retomar documentação upstream #41; contribuição comunitária.
- [ ] F12.03 Instaladores ativos Windows MSI/NSIS e Linux AppImage/deb/rpm conforme suporte; macOS DMG (Intel/ARM) BLOCKED até retoma, checksums/SBOM/licenças, estratégia de atualização e rollback; código assinado apenas se infraestrutura existir.
- [ ] F12.04 Matriz HIL: USB ELM, STN, SPP, BLE, TCP, gasolina/diesel, CAN 11/29 bit e legados disponíveis; registar protocolo, firmware, veículo anonimizado, build e limitações; não testar escritas em circulação.
- [ ] F12.05 Release gates: regressões P0 fechadas, CI verde, testes físicos mínimos e notas de release; beta antes de estável. Contribuir upstream apenas mudanças revisadas/compatíveis, mantendo fork independente.
- [ ] F12.06 Preservação de projeto: mirror Git, cópia de releases/docs/issues quando necessário, plano de sincronização upstream, atribuição e atualização da matriz de paridade.
**Aceitação:** releases reproduzíveis/documentadas em SO suportados, nenhuma P0 aberta no escopo, relatórios de CI/hardware e auditoria; não anunciar suporte onde o hardware ainda é bloqueador.

### F13 — Aplicações móveis (P2 opcional; após desktop estável)
- [ ] F13.01 ADR Tauri 2 mobile vs alternativa, reutilização do core Rust, permissões Android/iOS, limitações Bluetooth Classic iOS, BLE/Wi-Fi, background e bateria.
- [ ] F13.02 UI touch, dashboards, DTC, histórico e exportação local; paridade com desktop apenas quando viável.
- [ ] F13.03 Validação física, requisitos de lojas, assinatura e distribuição; não contratar contas pagas nem publicar automaticamente sem aprovação.
**Aceitação:** apps testadas em dispositivos reais e transportes suportados, limitações explícitas. Não bloquear objetivo de paridade desktop por mobile.

### F22 — Migração nativa Slint

**IN_PROGRESS** · [ADR-001](decisions/ADR-001-slint-migration.md) · [Pré-visualização](../experiments/slint-preview/README.md) · [Evidência](roadmap-history.md)

A 25 de dezembro, a [reconciliação de 50 dos 51 PRs](progress/2026-12-25-slint-integration.pt-PT.md) inclui a verificação local do VIN, os bytes dos quadros congelados por ECU e a seleção manual de medições. O [#127](https://github.com/croquete1/obdium/pull/127) foi encerrado sem integração. O substituto [#287](https://github.com/croquete1/obdium/pull/287) continua aberto em rascunho; as duas conversas de revisão originais continuam por resolver e a base publicada (`c9c8173a`) antecede a `main` atual (`8b74f15b`). Os códigos Mode 01 acompanham os nomes das medições em direto e na reprodução desde o [#308](https://github.com/croquete1/obdium/pull/308). Tauri continua em utilização.

**IN_PROGRESS** · F22.05–06 · O Slint permite consultar [DTC e prontidão por ECU](progress/2026-12-25-slint-integration.pt-PT.md#dtc-e-prontidão-por-ecu) em gravações CAN completas. A prontidão em direto também identifica a ECU de cada monitor e mostra os bytes originais no resumo.

**IN_PROGRESS** · F22.05 · [#473](https://github.com/croquete1/obdium/pull/473) integrado em `cfee9c9d3469ccfc94482992a7e34db47c6adf82`; a monitorização temporária Mode 22 aceita até 32 definições, serializa pedidos e preserva as restantes evidências da sessão. O [#474](https://github.com/croquete1/obdium/pull/474) foi integrado em `d29a93bb0860889f3f29b5ce1998a29efded9e59` e acrescenta leituras Mode 01 condicionadas por suporte da ECU na mesma sessão. Os seis workflows de push passaram nesse SHA exato: [CI](https://github.com/croquete1/obdium/actions/runs/52096775141), [Slint](https://github.com/croquete1/obdium/actions/runs/52096775223), [instalação Linux](https://github.com/croquete1/obdium/actions/runs/52096775225), [core headless](https://github.com/croquete1/obdium/actions/runs/52096775153), [House Rules](https://github.com/croquete1/obdium/actions/runs/52096775144) e [formato](https://github.com/croquete1/obdium/actions/runs/52096775145). O [#475](https://github.com/croquete1/obdium/pull/475) acrescentou três notas EVAP e foi integrado em `8b74f15b1e9e0b27fce59f0dda945ebb54e63140`; CI, Slint, House Rules e formato passaram no push desse SHA. Core headless e instalação Linux não foram acionados pelos filtros de caminhos. Os registos [Mode 22](progress/2026-12-27-slint-custom-pid-monitor.pt-PT.md), [Mode 01](progress/2026-12-27-slint-custom-pid-mode01.pt-PT.md) e [EVAP](progress/2026-12-27-slint-dtc-evap-circuits.pt-PT.md) documentam os limites. F22.05, aceitação global e migração de produção F22.09 continuam incompletas.

**IN_PROGRESS** · F22.05–08 · O [balanço de 26 de dezembro](progress/2026-12-26-slint-parity.pt-PT.md) inclui as leituras individuais nos nove protocolos com respostas simuladas, as seis unidades de apresentação, a exportação de DTC e prontidão e a leitura do perfil PT-PT após instalação e reversão. O Slint permite consultar 41 campos do catálogo vPIC local, instalar a base a pedido e alternar entre a tradução PT-PT e os valores originais. O [balanço da interface](progress/2026-12-26-slint-workbench.pt-PT.md) regista os ensaios de arranque em Windows e Linux, os gráficos por ECU, a leitura do quadro 00, os seletores acessíveis e a reversão entre duas versões da pré-visualização. A validação física fica para o fim.

**IN_PROGRESS** · F22.08 · [#462](https://github.com/croquete1/obdium/issues/462) · A [prova nativa WebView2](progress/2027-01-01-slint-webview.md) verificou leituras, lacunas e capacidade a 100% e 150%. Falta medir a apresentação pelo compositor.

**IN_PROGRESS** · F22.08 · [#462](https://github.com/croquete1/obdium/issues/462) · A [atualização das tendências](progress/2027-01-02-slint-tendencias.md) da #531 preserva a seleção quando os dados coincidem e a precisão do caudal. O p95 melhorou nas duas escalas. A mediana a 960×540 e o executor Windows continuam em aberto.

**IN_PROGRESS** · F22.08 · [#462](https://github.com/croquete1/obdium/issues/462) · A [paridade dos gráficos](progress/2027-01-01-slint-paridade.md) cobre zeros isolados, lacunas, contraste, tempo e revisão de preferências em ecrãs compactos. Falta comparar a latência visível com o Tauri nativo.

**IN_PROGRESS** · F22.08 · [#26](https://github.com/croquete1/obdium/issues/26) · A [validação Windows](progress/2027-01-01-slint-windows.md) cobre a compilação e extração de MSI e NSIS, a sequência transacional e os limites de versão do MSI, vinte arranques com dez perfis isolados, a preservação das unidades entre versões, as escalas de PID, a comparação entre ECU e as lacunas nas escalas de gráficos em direto e gravados. Na [composição Windows de #530 e #531](https://github.com/croquete1/obdium/actions/runs/53148646592) passaram instalação e recusas NSIS, instalação, atualização, reversão e remoção MSI entre versões e arranque comparativo. Faltam CI das PRs e aceitação independente.

**IN_PROGRESS** · F22.08 · [#26](https://github.com/croquete1/obdium/issues/26) · [Validação Linux em conjunto](progress/2027-01-01-slint-linux.pt-PT.md) com duas versões Slint, recuperação DEB, sete ecrãs e medições de arranque. Aceitação Windows e revisão independente pendentes.

**IN_PROGRESS** · F22.05–08 · [#462](https://github.com/croquete1/obdium/issues/462) · A [prova parcial do gráfico](progress/2026-12-27-slint-chart-benchmark.pt-PT.md) mede 45 atualizações por interface sobre a mesma sequência sintética e verifica a retenção exata das 60 posições mais recentes. O frontend legado foi alinhado com o limite do histórico nativo. A [continuação PT-PT](progress/2026-12-27-slint-chart-elapsed-span.pt-PT.md) apresenta no Slint o intervalo monotónico entre a amostra observada mais antiga e a mais recente, por ECU. Os pontos continuam em ordem de leitura e as lacunas não recebem instantes inventados. Não se demonstrou latência visível equivalente num anfitrião Tauri/WebView2 empacotado; #462 mantém-se incompleta.

A prioridade é consolidar F01 e F22 mantendo a aplicação Tauri operacional. F14–F21 não foram adotadas: o [#13](https://github.com/croquete1/obdium/pull/13) foi integrado com a descodificação DBC passiva. O plano F23 foi integrado no [#162](https://github.com/croquete1/obdium/pull/162).

| Âmbito | Critério de passagem |
| --- | --- |
| F22.01–03 | Decisão de arquitetura, compilação isolada e extração do núcleo Rust com paridade verificada |
| F22.04–06 | Sessão e worker tipados, leitura e demonstração, ficheiros, bases locais, traduções e acessibilidade |
| F22.07 | Manter ações sensíveis bloqueadas até revisão e validação específicas |
| F22.08 | Instalação limpa, atualização, arranque offline, desempenho e reversão em Windows e Linux |
| F22.09 | Substituir a interface anterior apenas após paridade, preservação de dados e aceitação independente conforme ADR |

### F23 — Motor de diagnóstico automático multimarca (P1; F01/F03/F22, OEM condicionado por F10)

**Objetivo central:** uma ação «Ligar ao veículo» na aplicação nativa Rust/Slint deve conduzir automaticamente à identificação verificável, descoberta de capacidades, seleção de perfis compatíveis e apresentação adaptativa de diagnóstico de leitura. Sem perfil OEM validado, manter OBD-II/EOBD genérico quando disponível; nunca prometer cobertura universal. Issue [#161](https://github.com/croquete1/obdium/issues/161); especificação e critérios em [Motor de diagnóstico automático multimarca](automatic-multibrand-diagnostics.md). Estado IN_PROGRESS (parcial); não é aprovação dos PRs existentes nem evidência de implementação.

- [ ] F23.01 Orquestrador tipado, cancelável e limitado; reutilizar F03/F22.04.
- [ ] F23.02 Identificação adaptador/protocolo/VIN/ECU e evidência de confiança.
- [ ] F23.03 Inventário de capacidades normalizadas e leitura inicial por ECU.
- [ ] F23.04 Registo OEM neutro e seleção única de perfil validado; origem/versão/hash/licença/identidade.
- [ ] F23.05 Plano de leitura limitado e fallback explícito para diagnóstico genérico; operações OEM adicionais apenas quando verificadas e consentidas.
- [ ] F23.06 Painel adaptativo Slint com estado, origem, qualidade, idade, progresso e cancelamento.
- [ ] F23.07 Cache local opcional por veículo/ECU, revalidação em cada sessão, invalidação e privacidade.
- [ ] F23.08 Aceitação de ponta a ponta com fake transport/replay, testes nativos Windows/Linux e matriz física autorizada.

**Aceitação:** demonstrar o fluxo integrado desde a ligação, incluindo fallback e falhas parciais, ausência de comandos não autorizados, cache obsoleta e sessões substituídas; preservar todos os gates de AGENTS.md. Priorizar a base genérica e integração Slint; aproveitar F03/F04/F05/F07/F09/F10/F22 quando os respetivos slices forem aceites. Não duplicar parsers, orquestradores ou trabalho ativo. Operações sensíveis permanecem em F11/F22.07.

**Evidência em 09/12/2026 (estado IN_PROGRESS, parcial; nenhum item concluído):** CI aprovado não equivale a aceitação. Os PRs abaixo eram rascunhos nessa data. Desde então foram integrados o #166 (19/12), o #13, o #167, o #168 e o #165 (24/12).

| Item | Implementação | Integração | Validação simulada | Validação física |
| --- | --- | --- | --- | --- |
| F23.01 | Uma ação percorre sondagem, VIN, prontidão, leituras normalizadas suportadas e, se comunicados, DTC confirmados, com prazo e cancelamento; opção desligada por defeito para iniciar logo após a ligação ([#168](https://github.com/croquete1/obdium/pull/168)) | Sessão Slint existente; sem pedidos OEM | Veículo simulado; CI completo aprovado no #168 `f60e1a1` e no #167 `e736c93` (registo de 327 modelos), com auditoria de autor da regra 33 publicada em ambos, incluindo testes Rust, núcleo e pré-visualização Slint em Linux e Windows | Nenhuma |
| F23.02 | VIN e endereço da ECU em sessão e em gravações; versão de software (DID F189) só em gravações ([#167](https://github.com/croquete1/obdium/pull/167)) | Slint | Testes sintéticos | Nenhuma |
| F23.03 | Capacidades por ECU e valores normalizados suportados (#168) | Slint | Veículo simulado, CI aprovado | Nenhuma |
| F23.04 | Importadores OBDb (#163), DDT (#152, #153, #155, #159) e registo ([#164](https://github.com/croquete1/obdium/pull/164)) integrados na main; o importador ODX/PDX ([#166](https://github.com/croquete1/obdium/pull/166)) foi entretanto integrado em `d65298c6`. Registo comum com SHA-256, regra de software explícita e comprimento exato (#167) | Núcleo partilhado (#167). Registo incluído com referências a 327 modelos de 33 marcas (todos os modelos OBDb com padrões vPIC), com ECUs CAN de 29 bits (Honda, Acura), 21 elétricos ou híbridos; as definições não são distribuídas. 32 modelos VW, Audi e Porsche também com regras para VIN europeus; onde dois modelos partilham um padrão nos mesmos anos, nenhum é selecionado; padrões sobrepostos entre perfis são retirados | 16 valores de respostas reais publicadas pela OBDb e um PDX de terceiros | Nenhuma |
| F23.06 | Linhas agrupadas por ECU conforme o que o veículo comunica, com idade e estado (#168) | Página «Vehicle and ECUs» | Teste das linhas OEM | Nenhuma |
| DoIP (F23.02) | Cliente só de leitura com prazo por fase e total ([#165](https://github.com/croquete1/obdium/pull/165)) | Nenhuma | Ligação simulada; formatos comparados com python-doipclient (MIT), não com o texto da norma ISO 13400-2 | Nenhuma |

F23.05 e F23.07 IN_PROGRESS (parciais, em #168): sem VIN a página indica o motivo e mantém valores OBD genéricos; memória opcional de capacidades por hash do VIN, protocolo e ECU, desligada por defeito, revalidada em cada sessão e expirada ao fim de 180 dias; e substituída quando o registo de perfis OEM muda. F23.08 IN_PROGRESS (parcial): teste de ponta a ponta com veículo simulado, da identificação à seleção de perfil e à memória (#168); a gravação incluída sem VIN não seleciona perfil (#167). Falta o replay da identificação sobre gravações, que depende do replay determinístico por pedido de [#133](https://github.com/croquete1/obdium/pull/133), para não duplicar esse trabalho; falta também a matriz física (#28). Segurança: serde_json 1.0.157 nos locks do núcleo e do Slint em [#199](https://github.com/croquete1/obdium/pull/199), complementar a #188. Dependências: pilha Slint (#26), já sincronizada com a main através de #99; revisão independente; matriz física (#28). As leituras OEM em veículos através destes perfis não existem e continuam bloqueadas.

Limitações do registo: os padrões de VIN vêm da vPIC (NHTSA). VIN europeus só selecionam perfil para VW, Audi e Porsche, através do código de modelo nas posições 7-8 e do ano na posição 10, declarados por regra; Skoda, Seat e Cupra não estão na vPIC. As referências do catálogo a CAN de 29 bits não comprovam a comunicação física com veículos Honda ou Acura. Continuam por validar o endereçamento estendido (BMW) e os padrões de VIN para Renault, Dacia, Peugeot e Citroën. Faltam definições ODX/PDX de fabricantes com direitos de utilização. A OBDb pede contacto prévio antes de lançar um produto com os seus dados.

22/12/2026 — F23.06 **IN_PROGRESS** · [#161](https://github.com/croquete1/obdium/issues/161) · [#168](https://github.com/croquete1/obdium/pull/168) em ba1dafc. Valores de identificação e perfis OEM em PT-PT e inglês, com unidades e identificadores preservados. Passaram 89 testes Slint, Clippy, smoke bilingue Windows e 94 testes Python Linux offline. O [#154](https://github.com/croquete1/obdium/pull/154) em a528368 preserva o aviso de gravação incompleta no percurso de reprodução. CI confirmada nas bases anteriores [#131](https://github.com/croquete1/obdium/pull/131) (5de111c, 12/12) e [#122](https://github.com/croquete1/obdium/pull/122) (e932760, 18/18). Pendentes validação dos novos candidatos, revisão independente e aceitação em hardware.

23/12/2026 — F23.06/08 **IN_PROGRESS** · O [#168](https://github.com/croquete1/obdium/pull/168) em `2133a57` distingue medição inválida, escala por verificar, falta de resposta e ausência de leituras validadas. As unidades OEM seguem o idioma no resumo e na análise offline. A [CI Slint](https://github.com/croquete1/obdium/actions/runs/51326809302) passou em Windows e Linux. A [matriz do #28](https://github.com/croquete1/obdium/issues/28#issuecomment-7992613658) documenta separadamente as simulações dos nove protocolos no #99 em `d3ab66a`. Faltam os ensaios físicos e a integração na `main`.

## 7. Entregas e gates

| Marco | Escopo | Condição de aprovação |
|---|---|---|
| M0 baseline | F01/F02 | Build e CI reproduzíveis, fixtures e segurança inicial |
| M1 diagnóstico fiável | F03/F04 | P0 do motor/DTC fechadas, regressões e testes físicos mínimos |
| M2 paridade desktop | F05–F08 | Comparativo item a item com cobertura demonstrada, transportes e UI validados; Mode 08 pendente se ainda bloqueado |
| M3 modo oficina | F09 | Histórico, PDF, backup, sessões e privacidade |
| M4 extensões | F10/F11/F12 | Perfis OEM e operações ativas aprovados individualmente; releases verificadas |
| M5 mobile opcional | F13 | Compatibilidade por plataforma demonstrada |

Paridade Premium integral só pode ser declarada quando todas as linhas de referência aplicáveis estiverem implementadas, incluindo Mode 08 com segurança, ou quando as exclusões forem declaradas. Não confundir contagem de funcionalidades com equivalência técnica. Sem prazos ou percentagens inventados.

## 8. Processo de execução para Codex/Claude

1. Ler este roadmap e `git status`, confirmar branch/HEAD reais e upstream, procurar implementações e PRs existentes antes de duplicar trabalho.
2. Selecionar item de maior prioridade desbloqueado. Abrir issue (ou ligar existente) com ID, escopo, evidência, dependências e critérios. PR pequena/atómica; paralelizar apenas trabalho independente sem conflito.
3. Reproduzir bug, adicionar teste, implementar, validar lint/test/build e segurança; não reduzir cobertura para passar CI. Corrigir erros observados e acrescentar regressão.
4. Rever diffs, comentários CI/CodeRabbit/revisores; resolver findings válidos, justificar falsos positivos, reexecutar verificações. Não gastar créditos nem subscrever serviços.
5. Só fazer merge com checks e critérios do item satisfeitos. Hardware em falta = BLOCKED/validação pendente, não DONE; documentação pode avançar em paralelo.
6. Atualizar este roadmap após trabalho real: estado, issue/PR, SHA merge, comandos executados/resultados, limitações, evidência de hardware quando aplicável, riscos e próximas tarefas. Não marcar fases fechadas por percentagens estimadas.
7. Não modificar upstream sem autorização, não apagar código/branches de terceiros e não publicar dados VIN/capturas identificáveis. Preservar licença e fontes de dados.

### Definition of Done

- [ ] Critérios específicos satisfeitos; testes de regressão adicionados e resultados anexados.
- [ ] CI exigido verde no SHA da PR e estado pós-merge verificado; sem panics/erros ocultados introduzidos.
- [ ] Revisão independente; findings críticos/altos resolvidos; documentação, i18n, compatibilidade e licenças atualizadas conforme impacto.
- [ ] Teste físico quando necessário; indicação clara de bloqueios e funcionalidades não verificadas.
- [ ] Roadmap e issue ligados ao commit/PR; nenhum claim de suporte sem evidência.

## 9. Histórico de execução

Consultar os [registos por entrega](progress/) e as [lições de engenharia](lessons-learned/). Os marcos anteriores continuam disponíveis no arquivo.

- <a id="9-estado-inicial-e-limitações"></a>[9. Estado inicial e limitações](roadmap-history.md#9-estado-inicial-e-limitações)
- <a id="estado-consolidado--29112026"></a>[Estado consolidado — 29/11/2026](roadmap-history.md#estado-consolidado--29112026)
- <a id="progresso-verificado--26112026"></a>[Progresso verificado — 26/11/2026](roadmap-history.md#progresso-verificado--26112026)
- <a id="integração-sequencial--26112026"></a>[Integração sequencial — 26/11/2026](roadmap-history.md#integração-sequencial--26112026)
- <a id="f22--migração-nativa-slint-proposta-de-governação"></a>[F22 — Migração nativa Slint (proposta de governação)](roadmap-history.md#f22--migração-nativa-slint-proposta-de-governação)
- <a id="f2203-extraction-and-synchronization"></a>[F22.03 extraction and synchronization](roadmap-history.md#f2203-extraction-and-synchronization)
