# Slint no OBDium · ecrãs, ficheiros e preferências

31 de dezembro de 2026 · **IN_PROGRESS** · [#530](https://github.com/croquete1/obdium/pull/530) · [#498](https://github.com/croquete1/obdium/issues/498) · [#26](https://github.com/croquete1/obdium/issues/26) · [English](2026-12-31-slint-pages.en.md)

A pré-visualização nativa já permite importar preferências com pré-visualização e cópia de segurança, continuar a ler uma gravação quando a substituição falha e guardar a ficha de veículo. O utilizador pode pesquisar os controlos e os resultados com o teclado. O contraste, a indicação de indisponibilidade e as secções que ficam visíveis em janelas pequenas foram verificados em ambos os temas.

O resultado mais recente vem primeiro. As secções seguintes registam as revisões anteriores e os testes executados em cada uma. As contagens são independentes. As provas de composição incluem também a [#531](https://github.com/croquete1/obdium/pull/531). O Tauri continua disponível durante a migração de acordo com o [ADR-001](../decisions/ADR-001-slint-migration.md).

## Exportar a ficha do veículo · F09.03 e F22.05–06

O Tauri já permitia guardar o resultado de uma consulta local em `vin_details.json`. Na versão Slint anterior a [c3cef82c](https://github.com/croquete1/obdium/commit/c3cef82cc646782368618d8d39a5f11aeb500943), o ensaio com a janela GTK conseguia consultar o catálogo, mas não encontrava como guardar o resultado. O ecrã **Veículo e ECU → Ficha** oferece agora duas saídas explícitas.

- **Guardar sem VIN** é a opção inicial. Produz o documento `obdium.vehicle-catalogue.v1` com os 41 campos, independentemente do filtro do ecrã. Indica a origem NHTSA vPIC, o SHA-256 da base e se o resultado é parcial. Os números conservam o tipo e a unidade aplicável. Um valor zero mantém-se zero. Os estados em falta, inválido, ambíguo, indisponível e sem suporte não inventam um valor.
- **Incluir VIN** leva a uma segunda escolha, válida só para esse ficheiro. A saída mantém o formato plano do Tauri, valores textuais em maiúsculas, exclusão de campos sem leitura e a grafia histórica `axel_count`. A ficha não comprova o equipamento instalado. Mesmo a cópia sem VIN pode revelar características do veículo.

O documento é gerado a partir da consulta validada que aparece no ecrã, sem voltar a ler a base. Uma nova consulta, edição ou cancelamento invalida a escolha anterior. Reescrever o mesmo VIN não reativa um diálogo antigo. O seletor e o gravador partilham a exclusão mútua dos relatórios. A gravação exige um nome livre e não substitui ficheiros. Fechar, alterar a consulta ou exceder a validade impede uma confirmação indevida.

A primeira passagem em Windows mostrou que o foco voltava à introdução do VIN depois de cancelar o seletor. O ecrã conserva agora a secção do resultado. A 960 × 540 as três ações em português não cabiam na mesma linha. A ação de guardar ocupa uma linha própria. As imagens sintéticas mantêm a escrita desativada. Os ensaios com diálogos reais usam um perfil temporário.

### Regressões e ensaios locais

- `legacy_export_requires_a_new_identified_choice_and_preserves_the_tauri_contract`, `report_keeps_all_statuses_units_and_zero_but_never_needs_an_identifier`, `retyping_the_same_vin_cannot_revive_a_picker_or_overlap_another_export`, `completion_before_retyping_never_confirms_the_next_profile` e `export_consent_keeps_the_results_section_after_cancellation_and_reopening` passaram.
- Na #530 isolada passaram 300 testes Rust em Linux e 295 em Windows. A formatação, os dois modos de Clippy, a compilação de distribuição, os 427 testes dos scripts e a verificação de House Rules passaram. Cada sistema produziu 245 capturas verificadas dos sete ecrãs, incluindo 24 casos dos dois formatos de ficha.
- Em Windows, `slint_windows_choices.ps1 -IncludeVehicleExport -IncludePreferenceMigration` instalou o catálogo no perfil de teste, confirmou a consulta, o cancelamento e os dois ficheiros. No Linux, `slint_import_dialogs.py` e a variante `--vehicle` validaram os seletores GTK reais, a instalação, os documentos e o restauro. Passaram ainda o arranque X11 e Wayland, a navegação AT-SPI, o arranque em Windows e UI Automation.
- SHA-256 dos executáveis locais desta revisão em Linux `0bcc6c9539553e89ea2d01e0c9e11616982a5d94e1db857b6b38e33f337cc8ae` e Windows `3cb53ebca1567b1dad26f68acc9d43a18e20e608cb4d36363132989e902c75c4`. Estes testes não envolveram um veículo nem substituem a aceitação independente, a CI ou os testes de distribuição.

## Substituir uma gravação sem perder a leitura em curso · #498 · F22.05/F22.06

Antes de [41144986](https://github.com/croquete1/obdium/commit/411449860c1cd2d71d809b0a138a445f63575592), o seletor de ficheiros real em Linux demonstrou que a segunda escolha inválida eliminava da interface a gravação já aberta e o botão para a fechar. A importação encerrava o leitor ativo antes de conhecer o resultado.

- O leitor em uso mantém a posição por PID, as respostas em memória e os resultados já apresentados enquanto outro leitor valida a escolha. A troca só ocorre quando esse leitor devolve uma gravação válida. O limite mantém-se em 16 MiB por ficheiro, com uma única substituição em validação.
- A mensagem explica que o ficheiro anterior continua aberto. Fechar descarta a escolha pendente e uma resposta tardia. Uma caixa de seleção ainda aberta não permite iniciar uma segunda seleção. O botão de fecho fica junto da importação. Em janelas curtas os totais passam a três linhas para manter as respetivas etiquetas.
- A regressão de leitura verifica primeiro o zero válido e depois 42 km/h, sem depender de voltar a ler o ficheiro original. Cobre ficheiros inacessíveis, demasiado grandes ou malformados, encerramento, uma troca válida e as restrições de uma gravação parcial. O primeiro ensaio de encerramento durante a escolha ainda permitia uma segunda caixa de diálogo. O estado pendente passa a terminar apenas quando a primeira devolve o resultado.

Na #530 isolada passaram 294 testes Rust em Linux e 289 em Windows, os dois modos de Clippy e 427 testes dos scripts. Os dois sistemas produziram 221 PNG cada. A verificação AT-SPI em Linux e a de UI Automation em Windows passaram. Os 11 diálogos GTK incluíram a rejeição seguida da troca válida e a confirmação dos bytes dos ficheiros de teste. A prova de Windows inclui o perfil de preferências e o cancelamento. O ciclo real de seleção de duas gravações foi medido em Linux. SHA-256 dos executáveis de distribuição locais em Linux `43eafe2d4221cb6d9f9ff0db1183b052822d9d585801a6df369657535442075b` e em Windows `ff4e62aa255212ccc6fca79b41bb9d2de38cfefb4c7c96c369259f4b8fb1ba92`.

## Seleção da secção após importar e redimensionar · #498 · F07.06

O ficheiro válido revelou outro problema no primeiro uso. A posição de destino era calculada antes de existirem as duas linhas de unidades guardadas. No ensaio a 960 × 540, o resumo ultrapassava a área visível em 165 px. Depois de o fazer aparecer, o indicador ainda ficava em Unidades porque dois destinos diferentes podiam coincidir com o fim da página.

Os atalhos de secção de diagnóstico, veículo, gravações, demonstração, definições e consola agora conservam o destino escolhido enquanto a posição se mantém. Uma mudança no tamanho da janela ou no conteúdo reposiciona essa secção sem voltar a focar o primeiro campo. Ao deslocar manualmente a página, o indicador volta a seguir a posição visível. A abertura do seletor, o restauro e a gravação das unidades continuam a exigir ações próprias.

`migration_review_reveals_both_rows_on_the_first_import_and_after_restore` verifica a primeira importação, nova importação, restauro e os painéis abertos. `a_new_profile_keeps_the_migration_tab_until_the_user_moves_to_another_section` mede o sublinhado desenhado pelo Slint e verifica a edição com teclado. Antes da alteração do componente partilhado, o sublinhado desaparecia do separador certo ao passar para 1024 × 768.

Em Windows, três de cinco ensaios com `-IncludePreferenceMigration` falharam na confirmação redundante da expansão do menu Idioma. A árvore UI Automation já tinha retirado o controlo entre duas leituras. Reutilizei o procedimento `Set-Expansion` da #531 (introduzido em `9a9ddef2`). A ação inicial é única. A prova posterior exige o estado e conteúdo corretos numa árvore válida, antes e depois do pedido redundante, dentro dos mesmos cinco segundos. Oito execuções seguidas com perfis isolados passaram.

Outra regressão reproduzida em Definições ocorria quando surgia o destino de gravação. O separador ativo mudava enquanto se editavam unidades. A seleção passa a identificar a secção, mesmo quando se acrescenta ou retira o destino. `unit_edits_keep_the_same_section_when_a_recording_destination_appears_and_disappears` e `recorded_dtc_section_survives_the_insertion_and_removal_of_the_chart` cobrem as duas listas de secções.

A revisão [3e0bc713](https://github.com/croquete1/obdium/commit/3e0bc713a5d0b138eef29c986feed2392fe4ccf7) passou 282 testes em Windows e 287 em Linux. Em [f59f7985](https://github.com/croquete1/obdium/commit/f59f7985eabe6f94d6b7742e45c74914b019dff7), passaram os 286 testes em Windows, 291 em Linux, 426 dos scripts em Linux, House Rules, formatação, Clippy com e sem `test-support` e compilação de distribuição. A matriz visual verificou 221 PNG por plataforma, incluindo a revisão e o restauro. Os nove diálogos GTK, AT-SPI, X11, Wayland e a navegação UI Automation em Windows passaram com perfis isolados. A prova de Windows inclui o parâmetro `-IncludePreferenceMigration`. Os resumos SHA-256 dos executáveis são `f83ee54baae5cb71776f5d40ab2debfe4c847c2ea1df3c39644f3f7d4039f507` (Windows) e `b31c0c3030275f89a50b9d8bf2dc0cb6d6f949e404a184e6de3f06dd5cadc279` (Linux).

## Manter o perfil guardado visível após um erro · #498 · F22.06

Na versão que junta #530, #531, main e #490, a abertura de um ficheiro inválido fazia desaparecer o resumo da árvore de acessibilidade. O ficheiro guardado mantinha os mesmos bytes. O seletor de ficheiros GTK mostrou a diferença. A linha de erro passava a ocupar 24 px e o conteúdo seguinte ficava fora da área visível. Em `migration_review_shows_the_error_and_saved_profile_without_scrolling_after_bad_input`, a 960 × 540, faltavam 77 px para ver o resumo.

O fluxo volta a colocar o foco na importação após uma tentativa sem sucesso. A grelha junta as seis unidades guardadas e separa as opções informativas. O teste verifica a apresentação em português e inglês com o painel aberto e fechado. Em Linux, `slint_import_dialogs.py` passou nos nove diálogos nativos. Exige o erro, o estado do perfil, as seis unidades exatas e as opções de diagnóstico na mesma leitura, sem deslocar a página. O ficheiro inválido e o perfil anterior ficaram inalterados.

A [#530 em `3e0bc713`](https://github.com/croquete1/obdium/commit/3e0bc713a5d0b138eef29c986feed2392fe4ccf7) inclui a opção `-IncludePreferenceMigration` em `scripts/tests/slint_windows_choices.ps1`. Usa o exemplo em `frontend/tests/fixtures/legacy-preferences-v1.json` e um perfil temporário com as pastas de utilizador, necessárias ao seletor. Fecha apenas a janela modal do processo de teste, valida o cancelamento, compara as impressões digitais dos dois ficheiros antes da confirmação e, depois do restauro, compara todo o conteúdo JSON. A serialização Rust altera a ordem das propriedades. O primeiro ensaio que comparava texto mostrou esta diferença. A verificação atual conserva tipos, dados e nomes dos campos. A seleção de um ficheiro real em Windows não foi ensaiada. Em Linux foi usado o seletor GTK com ficheiros sintéticos.

## Rever preferências e recuperar uma cópia · #498 · F22.06

Após uma importação válida, escolher um JSON malformado no diálogo nativo mantinha o ficheiro guardado, mas ocultava o resumo e a opção de aplicar a ligação. Também era possível repor seis unidades sem conhecer o efeito da cópia. O [dff1c6b9](https://github.com/croquete1/obdium/commit/dff1c6b9f2a02f200c0b29e1464ef487aa698735) separa a seleção, a revisão e a aplicação.

- A tabela mostra os valores atuais, propostos e efetivos. As escolhas locais continuam assinaladas mesmo quando o ficheiro propõe outro valor. O marcador identifica apenas as linhas alteradas. O resumo oculta a porta e distingue os automatismos pedidos no ficheiro antigo do comportamento da aplicação nativa.
- Abrir o ficheiro mantém os dados em revisão. O foco inicial permite cancelar. Sair da página cancela a revisão. Cada restauro exige nova confirmação. Alterar a cópia invalida a autorização. Um ficheiro malformado preserva o perfil e o rascunho.
- O processo não liga o adaptador, não pede diagnósticos e não altera as bases de dados nem o ficheiro Tauri original.

As seis regressões `migration_review_` verificam a disposição, os marcadores, as unidades, as confirmações repetidas ou desatualizadas, os dados inválidos e o consentimento. A verificação compacta encontrou textos a exceder o painel em 13 px e 23 px, seguidos de um corte de 7 px em Windows. A correção passou 281 testes em Windows e 286 em Linux, com 221 capturas em cada sistema. O ensaio isolado em Linux inclui nove diálogos nativos. Compara os ficheiros durante a revisão, após cancelar, após uma seleção inválida e na criação e reposição da cópia.

A combinação das duas branches revelou mensagens `Speed` e `Cancel` duplicadas, apesar de a junção Git não ter conflitos. Os testes de tradução rejeitaram a combinação. A tabela reutiliza agora o termo da velocidade do veículo e o botão de cancelar identifica a revisão. O catálogo comum é verificado com ambas as branches presentes.

## Ficha local, definições e consola · #498 · #530 · F07.03/F22.06 · IN_PROGRESS

A 960 × 540, com os dois painéis abertos, a ação para guardar unidades ficava 149 píxeis lógicos abaixo da área visível. A consola não mostrava um código completo, a demonstração escondia as primeiras respostas sob os filtros e o catálogo cortava o cabeçalho dos resultados. Os testes da janela compacta e as capturas nativas cobrem estes casos.

- Em Definições, o estado das seis unidades acompanha a mudança de secção. Guardar e descartar continuam a usar as ações existentes. Os erros têm prioridade sobre as mensagens de sucesso. A confirmação de gravação mantém a altura disponível.
- A demonstração distingue um zero observado de uma ausência de resposta. Na consola, Enter preenche o código se a pesquisa encontrar uma única opção. Só a ação explícita de leitura envia o pedido.
- Em Veículo e ECU, o atalho Ficha leva ao filtro dos resultados. É possível pesquisar os 41 campos das seis secções e filtrar por estado. A contagem considera os resultados antes do filtro de estado. A pesquisa admite até 256 bytes em UTF-8 e usa os valores apresentados no idioma escolhido. Exclui o conteúdo original de campos sem resolução. Uma nova ficha limpa os filtros. Não há nova consulta, instalação ou pedido ao veículo.
- Ao deslocar uma ficha curta até ao fim, a barra realçava VIN local. O destaque acompanha agora a deslocação manual e respeita a escolha explícita entre atalhos com a mesma posição. Na primeira passagem, duas capturas em português no Windows ainda ultrapassavam a altura disponível. A contagem passou para junto da opção de valores originais, mantendo a verificação de altura total. Os 12 casos do catálogo passaram.

Em `342219b108dcb8922683ee9c50a050028cd9f46c`, o Slint passou 271 testes no Windows e 276 em Linux com `test-support`, as duas configurações de Clippy, a compilação de produção sem rede, UI Automation no Windows, AT-SPI, X11 e Wayland em Linux e 197 capturas nativas em cada sistema. Os 426 testes dos scripts passaram em Linux. Entre as regressões estão `compact_unit_actions_follow_a_draft_across_sections_without_implicit_saves`, `compact_console_search_accepts_only_one_match_and_never_submits_a_read`, `compact_demo_exposes_zero_and_no_reply_before_filters` e os seis testes `catalogue_review_`. A prova usa um perfil sintético e sessões simuladas.

## Percurso por teclado nas duas branches · F07.06/F22.06

O percurso prolongado nos gráficos chegou à última ação sem tempo para validar o resultado. O limite é de oito segundos. Cada Tab consultava a função de todos os elementos, incluindo textos sem foco. Para cada tecla, a verificação agora obtém todos os estados e só consulta a função de quem tem foco e de todos os candidatos com o nome pedido. A validação continua a rejeitar duplicados, funções erradas, estados inválidos, perda de foco e processos substituídos. Mantém o limite de tempo, o número máximo de teclas e o orçamento de recuperação da árvore.

`test_tab_preserves_the_focus_role_without_querying_unrelated_labels` detetou três leituras da função de um controlo que recebeu foco uma vez. Agora só há uma. A travessia usa a leitura de cada ramo antes dos irmãos da #530 e reutiliza a observação anterior da #531. `test_reads_each_child_before_a_sibling_can_invalidate_it` e `test_tab_moves_focus_to_the_button_without_activation` verificam o comportamento em ambas. Após a redução das consultas, três ensaios instrumentados na #531 chegaram à última verificação com 1,66 a 1,91 segundos ainda disponíveis. As provas simulam dados e exercitam o teclado na janela nativa. A avaliação com utilizadores de leitores de ecrã permanece em aberto.

## Medição da proposta tipográfica da #498

A família continua em avaliação. Usei em memória o ZIP de [Inter 4.1](https://github.com/rsms/inter/releases/tag/v4.1), com 33 707 794 bytes. O ficheiro `InterVariable.ttf` tem 879 708 bytes. A [licença desta versão](https://github.com/rsms/inter/blob/v4.1/LICENSE.txt) ocupa 4 380 bytes e corresponde ao ficheiro no repositório. O GitHub não publicou um resumo no campo `digest` deste anexo. Os valores SHA-256 abaixo identificam os bytes consultados localmente.

| Ficheiro | SHA-256 |
| --- | --- |
| Inter-4.1.zip | `9883fdd4a49d4fb66bd8177ba6625ef9a64aa45899767dde3d36aa425756b11e` |
| InterVariable.ttf | `4989b125924991b90d05b2d16e0e388c48f7d5bb8b30539bbf9c755278d0ccaf` |
| LICENSE.txt | `262481e844521b326f5ecd053e59b98c8b2da78c8ee1bdbb6e8174305e54935a` |

Com `fc-query --index 0 --format '%{charset}'` (fontconfig 2.15.0) a fonte declarou 2 851 pontos Unicode. Cobriu os 109 caracteres imprimíveis distintos das 1 430 mensagens portuguesas na #530 (`3e0bc713`) e os 124 das 1 639 da #531 (`72fa4092`), assim como os textos ingleses e os símbolos literais dos ficheiros Slint das duas revisões. Esta contagem exclui os cabeçalhos dos catálogos. Os nomes de ficheiros, valores do utilizador e texto livre do equipamento podem exigir outra família de substituição.

Para estimar o custo, subtraí o tamanho do arquivo vazio ao de um arquivo em memória com `fonts/InterVariable.ttf` e `fonts/LICENSE.txt`. O acréscimo no formato ZIP sem compressão usado pelo teste portátil foi de 884 320 bytes. Para a carga Linux, com os mesmos dois ficheiros sob `opt/obdium-slint-preview/`, tar com gzip no nível 1 acrescentou 564 227 bytes. Os instaladores finais incluem outros dados e metadados. Faltam a decisão sobre a família, provas de legibilidade a 12 e 13 px e a medição do pacote integrado. A aplicação conserva as fontes do sistema. Nenhuma fonte foi instalada, guardada no repositório ou incluída no executável.

## Seleção e prontidão em janelas compactas · #498 · #530 · F07.01/F22.06 · IN_PROGRESS

Nos sete ecrãs, os seletores com mais de seis opções permitem pesquisar localmente. Com o menu aberto, as setas e as teclas Page Up e Page Down percorrem as opções. Enter confirma e Esc cancela. A pesquisa aceita termos fora de ordem e sem acentos. Cada opção mantém o índice e o texto originais. Se a lista for substituída, o menu fecha. A caixa de seleção, o título e a descrição partilham um único alvo de foco.

Os filtros ocultos de prontidão ainda ocupavam espaço e empurravam uma ECU sem resposta para fora da área visível. A vista de revisão remove esses controlos e compacta os resumos por ECU. A vista completa mantém todos os monitores, as origens e os bytes. O teste de teclado verifica que é possível repor uma unidade sem alterar os restantes cinco rascunhos.

Os testes reproduziram a alteração prematura de PID, a falta de indicação de foco e a perda de um aviso na versão compacta desta branch. Cobrem os dois temas, pesquisas sem resultados, valores duplicados, limites da consulta, substituição da lista e teclas modificadoras. Os testes dos diálogos Linux e da consola em Windows exigem a gravidade localizada na mensagem. O Windows UI Automation e o AT-SPI verificam também a explicação para a indisponibilidade da comparação de VIN.

A 960 × 540 o painel histórico precisava de 424 px numa área de 328 px. O seletor de origem e o filtro de revisão partilham agora uma linha no diagnóstico e nas gravações. A idade da consulta fica junto ao título. Apenas as linhas de leitura usam menos espaço vertical. As seis respostas históricas, incluindo a resposta pendente, cabem com os dados originais. Uma pesquisa com dois resultados ocupa duas linhas. Na versão anterior, a altura medida era de 331 px antes e depois do filtro.

O ensaio Linux procurava o nome antigo das definições em maiúsculas. Um perfil preparado também podia esconder a falta de recursos. O ensaio verifica o nome e a função do controlo e confirma a presença do marcador de compilação. O arranque com perfil vazio falhou primeiro por não encontrar o catálogo. Com a estrutura completa, o Tauri instalou e verificou os 1 453 146 112 bytes. Mantiveram-se os limites de tempo e o comportamento da aplicação.

No painel de ligação de 960 × 540, o botão de ligar terminava 106 px fora da área visível em Windows. A vista compacta retira mensagens de espera repetidas, conserva os erros e o estado de ligação ou demonstração e mostra a consulta de capacidades após a ligação. O painel acompanha a posição do botão depois de dispor os dados de porta, protocolo e validação. A primeira versão reagia antes desse ajuste e ainda cortava 31 px. O teste verifica o arranque, a seleção da porta, a validação e a vista com ligação em ambas as línguas e sistemas. Nenhuma porta é aberta.

A verificação das gravações encontrou outro corte a 960 × 540. O gráfico ultrapassava a área visível em 40 px no Windows e 36 px no Linux. O título da tendência e o intervalo de respostas partilham a mesma linha. Os cartões compactos usam menos espaço vertical. O teste verifica ambos os limites do gráfico de oito posições, o gráfico em direto e as seis linhas de diagnóstico em português e inglês.

Na interface anterior herdada da #500, medi os ícones e os rótulos da barra lateral da #498. As opções inativas usam #d4dadf sobre #0f0f0f (13,59:1 face aos 2,05:1 reportados). A opção ativa usa #f7f3ff sobre #173b46 (10,98:1). O Edge apresentou essas cores nos nove destinos, nas três resoluções, com altura mínima de 40 px. O ensaio usou a simulação local do navegador e não valida o Tauri ou o adaptador.

No [caso da #498 com o ponteiro sobre o seletor](https://github.com/croquete1/obdium/issues/498#issuecomment-8160498609), o contorno Slint usa a cor de destaque sobre o painel. O contraste é de 5,60:1 no tema claro e 7,39:1 no escuro (antes 2,71:1 e 2,84:1). Em repouso, o contorno sobre o mesmo painel atinge 3,75:1 e 4,69:1. O teste nativo verifica os píxeis em repouso, com o ponteiro e com foco.

A base própria da #530 ainda usa o ficheiro de versões de #500. As 552 entradas resolveram-se, 434 no grafo Linux e 340 no Windows. As 64 indicações de licença em falta na raiz de cada pacote coincidem em identidade, proveniência e papel por plataforma com o [inventário anterior](f22-registry-license-files/provenance.json). Para a integração com a `main`, aplica-se o inventário de 557 entradas registado na [#531](https://github.com/croquete1/obdium/pull/531).

## Validação local em 31 de dezembro · F22.08 · IN_PROGRESS

Árvore funcional desta branch antes da atualização documental `4d2df942558edf5ed29454169632743559f60ff9`. Passaram 261 testes Windows, 266 Linux e 426 dos scripts em Linux. A árvore `bdb141d38326932080278f0b21d34f588c528bb7` combina as alterações de #530 e #531 com `main` (104253ee) e a proteção de dados da #490 (829e35e6). Nessa árvore passaram 427 testes Windows, 432 Linux e 497 dos scripts. O ensaio adicional com a #485 (73cd9435) passou 430 testes Windows, 435 Linux e 501 dos scripts sem conflitos de integração.

- Rust 1.100.0 com `cargo fmt --all -- --check`, `cargo clippy --locked --offline --all-targets -- -D warnings`, `cargo test --locked --offline --features test-support` e `cargo build --locked --offline --release` em `experiments/slint-preview`. Em cada branch e na versão combinada passou também o Clippy com `--features test-support`.
- Na raiz, `python3 -B scripts/check_house_rules.py` e `python3 -B -m unittest discover -s scripts/tests -p 'test_*.py'`. A interface anterior passou os 170 testes de JavaScript em Windows com Node 24.22.3.
- A versão combinada passou a verificação de origem do núcleo e de dependências nativas, a navegação no Windows UI Automation e no AT-SPI, o arranque X11 e Wayland, cinco diálogos de importação em Linux, o ciclo de atualização e reversão em ZIP Windows e DEB Linux com perfis sintéticos.
- Por plataforma, a #530 passou 197 capturas e a #531 passou 657. As 921 capturas da versão combinada em cada plataforma cobriram os sete ecrãs, PT-PT e inglês, os temas claro e escuro, 960 × 540, 1024 × 768 e 1440 × 880. Incluem 104 casos de faixas. O ensaio de escala separado passou 132 combinações em cada plataforma (44 a 125%, 44 a 150% e 44 a 200%). O teste mede a separação e o rótulo do eixo em píxeis lógicos. Os testes de dados usam exclusivamente simulação ou reprodução.
