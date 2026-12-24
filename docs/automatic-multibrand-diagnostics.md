# F23 — Motor de diagnóstico automático multimarca

[English](automatic-multibrand-diagnostics.en.md)

**Estado:** IN_PROGRESS (parcial); evidência por item no [roadmap](ROADMAP.md). **Issue:** [#161](https://github.com/croquete1/obdium/issues/161).
**Plataformas:** Windows e Linux. **Arquitetura:** núcleo Rust, interface Slint e armazenamento SQLite local; respeitar ADR-001 e critérios de cutover F22.

## Experiência do utilizador

Uma ação explícita «Ligar ao veículo» inicia a sessão de leitura. Se houver vários adaptadores plausíveis, pedir uma escolha; não abrir indiscriminadamente portas nem assumir que uma porta série é um adaptador OBD. Apresentar estados de progresso, opção de cancelamento, resultados parciais e motivo de qualquer indisponibilidade. Sem introdução manual de fórmulas, PIDs ou modelo para o fluxo normal suportado. Sem conta, Internet ou IA obrigatória. Simulação/replay e ligação física nunca se confundem.

## Sequência e fronteiras

| Etapa | Resultado verificável | Degradação segura |
| --- | --- | --- |
| Inventário e ligação | Adaptador selecionado, firmware/capacidades e sessão única | Escolha explícita, erro tipificado, nenhum pedido ECU se falhar |
| Protocolo | Configuração pedida, protocolo reportado e resposta válida distinguíveis | Não inventar protocolo nem forçar fallback não suportado |
| Identificação | VIN quando disponível, identidade por ECU, CALID/CVN e versão quando legitimamente acessíveis | VIN ausente/conflitante não bloqueia OBD genérico; sem seleção OEM ambígua |
| Capacidades | Inventário normalizado por ECU, evidência de suporte e qualidade | Desconhecido não é não suportado; sem sondagem OEM indiscriminada |
| Perfil | Correspondência única por identidade, protocolo, endereçamento, versão e fonte validada | Ausente, ambíguo, incompatível ou não validado: OBD genérico e motivo |
| Leitura | Plano limitado, comandos tipados permitidos, resposta correlacionada, escala/unidade verificadas | Timeout, erro, pendente, ausência e zero reais distintos; continuar apenas se seguro |
| Apresentação | Painel adaptativo, códigos de avaria, prontidão e medições por ECU com idade e fonte | Sem dados inventados nem indicadores verdes enganosos |

O orquestrador deve reutilizar o worker/sessão e os descodificadores existentes, nunca criar um segundo motor de protocolo na UI. Modelar transições explicitamente (desligado, ligação, identificação, descoberta, seleção, leitura, concluído/parcial/erro/cancelado); exigir geração de sessão em toda resposta publicada. Impor limites de fila, memória, pedidos, deadlines monotónicos por etapa e global, backpressure e cancelamento. Serializar transações por ligação; não repetir pedidos automaticamente após resposta pendente ou efeito incerto. Usar as políticas verificadas por protocolo. Leituras OBD suportadas podem seguir a ação de ligação; sondagens OEM adicionais só quando perfil, alvo, operação e condições forem validados e consentidos no âmbito explícito. Nunca converter uma definição importada em autorização de transporte.

## Conhecimento multimarca

Separar normalização de parâmetros OBD-II/EOBD da extensão OEM. Perfil declarativo local: origem/versionamento/hash/licença/direitos de redistribuição, mercado/plataforma, identidade ECU e versões compatíveis, bus, endereçamento e capacidades de adaptador, serviço/PID/DID, identidade e comprimento da resposta, escala, sinal, endian, unidade e evidência. Validar esquema, limites e integridade antes de ativar. Um VIN, marca ou CAN ID isolado não prova correspondência. Não escolher o primeiro candidato, não aceitar wildcard implícito nem inferir significado de bytes desconhecidos. Separar ausência de unidade de unidade adimensional explícita. DDT4All, OBDb, ODX/PDX, EDIABASLib e KW1281Test são fontes candidatas para investigação e importadores independentes em Rust; cada fonte/perfil precisa de verificação legal e técnica. Não distribuir bases OEM proprietárias sem direitos.

Cobertura a investigar: Renault/Dacia, Nissan/Infiniti, VAG (VW/Audi/SEAT/Skoda/CUPRA), BMW/MINI, Mercedes/Smart, Stellantis (Peugeot/Citroen/DS/Opel/Fiat/Alfa Romeo/Jeep/Abarth/Chrysler), Ford/Lincoln, Toyota/Lexus, Hyundai/Kia/Genesis, Honda/Acura, Mazda, Mitsubishi, Subaru, Suzuki, GM, Volvo/Polestar e Tesla. Tratar plataformas e gerações distintas separadamente; híbridos/EV podem não disponibilizar OBD de emissões. A lista não é compatibilidade comprovada. Priorizar o fluxo genérico comum e só depois famílias com dados e hardware verificáveis. Sem dependência Python ou runtime web novo.

## Aprendizagem local determinística

Guardar, se o utilizador optar por isso, observações de capacidades (não inferências de novos DIDs) em armazenamento local. Chave deve incluir identidade de veículo/ECU verificada e contexto relevante (protocolo, firmware/calibração, capacidades do adaptador, versão/hash do perfil e versão de schema). Guardar fonte, timestamp e estado; não tratar cache como autorização nem como suporte atual. Revalidar em cada ligação e invalidar em mudança de identidade, versão, perfil ou evidência contraditória. Sem identificação suficiente, usar apenas cache de sessão descartável. Sem upload automático de VIN ou traces. Permitir consultar e apagar a cache sem apagar gravações, diagnósticos ou dados do utilizador.

## Entregas incrementais

| ID | Entrega | Reutilizar / dependências |
| --- | --- | --- |
| F23.01 | Orquestrador genérico tipado e cancelável com fake transport | F03, F22.04; #23, #26 |
| F23.02 | Identificação adaptador/protocolo/VIN/ECU e confiança | F03.05/07, F05.05, F09.03, F22.05 |
| F23.03 | Inventário normalizado de capacidades e leitura inicial | F04/F05, #20/#21/#26 |
| F23.04 | Registo OEM neutro, correspondência exata e validação de origem | F10.01–03, #24/#33; #152–155/#159; F14–F20 quando aceites |
| F23.05 | Plano de leitura limitado e motivo da seleção do modo genérico | F23.01–04; #125/#156/#160 sem expandir autorização implicitamente |
| F23.06 | Painel Slint adaptativo PT-PT/EN, progresso, cancelamento e origem | F07, F22.05/06; #131 e componentes existentes |
| F23.07 | Cache local versionada, revalidação e privacidade | F09, F23.02–05 |
| F23.08 | Aceitação de ponta a ponta, simulador/replay e matriz física | F02, F06, F22.08/09, #28; F21 quando aceite |

Prioridade P1 para o fluxo genérico e UX integrados após a fundação F01/F03/F22; expansão OEM dependente da evidência de F10 e perfis específicos. Não bloquear o fluxo genérico por falta de OEM. Não criar oito PRs simultâneos: reclamar slices independentes e respeitar o limite e serialização do AGENTS.md. F14–F21 estão em #13, não em main, e não são aprovados por esta especificação. Reconciliar roadmap com #13 e PRs Slint sem substituir históricos nem IDs.

## Critérios de aceitação

- A partir de uma única ação de ligação, fake transport percorre identificação, capacidades e leituras suportadas, com dashboard correspondente e sem entrada manual de PIDs. Testar sem VIN, VIN contraditório, múltiplas ECUs, CAN 11/29 e protocolos efetivamente suportados; não alegar cobertura além da evidência.
- Captura sintética dos pedidos enviados prova ausência de pedidos fora do plano validado. Testar adaptador múltiplo/desligado, timeout, cancelamento em cada etapa, resposta tardia de sessão substituída, limite global e erro parcial, zero genuíno, dados ausentes e negativos.
- Perfis único, ambíguo, ausente, alterado, incompatível e sem proveniência: só o único validado e autorizado pode originar leituras OEM; restantes mantêm genérico e motivo. Fixtures independentes com escala/unidade e endereçamento esperados; sem permissões de escrita importadas.
- Cache: mudança de ECU/firmware, adaptador incompatível, perfil alterado, TTL/política documentada e versão de schema invalidam evidência antiga. Reconnect sempre revalida. Falha de SQLite não bloqueia diagnóstico de leitura e não causa perda de dados existentes.
- Slint apresenta capacidades reais por ECU, qualidade e idade; progressos e falhas parciais localizados, operação por teclado, acessibilidade e layout responsivo; ausência de dados nunca apresentada como zero ou sucesso.
- Gates: testes unitários, integração real do orquestrador com fake transport/replay, Rustfmt, Clippy, locked tests/build, smoke nativo e matriz Windows/Linux conforme CI, revisão de diff e regras de integração. Hardware só por humano autorizado em condições seguras, com matriz por veículo/mercado/ECU/protocolo/adaptador/OS. Sem testes físicos, compatibilidade física permanece BLOCKED. Não marcar DONE por documentação ou CI isolado.

## Segurança operacional

Este fluxo é de leitura. Nunca enviar Mode 04/08, escrita UDS, reset, coding, security access, rotinas, regeneração, atuação ou contorno de gateways na descoberta. Operações ativas permanecem em F11/F22.07 com autorização e aceitação próprias. Nenhum agente opera autonomamente veículos físicos. Aplicam-se integralmente as regras 14–18, 19–22 e 33 de AGENTS.md.
