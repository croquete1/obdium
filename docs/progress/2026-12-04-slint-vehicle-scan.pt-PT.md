# F23.01/02/03/05/06 — Identificação do veículo numa única ação

[English](2026-12-04-slint-vehicle-scan.md)

Estado IN_PROGRESS (parcial). Issue #161. Sobre #167.

| Nível | Estado |
| --- | --- |
| Implementação | `VehicleScan` executa uma sondagem, lê VIN, prontidão e cada valor normalizado suportado em tempo real |
| Integração | «Identificar veículo» na página «Veículo e ECUs» do Slint. As linhas dependem do que o veículo comunica |
| Validação simulada | Processo simulado com pesquisa completa, prazo e cancelamento pelo utilizador |
| Validação física | Nenhuma. BLOCKED por #28 |

- Ler os códigos de avaria confirmados (modo 03) em último lugar e apenas se a prontidão indicar pelo menos um (F23.03).
- Uma opção desativada por predefinição inicia a identificação logo após a ligação, permitindo chegar ao relatório com uma única ação de ligação (F23.01).
- A pesquisa usa apenas as leituras existentes da sessão, sem pedidos OEM ou repetições.
- O registo incluído ou uma pasta de perfis importada identifica um perfil por ECU. Sem VIN único, a página explica a ausência de perfil e mantém os valores OBD genéricos (F23.05). Como não se lê a versão de software de um veículo ligado, os perfis específicos de versão ficam por selecionar.
- O prazo de 90 segundos cancela a sessão. A evidência anterior à interrupção permanece visível com a respetiva idade.
- Tal como na sessão existente, só veículos CAN clássico recebem leituras após a sondagem.

## F23.07 Memória de capacidades opcional

- `capability_cache` guarda por hash do VIN, protocolo e ECU os PID 01-20 do modo 01 indicados na sondagem. Nunca guarda o VIN.
- Desativada por predefinição. Cada identificação concluída compara os dados com a memória e indica por ECU se são novos, iguais ou alterados. Todas as sessões repetem a sondagem.
- Um ficheiro inválido é assinalado e preservado. A escrita usa um ficheiro temporário único e mudança de nome. «Esquecer capacidades guardadas» esvazia a memória.
- As observações com mais de 180 dias são assinaladas como expiradas e substituídas. O formato tem versão. Uma versão diferente é rejeitada sem alterar o ficheiro.
- Cada entrada regista o hash do registo de perfis OEM em uso. A mudança de registo substitui a entrada e informa o utilizador.

## 22/12/2026 — F23.06 / F22.06 · IN_PROGRESS

