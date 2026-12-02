# OBDium — Roadmap de desenvolvimento e auditoria técnica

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

Todos abertos. **C** = confirmado por inspeção do código; **R** = risco a reproduzir; **U** = reportado por upstream/comunidade. P0 bloqueia release fiável, P1 importante, P2 evolução. Links relativos ao SHA baseline, não à main mutável. Cada item exige teste que falha antes da correção e passa depois, quando aplicável.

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

**Estados:** TODO / IN_PROGRESS / REVIEW / BLOCKED / DONE. Todos os itens abaixo começam TODO. P0 primeiro; P1 após motor fiável; P2 extensões. Um item só fecha com critérios de aceitação, PR e evidências. IDs estáveis para futuras issues; dependências entre fases indicadas.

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
- [ ] F03.01 Interface Transport com open/read/write/close, cancelamento, deadlines, limites de buffer e classificação de erros; preservar backend serial existente.
- [ ] F03.02 Corrigir RX clear e parsing de prompt; transações completas, timeout absoluto, retries limitados apenas para operações idempotentes; distinguir adaptador conectado de ECU comunicante.
- [ ] F03.03 Sessão única com estados disconnected/connecting/ready/degraded/disconnecting; cancelar filas e listeners, rejeitar eventos antigos por session_id; reconectar sem repetir escritas.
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
  - [ ] F03.05.09 (P1) Capacidades ELM/STN por evidência, não por versão anunciada; separar adaptador, transporte e barramento.
  - [ ] F03.05.10 (P1) Painel de ligação com seleção, protocolo reportado, confirmação ECU, latência medida e erros; dados desconhecidos explícitos.
  - [ ] F03.05.11 (P1) Matriz por protocolo/adaptador/SO/serviço (01/02/03/04/06/07/09/0A quando aplicável); distinguir não suportado, simulado, CI e hardware.
  - [ ] F03.05.12 (P0) Validação física dos nove protocolos com veículos ou bancada apropriada; só leitura por defeito, sem novos comandos de escrita; Mode 04 sujeito à política F04/F11.
  - Referência técnica: [ELM327DSL](https://elmelectronics.com/wp-content/uploads/2020/05/ELM327DSL.pdf), AT SP, AT DP/DPN; configuração reportada não prova ligação ECU. J1939, UDS/OBDonUDS, DoIP, CAN FD, J2534 e KWP1281 ficam como extensões futuras separadas, não como opções ELM equivalentes.
- [ ] F03.06 Parser binário com ISO-TP, sequência, length, timeout e ECU de origem; não misturar frames. Distinguir erros de transporte, resposta negativa, não suportado, indisponível e malformed.
- [ ] F03.07 Descobrir ECUs OBD normalizadas e PIDs suportados por ECU; cache por sessão, sem sondagem OEM indiscriminada.
- [ ] F03.08 Resolver valores ausentes/panics (BUG-005/006/010/014/015/024/027), testes de reconexão, stress e memória.
**Aceitação:** 100 ciclos de reconexão no simulador sem duplicação, nenhuma leitura incorreta de resposta rápida, isolamento das ECUs, filas limitadas e validação com USB ELM/STN antes de declarar suporte físico.

### F04 — DTC e Freeze Frame (P0; F03)
- [ ] F04.01 Decodificar 03/07/0A por serviço e ECU, preservar estados, timestamp, raw evidence; não usar contagem 0101 para omitir consulta.
- [ ] F04.02 Resolver descrições genéricas P/B/C/U, pesquisa local, separação de códigos específicos OEM com contexto, fonte/versão/idioma; não confundir código com diagnóstico conclusivo.
- [ ] F04.03 Mode 02 com frame index e ECU, DTC associado e dados originais; não substituir valores live por snapshots.
- [ ] F04.04 Mode 04: guardar diagnóstico e avisar perda de Freeze Frame/readiness; confirmação explícita, ACK por ECU, resultado parcial/erro, reler e nunca prometer apagar permanentes. Não repetir automaticamente.
- [ ] F04.05 UI de DTC com filtros, estado, descrição, ECU, contexto, exportação tipada e comparação; causas/sintomas e verificações apenas com fonte validada/licenciada.
**Aceitação:** fixtures de DTC com 43 interno, >3 códigos, vários módulos, duplicados e zeros válidos; Mode 07 distinto; Freeze Frame 42 validado; nenhuma mensagem de sucesso antes da confirmação; teste físico controlado para escrita.

### F05 — Paridade de diagnóstico normalizado (P1; F03/F04)
- [ ] F05.01 Inventariar PIDs SAE J1979/DA suportados e comparar com referência; metadados de serviço, bytes, unidades, scaling, limites e bitmaps; expandir catálogo sem duplicar. Gasolina/diesel e parâmetros adicionais conforme suporte.
- [ ] F05.02 Readiness desde reset e ciclo atual (01/01 e 01/41), diferenças spark/compression, MIL, distância/tempo desde reset, warmups; distinguir unsupported/incomplete/complete/unknown.
- [ ] F05.03 Mode 05 para protocolos aplicáveis; em CAN usar monitores pertinentes do Mode 06.
- [ ] F05.04 Mode 06: descoberta MID/TID, resultado/limites/unidade/scaling, sinal, testes de catalisador, misfire, sensores O2, EGR, EVAP, NOx, partículas etc. quando expostos; retirar stubs ou marcar explicitamente unsupported.
- [ ] F05.05 Mode 09: VIN, ECU name, CALID, CVN, IUPR, restantes itens normalizados disponíveis (serial do motor/homologação quando suportados), protocolo e norma OBD; montar ISO-TP antes de descodificar.
- [ ] F05.06 Página de emissões e inspeção (sem certificar aprovação legal): monitores, contexto DPF/EGR/SCR/NOx e valores suportados, distinção OEM vs genérico.
**Aceitação:** cada serviço tem fixtures positivas, negativas, não suportadas e truncadas; escalas validadas com especificações autorizadas e medições de referência; matriz de cobertura e comparação publicada.

### F06 — Adaptadores e transportes (P1; F03)
- [ ] F06.01 USB/serial Windows COM e Linux tty/udev; macOS BLOCKED até retoma; seleção manual, baud rate, portas virtuais, permissões e diagnóstico (#19/#38/#45).
- [ ] F06.02 Bluetooth Classic SPP nativo ou porta virtual, descoberta e emparelhamento orientado; BLE GATT com perfis específicos por adaptador e MTU/fragmentação.
- [ ] F06.03 TCP/Wi-Fi com host/porta configuráveis, timeout e reconexão; descoberta opcional limitada, comunicação apenas com dispositivo escolhido.
- [ ] F06.04 ELM327, STN/OBDLink EX/MX+/CX, Vgate/vLinker e clones testados individualmente; identificar firmware/capacidades sem prometer universalidade.
- [ ] F06.05 Assistente de ligação, diagnóstico de erros, teste de latência, log redigido, perfis guardados e matriz adaptador/OS/protocolo.
**Aceitação:** testes fake por transporte; ensaios físicos por método e SO antes de rotular como suportado; desligar adaptador/ignição não deixa tarefas ou UI bloqueadas.

### F07 — Interface e acessibilidade (P1; contratos F03/F04)
- [ ] F07.01 Auditoria UX e design system próprio, navegação Connection/Dashboard/DTC/Readiness/Monitors/ECU/VIN/History/Reports/Settings; manter identidade e ações claras.
- [ ] F07.02 Migrar JS incrementalmente para TypeScript e Vite; decidir React ou alternativa por ADR, sem reescrever tudo. IPC tipado e testes de contrato.
- [ ] F07.03 Layout responsivo desktop, temas claro/escuro, teclado, foco visível, labels e contrastes; reduzir largura mínima atual; sem cor como único indicador de estado.
- [ ] F07.04 i18n PT-PT e inglês primeiro, unidades métricas/imperiais por categoria, formatos de data/número locais; outras traduções comunitárias.
- [ ] F07.05 Dashboard editável: cards, indicadores digitais/analógicos, seleção de PID por ECU, perfis guardados, full screen; distinguir qualidade e dados desatualizados.
- [ ] F07.06 Testes E2E em simulador: ligar, navegar, desconectar, DTC/readiness/exportação, acessibilidade e screenshots.
**Aceitação:** fluxos críticos funcionam sem rato, sem perda de funcionalidades existentes, 1024x768 alvo a validar, dados simulados claramente rotulados; revisão visual e testes E2E.

### F08 — Monitorização, gravações e análise (P1; F03/F07)
- [ ] F08.01 Gráficos em tempo real com pelo menos 6 séries sobrepostas e 4 painéis independentes como alvo de paridade; seleção por ECU, unidades/eixos, zoom, pausa e cursores.
- [ ] F08.02 Histogramas e mínimo/média/máximo, percentis opcionais; amostras inválidas não entram em estatísticas, timestamp e intervalos claros.
- [ ] F08.03 Frequência configurável por sensor, downsampling para visualização sem alterar dados brutos, buffer limitado e sessões longas; medir polling/latência por adaptador.
- [ ] F08.04 Logging persistente append-only/SQLite com lote, timestamp e qualidade; recuperação após falha, quotas e rotação; importar requests.json legado sem destruir original.
- [ ] F08.05 Exportar CSV de sensores, JSON estruturado, TXT log e PNG de gráficos, com unidades, ECU, timestamps e metadados; validar escaping/CSV injection e exportações grandes.
- [ ] F08.06 Replay cronológico, velocidade/seek, comparação de séries, modo simulado sem transporte físico; anonimização antes de partilhar.
- [ ] F08.07 Alertas configuráveis com histerese/debounce, regras explicáveis e contexto; estatísticas de viagens e consumo estimado apenas quando entradas válidas; indicar incerteza.
**Aceitação:** sessão longa (alvo 2h) sem crescimento de memória ilimitado; dados exportados correspondem às amostras originais; sessões corrompidas preservadas; demo reproduzível; benchmark por hardware publicado.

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

## 9. Estado inicial e limitações

A auditoria foi estática, sobre árvore do repositório, ficheiros selecionados, PRs, issues e runs; não foi uma revisão linha a linha integral nem uma análise de logs de jobs, compilação ou teste físico. O comparativo provém da documentação pública do fornecedor e não de ensaios lado a lado. As prioridades e arquitetura são propostas técnicas a validar. O fork `croquete1/obdium` foi criado pelo proprietário e confirmado com a main inicial no SHA auditado em 25/11/2026. Este documento inaugura o roadmap canónico em `docs/ROADMAP.md`; não implementa correções, não configura CI e não comprova testes físicos. Todos os IDs permanecem abertos até haver evidência.

### Estado consolidado — 29/11/2026

Registo de progresso factual, sem alteração dos critérios, IDs ou regras de governação. Os incrementos abaixo foram integrados e validados após merge; **nenhuma fase completa é declarada DONE**. A revisão/autorizações e os resultados exatos de cada integração estão registados nos respetivos PRs.

| IDs | Incremento integrado | SHA main após merge | CI pós-merge |
|---|---|---|---|
| F22.03 | [#49](https://github.com/croquete1/obdium/pull/49) — pacote experimental Rust headless, sem dependências GUI | `6c0ecbb472ee0c438c575404ed15cbc8761f5989` | [46295138664](https://github.com/croquete1/obdium/actions/runs/46295138664) |
| F01.03 | [#50](https://github.com/croquete1/obdium/pull/50) — verificação da evidência de CI da base | `f88a446b0b085ee509503a702b5061144a1c41cd` | [46297364521](https://github.com/croquete1/obdium/actions/runs/46297364521) |
| F03.03 | [#51](https://github.com/croquete1/obdium/pull/51) — proprietário do watchdog | `dcb4c89d9732b9c7c71f4705f3a69d6c59048f78` | [46303307019](https://github.com/croquete1/obdium/actions/runs/46303307019) |
| F03.07 | [#52](https://github.com/croquete1/obdium/pull/52) — inventário inicial por ECU | `b4873cb952c46068a0ea6deb899177fcd530d01c` | [46307336013](https://github.com/croquete1/obdium/actions/runs/46307336013) |
| F03.07 | [#53](https://github.com/croquete1/obdium/pull/53) — segundo intervalo CAN | `426f364398906e9b61bd4516e4d13c0c99cd1ae0` | [46309689397](https://github.com/croquete1/obdium/actions/runs/46309689397) |
| F03.07 | [#54](https://github.com/croquete1/obdium/pull/54) — continuação CAN sequencial | `5567b18e064553d91759b2d46e8bf18449b37edb` | [46312274523](https://github.com/croquete1/obdium/actions/runs/46312274523) |
| F03.07 | [#55](https://github.com/croquete1/obdium/pull/55) — continuação dos cinco protocolos legados | `b2659948f7cc6d7952044011064081319b084531` | [46315884154](https://github.com/croquete1/obdium/actions/runs/46315884154) |
| F03.03/F03.07 | [#56](https://github.com/croquete1/obdium/pull/56) — checkpoint inicial associado à ligação | `71d3c033a2ab2f9db25c2870fe89c6de2aa952bf` | [46317845311](https://github.com/croquete1/obdium/actions/runs/46317845311) |
| F03.07 | [#57](https://github.com/croquete1/obdium/pull/57) — aquisição explícita e limitada | `243ce54cba2f3c08a2ee21aaa603b77bfb345e86` | [46320582975](https://github.com/croquete1/obdium/actions/runs/46320582975) |

F03.03/F03.07 **IN_PROGRESS**: descodificação dos formatos testados para nove protocolos, aquisição de leitura explícita e isolamento conservador do checkpoint inicial. Não existe ainda cache persistente por sessão, correlação completa de eventos, integração automática na UI ou validação física. O #57 inclui 151 testes de biblioteca e 3 bridge em Linux (CI pré-merge 46319082582), com matriz Windows/macOS e núcleo independente aprovada. F03.05.12 mantém-se aberto.

F01.03/F22.03 **REVIEW (parcial)**: [#58](https://github.com/croquete1/obdium/pull/58) validou paridade das declarações reais Cargo e controlos positivos/negativos no SHA `affa0412be8cdca647dfa41011c635f52171e0f8`, [CI headless 46320625568](https://github.com/croquete1/obdium/actions/runs/46320625568); integrado na main `253eb1fe96aedd86ee37faf7698e203defe64e45` após aprovação de CI final 46321821953, Rustfmt 46321821955 e main evidence 46321821844. CI pós-merge pendente à data deste registo. Não comprova paridade de resolução transitiva ou licenças.

F03.07/F03.05.10 **IN_PROGRESS**: [#59](https://github.com/croquete1/obdium/pull/59) prepara representação por ECU com três estados. No SHA inicial `8199f0db849dd2638bdc2c99ddd2c2c4baa02e5d`, 154 testes de biblioteca + 3 bridge passaram em Linux, mas Rustfmt falhou. No candidato corrigido `a169c6e1f51ccc2e132f3165e1871d3532e5f2c6`, Rustfmt 46322002397 e núcleo independente 46322002391 passaram (154+2 testes Linux), e Linux desktop 141533685584 passou 154+3 testes. Windows/macOS desktop ainda em execução na última observação; sincronização com #58 exige nova matriz. Não há ligação à UI nem aceitação física.

F01.03/F22.03 **IN_PROGRESS (evidência atualizada)**: #58 integrado em `253eb1fe96aedd86ee37faf7698e203defe64e45`; push CI 46323173973, House 46323173963, Rustfmt 46323173976 e núcleo 46323173991 aprovados. [#63](https://github.com/croquete1/obdium/pull/63) integrou descoberta automática dos testes JavaScript em `b6bc3efaacad1d66fa709a0ccd9b27a2a61b23ef`; [push CI 46374901033](https://github.com/croquete1/obdium/actions/runs/46374901033), House 46374901004 e Rustfmt 46374901146 aprovados. 47/47 testes, quatro invocações para uma; duração TAP observada de 563 para 308 ms em execuções distintas, não benchmark global. [#64](https://github.com/croquete1/obdium/pull/64) **experiência encerrada sem merge**: matriz cold-cache 46384619234 aprovada, gravação ignorada nos PRs. Benefício líquido não demonstrado e quota/custos não verificáveis nesta sessão; preservar a branch e só reabrir com evidência de benefício e armazenamento gratuito. Não marcar F01.03 como DONE.

F03.03/F03.07/F03.05.10/F07.06 **IN_PROGRESS**: [#59](https://github.com/croquete1/obdium/pull/59) integrado em `b2d033496483b44b27adcd412cfd5e42f9fe020b`; push CI 46326415024, núcleo 46326415003, House 46326414965 e Rustfmt 46326415032 aprovados. [#60](https://github.com/croquete1/obdium/pull/60) integrado em `c627228dfc9d7236daa6203a5c34ee5c7fd13d92`; push CI 46328815190, núcleo 46328815170, House 46328815200 e Rustfmt 46328815226 aprovados. [#61](https://github.com/croquete1/obdium/pull/61) integrado em `d96635230abc3323f0edd97da37619bd0a30b5a3`; [push CI 46384213126](https://github.com/croquete1/obdium/actions/runs/46384213126), House 46384213129 e Rustfmt 46384213138 aprovados. 49/49 regressões JS no candidato final; remoção de catálogo obsoleto, preservação de linhas personalizadas e renderização literal. [#62](https://github.com/croquete1/obdium/pull/62) integrado em `fa59a35254a8e4f491d37b4df58e7a9d502d6f4d`: publicação automática do catálogo; CI inicial 46384301635 e núcleo 46384301601 aprovados. Execução final [46387638514](https://github.com/croquete1/obdium/actions/runs/46387638514) inicialmente falhou por cancelamento do job macOS 141741879168 (sem logs disponíveis); repetição seletiva 141750283637 passou, 161 testes Rust macOS, zero falhas/ignorados, todos os quatro jobs aprovados. House 46384301629, Rustfmt 46387638364 e main evidence 46387638347 aprovados no HEAD final. Push CI 46392931920, núcleo 46392931835 e Rustfmt 46392931931 pendentes nesta observação; House 46392931864 aprovado. Causa do cancelamento desconhecida; não foi necessária alteração de código. Correlacionar eventos enfileirados por sessão, seleção de gráficos, entrega nativa e aceitação física continuam abertos.

**Lições operacionais (30/11):** no #61 copiar ficheiros sem integrar a ancestralidade real da main provocou falha correta do gate 46375006074; a correção integrou a base com dois pais e validou o diff. No #62 a sincronização foi preparada numa única árvore, verificados os blobs e a ancestralidade antes de atualizar a branch uma vez. Em cancelamentos isolados, consultar os jobs e repetir apenas o job afetado, preservar os resultados bem-sucedidos e exigir o resultado final do mesmo HEAD; ausência de logs não comprova falha de infraestrutura nem de código. Não alterar código ou reduzir controlos para esconder cancelamentos.

F01.06/BUG-017 **BLOCKED (aceitação)**: [#48](https://github.com/croquete1/obdium/pull/48) tem evidência real de seletores e controlos de permissões em Windows/Linux/macOS (matriz [46313587163](https://github.com/croquete1/obdium/actions/runs/46313587163)), bem como regressão simulada de reconexão ([46316055324](https://github.com/croquete1/obdium/actions/runs/46316055324)). Não confundir fixture nativa com ciclo de vida completo da aplicação ou proveniência de eventos do backend; ambos por validar. Não repetir CI por rotina numa branch bloqueada.

F22.01 **BLOCKED (aprovação humana)**: proposta Slint [#14](https://github.com/croquete1/obdium/pull/14) e protótipo [#15](https://github.com/croquete1/obdium/pull/15) continuam separados da aplicação integrada. Sem alteração às regras de arquitetura vigentes. A extração canónica e a aceitação nativa são passos distintos.

### Progresso verificado — 26/11/2026

- F01.02 / F01.05 — **REVIEW (parcial):** [PR #2](https://github.com/croquete1/obdium/pull/2) consolida o lockfile em `backend/`, atualiza os requisitos e incorpora a resolução real de 486 pacotes produzida por `cargo update` no [run 45792986407](https://github.com/croquete1/obdium/actions/runs/45792986407), artefacto 15103627090. `cargo metadata --locked` passou nesse run; blob Git do lockfile importado: `5d1dfd69726472311c68b0eb90f6f521cdad7753`. Tauri 2.12.7, serialport 4.10.1, SQLite 0.37.4, Tokio 1.54.1 e plugins atualizados. Dependabot semanal preparado, ainda não confirmado ativo. Faltam compilação/testes no HEAD final, auditoria de licenças/vulnerabilidades, revisão e migrações incompatíveis (Rand/Evalexpr), além de validação física quando aplicável.
- F01.03 — **IN_PROGRESS:** [PR #3](https://github.com/croquete1/obdium/pull/3) introduz CI locked em Linux, Windows e macOS, Rustfmt, Clippy, testes, build e sintaxe JS. [Run 45793443189](https://github.com/croquete1/obdium/actions/runs/45793443189) observado em fila; não constitui aprovação. PR #2 temporariamente aponta para a branch de CI para validação combinada; retarget para main após integração de #3 e voltar a validar. Nenhum merge efetuado. Mantêm-se pendentes os gates, a matriz completa e a modernização do release.
- F01.09 — **REVIEW (parcial):** [PR #1](https://github.com/croquete1/obdium/pull/1) contém AGENTS.md e CLAUDE.md; não integrada. Nenhum item F01 é marcado DONE nesta atualização.

- F01.03 — **IN_PROGRESS (seguimento):** [CI 45797534369](https://github.com/croquete1/obdium/actions/runs/45797534369): Rustfmt Linux passou; os dois testes Mode 06 e builds Release passaram em Linux/Windows; Clippy falhou por `for_kv_map` em stats.rs:562 e macOS foi cancelado. A [PR #3](https://github.com/croquete1/obdium/pull/3) corrigiu a iteração no SHA `b7b4f064453e40083ad995f33dbf3a6a3dcc5dc9`; validação do novo HEAD pendente. Preview 45797534533 passou. O registo de lições na PR #3 contém causas e evidências. BUG-007 continua parcial: erro tipado em vez de panic, não implementação de Mode 06.
- F01.09 — **REVIEW (seguimento):** [PR #1](https://github.com/croquete1/obdium/pull/1), SHA `d09283bb7537d7cf22d0557bc4fc3dfdc080d203`, acrescenta verificador estrutural House Rules, nove testes e workflow read-only. Execução/branch protection e CodeRabbit não confirmados. Issues desativadas (HTTP 410 na tentativa de criar BUG-004); manter IDs no roadmap até o proprietário ativar Issues. Sem merges ou releases.

- 26/11/2026 — F03.02/F03.08, BUG-001/015 **REVIEW (parcial):** [PR #4](https://github.com/croquete1/obdium/pull/4), [CI 45806415372](https://github.com/croquete1/obdium/actions/runs/45806415372), SHA `062c787eb19f3ba40bda38b6dd6fc0e032fb789a`, passou Clippy, testes e build em três plataformas; Linux executou sete testes Rust. Novo SHA `5c0734e469b6a4e65ef80f450548e4f74e0649d3` acrescenta quatro testes da transação real com porta série simulada (resposta imediata, ordem de limpeza/escrita, falhas de setup/limpeza/escrita e desconexão). Validação desse novo SHA e hardware pendentes. Lição: testes de helper não detetam necessariamente regressões no consumidor; testar a fronteira real de produção. Limite provisório 64 KiB e deadline global/propagação em query/ISO-TP ainda abertos.
- F01.03/F01.05 **REVIEW (parcial):** [CI 45804376625](https://github.com/croquete1/obdium/actions/runs/45804376625), SHA `360a81347d8129f5536ac3885f613f078bd891f8`, passou integralmente na PR #2 com a base de #3; [CI 45804216833](https://github.com/croquete1/obdium/actions/runs/45804216833) de #3 passou Linux/Windows e macOS foi cancelado; solicitado rerun do job macOS 139855065236, sem enfraquecer gates. [House Rules 45804327402](https://github.com/croquete1/obdium/actions/runs/45804327402): 9/9 testes e verificação estrutural aprovados no HEAD de #1. Revisões independentes e merges pendentes. Nenhum resultado anterior é aprovação automática de HEAD novo.

- 26/11/2026 — F01.03/F01.05: [PR #2 CI 45809352372](https://github.com/croquete1/obdium/actions/runs/45809352372) e [PR #3 CI 45804216833](https://github.com/croquete1/obdium/actions/runs/45804216833) (segunda tentativa macOS) passaram integralmente nos HEADs então validados. PR #4, [CI 45811915994](https://github.com/croquete1/obdium/actions/runs/45811915994), SHA `60131ac9e597cd8fd0fdb7fb5187c923b6e43285`: matriz aprovada após correção de lint da fixture; 11 testes Rust já executados no CI anterior. Sem revisão independente ou hardware; nenhum merge.
- F04.01 / BUG-002/003/005 **REVIEW (parcial):** [PR #5](https://github.com/croquete1/obdium/pull/5), [CI 45811887253](https://github.com/croquete1/obdium/actions/runs/45811887253): 10 testes por plataforma e builds passaram, Clippy e Rustfmt falharam. Corrigidas duas diferenças oficiais de formatação e iteração com `as_chunks::<2>()` após validação do comprimento, SHA `7d51b7b646ebf286d6cbb3aea471b4f5ca4e2ae2`. Lição: aproveitar tipos de tamanho fixo e aplicar o formatador oficial também às fixtures. Novo CI pendente; descodificador ainda não integrado na aplicação.
- F03/F04.01 / BUG-005 **IN_PROGRESS:** [PR #6](https://github.com/croquete1/obdium/pull/6), SHA `3ae0f95f04169e4f5465c4de012cbc33ba2be125`, acrescenta montagem ISO-TP CAN clássico por ECU, validação de sequência/comprimento, limites provisórios, erro explícito para ausência de frames e dez testes escritos. Sem validação de hardware nem integração com parser ELM/descodificador DTC. CAN FD, formatos de endereçamento não normal e comprimentos estendidos excluídos. Não declarar correção end-to-end. CI pendente e revisão independente necessária.

### Integração sequencial — 26/11/2026

- PR #1 integrada: main `f6cfb2ff18d6163bfa8be255b005794f0e2c4431`, House Rules [45890012369](https://github.com/croquete1/obdium/actions/runs/45890012369) aprovado.
- PR #3 integrada: main `d12f46336fbfb782fb78be873c77880f4bb123b6`, CI pré-merge [45890495779](https://github.com/croquete1/obdium/actions/runs/45890495779), preview 45890495686 e House Rules 45890495638 aprovados. CI pós-merge 45892953641 pendente à data deste registo.
- PR #2: a primeira atualização de base (`47cd042`) aparentava não ter conflitos, mas a comparação com main revelou remoção dos workflows e reversões Rust da PR #3. Corrigida por construção a partir da árvore exata da main, preservando apenas os cinco caminhos próprios da PR #2, incluindo a remoção do lockfile de raiz obsoleto. Validar novamente o diff final e todos os workflows; não considerar mergeable=true prova de preservação de alterações.
- Candidato integrado #9 `8365da146e0f389a9ad851cc0a4d7e3fede0af0f`: CI [45889596251](https://github.com/croquete1/obdium/actions/runs/45889596251), preview 45889596216 e House Rules 45889596213 aprovados. 68+3 Rust, 40 Node, 9 Python = 120 testes distintos. Validação conjunta, não merge. Ensaios físicos e WebView ainda pendentes.

### F22 — Migração nativa Slint (proposta de governação)

Estado **REVIEW** para ADR-001; implementação **IN_PROGRESS (parcial)**. Plano autorizado pelo mantenedor em 27/11/2026. Critérios detalhados em [ADR-001](decisions/ADR-001-slint-migration.md). F22.01 aprovação da arquitetura; F22.02 prova de compilação isolada; F22.03 separação do núcleo; F22.04 sessão tipada e worker; F22.05 paridade UI leitura/demo; F22.06 ficheiros, bases, i18n e acessibilidade; F22.07 ações sensíveis e evidência; F22.08 CI/instalação/rollback; F22.09 substituição e remoção do legado. Preservar F01–F21 (F14–F21 estão em PR #13, não em main) e coordenar os conflitos de roadmap com #11 e #13. A PR #9 de validação conjunta não pode ser merged. Nenhuma funcionalidade está concluída por efeito desta proposta.

- 29/11/2026 — F22.03: prova experimental independente [#49](https://github.com/croquete1/obdium/pull/49) integrada na main `6c0ecbb472ee0c438c575404ed15cbc8761f5989`; CI headless 46292887086 aprovado em Linux, Windows e macOS (125 testes Rust em Linux); CI pós-merge 46295138664, Rustfmt 46295138589 e House Rules 46295138554 aprovados. A extração canónica, serviços de sessão e paridade nativa continuam por realizar. F22.01 permanece REVIEW, sem aprovação automática desta proposta.

- 30/11/2026 — Prioridade confirmada pelo mantenedor: antecipar F22 e concluir a fundação F01 para a arquitetura nativa Rust/Slint, evitando novo investimento no empacotamento Tauri. Manter correções existentes e critérios de aceitação; não remover a aplicação legada até paridade e validação. F22.01 REVIEW; F22.02–09 não concluídas por esta decisão. PRs #68 (núcleo/isolamento), #70 (resultados DTC) e #72 (gráficos): transportar as invariantes e regressões aplicáveis para a nova arquitetura, sem tratar testes simulados como paridade nativa.

- 01/12/2026 — F22.05 **IN_PROGRESS (candidata)**: [#99](https://github.com/croquete1/obdium/pull/99), então empilhada sobre #88 em `b9df77d58c8c70b1ff495e7c3c9162abaadeaadf`, liga a sessão Slint a pedidos explícitos read-only pelo `DiagnosticWorker` e preserva estado por ECU, respostas ausentes e idade monotónica. Os testes, builds e smoke Windows locais foram executados em `2e4ab594e969422617c9ed8f0b76f9e4881412b5`; árvore de acessibilidade e foco visível foram inspecionados no Windows. No HEAD `4af58b984a37e0db22b0f895627b2a1cbdfec711`, CI `46754968404`, Slint `46754421629`, headless core `46754421634`, Rustfmt `46754968284` e House Rules `46754421445` passaram; CI anterior `46754421432` foi cancelado. O HEAD ainda anterior `fe5e89a3b19c041b9c173301ea04eac705c6af9c` passou em Linux/Windows; o seu job macOS falhou e não conta como aceitação. Esta evidência é histórica. Leitor de ecrã, paridade restante, persistência/rollback e aceitação física continuam pendentes; não há cutover nem remoção do Tauri.

- 01/12/2026 — F22.05 **IN_PROGRESS (candidata)**: [#102](https://github.com/croquete1/obdium/pull/102), então baseada no HEAD #99 `4af58b984a37e0db22b0f895627b2a1cbdfec711`, acrescenta uma leitura explícita Mode 01 PID 01 e preserva payload `41 01`, MIL/contagem, monitores, identidade ECU, ausência e falta de suporte. Sem polling, retry automático ou escrita. No então-HEAD `ef8f07ab503f2796ec10e7e1b64c3df1b5592672`, CI `46755369245`/`46761114830`, Slint `46755369294`, headless core `46755369219`, Rustfmt `46761117783` e House Rules `46755369194` passaram. Os checks locais Windows registados foram 253 testes unitários + 2 headless do núcleo, 7 da bridge, 32 Slint, Clippy e builds release com smoke offline; três avisos de dependências inutilizadas existentes permaneceram. A revisão independente, leitor de ecrã, paridade restante, persistência/rollback e aceitação física continuam pendentes. Sem hardware, cutover ou remoção do Tauri.

- 01/12/2026 — F22.05 **IN_PROGRESS (candidata)**: [#105](https://github.com/croquete1/obdium/pull/105), baseada no então-HEAD #102 `ef8f07ab503f2796ec10e7e1b64c3df1b5592672`, acrescenta histórico de tendência limitado em memória, só com leituras live explícitas bem-sucedidas. Cada série preserva PID/ECU, idade e unidade; valores inválidos, unidades erradas, amostras fora de ordem e capacidade excedida não viram resultados falsos. A história limpa em nova ligação, re-probe, desconexão ou falha. O follow-up usa gráficos vetoriais Slint, escala por ECU e mantém os valores em texto. No então-HEAD `7ee2f969b37d77bafa0b1ea9562f571c966bc189`, CI `46765238964`, Slint `46765179233`, headless core `46765179210`, Rustfmt `46765238906` e House Rules `46765179364` passaram; uma repetição de CI `46765179192` foi cancelada. O Windows local registou 36 testes Slint, Clippy, formato, build release locked e smoke offline; a evidência do core (257 + 2 testes) e bridge (7) veio do candidato parent. Leitor de ecrã, checks do novo HEAD, migração de dados/restore e aceitação final continuam pendentes. Sem hardware, merge, cutover ou remoção do Tauri.

- 02/12/2026 — F22.02: PR [#15](https://github.com/croquete1/obdium/pull/15) sincronizada com `main` `b661da9930f1db7d139c3de1d0a53bee8aa0ff92` por merge normal; workflow da experiência Slint mantém Linux e Windows, com macOS adiado segundo a política ativa. No HEAD `30dca3e19e7a462fd684971ed9ef655c84e925c7`, CI `46886423820`, Slint `46886423851`, Rustfmt `46886681687`, House Rules `46886423870` e Main push evidence `46886423853` passaram; a repetição de CI `46886681609` também terminou com sucesso. PR continua draft; revisão independente, paridade, acessibilidade, migração de dados e instalação/rollback continuam pendentes. Esta sincronização não conclui F22 nem autoriza remover Tauri.

- 02/12/2026 — F22.05: PR [#99](https://github.com/croquete1/obdium/pull/99) sincronizada com #88 HEAD `761708f1831cce3b7c40b561a7feb1fddd3a3fb7` pelo merge não reescrito `28bc652`; o limite permanece em pedidos explícitos read-only e apresentação por ECU. Os format checks locais de `backend/Cargo.toml` e `experiments/slint-preview/Cargo.toml` passaram; CI do novo HEAD, leitor de ecrã, paridade restante, migração de dados e instalação/rollback continuam pendentes. Tauri permanece operativo; sem cutover nem aceitação física.

- 02/12/2026 — F22.05: PR [#102](https://github.com/croquete1/obdium/pull/102) sincronizada com #99 HEAD `13226bb88a63554161e388ce2e63f6bdd61921c4` pelo merge não reescrito `9287787`; a ação de readiness permanece explícita, por ECU e limitada a leitura suportada. `cargo fmt --manifest-path backend/Cargo.toml --all -- --check` e o mesmo comando para `experiments/slint-preview/Cargo.toml` passaram localmente; CI do novo HEAD, acessibilidade por leitor de ecrã, paridade, migração de dados e instalação/rollback continuam pendentes. Sem polling automático, comandos de escrita, cutover ou aceitação física.

- 02/12/2026 — F22.05: PR [#105](https://github.com/croquete1/obdium/pull/105) sincronizada com #102 HEAD `5f756141c41c1c899d0f950a43821e0778ca8927` pelo merge não reescrito `6f53081`; preserva tendência limitada em memória e gráficos vetoriais por ECU, preenchidos apenas por leituras explícitas. Os format checks locais do core legado e do preview Slint passaram; CI do novo HEAD, leitor de ecrã, migração de dados, instalação/rollback e aceitação final continuam pendentes. Sem polling, veículo físico, cutover ou remoção do Tauri.

- 01/12/2026 — F22.05 **IN_PROGRESS (candidata)**: claim [#26](https://github.com/croquete1/obdium/issues/26#issuecomment-7329170455) e draft [#106](https://github.com/croquete1/obdium/pull/106), empilhado sobre #105 no então-HEAD `7ee2f969b37d77bafa0b1ea9562f571c966bc189`. Acrescenta descodificadores para 0B, 0F, 10 e 11; o follow-up `2ca0657b3752964edf77e0ed356d32c6e4dcc104` bloqueia MAP (0B) e MAF (10) no caminho nativo até haver escala por ECU verificada na sessão atual. PID 00 prova suporte anunciado, não a escala. Sem dispatch, seleção, valores apresentados ou amostras de gráfico para esses dois PIDs; regressões RED/GREEN cobrem dispatch, sessão, seletor, apresentação e histórico. No HEAD `a860976ebd9111404f8a4641e4fee49b9cada406`, CI [46789848906](https://github.com/croquete1/obdium/actions/runs/46789848906), Slint [46784885720](https://github.com/croquete1/obdium/actions/runs/46784885720), headless core [46784885782](https://github.com/croquete1/obdium/actions/runs/46784885782), House Rules [46784885787](https://github.com/croquete1/obdium/actions/runs/46784885787) e Rustfmt [46789848888](https://github.com/croquete1/obdium/actions/runs/46789848888) passaram. Os checks locais Windows registados foram 263 testes + 2 headless do core, 263 testes de biblioteca + 7 da bridge legacy, 39 testes Slint, Clippy estrito core/preview, builds release preview/Tauri, smoke offline, Rustfmt, 9 testes e checker House Rules. Sem hardware ou dependências alteradas.

- 02/12/2026 — F22.05 **IN_PROGRESS (candidata)**: PR [#106](https://github.com/croquete1/obdium/pull/106) sincronizada em worktree dedicado com o HEAD #105 `aa14d0ca09f442b7e09e0f4764f5c6c8b655491c` por merge não reescrito. Mantém MAP (0B) e MAF (10) indisponíveis até existir escala por ECU verificada na sessão atual; os seis PIDs standard restantes preservam leituras explícitas. Os checks completos acima pertencem ao HEAD anterior `a860976ebd9111404f8a4641e4fee49b9cada406` e não validam a nova combinação. CI do HEAD sincronizado, revisão, leitor de ecrã, paridade restante, migração de dados, instalação/rollback e aceitação final continuam pendentes. Tauri permanece operativo; sem hardware, cutover ou remoção.

- 02/12/2026 — F22.05: PR [#110](https://github.com/croquete1/obdium/pull/110) sincronizada com o novo HEAD #106 `1ba21c54075901350d65f081c2eeb93416cf7162` por merge não reescrito, sem conflito nos dois ficheiros de classificação de respostas. A correção continua a reconhecer apenas `NO DATA`/`NODATA` ASCII-insensitive e resposta completa, sem retry ou alteração de dispatch. No HEAD anterior `cb5bbe3731172695bb55975a66532d3c70d90c35`, CI [46791621366](https://github.com/croquete1/obdium/actions/runs/46791621366), Slint [46791621428](https://github.com/croquete1/obdium/actions/runs/46791621428), headless core [46791621338](https://github.com/croquete1/obdium/actions/runs/46791621338), House Rules [46791621388](https://github.com/croquete1/obdium/actions/runs/46791621388) e Rustfmt [46791621324](https://github.com/croquete1/obdium/actions/runs/46791621324) passaram; esta combinação atual precisa de novos checks. Sem hardware, escrita, cutover ou remoção do Tauri.

- 02/12/2026 — F22.06 **IN_PROGRESS (candidata)**: PR [#109](https://github.com/croquete1/obdium/pull/109) sincronizada com o HEAD #110 `0a7abff2d6a3b4552855bfa33ba83cab989c28bf`, que inclui #106 e o bloqueio fail-closed de MAP/MAF. O conflito em `diagnostic_view.rs` foi resolvido preservando as conversões km/h→mph e °C→°F, a rejeição de unidades canónicas incorretas e o estado indisponível para escalas não verificadas. Regressão integrada confirma que preferências mph/°F não tornam MAP/MAF disponíveis. O HEAD anterior #109 `2c56fee0550f127b85ff6315d7cb8089b8399fc3` passou CI [46790364434](https://github.com/croquete1/obdium/actions/runs/46790364434), Slint [46787599832](https://github.com/croquete1/obdium/actions/runs/46787599832), House Rules [46787599809](https://github.com/croquete1/obdium/actions/runs/46787599809) e Rustfmt [46790364500](https://github.com/croquete1/obdium/actions/runs/46790364500), mas esses resultados não cobrem a combinação atual. O escopo continua limitado às preferências allowlisted; SQLite, logs, gravações, histórico VIN e PIDs personalizados permanecem por migrar. Novos checks, revisão, leitor de ecrã, migração restante e instalação/rollback pendentes; Tauri continua em produção.

- 02/12/2026 — F22.06: PR [#111](https://github.com/croquete1/obdium/pull/111) sincronizada com o novo HEAD #109 `08afc6a9666253a647e4f9e6bb2125085483e31b` por merge não reescrito. Preserva a catalogação PT-PT/inglês e a preferência local de idioma; o conflito foi apenas no roadmap. No HEAD anterior #111 `8bd2cd2525ef661337a9154b55f47c5c4f6c47e3`, CI [46795983684](https://github.com/croquete1/obdium/actions/runs/46795983684), Slint [46795192738](https://github.com/croquete1/obdium/actions/runs/46795192738), House Rules [46795192728](https://github.com/croquete1/obdium/actions/runs/46795192728) e Rustfmt [46795983626](https://github.com/croquete1/obdium/actions/runs/46795983626) passaram; não validam a combinação atual. Revisão, leitor de ecrã, localização dinâmica, i18n completa, migração de dados e instalação/rollback continuam pendentes; sem cutover nem remoção do Tauri.

- 02/12/2026 — F22.06: PR [#112](https://github.com/croquete1/obdium/pull/112) sincronizada com o novo HEAD #111 `97253d2035c7bd35de80663df5ce1c996f3514b9` por merge não reescrito; os ficheiros Rust/Slint integraram sem conflito. Mantém raízes de recursos e dados explícitas, gravações locais limitadas e preservação de ficheiros corrompidos; não migra o histórico existente automaticamente. No HEAD anterior #112 `75b96f707ddfe6102280122cb247d769872f71a2`, CI [46805871571](https://github.com/croquete1/obdium/actions/runs/46805871571), Slint [46805871589](https://github.com/croquete1/obdium/actions/runs/46805871589), headless core [46805871442](https://github.com/croquete1/obdium/actions/runs/46805871442), House Rules [46805871530](https://github.com/croquete1/obdium/actions/runs/46805871530) e Rustfmt [46805871562](https://github.com/croquete1/obdium/actions/runs/46805871562) passaram; não validam o novo merge. Migração de gravações antigas, histórico SQLite/VIN/PIDs personalizados, leitor de ecrã e instalação/rollback continuam pendentes; Tauri continua em produção.
- 02/12/2026 — F22.05 **IN_PROGRESS (candidata)**: PR [#113](https://github.com/croquete1/obdium/pull/113) mantém a leitura explícita read-only Mode 09 PID 02, reassemblagem ISO-TP por ECU, validação do VIN e apresentação apenas em memória. O HEAD anterior `3a0c58b1a6f37f3d284ea604b3e19daf27327f18` passou CI [46812031629](https://github.com/croquete1/obdium/actions/runs/46812031629), headless [46811861524](https://github.com/croquete1/obdium/actions/runs/46811861524), Rustfmt [46812031453](https://github.com/croquete1/obdium/actions/runs/46812031453), Slint [46811861600](https://github.com/croquete1/obdium/actions/runs/46811861600) e House Rules [46811861554](https://github.com/croquete1/obdium/actions/runs/46811861554); estes resultados não validam a combinação atual. O novo HEAD `21d5b7a742999a72dad629127e4cabfbabdc29a8` integra por merge não reescrito o novo #112 `66c59cf28ee844aa9f425d01a7d05dcb3709d5b3`; a resolução preserva a API por inventário de ECU, a retenção de VIN por ECU e o bloqueio fail-closed das escalas MAP/MAF. Windows local no novo HEAD: Rustfmt backend/preview, `git diff --check`, 293 testes core + 2 headless, 57 testes Slint, Clippy estrito core/preview, 12 testes Python/House Rules e teste `test-stacked-base.sh` passaram. O Clippy/core reportou três avisos de dependências não usadas (`once_cell`, `regex`, `tokio`); não foram removidas neste âmbito. O fixture `test-main-push-evidence.sh` não foi executado localmente porque falta `jq`; checks GitHub do novo HEAD ainda pendentes. Leitor de ecrã, paridade restante, persistência/rollback e aceitação física continuam pendentes; Tauri permanece operativo, sem hardware, cutover ou remoção.
- 02/12/2026 — F22.05 follow-up da PR [#113](https://github.com/croquete1/obdium/pull/113): a leitura VIN agora partilha is_explicit_no_data com live, readiness e DTC, reconhecendo apenas NO DATA/NODATA completas sem distinguir maiúsculas ASCII. A regressão cobre variantes de caixa e mantém NO DATA ERROR/BUS BUSY como respostas inválidas. RED reproduzido com o classificador antigo (VIN devolvia erro de framing); GREEN com a correção. No HEAD 3d02fcbedb51bc76ab685f9148ba4f03dee61afb, Windows: core 293 + 2 headless, Slint 57, Clippy estrito core/preview, Rustfmt e git diff --check passaram; os checks GitHub deste HEAD ainda aguardam o push. O Clippy continua a reportar dependências não usadas no manifesto do core; sem alterações de dependências neste follow-up.
- 02/12/2026 — F22.06 **IN_PROGRESS (candidata)**: PR [#114](https://github.com/croquete1/obdium/pull/114) sincronizada por merge não reescrito 1dab16449a300e3ff31cfc64eff4c8b49b185fa6 com o novo HEAD #113 c2c7f05b117ddbed843d5b4c51d1d34f43c34a9c. Preserva UiStatus tipado e acrescenta apresentação PT-PT/inglês para UnresolvedLiveScale, sem expor erro técnico nem desbloquear MAP/MAF; o smoke release verifica ambas as traduções. O HEAD anterior #114 a211c964408b8f710af66da3870459f9879eeb43 passou CI [46818843207](https://github.com/croquete1/obdium/actions/runs/46818843207), Slint [46818745019](https://github.com/croquete1/obdium/actions/runs/46818745019), House Rules [46818745034](https://github.com/croquete1/obdium/actions/runs/46818745034) e Rust format [46818843200](https://github.com/croquete1/obdium/actions/runs/46818843200); não validam a combinação atual. No novo merge, Windows local: Rustfmt backend/preview, git diff --check, 60 testes Slint, Clippy estrito da preview, 12 testes Python/House Rules, checker estrutural e smoke release PT-PT/inglês passaram; checks GitHub do novo HEAD ainda pendentes. Mensagens dinâmicas de detalhes de diagnóstico/preferências, formato local de datas/números, leitor de ecrã, migração de dados e instalação/rollback continuam pendentes; Tauri continua operativo, sem hardware, cutover ou remoção.

- 02/12/2026 — F22.06: PR draft [#115](https://github.com/croquete1/obdium/pull/115) sincronizada por merge não reescrito `2297f0d` com o novo HEAD #114 `ed3b99b1b61a82f477e26bcb9b386c913a21ce28`. A alteração funcional mantém DTCs tipados até ao Slint e traduz os estados de resposta sem perder fonte ECU, códigos ou contagem omitida. No novo HEAD Windows local: core 293 + 2 headless, Slint 62, Clippy estrito Slint, smoke release nativo, Rustfmt backend/preview, 12 testes Python/House Rules, checker estrutural e `git diff --check` passaram; o core mantém avisos preexistentes de dependências não usadas (`once_cell`, `regex`, `tokio`). Checks hospedados do novo HEAD ainda por executar após push. Leitor de ecrã, revisão independente, restante paridade, migração de dados e instalação/rollback continuam pendentes; Tauri continua operativo, sem hardware, cutover ou remoção.

- 02/12/2026 — F22.06: PR draft [#116](https://github.com/croquete1/obdium/pull/116) sincronizada por merge não reescrito `ca9091f9e753715251afd995c4842e8f3d802444` com o novo HEAD #115 `eff1b6130c789bb546ac8cf48559e02a1e6eed29`. A resolução preserva as linhas DTC localizadas e incorpora as leituras/tendências live tipadas; o conflito exigiu reconciliar `diagnostic_view.rs`. A combinação agora traduz os títulos dos oito PIDs e bloqueia no limite de apresentação valores MAP/MAF sem escala verificada por ECU, com regressão do modelo e smoke PT-PT/inglês. Windows local no novo merge: 64 testes Slint, Clippy estrito da preview, smoke release nativo, Rustfmt backend/preview, 12 testes Python/House Rules, checker estrutural e `git diff --check` passaram. Checks hospedados do novo HEAD pendentes após push; revisão independente, acessibilidade, migração de dados e instalação/rollback continuam pendentes. Tauri operacional; sem hardware, cutover ou remoção.

- 02/12/2026 — F22.06: PR draft [#117](https://github.com/croquete1/obdium/pull/117) sincronizada por merge não reescrito `6519fdff25bc84d24d9e830c5031cdf68918a543` com o novo HEAD #116 `6e82c640d0a7f3ff6e6d5f5ed4bee2cfdfbf4eb5`. O conflito foi apenas no roadmap. Mantém resultados readiness por ECU tipados e localizados, distinguindo MIL, contagem DTC, monitores, ausência de resposta e suporte não anunciado; preserva também a proteção de escala live herdada de #116. Windows local no novo merge: 65 testes Slint, Clippy estrito da preview, smoke release nativo, Rustfmt backend/preview, 12 testes Python/House Rules, checker estrutural e `git diff --check` passaram. Checks hospedados do novo HEAD pendentes após push; leitor de ecrã, paridade restante, migração de dados e instalação/rollback continuam pendentes. Tauri operacional; sem hardware, cutover ou remoção.
- 02/12/2026 — F22.06: PR draft [#120](https://github.com/croquete1/obdium/pull/120) sincronizada por merge não reescrito `9156c4337739cc28e07b812ed756a4a85c0cd869` com o novo HEAD #117 `8b1ff962b34215ece2383b3433074a9c90dd43e8`. A resolução em `diagnostic_view.rs` preserva capabilities tipadas, readiness, DTC/live localizados e os oito PIDs; MAP/MAF continuam indisponíveis sem escala verificada por ECU. O smoke nativo estava desatualizado após o modelo crescer de 12 para 20 linhas e agora verifica também o suporte do segundo ECU. Windows local no merge: 293 testes core + 9 bridge, 66 testes Slint, Clippy estrito backend/preview, smoke release nativo, Rustfmt backend/preview, 12 testes Python, House Rules e `git diff --check` passaram. `main` é antecessor da base atual; checks hospedados deste HEAD ainda pendentes após push. Linux, leitor de ecrã, revisão independente, paridade restante, instalação/rollback e aceitação global continuam pendentes. Tauri operacional; sem hardware, merge ou cutover.
- 02/12/2026 — F03.02/F03.08/F22.06: PR draft [#126](https://github.com/croquete1/obdium/pull/126) sincronizada por merge não reescrito `312a4dab8b34fa18722aed2395783028517e9b4f` com o novo HEAD #120 `4af6642a11a9ad203e2cfc5ac854cfe323b4367d`. A resolução preserva as regressões do parser ELM e as alterações Mode 22/temperatura já presentes na base. Erros de reset, overflow e comunicação chegam como categorias tipadas ao fluxo nativo; a sessão limpa os resultados, aguarda desconexão correlacionada e só então apresenta texto PT-PT/inglês, sem expor texto bruto nem repetir comandos. Windows local no merge: 301 testes core + 9 bridge, 66 Slint, Clippy estrito backend/preview, smoke release nativo, Rustfmt backend/preview, 12 testes Python, House Rules e `git diff --check` passaram. O teste shell `test-stacked-base.sh` não foi executado localmente: a revisão automática bloqueou a rotina de limpeza recursiva do diretório temporário. `main` é antecessor da base; CI exata pendente após push. Linux, revisão independente, leitor de ecrã, restantes integrações, paridade, instalação/rollback e aceitação global continuam pendentes. Sem hardware, merge ou cutover; Tauri operacional.
- 02/12/2026 — F22.06 **IN_PROGRESS (candidata)**: claim [#26](https://github.com/croquete1/obdium/issues/26#issuecomment-7344516825), PR draft [#128](https://github.com/croquete1/obdium/pull/128), branch `codex/slint-recording-summary`, commit `57e23b45be202ec4530087ad5561c3b5fc512e93`, empilhada no PR #126 ao HEAD exato `0410f5b42090604f6b6cc905e178cc2b6c821943`. Importa gravações JSON escolhidas pelo utilizador, estritamente validadas e limitadas a 16 MiB/100.000 entradas; conta incrementalmente e só mostra total de registos e campos de resposta vazios/não vazios. Não mostra conteúdo bruto, não copia/altera gravações, não ativa replay nem envia comandos automóveis; sem nova dependência. Windows local: 71 testes Slint, Clippy estrito, Rustfmt, build release, smoke da janela bilingue e `git diff --check` passaram. Linux local Docker (snapshot read-only/offline): 285 testes core, 9 bridge, 71 Slint, builds release, fronteira de dependências, smoke X11/Xvfb e 10 testes/checker House Rules passaram; Xvfb emitiu apenas aviso de D-Bus de sessão indisponível. CI hospedada do novo PR aguarda resultado. O `main` observado `b661da9930f1db7d139c3de1d0a53bee8aa0ff92` não é antecessor da stack; manter draft. Revisão independente, acessibilidade/visual, layout empacotado, migração de dados, instalação/rollback e aceitação global continuam pendentes; sem hardware, merge ou cutover. Tauri permanece operacional. Evidência detalhada: [registo de progresso](progress/2026-12-02-slint-recording-import.md).
- 02/12/2026 — F22.06: PR draft [#128](https://github.com/croquete1/obdium/pull/128) reconciliada localmente por merge não reescrito `260a87d0eab2035069da0e671cb5a197d16db5ab` com o HEAD #126 `62fa1a0608b601e60b00f242418fe2e818f18b36`. A integração mantém a importação offline de gravações limitada e sem replay, e incorpora as alterações atuais de sessão, readiness, DTC/live e apresentação. Windows no merge: 301 testes core + 9 bridge, 75 testes Slint, Clippy estrito backend/preview, build release e smoke nativo, Rustfmt backend/preview, 12 testes Python, House Rules e `git diff --check` passaram. CI hospedada/Linux deste merge, revisão independente, leitor de ecrã/visual, migração de dados e instalação/rollback continuam pendentes; o script local `test-stacked-base.sh` não foi executado porque a revisão automática bloqueou a limpeza recursiva do temporário. Tauri continua operacional; sem hardware, merge ou cutover.
- 02/12/2026 — F22.06 **IN_PROGRESS (candidata)**: PR draft [#131](https://github.com/croquete1/obdium/pull/131) reconcilia a bancada Slint de seis páginas com o HEAD #128 `196f8d5d03c86ff8b6be8708e31338df1b0a512d`. Corrige a compilação do painel de ligação removendo limites de largura incompatíveis e adiciona regressão estrutural; commit de código Windows/Linux `541579b8a2a0048ae6a6d8e04e9a4264c230b3d9`. Windows: 301 core + 9 bridge, 75 Slint, Clippy estrito backend/preview, Rustfmt, 13 testes Python, House Rules e smoke release nativo passaram. Docker Linux isolado/read-only com tooling #127: 302 core + 9 bridge, 75 Slint, Clippy, Rustfmt, builds release, fronteiras de dependências, smoke X11/Xvfb e 13 testes Python/House Rules passaram; `core-probe` foi `SKIP` por manifest ausente e o aviso D-Bus do Xvfb não impediu o smoke. Inspeção nativa Windows em 1440×880 e 1120×600, navegação/foco de teclado e PT-PT/inglês; sem acesso a veículo. `main` observado `b661da9930f1db7d139c3de1d0a53bee8aa0ff92` é antecessor. A branch existente foi atualizada por fast-forward; `gh pr checks 131` não reporta checks hospedados e a revisão independente continua pendente, portanto manter draft. Leitor de ecrã, tema, diálogos de importação, migração histórica e instalação/upgrade/rollback também pendentes. Tauri mantém-se operacional; sem hardware, merge ou cutover. Evidência: [registo de progresso](progress/2026-12-02-slint-workbench-131.md).
