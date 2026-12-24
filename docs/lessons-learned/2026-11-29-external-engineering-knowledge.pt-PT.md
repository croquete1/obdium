# Conhecimentos de engenharia de fontes externas — 2026-11-29

[English](2026-11-29-external-engineering-knowledge.md)

Acompanhamento em [#33](https://github.com/croquete1/obdium/issues/33). Registo datado de aprendizagem, sem alterar a política de agentes nem substituir o plano. Base da main em `314fa378b4de35cd9c44a6bc2df2aab9dddefa11`. Ramos ativos relacionados — #4 `39cce23`, #11 `e7cf0f3`, #12 `43b8a5d`, #32 `9a614e1` (apenas validação) e #13–#16 conforme o plano e os PRs. Ler AGENTS.md e docs/ROADMAP.md antes de atuar. Sem importação de código, conjuntos de dados, binários, dependências de execução, alterações de política ou operações físicas em veículos.

## Seleção das fontes e regras de evidência

Interpretaram-se os quatro repositórios Storytold anteriormente discutidos como [pdfcraft](https://github.com/storytold/pdfcraft), [craft-libs](https://github.com/storytold/craft-libs), [craft-contrib](https://github.com/storytold/craft-contrib) e [craft-common-actions](https://github.com/storytold/craft-common-actions). Complementar com referências automóveis e fontes de engenharia reconhecidas. Consultaram-se problemas públicos, documentação e notas de lançamento em 2026-11-29. As referências mutáveis representam observações datadas. Um relato externo justifica investigação sem comprovar um defeito no OBDium. Estados de origem EXTERNAL-REPORT, EXTERNAL-FIX-REPORTED, DOCUMENTED-CONTRACT, PROPOSAL. Estados locais TRACKED/PARTIAL ou INVESTIGATE, sem alegar novas execuções. Evitar copiar implementações sem análise, redistribuir dados de fabricantes, acrescentar dependências Python/Craft ou presumir compatibilidade LGPL/GPL. Preferir Rust de autoria independente, dados sintéticos e especificações autorizadas. Associar problemas em curso sem duplicar trabalho.

## Registo de aprendizagem

### EXT-001 — Uma inicialização recuperável não garante um arranque bem-sucedido
- Evidência — [PdfCraft #1046](https://github.com/storytold/pdfcraft/issues/1046), [#1042](https://github.com/storytold/pdfcraft/pull/1042). Um colaborador confirmou a seleção automática de outro motor de apresentação após falha de inicialização de DX12. O controlador não foi corrigido. O relato encerrado distingue a main das versões distribuídas. EXTERNAL-FIX-REPORTED.
- Aplicação — ao falhar o arranque nativo Slint ou a configuração do adaptador, indicar a causa e um estado seguro de indisponibilidade. Usar apenas alternativas explicitamente suportadas. Nunca selecionar outra ECU silenciosamente nem repetir ações sensíveis. #15/#26 e #19/#23.
- Regressão — simular falha da inicialização principal. Confirmar ausência de tarefas ou recursos abandonados, estado explícito, sucesso da alternativa suportada ou erro tipado. Verificar a falha controlada de ambos os percursos. Testar separadamente o arranque real no sistema operativo.
- Estado local TRACKED/PARTIAL. Existe teste básico de arranque Slint em Linux. O arranque real em Windows/macOS/Wayland continua em aberto.

### EXT-002 — Percursos distintos de encerramento
- Evidência — [PdfCraft #3058](https://github.com/storytold/pdfcraft/issues/3058), [#2695](https://github.com/storytold/pdfcraft/issues/2695), [#1533](https://github.com/storytold/pdfcraft/pull/1533). Na comparação comunicada de encerramentos repetidos em macOS ocorreram 7/10 falhas antes e 0/10 depois no hardware e compilação testados. Evitar generalizar a todas as máquinas. EXTERNAL-FIX-REPORTED.
- Aplicação em #26 e #21 — modelar o encerramento como transição explícita de estado, parar o trabalho antes de libertar a interface, escoar ou cancelar dentro de limites e libertar subscrições e porta uma única vez.
- Regressão — sair pelo menu, fechar a janela, desligar repetidamente, fechar com conclusão de tarefa pendente, falha no arranque e cancelamento duplicado. Confirmar a junção da thread e a ausência de eventos tardios ou escritas adicionais. Testar a matriz nativa além do teste básico sem interface.
- Estado local TRACKED/PARTIAL. O teste básico da pré-visualização não cobre todas as formas de saída.

### EXT-003 — Falhas num componente partilhado exigem uma correção comum
- Evidência — [craft-libs #3](https://github.com/storytold/craft-libs/issues/3) em aberto à data da revisão. Várias aplicações comunicaram falhas semelhantes ao remover observadores. A hipótese relacionada com acessibilidade continua explicitamente por confirmar. EXTERNAL-REPORT.
- Aplicação em #19/#21/#26 — consolidar a titularidade e as invariantes de sessão no núcleo Rust de diagnóstico, evitando correções avulsas na interface. Manter separado o adaptador de plataforma.
- Regressão — reproduzir o mesmo cenário no núcleo sem interface e no consumidor da interface. Verificar paragem e libertação únicas e ausência de chamadas após fechar. Investigar a causa real antes de atribuir responsabilidades.
- Estado local TRACKED/PARTIAL. Sem evidência do mesmo defeito externo em Slint.

### EXT-004 — Limites individuais não garantem um limite global de recursos
- Evidência — [craft-libs PDF README](https://github.com/storytold/craft-libs/blob/main/crates/pdf/README.md), secção de leitura e diagnóstico. Os percursos de descodificação têm orçamentos distintos. A documentação limita explicitamente as garantias de memória e tempo totais e de resultados parciais. DOCUMENTED-CONTRACT.
- Aplicação em #19/#20/#23, F02.04 — os atuais limites de 64 KiB até ao indicador de espera e cinco segundos de receção do OBDium não limitam uma sessão ou transação completa. Definir limites revistos independentemente para tempo total, número de tramas, bytes, número de ECU, filas, histórico e importação. Evitar limiares arbitrários.
- Regressão — muitas tramas ou ECU individualmente válidas que excedam o limite agregado, chegada lenta, indicador tardio e lote incompleto. Verificar memória e trabalho limitados e falha explícita sem sucesso parcial.
- Estado local TRACKED/PARTIAL. #4 trata o limite de receção. A política da transação completa permanece em aberto.

### EXT-005 — O resultado recuperado pelo analisador pode estar incompleto
- Evidência — mesmo contrato de leitura de craft-libs. [PdfCraft gaps](https://github.com/storytold/pdfcraft/blob/main/docs/gaps.md) documenta um erro de limite do descodificador alternativo que substituiu a aceitação de um fluxo parcial. DOCUMENTED-CONTRACT / EXTERNAL-FIX-REPORTED.
- Aplicação em #20/#23/#24 — preservar ECU, serviço e sequência validados. Rejeitar ISO-TP incompleto e hexadecimal malformado sem filtrar o erro. Indicar diagnósticos parciais sem concluir que não há DTC. Limpar dados antigos em caso de falha.
- Regressão — truncar a última trama, corromper o PCI, usar origem ou sequência errada, prefixo válido e fim inválido, ausência de resposta e contagem zero genuína. Verificar o resultado DTC observável e a evidência em bruto.
- Estado local TRACKED/PARTIAL. #5/#6/#7 são componentes isolados. A integração em tempo real continua em aberto.

### EXT-006 — Os testes de contrato sem interface e da aplicação complementam-se
- Evidência — [craft-libs PDF README](https://github.com/storytold/craft-libs/blob/main/crates/pdf/README.md) documenta alvos separados de teste do consumidor e do backend, grafo de funcionalidades e verificações de cancelamento. Testar o espaço de trabalho não cobre por si só pacotes incorporados excluídos. DOCUMENTED-CONTRACT.
- Aplicação em #26/#27, F02.04 — definir uma matriz de testes do núcleo de diagnóstico partilhado sem dependências gráficas, testes da integração real da aplicação e arranque e encerramento nativos. Verificar funcionalidades e alvos para evitar exclusão silenciosa de código do backend na CI.
- Regressão — comparar os mesmos dados de teste através do núcleo e da interface real, incluindo resultado negativo, cancelamento e sessão antiga. Confirmar a existência dos alvos e contar os testes efetivos. Nunca aceitar uma bateria vazia como sucesso.
- Estado local TRACKED/PARTIAL. A pré-visualização #15 e o fluxo de formatação #16 já cobrem parte do trabalho.

### EXT-007 — Reproduzir falhas de processos de forma independente
- Evidência — [craft-contrib #19](https://github.com/storytold/craft-contrib/issues/19), proposta aberta e ensaios em várias aplicações comunicados pelo autor, pressupostos incompatíveis sobre contratos e reprodução independente. PROPOSAL/EXTERNAL-REPORT, sem adoção como política.
- Aplicação em #19–#23 e #26 — simular o fluxo completo de ligação → identificação do protocolo → leitura válida → leitura malformada → desligação → nova ligação, com resultados tipados esperados e observados e versão exata. Sem operação em veículo real nem gateway obrigatória para agentes.
- Regressão — transporte simulado com ordem determinística, eventos duplicados ou tardios e alteração dos dados de teste. Rever independentemente a evidência de falha antes e sucesso depois. Testar o consumidor efetivo além da função auxiliar.
- Estado local TRACKED/PARTIAL. Não se executaram novos testes neste lote documental.

### EXT-008 — Entradas imutáveis para o lançamento
- Evidência — [craft-common-actions #6](https://github.com/storytold/craft-common-actions/issues/6), proposta encerrada sobre referências mutáveis em fluxos. O encerramento não comprova a migração de todos os consumidores. [GitHub secure use reference](https://docs.github.com/en/actions/reference/security/secure-use) recomenda fixar o SHA completo. EXTERNAL-REPORT/DOCUMENTED-CONTRACT.
- Aplicação em F01.04/F01.05/F12.03, #27 — auditar ações externas, fluxos reutilizáveis, ferramentas efetivas do executor, bloqueio das dependências e limites da assinatura. Manter atualizações passíveis de revisão e reproduzir as entradas do lançamento. Sem alterações de definições.
- Regressão — obter uma cópia limpa no SHA exato da proposta, verificar referências de fluxos e ações e a resolução bloqueada. Rejeitar divergências e entradas sem revisão. Isolar credenciais de lançamento do código não fidedigno dos PRs.
- Estado local TRACKED. A CI existente fixa as ações. Este lote não auditou todo o processo de lançamento.

### EXT-009 — Testar o artefacto efetivo e o commit exato de lançamento
- Evidência — [WordCraft #974](https://github.com/storytold/wordcraft/issues/974) refere lacunas nos filtros de caminhos e cobertura de testes dos PRs e nos critérios de lançamento da revisão indicada. A aplicabilidade atual ao WordCraft exige nova auditoria. EXTERNAL-REPORT. [PdfCraft #1046](https://github.com/storytold/pdfcraft/issues/1046) ilustra um lançamento anterior à correção na main.
- Aplicação em F01.03/F01.05/F12.03, #27/#29 — executar as verificações de lançamento no commit exato. Documentar a identidade do código, compilação e artefacto. Distinguir verificações aprovadas na base de testes da proposta.
- Regressão — impedir empacotamento e publicação de um candidato sintético com um teste obrigatório falhado ou ausente. Autorizar separadamente instalação limpa, atualização, reversão e verificação da soma de controlo por sistema operativo. Nenhum lançamento iniciado.
- Estado local TRACKED. As execuções temporárias de #30/#31 validaram propostas isoladas, sem validar um binário distribuído.

### EXT-010 — Categorias de erros e endereçamento ISO-TP
- Evidência — [Linux ISO-TP documentation](https://docs.kernel.org/networking/iso15765-2.html) distingue prazo de receção excedido, erros de sequência de tramas e preenchimento e documenta o endereçamento e o controlo de fluxo. DOCUMENTED-CONTRACT. A implementação Linux SocketCAN não substitui SAE/ISO ou o comportamento específico de ELM.
- Aplicação em #19/#20/#23 — manter categorias tipadas e identidade da ECU e do endereçamento. Verificar preenchimento configurado apenas onde aplicável. Não extrapolar suporte CAN clássico para CAN FD ou endereçamento misto.
- Regressão — sequência errada, CF isolada, dados truncados, preenchimento incorreto num perfil definido, endereço errado, fluxos simultâneos de ECU e prazo limitado.
- Estado local TRACKED/PARTIAL. Mantêm-se os limites de âmbito de #6/#7/#12.

### EXT-011 — Temporizadores distintos de inatividade, resposta do protocolo e prazo absoluto
- Evidência — [python-udsoncan #73](https://github.com/pylessard/python-udsoncan/issues/73), [#40](https://github.com/pylessard/python-udsoncan/issues/40), [client contract](https://github.com/pylessard/python-udsoncan/blob/master/doc/source/udsoncan/client.rst). Os relatos históricos abordam respostas pendentes e precedência da configuração. A documentação distingue P2/P2* do prazo do pedido completo. EXTERNAL-REPORT/DOCUMENTED-CONTRACT.
- Aplicação em #19/#23/F10.03 — o trabalho atual sobre inatividade tipada na leitura e prazo de receção cobre apenas parte da transação. O futuro tratamento UDS apenas para leitura exige P2/P2* próprios do protocolo, prazo global limitado e precedência explícita da configuração. Uma resposta pendente nunca autoriza espera ilimitada nem repetição automática de ações sensíveis. Não importar Python nem presumir que os tempos UDS se aplicam a OBD genérico.
- Regressão — relógio monotónico simulado antes, no limite e após o prazo, respostas pendentes repetidas, resposta iniciada antes do prazo e concluída depois, conflito de configuração, cancelamento e trama tardia após nova ligação.
- Estado local TRACKED/PARTIAL. #31 passou 27 testes isolados em Linux. #32 valida a adaptação do ramo encadeado. Sem alegação de implementação de temporizador global.

### EXT-012 — Comportamento dos prazos por transporte
- Evidência — [DDT4All releases](https://github.com/cedricp/ddt4all/releases), a nota de lançamento [#1900](https://github.com/cedricp/ddt4all/pull/1900) descreve a correção do tratamento de prazos em Wi-Fi. [ELM adapter docs](https://github.com/cedricp/ddt4all/blob/master/documentation/ddt4all/core/elm/elm.md). EXTERNAL-FIX-REPORTED. A alteração de código não foi auditada aqui.
- Aplicação em #19/#23/#28, F06.02–F06.05 — o contrato comum de transporte deve distinguir porta série, TCP e Bluetooth. Limitar operações e E/S parcial sem presumir comportamento idêntico dos controladores ou repetir pedidos de forma oculta.
- Regressão — simular receção parcial no socket, EOF, prazo excedido, indicador tardio, desligação durante escrita, nova ligação e capacidades documentadas por adaptador. Resultados físicos em separado.
- Estado local TRACKED/PARTIAL. Sem alegações de implementação ou compatibilidade sem fios.

### EXT-013 — Fuzzing e evidência determinística de regressão
- Evidência — [PdfCraft README](https://github.com/storytold/pdfcraft) refere reforço contra ficheiros hostis com testes de regressão. [Rust cargo-fuzz](https://github.com/rust-fuzz/cargo-fuzz), [Rust Fuzz Book](https://rust-fuzz.github.io/book/cargo-fuzz.html). DOCUMENTED-CONTRACT.
- Aplicação em F02.04/#20/#21/#23/#24 — rever primeiro ferramentas e licenças. Fuzzing opcional e isolado apenas em desenvolvimento, sem dependências de execução nem serviços pagos. Testar pontos de entrada puros dos analisadores com bytes sintéticos, reduzir os casos de falha e convertê-los em testes determinísticos normais. Uma rejeição tipada prevista é correta. Pânico, bloqueio, alocação ilimitada e aceitação de resultados incorretos constituem defeitos.
- Regressão — usar sementes exatas dos dados de teste e propriedades (nunca entrar em pânico, limitar saída, evitar falsos resultados completos, preservar identidade da ECU, impedir que dados malformados se tornem zero). Controlar tempo e CPU e registar a semente. Sem registos identificáveis de veículos.
- Estado local INVESTIGATE. Já previsto no plano. Evitar reservas de implementação duplicadas.

## Recolha e triagem operacional

Atribuir a cada nova observação externa um ID EXT estável e datado. Conservar URL, problema, PR, versão e estado observado. Resumir por palavras próprias e distinguir relato, comportamento reproduzido e versão corrigida. Conferir o código atual do OBDium e os PRs ativos. Registar aplicabilidade, risco, contrato afetado, regressão esperada, responsabilidade, SHA e execução de verificação e estado. Após reprodução, associar um problema existente ou abrir outro específico apenas para o âmbito em falta. Manter riscos por confirmar em INVESTIGATE sem afirmar uma vulnerabilidade. Registar as lições rejeitadas e os motivos em vez de copiar todos os padrões. Este documento não cria regras. Alterações permanentes exigem revisão de governação separada. Sem importação automática de código externo, operações físicas autónomas ou serviços pagos. CI aprovada e cobertura ampla reduzem o risco sem garantirem ausência de erros.

## Prioridades de aplicação

P0 — #19 prazo da transação completa (EXT-004/010/011/012), #20 integração DTC (EXT-005/010), #21 identidade da sessão e medição (EXT-002/003/007), #23 protocolos (EXT-004/010/011/012). P1 — #26 ciclo de vida nativo e contratos do núcleo (EXT-001/002/003/006), #27 e F01/F12 integridade do lançamento e CI (EXT-008/009), F02.04 conceção de regressões e fuzzing limitado (EXT-013). Continuam obrigatórios os critérios de segurança #22 e a validação autorizada em hardware #28. #29 exige revisão independente e integrações sequenciais, sem autoaprovação.

Verificação deste lote — revisão das ligações às fontes e comparação das afirmações locais com o plano e os metadados atuais dos PRs. Sem alterações ao código da aplicação ou aos fluxos e sem testes Rust ou de hardware. Mantêm-se necessárias a revisão do PR documental e a CI aplicável do repositório.