[PR #168](https://github.com/croquete1/obdium/pull/168) · [#26](https://github.com/croquete1/obdium/issues/26#issuecomment-7966449221). O formatador da bancada passa a abranger os valores em tempo real, os PID personalizados, as tendências, a amplitude e as marcas dos gráficos. A verificação bilingue distingue -2,50 de -2.50 e preserva N.m, o identificador CAN e os bytes brutos. Windows passou 89 testes Slint, Clippy, rustfmt, build debug e smoke nativo. Linux offline passou 94 testes Python. Sem hardware, revisão independente ou aceitação visual completa.

[Atualização F22.06](https://github.com/croquete1/obdium/issues/26#issuecomment-7967694057) em 22/12/2026 · A bancada partilha frases completas para a idade da identificação e do VIN, distingue 1 resultado dos restantes na pesquisa de portas e apresenta filtros de preferências e gravações em PT-PT e inglês. O seletor inclui JSON Lines. Passaram 89 testes Slint, Clippy, rustfmt, smoke bilingue Windows e 94 testes Python Linux. Os diálogos nativos não foram abertos pelo smoke. CI e revisão pendentes.

## 22/12/2026 — F23.07 · IN_PROGRESS

[PR #168](https://github.com/croquete1/obdium/pull/168) · [#161](https://github.com/croquete1/obdium/issues/161#issuecomment-7968108425). O estado de remoção das capacidades guardadas acompanha a mudança de idioma sem duplicar mensagens nas linhas da ECU. O aviso de falha distingue a remoção não confirmada. A regressão de colisão do ficheiro temporário falhou antes da correção e passou depois. Windows passou 582 testes core, 89 Slint, Clippy, rustfmt e smoke bilingue. Linux offline passou 94 testes Python. Pendentes CI do candidato e revisão independente. Sem hardware.

## F22.06 · Demonstração Slint · IN_PROGRESS

[PR #168](https://github.com/croquete1/obdium/pull/168) · [#26](https://github.com/croquete1/obdium/issues/26#issuecomment-7969337190). A demonstração recebe o estado da amostra e a sequência separadamente. A mudança de idioma atualiza a indicação de simulação, as rotações e as respostas por ECU sem nova leitura. A pré-visualização usa as mesmas linhas da apresentação em tempo real. O teste bilingue distingue zero de ausência de resposta e verifica a remoção da identidade da amostra quando esta deixa de estar disponível. Windows passou 582 testes core, 89 Slint, Clippy, rustfmt e smoke bilingue. Linux offline passou 94 testes Python. Pendentes CI do novo SHA, acessibilidade nativa e revisão independente. Sem hardware.

## F22.06 · Preferências importadas · IN_PROGRESS

[PR #168](https://github.com/croquete1/obdium/pull/168) · [#26](https://github.com/croquete1/obdium/issues/26#issuecomment-7969533807). O resumo em inglês fixo passou a usar o catálogo Slint. A mudança PT-PT/EN preserva as unidades e distingue o pedido de ligação automática da aplicação anterior da ligação nativa desativada. O modelo exclui a porta série. O teste nativo verifica a mudança de idioma e a remoção de dados obsoletos. Windows passou 89 testes Slint, rustfmt, Clippy e smoke. Linux offline passou 94 testes Python. Sem hardware. CI remota e revisão pendentes.

## F22.06 · Protocolos · IN_PROGRESS

[PR #168](https://github.com/croquete1/obdium/pull/168) · [#26](https://github.com/croquete1/obdium/issues/26#issuecomment-7970637242). O resumo de capacidades mantinha o identificador CAN em inglês. O teste nativo PT-PT falhou antes da correção e passou com o mesmo catálogo Slint para a seleção e as capacidades. A cobertura inclui o modo automático, os nove protocolos em ambos os idiomas, a velocidade da porta independente da rede e a limpeza da seleção. Windows passou 89 testes Slint, rustfmt, Clippy e smoke. Linux offline passou 94 testes Python. Sem hardware. CI remota e revisão pendentes.

## F22.06 · Seletores e unidades · IN_PROGRESS

[PR #168](https://github.com/croquete1/obdium/pull/168) · [#26](https://github.com/croquete1/obdium/issues/26#issuecomment-7971062086). A apresentação usava diretamente os nomes internos das unidades. O teste nativo falhou antes da correção e passou com o catálogo Slint. As 26 posições do seletor de unidades e as quatro opções CAN são verificadas em PT-PT e inglês. Os resultados personalizados, medições e gráficos usam a mesma função de apresentação. O conteúdo bruto e a configuração permanecem inalterados. Windows passou 89 testes Slint, rustfmt, Clippy e smoke. Linux offline passou 94 testes Python. Sem hardware. CI remota e revisão pendentes.

## F22.06 · Contagem de DTC e idade das respostas · IN_PROGRESS

[PR #168](https://github.com/croquete1/obdium/pull/168) · [#26](https://github.com/croquete1/obdium/issues/26#issuecomment-7971529953). O teste PT-PT reproduziu «+1 adicionais». A contagem permanece numérica até à apresentação. O teste nativo passou em ambos os idiomas com respostas sintéticas de quatro, cinco e seis códigos pendentes. DTC, capacidades, prontidão, medições e PID personalizados usam uma função Slint comum para o tempo decorrido. Windows passou 89 testes Slint, rustfmt, Clippy e smoke. Linux offline passou 94 testes Python. Sem hardware. CI remota e revisão pendentes.

## F22.06 · Gravações JSON Lines · IN_PROGRESS

[PR #168](https://github.com/croquete1/obdium/pull/168) · [#26](https://github.com/croquete1/obdium/issues/26#issuecomment-7972186462). A análise OEM aceitava apenas listas JSON após validar o resumo JSON Lines. O teste de leitura offline falhou antes e passou com o leitor comum. Os limites de 16 MiB e 100 000 entradas mantêm-se. Uma última linha truncada após entradas válidas permite apenas um resumo parcial com aviso PT-PT/EN. A análise rejeita dados parciais e a importação rejeita linhas inválidas completas. Sem alterações nos ficheiros do utilizador ou comandos ao veículo. Windows passou 90 testes Slint, rustfmt, Clippy e smoke bilingue. Linux offline passou 94 testes Python. Sem hardware. CI remota e revisão pendentes.

## F22.06 · Identidade da gravação · IN_PROGRESS

[PR #168](https://github.com/croquete1/obdium/pull/168) · [#26](https://github.com/croquete1/obdium/issues/26#issuecomment-7972860213). A substituição do ficheiro após a importação alterava os dados analisados sem alterar o resumo. A regressão falhou antes e passou com uma única leitura. A aplicação conserva as entradas completas em memória até fechar a gravação, substituir a importação ou sair. Mantêm-se os limites de entrada de 16 MiB e 100 000 registos. O fecho limpa o resumo e o resultado offline sem eliminar o ficheiro nem descarregar os perfis de identificação. Windows passou 91 testes Slint, rustfmt, Clippy e smoke. Linux offline passou 94 testes Python. Sem hardware. CI remota e revisão pendentes.

## F23.07 e F23.06 · Validade temporal · IN_PROGRESS

[PR #168](https://github.com/croquete1/obdium/pull/168) · [#161](https://github.com/croquete1/obdium/issues/161#issuecomment-7973517749). A subtração saturada tratava observações futuras como recentes. A regressão falhou antes e passou com validação temporal anterior a qualquer atualização. Como a ordenação para retenção é global, qualquer entrada futura impede a comparação e a gravação do lote até o relógio alcançar a data guardada. O diagnóstico continua. Slint explica em PT-PT/EN a ausência de VIN único, de dados da pesquisa ou de hora válida. Windows passou 583 testes core, 91 Slint, Clippy, rustfmt e smoke bilingue. Linux offline passou 94 testes Python. Sem hardware. CI remota e revisão pendentes.

## F23.01, F23.03 e F23.06 · Sessão, prazo e respostas parciais · IN_PROGRESS

[PR #168](https://github.com/croquete1/obdium/pull/168) · [#161](https://github.com/croquete1/obdium/issues/161#issuecomment-7974142070). O prazo era verificado apenas com pedidos pendentes. Uma conclusão no limite podia iniciar outra leitura e uma identificação antiga podia cancelar outra sessão. Ambas as regressões falharam antes da correção. A identificação valida a instância e a geração antes de agir e descarta a conclusão tardia, preservando a evidência anterior. Uma simulação com duas ECU mantém as ausências de VIN, prontidão e DTC junto das respostas válidas. A interface distingue resultados parciais e PID 01 não suportado. Windows passou 587 testes core, 91 Slint, Clippy, rustfmt e smoke bilingue. Linux offline passou 94 testes Python. Sem hardware ou comandos de escrita. CI remota e revisão pendentes.

## F23.04/05/06/08 · Cobertura OEM por ECU · IN_PROGRESS

[PR #168](https://github.com/croquete1/obdium/pull/168) · [#161](https://github.com/croquete1/obdium/issues/161#issuecomment-7974776528). A regressão de dois perfis com o mesmo endereço de pedido e respostas CAN distintas reproduziu uma ambiguidade indevida. A seleção por resposta exclui apenas endereços de resposta conhecidos e diferentes. Correspondências sobrepostas ou sem versão necessária continuam bloqueadas. O cenário simulado de duas ECU verifica uma correspondência, uma versão ausente e a sequência exata de pedidos OBD padrão. O painel PT-PT/EN resume as ECU detetadas, as correspondências únicas e as ECU com OBD genérico. Uma nova ligação limpa os resultados anteriores. Sem novas definições de fabricantes, pedidos OEM ou hardware. Windows passou 589 testes core, 91 Slint, Clippy, rustfmt e smoke bilingue. Linux offline passou 94 testes Python. CI remota e revisão pendentes.

## F23.04/06/08 · Evidência de software e painel offline · IN_PROGRESS

[PR #168](https://github.com/croquete1/obdium/pull/168) · [#161](https://github.com/croquete1/obdium/issues/161#issuecomment-7975227659). Uma resposta inválida de versão podia ser ignorada perante uma versão válida. Duas regressões falharam antes da correção. A análise conserva no máximo uma versão por ECU e distingue dados inválidos, versões contraditórias e respostas negativas, incluindo 0x78, sem repetir pedidos. Apenas a ECU afetada fica sem perfil. O painel PT-PT/EN calcula a cobertura antes de limitar as linhas e limpa os dados ao fechar a gravação. Simulações com duas ECU, ordem invertida, versões duplicadas, perfis universais e respostas negativas. Windows passou 591 testes core, 91 Slint, Clippy, rustfmt e smoke bilingue. Linux offline passou 94 testes Python. Sem hardware, novos perfis ou pedidos ao veículo. CI remota e revisão pendentes.
