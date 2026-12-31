# Navegação e contraste nas sete páginas Slint

[#498](https://github.com/croquete1/obdium/issues/498) · [PR #530](https://github.com/croquete1/obdium/pull/530) · [0d4e05f1](https://github.com/croquete1/obdium/commit/0d4e05f1701208575618254d2b9a2f172c1fcf65)

F07.01, F07.03 e F22.06 continuam **IN_PROGRESS**. A base é a [PR #500](https://github.com/croquete1/obdium/pull/500), revisão `d11bbae8`. As [capturas nativas](https://github.com/croquete1/obdium/pull/530) usam dados sintéticos.

## O que se pode fazer sem adaptador

| Página | Problema observado e correção |
| --- | --- |
| Tempo real | Um seletor vazio e ações indisponíveis deixavam a pessoa sem orientação. A página dá acesso à demonstração e às gravações. A porta vazia mostra uma indicação sem selecionar um dispositivo. |
| Diagnóstico | A pesquisa local de DTC ficava depois dos comandos do veículo. Abre primeiro e responde a Enter. Os atalhos mantêm os campos e levam às categorias, prontidão, dados históricos e PID personalizados. |
| Veículo e ECU | A identificação, o VIN local e as ECU têm atalhos permanentes. A ausência de sessão deixa de parecer um pedido em curso. |
| Demonstração | Os comandos aparecem antes da lista extensa de capacidades. A amostra identifica a simulação, o sensor e a categoria de DTC. O exemplo distingue 0 km/h de uma resposta em falta. |
| Gravações | A importação JSON e JSONL surge primeiro. Os detalhes dependem da gravação e o estado dos perfis continua visível se a importação falhar. |
| Definições | Aspeto, idioma e seis unidades usam grupos com rótulos. A navegação preserva as alterações pendentes e os controlos de consentimento, migração e recuperação. |
| Consola | Treze atalhos identificam códigos de leitura. Escolher um código preenche o campo e devolve-lhe o foco. O envio é separado e requer a autorização Rust existente. |

A captura nativa tinha outro problema. As opções e os resultados da demonstração não seguiam a inicialização normal. A preparação agora usa a mesma função das listas e uma resposta aceite pela sessão sintética. A imagem não pressupõe uma ligação física.

## Contraste e alvos de navegação

O [relato de contraste](https://github.com/croquete1/obdium/issues/498#issuecomment-8160498609) afetava o seletor ativo. O contorno reutilizava a cor da grelha. Ao passar o ponteiro, o painel ficava dos dois lados do contorno. A nova cor dos controlos é independente da grelha. O foco tem dois píxeis de espessura.

| Contorno face ao painel | Claro | Escuro |
| --- | ---: | ---: |
| Anterior, com ponteiro | 2,71∶1 | 2,84∶1 |
| Atual, em repouso | 3,75∶1 | 4,69∶1 |
| Atual, com ponteiro ou foco | 5,60∶1 | 7,39∶1 |

O mesmo problema afetava os campos de texto. O novo contorno abrange os doze pontos de edição e mantém os rótulos, a introdução de texto e a validação do componente nativo. A 960 × 540 no Windows, o limite exterior do campo de DTC passou de 1,03∶1 para 3,75∶1 em tema claro e de 1,49∶1 para 4,69∶1 em escuro. Na consola passou de 1,10∶1 para 4,10∶1 e de 1,48∶1 para 5,45∶1, respetivamente.

Os ícones ficavam seis píxeis acima do centro e o clique não selecionava a página. O ícone e o rótulo agora ativam o mesmo botão nativo, com uma única paragem de foco. A altura de cada destino adapta-se entre 32 e 46 píxeis. Permanecem os atalhos Ctrl+1 a Ctrl+7.

Outras 14 capturas usam a renderização por software do Slint no Windows. Um teste enviou eventos de ponteiro, foco e teclado numa cópia isolada da mesma interface. Estas imagens documentam o contorno e a edição. A matriz do executável de distribuição e os testes pelo teclado são independentes.

## Regressões observadas

- `enabled_choice_has_a_distinct_edge_at_rest_on_hover_and_on_focus` detetou 2,963∶1 no contorno claro sobre a superfície. Verifica os píxeis interiores e exteriores na posição real do seletor, incluindo após abrir e fechar com Escape.
- `editable_fields_keep_an_outline_without_losing_native_text_entry` falhou no contorno do campo de DTC. O teste verifica a apresentação em repouso, ao passar o ponteiro, ao receber o foco e ao introduzir P0300.
- `navigation_centres_icons_and_accepts_the_whole_row_at_both_sizes` falhou com o ícone descentrado. Mede o alinhamento e clica no ícone fora do botão de texto.
- `compact_navigation_and_each_workspace_fit_with_both_panels_open` detetou deslocamento horizontal, incluindo 14 píxeis em PT-PT no Linux. Exercita as sete páginas e as gravações com e sem sessão simulada.
- `captures_show_the_localized_choices_and_accepted_demo_without_an_adapter` e `console_shortcuts_only_edit_the_current_field_and_keep_the_real_gate` verificam a apresentação e os efeitos dos atalhos.

## Validação local

Código `0d4e05f1701208575618254d2b9a2f172c1fcf65` com Rust 1.100.0. As verificações acima passaram. Cada sistema gerou 197 capturas nativas, com os temas explícitos, inglês, PT-PT, 960 × 540, 1024 × 768, 1440 × 880 e os casos de escala adicional da matriz.

| Sistema | Verificações | SHA-256 do executável |
| --- | --- | --- |
| Windows x64 | 222 testes Rust, 143 testes Slint dos scripts, UI Automation e pacote portátil | `2f9fe7eef511b1dfebebd3de47bcab5193036bbc98a095ab51cbb805ece7b597` |
| Linux x64 | 227 testes Rust, 418 testes dos scripts, AT-SPI, X11, Weston e ciclo privado do DEB | `6adcc21d05b6223d199c5dd429bdca8da32255a69bf05515fd3321dcd277c47b` |

Executar Cargo em `experiments/slint-preview` e os restantes comandos na raiz. O empacotamento usa o binário de cada sistema.

- `cargo +1.100.0 fmt --all -- --check`
- `cargo clippy --locked --offline --all-targets -- -D warnings`
- `cargo clippy --locked --offline --all-targets --features test-support -- -D warnings`
- `cargo test --locked --offline --features test-support`
- `cargo build --locked --offline --release`
- `python -B -m unittest discover -s scripts/tests -p "test_slint*.py" -q`
- `python -B scripts/capture_slint_visual_evidence.py <binary> <empty-directory>`
- `python -B scripts/ci/slint_package.py`
- `git diff --check`

A interação passou pelos scripts `scripts/tests/slint_windows_choices.ps1` e `scripts/tests/slint_atspi_smoke.py`. No Linux também foi executada a descoberta com `test_*.py` na cópia isolada do repositório.

## Grupos de ações e navegação assistida

Em [2a806725](https://github.com/croquete1/obdium/commit/2a80672519d8acf47326bf7bdf402464f5e72cf4), as quatro ações locais passam a ter grupos com nomes estáveis na árvore de acessibilidade. As observações e as ações partilham a disposição visual e têm verificações distintas. Em Gravações, os formatos JSON e JSON Lines dão o nome ao grupo. O estado da importação é anunciado separadamente. Os atalhos para a demonstração, a pesquisa local, a importação e o preenchimento da consola mantêm as condições de acesso existentes.

O novo teste AT-SPI falhou na versão anterior por não encontrar o grupo de trabalho sem adaptador. A primeira versão com o grupo ainda expunha o mesmo nome numa segunda entrada de função desconhecida. O título visual herda o estilo através dos tokens do tema e o seu texto fica fora da árvore assistida. O AT-SPI voltou a passar e encontrou um único grupo. O teste Windows verifica o tipo de grupo, o nome e o controlo associado nas quatro páginas e a presença do título da secção de prontidão. Entre as 48 capturas PT-PT do Windows, 42 mantiveram o mesmo conteúdo binário. As seis alterações de imagem ocorreram em Gravações e foram revistas nos tamanhos 960 × 540, 1024 × 768 e 1440 × 880. Um ensaio de composição com a [PR #485](https://github.com/croquete1/obdium/pull/485) em `73cd9435` já não colide na contagem dos resultados.

Voltaram a passar a formatação, Clippy com e sem suporte de teste, a compilação de distribuição e 197 capturas em cada sistema. No Windows passaram 222 testes Rust, 144 testes dos scripts Slint, UI Automation e o pacote portátil. No Linux passaram 227 testes Rust, os 419 testes dos scripts, AT-SPI, X11, Weston e o ciclo privado de instalação, atualização, recuperação e remoção do DEB.

- Windows x64 · SHA-256 `c5f743768a7e1ce4aab8fbc5f2edd2b80475f1c25406417e2a2eb5c522ace274`
- Linux x64 · SHA-256 `272c7cb0161add4dcd2071e701e3ac941246053791e6f7ebe978cff08ca3b31a`

## Gravar, guardar ou eliminar

Em [9f709799](https://github.com/croquete1/obdium/commit/9f709799e2ce1c46b5495c5590e20c434f47e55f), a secção Gravação fica disponível no topo das Definições quando existe uma decisão de gravação. Os avisos sobre autorização, dados pessoais, limites e perda da cópia em memória ficam com as ações correspondentes. A quantidade de pedidos concluídos e o tamanho em bytes usam números inteiros com grupos de três algarismos. A alteração é de apresentação. O ficheiro JSON Lines, os limites, o consentimento e o pedido de confirmação para eliminar mantêm o comportamento anterior.

A 960 × 540, o botão para iniciar ficava parcialmente fora da área visível. O teste `the_complete_recording_panel_and_its_confirmation_fit_the_short_settings_view` falhou antes da correção. A verificação mede agora os dois eixos nos quatro estados, em inglês e português e nos dois temas. O teste de interação também revelou que o clique numa caixa de seleção não lhe passava o foco. A sequência clique, Tab e Espaço ativa agora a ação certa apenas depois de confirmar. O teste usa uma sessão simulada e verifica o número exato de pedidos e a ausência de diálogos inesperados.

Com Rust 1.100.0 passaram a formatação, Clippy com avisos tratados como erros e os testes com e sem `test-support`. Windows executou 169 e 225 testes, Linux 174 e 230, respetivamente sem e com suporte. Passaram ainda 144 testes de scripts Slint em Windows, os 419 testes de scripts em Linux, as compilações de distribuição e 197 capturas nativas por sistema. A validação local incluiu UI Automation e o pacote portátil em Windows, AT-SPI, X11, Weston e o ciclo de instalação, atualização, recuperação e remoção do DEB numa raiz privada em Linux. Na comparação das 48 capturas Windows em português no tema claro, mudaram apenas as nove da gravação.

- Windows x64 · SHA-256 `5112481d74bb2fc808f6d13980f52f07ae7de775f2649a07f8ac1ef9e729fc0e`
- Linux x64 · SHA-256 `0639a95ff5b3bb4917980d1a26fe5bc86b72b3cb7b6cfac22baaa586d32c2ea1`

## Foco entre secções

Em [99c2b156](https://github.com/croquete1/obdium/commit/99c2b1562a912d3daf6af8088ffdfd7fe2c19812), os atalhos de secção do Diagnóstico, Veículo e ECU e Definições passam a retirar o foco ao editor anterior. Antes, a página deslocava-se enquanto o campo escondido continuava a receber teclas. Um clique em Ler VIN seguido de uma tecla acrescentava uma letra ao VIN local. No Diagnóstico a primeira letra do nome de um PID não chegava ao campo visível. Em Unidades a seta não chegava ao seletor de velocidade.

O botão de navegação recebe o foco primeiro. Se o destino tiver um campo de edição adequado ou um seletor disponível com opções, o foco segue para esse controlo. Caso contrário fica no botão. Mantêm-se os rascunhos existentes. Mudar de secção não inicia pedidos, importações ou gravações, nem confirma ou guarda opções.

No Windows falharam antes da correção `diagnostic_links_move_typing_between_the_lookup_and_the_custom_pid`, `vehicle_links_never_type_in_the_manual_vin_after_leaving_it` e `settings_links_preserve_drafts_and_move_arrows_away_from_inactive_fields`. Passaram depois com eventos de rato e teclado na janela Slint. Dois casos adicionais cobrem seletores ativos e indisponíveis e a secção extra de gravação sem aceitar o consentimento. Para repetir os cinco casos, executar `cargo test --locked --offline --features test-support core_boundary_tests::window::sections::` em `experiments/slint-preview`.

Repetiram-se as verificações locais com Rust 1.100.0. Passaram formatação, Clippy estrito nas duas configurações, testes Rust, compilação de distribuição, verificações de acessibilidade e empacotamento descritas acima. Windows passou 169 testes normais e 230 com suporte de teste, mais 144 de scripts Slint. Linux passou 174 e 235, mais os 419 de scripts. As 197 capturas nativas por sistema passaram. No Windows, as 192 imagens em repouso nos dois idiomas, dois temas e três tamanhos mantiveram-se idênticas à revisão anterior.

- Windows x64 · SHA-256 `6b88906d0382d3d63324611d549100026b7576d1d4b209870f09995b17c7e39d`
- Linux x64 · SHA-256 `6240058a45983f35dffa8042119200889a0dd7894db45cdc3f0d91f2a1545e73`

## Limites e reversão

As alterações desta PR abrangem o Slint, a validação e a documentação. Mantêm os dados, o transporte e a autorização. Para reverter a apresentação, reverter `99c2b156`, `9f709799`, `2a806725`, `0d4e05f1` e `83da0dcf` por esta ordem. O painel adaptável e os gráficos completos são validados em conjunto numa árvore temporária separada.

As Actions permanecem desativadas. A revisão independente, a avaliação humana da acessibilidade e da paleta do sistema, a validação de DPI físico, os instaladores Windows, a CI aplicável e a integração continuam pendentes. Não houve ensaio em veículo nem aprovação de lançamento.

## 30 de dezembro · Navegação e contraste (#498)

Os sete destinos usam agora uma única área de interação por linha. A seleção tem uma barra, texto a negrito e fundo de destaque. O foco acrescenta um contorno duplo. A medição das cores explícitas dá 6,58∶1 no tema claro e 9,09∶1 no escuro para o texto e ícone selecionados. Nas linhas inativas, o contraste é 11,21∶1 e 11,68∶1. A paleta automática depende do sistema.

Validação local no Windows com Rust 1.100.0 e perfil de desenvolvimento sem símbolos de depuração. Passaram 230 testes com test-support, 144 testes de scripts Slint, 197 capturas e o ensaio de UI Automation. A regressão de geometria mede a linha selecionada e o foco com o ponteiro fora do menu antes de clicar no ícone seguinte. Assim, o contorno de passagem do rato não altera a medição ao redimensionar. Reverter primeiro este lote para repor os botões anteriores. Os resultados Linux e de distribuição acima pertencem à versão anterior.

## Secções e consola · #498 · #530

A seleção de secções em Diagnóstico, Veículo e ECU, Definições e Consola tem agora fundo, sublinhado e um contorno de foco independente. O contraste do texto selecionado é de 10,12∶1 no tema claro e 8,62∶1 no escuro. O contorno atinge pelo menos 3,39∶1. A consola permite saltar entre a edição, a resposta e a lista de códigos sem enviar pedidos. O teste console_sections_preserve_drafts_and_move_focus_without_sending_a_read falhou antes da alteração e passou na composição local com a #531 no Windows. A revisão independente e a validação em Linux continuam pendentes.

## Demonstração e respostas por ECU · #498 · #530

A demonstração ativa mantém três destinos visíveis enquanto se percorrem os resultados. A navegação preserva as escolhas e não repete o pedido. A regressão demo_sections_preserve_choices_without_requesting_another_sample falhou antes da alteração e passou na composição local com a #531.

A demonstração, a ficha do veículo e a consola usam ResponseRow para separar respostas extensas sem truncar o identificador, o valor ou a unidade. O texto atinge 13,16∶1 no tema claro e 14,37∶1 no escuro. O tema automático depende do sistema. O ensaio Windows UI Automation abrange a seleção de exemplos e a consola. Linux e revisão independente continuam pendentes.

## Navegação em gravações e contraste de diagnóstico · #498 · #530

Ao abrir uma gravação completa com reprodução disponível, a barra de secções permite regressar ao ficheiro, selecionar um PID ou consultar códigos e testes. O destino Gráficos surge quando há curvas. A navegação altera apenas o ponto de deslocação e o foco. A regressão recording_sections_do_not_advance_the_file_or_change_the_selected_codes falhou antes da alteração e passou na composição local com a #531.

As respostas de diagnóstico, consola e ficheiro partilham a apresentação dos códigos, das ECU sem resposta e dos testes incompletos. Uma resposta negativa gravada conserva o texto e o código. Na superfície das respostas, a cor de aviso atinge 6,27∶1 no tema claro e 10,14∶1 no escuro. A paleta automática depende do sistema. A validação Windows usa dados sintéticos. Linux e revisão independente continuam pendentes.

## Comparar suporte por PID · #498 · #530

Em Veículo e ECU, a secção Suporte ECU abre no inventário quando há resultados. Escolha um bloco e um PID para comparar a mesma posição hexadecimal em todas as ECU. A primeira opção repõe o bloco completo. A comparação usa o inventário já recolhido e não executa uma leitura. Mudar de bloco ou desligar limpa a seleção. Um bloco por observar mantém o estado desconhecido. Os bits de continuação ficam fora do seletor.

A regressão comparing_one_pid_keeps_unseen_blocks_distinct_and_never_queries_the_vehicle cobre as duas línguas e a distinção entre suportado, não suportado e desconhecido. O primeiro ensaio a 960 × 540 depois de configurar o idioma e as fontes das medições não detetou o aviso no ecrã. O atalho passou a privilegiar os resultados e a linha de aviso ganhou uma barra de contraste, mantendo a explicação textual. A mesma apresentação cobre pesquisa de ECU, PID personalizados e resultados gravados de VIN, monitores, tramas e OEM. Validação Windows sintética. Linux e revisão independente pendentes.

### 30 de dezembro · Prontidão por ECU · #498 / #530

No Diagnóstico, na Consola e nas Gravações, a lista longa dificultava encontrar testes incompletos. Cada ECU apresenta agora totais calculados a partir dos testes observados. O filtro oculta apenas testes concluídos ou não suportados. Mantém a luz de avaria, a contagem de códigos, os dados brutos, os estados desconhecidos e as respostas em falta. A substituição dos resultados repõe a lista completa.

A regressão readiness_focus_keeps_each_ecu_missing_reply_and_incomplete_monitor reduz 26 linhas a cinco. Em PT-PT com os painéis abertos a 960 × 540, as ações lado a lado excediam a largura disponível. Os rótulos compactos mantêm os nomes acessíveis completos. Passaram 235 testes Rust locais em Windows e 419 testes de scripts em Linux. F07.01 continua em curso, com validação gráfica em Linux e revisão independente pendentes.

### 30 de dezembro · Quadros congelados por ECU · #498 / #530

No Diagnóstico e nas Gravações, a sequência de respostas dificultava a consulta de uma única ECU. A seleção usa a origem original, mantém linhas sem ECU identificada e indica quantas linhas ficam visíveis. Os dois filtros são independentes e regressam à lista completa quando chegam novos resultados. A seleção consulta apenas o modelo em memória. Os avisos usam a mesma faixa e contraste das restantes respostas. As respostas separadas podem corresponder a eventos diferentes.

O teste each_frame_keeps_its_request_and_query_time_across_settings_and_navigation verifica o zero real da segunda ECU, a resposta pendente, a ausência de dados e uma seleção inválida. A verificação de apresentação falhou antes da alteração e passou com o componente partilhado. F07.01 em curso. A validação gráfica em Linux e a revisão independente continuam pendentes.

### 30 de dezembro · Respostas DTC · #498 / #530

A Demonstração não assinalava os avisos como o Diagnóstico. O componente comum também cobre a Consola e as Gravações. Os totais distinguem linhas com códigos, zero explícito, falta de resposta e resultados não validados. O filtro opcional oculta apenas o zero explícito e é reposto quando o modelo muda. A categoria, a origem e os códigos omitidos mantêm-se. O teste dtc_focus_only_excludes_explicit_zero_replies verifica a ordem, a preservação das linhas e o modelo original. F07.01 em curso. Validação local com dados sintéticos, sem veículo.

### 30 de dezembro · Leituras e bytes originais · #498 / #530

A Consola e a Demonstração apresentavam respostas em falta como leituras comuns. Agora partilham a lista de medições com a leitura manual. A reprodução também distingue avisos de erros. O filtro de bytes originais só aparece quando há medições elegíveis. A apresentação completa continua a ser a predefinida. A seleção não muda a gravação, o pedido ou a evidência guardada.

A verificação de apresentação foi atualizada para confirmar o percurso completo e o compacto. O teste compact_readings_keep_zero_and_never_hide_negative_or_unattributed_bytes preserva o zero, o NRC e a resposta sem origem. Passaram 237 testes Rust em Windows e 419 testes de scripts em Linux. F07.01 em curso.

### 30 de dezembro · Limites do Modo 06 · #498 / #530

Nas Gravações, os valores convertidos e os limites confundiam-se com os códigos e bytes originais. A barra acompanha os limites numéricos que o núcleo já calcula. O losango localiza a leitura e o texto indica a sua posição. A escala inclui valores exteriores ao intervalo. Quando os limites coincidem, a barra representa um ponto. Escalas desconhecidas e limites invertidos conservam a evidência textual sem desenhar um intervalo enganador.

O teste numeric_bands_include_outliers_and_keep_unusable_limits_off_the_scale cobre valores com sinal, zeros, extremos e escalas indisponíveis. O indicador não determina se o teste terminou nem se foi aprovado. F07.01 em curso.

### F07.01 · #498 · #530 · IN_PROGRESS

A identificação permite isolar uma ECU quando há várias. Os resultados gerais permanecem visíveis e uma nova pesquisa repõe a lista completa. A identificação e os perfis OEM gravados distinguem versões inválidas ou contraditórias de dados em falta. Contraste mínimo calculado dos avisos e erros no fundo das linhas em ambos os temas de 6,27:1.

scan_selection_preserves_general_evidence_and_resets_on_replacement verifica grupos, estados e renovação. Passaram 239 testes Rust no Windows e 419 testes de scripts em Linux. A revisão visual completa continua pendente.

### Estado de suporte dos PID · F07.01 · #498 · #530 · IN_PROGRESS

Veículo e ECU, demonstração e consola agrupam os resultados PID 00 por estado. O filtro conserva o protocolo e a origem. Os totais contam respostas por ECU, sem inferir leituras válidas. A escala por validar e o estado desconhecido têm texto e realce de aviso, também no suporte dos sensores.

capability_filter_keeps_protocol_warnings_and_separates_uncertain_scales cobre as quatro opções e o regresso à lista completa. Passaram 240 testes Rust no Windows e 419 testes de scripts em Linux. Falta a revisão visual integral.

### Respostas Mode 01 gravadas · F07.01 · #498 · #530 · IN_PROGRESS

A reprodução permite filtrar a resposta por ECU e consultar apenas os avisos. As respostas sem origem permanecem em qualquer seleção e os bytes de erro ficam visíveis. Uma nova resposta repõe todas as origens e desativa o filtro de avisos.

replay_filters_preserve_unattributed_responses_and_negative_bytes verifica a seleção, os bytes negativos e a reposição. Passaram 241 testes Rust no Windows e 419 testes de scripts em Linux. A interface Linux continua por validar.

### Respostas DTC por ECU · #498 · #530 · F07.01 · IN_PROGRESS

Uma resposta com cinco códigos ocupava duas linhas e contava como duas respostas. Cada linha adicional passa a indicar que pertence à mesma resposta. Diagnóstico, demonstração, gravações e consola permitem selecionar uma ECU sem ocultar as respostas em falta ou por validar. O filtro de zero códigos é reposto ao mudar de origem.

dtc_display_rows_preserve_source_codes_omitted_count_and_missing_reply verifica as linhas de continuação. dtc_source_filter_counts_replies_once_and_keeps_missing_sources cobre a contagem e os filtros. Passaram 242 testes Rust no Windows e 419 testes de scripts em Linux. A interface Linux continua por validar.

### Triagem do modo 06 · F07.01 · #498 · #530 · IN_PROGRESS

A gravação permite escolher a ECU e ver totais por posição numérica nos resultados disponíveis. A vista de avisos conserva testes fora dos limites, leituras não comparáveis, suporte incerto e respostas em falta da seleção. Os limites invertidos e a lista parcial têm destaque textual. Estar dentro do intervalo não comprova a conclusão do teste.

mode06_filters_preserve_repeated_tests_and_uncertain_support verifica testes repetidos, origens, suporte incerto e reposição dos filtros. Passaram 243 testes Rust no Windows e 419 testes de scripts em Linux. A interface Linux continua por validar.

### Triagem de respostas · F07.01 · #498 · #530 · IN_PROGRESS

Nas leituras manuais, demonstração, consola e PID personalizados, o resumo distingue leituras, valores inválidos, falta de resposta e outros casos a rever. O filtro é reposto quando chegam novas respostas. As respostas sem origem mantêm os bytes e a conversão indisponível conserva o valor de origem com destaque de aviso.

response_review_keeps_unknown_sources_and_conversion_failures_separate_from_zero cobre o zero, a ausência de origem, a conversão e os erros. Passaram 244 testes Rust no Windows e 419 testes de scripts Linux. Falta validar a interface Linux e concluir a revisão de contraste.

### Avisos das gravações · F07.01 · #498 · #530 · IN_PROGRESS

O filtro por ECU já distinguia avisos de leituras. Agora é possível escolher respostas negativas, pendentes, vazias ou NO DATA, detalhes de escala e leituras sem origem. Cada opção mostra a contagem. Uma seleção vazia explica como recuperar as restantes respostas. Trocar de origem ou gravação repõe a seleção.

replay_filters_preserve_unattributed_responses_and_negative_bytes cobre os filtros combinados, as gravações só com avisos e a reposição. O teste de altura dos controlos detetou a falta da altura partilhada e passou após a correção. Passaram 419 testes de scripts Linux. A validação gráfica Linux continua pendente.

### Unidades da versão anterior · F22.05–08 · #498 · #530 · IN_PROGRESS

As seis escolhas mostram a unidade importada e a substituição local. A pré-visualização repõe Automática no rascunho e exige Guardar para aplicar. Não substitui edições em curso nem inicia uma ligação. imported_units_are_a_reversible_draft_and_never_replace_an_unfinished_edit cobre recusa, pré-visualização e descarte.

Windows passou 245 testes Rust e Linux 419 testes de scripts. Com #531, a árvore 458c24708cad1af7ad326cb76638ba9c612c206e passou 384 testes Rust no Windows, UI Automation e 817 capturas. O executável de desenvolvimento com recursos e perfil sintético passou --smoke-test --verify-upgrade e rejeitou uma cópia inconsistente sem alterar os ficheiros. A compilação Linux offline passou --smoke-test com Xvfb (aviso de ausência de barramento de definições XDG) e o teste Weston com o caminho do binário de desenvolvimento.

F22.09 continua bloqueada. Esta prova não cobre instalação limpa, atualização entre versões distintas, reversão, desempenho comparado, todos os dados e diálogos, revisão independente ou aceitação física. Manter Tauri operacional.

### Contraste de ações e consentimento · F07.01/F22 · #498 · #530 · IN_PROGRESS

Os botões indisponíveis usam texto com contraste de 5,60:1 em tema claro e 7,23:1 em escuro. O foco e a ação acessível partilham o mesmo controlo. O aviso de restauro mantém-se nos dois estados. Só a caixa ativa permite alterar o consentimento.

`unavailable_actions_keep_their_own_readable_face_in_both_schemes`, 419 testes de scripts Linux e a automação Windows com a #531 passaram. Em Linux, X11 e Wayland arrancaram. O AT-SPI perdeu um nó durante Ctrl+3 com a aplicação ainda ativa. A repetição passou nos sete ecrãs. A estabilidade da transição continua por demonstrar.

### Campos bloqueados e leitura por teclado · F07.01/F22 · #498 · #530 · IN_PROGRESS

Os seletores e campos bloqueados partilham a marca, o fundo e o contorno dos botões indisponíveis. O editor nativo mantém o valor e a semântica. O teste `locked_connection_choices_keep_their_values_and_change_surface_in_both_themes` compara os estados com opções preenchidas.

O leitor AT-SPI agora lê cada ramo antes de pedir o elemento seguinte. Mantém a ordem do resultado e os limites de tentativas, nós, profundidade e tempo. O teste `test_reads_each_child_before_a_sibling_can_invalidate_it` falhou antes e passou depois. Passaram 420 testes de scripts Linux e 145 testes Slint em Windows. A execução Linux combinada com a #531 passou nos sete ecrãs em isolamento. Houve um timeout na cronologia sob carga. A estabilidade continua por demonstrar.

### Gravidade dos avisos e contraste dos resultados · F07.01/F22 · #498 · #530 · IN_PROGRESS

Os cartões têm contornos com contraste mínimo de 3,75:1 sobre o painel. O triângulo de aviso e o octógono de erro acompanham o texto. No painel claro, o contraste do texto é 5,34:1 e 5,59:1, respetivamente. `live_chart_alerts_render_separate_warning_and_error_marks` verifica os quatro estados no ecrã.

O teste Linux perdeu um descendente ao abrir Definições. A leitura da lista de filhos agora consulta o fornecedor AT-SPI sem reutilizar a lista em cache. `test_registered_app_reads_current_children_after_a_page_change` falhou antes e passou depois. As três sessões isoladas com a #531 passaram nos sete ecrãs sem aumentar prazos nem tentativas. Ainda houve recuperações de elementos substituídos. Faltam a aceitação Windows e a revisão independente.

### Seleção na consola · F07.01/F22 · #498 · #530 · IN_PROGRESS

O código e a descrição formam um único botão. O visto indica a correspondência com o campo de edição. Nos temas explícitos, o contraste mínimo é 8,62:1 no código, 6,58:1 na descrição selecionada e 5,60:1 quando indisponível.

O teste `console_description_fills_the_draft_without_submitting` clica na descrição, verifica 0100 e edita o campo pelo teclado sem enviar pedidos. A primeira execução detetou uma ligação em falta na janela de teste. A versão corrigida usa o editor Rust. Com a #531 passaram 396 testes Rust e 457 testes de scripts em Linux. Em Windows passaram 146 testes de scripts. Faltam a validação nativa em Windows e a revisão independente.

### Resumos por estado · F07.01/F22 · #498 · #530 · IN_PROGRESS

Os resultados de suporte, leituras e prontidão usam a mesma escala em quatro colunas. Em áreas estreitas, uma faixa proporcional acompanha o resumo textual. A largura vem do painel de deslocamento para evitar dependências circulares. As contagens mantêm o significado original com os filtros ativos.

A regressão `capability_filter_keeps_protocol_warnings_and_separates_uncertain_scales` verifica as quatro proporções com o painel de ligação aberto e fechado. Nos dois temas explícitos, o contraste mínimo é 5,34:1 no texto sobre o cartão e 4,82:1 nas barras sobre o fundo. A aceitação nativa Windows e a revisão independente estão pendentes.

### Consulta de DTC nos resultados · F07.01/F22 · #498 · #530 · IN_PROGRESS

O diagnóstico, a demonstração, as gravações e a consola permitem consultar os códigos recebidos no catálogo local. A ação atualiza a pesquisa de diagnóstico e mostra o resultado no próprio ecrã. O seletor elimina repetições, preservando as linhas de continuação, a origem e os avisos na lista. O resumo distingue respostas com códigos, zero códigos, ausência de resposta e resultados por validar.

`dtc_source_filter_counts_replies_once_and_keeps_missing_sources` verifica que o seletor respeita o filtro, exclui entradas inválidas e preserva respostas em falta. A validação Windows e a revisão independente continuam pendentes.

### Limites de gravação e navegação · F07.01/F22 · #498 · #530 · IN_PROGRESS

O contraste dos separadores claros passou de 1,26 para 3,41 sobre o painel e atingiu 3,73 sobre a superfície. A secção ativa tem um traço três vezes mais espesso. A gravação distingue o número de pedidos, os bytes JSON Lines e o espaço com reserva para conversão. Os indicadores realçam os 90% sem alterar a decisão de parar, o consentimento ou os ficheiros.

A regressão em `test_slint_theme_contrast.py` falhou nos dois fundos antes da correção e passou depois. Passaram os 51 testes Linux de gravação do núcleo. A transição definitiva continua dependente da ADR-001.

### Legendas dos resultados · F07.01/F22 · #498 · #530 · IN_PROGRESS

A faixa compacta não identificava diretamente as categorias. A grelha coloca cada quantidade ao lado da categoria e usa um quadrado vazio para zero. Diagnóstico, prontidão, suporte de PID e leituras partilham a legenda. O resumo acessível continua a anunciar os números e a barra mantém a escala do conjunto. A regressão de suporte verifica as quatro marcas e as proporções nas duas larguras.

### Pesquisa na consola · F07.01/F22 · #498 · #530 · IN_PROGRESS

A pesquisa filtra os 13 códigos existentes por código e palavras da descrição traduzida. O contador mostra a fração visível e a ação de limpar devolve o foco à pesquisa. As mensagens de bloqueio usam o símbolo e o contraste dos avisos partilhados. A pesquisa é local e separada da edição e do envio. A regressão em `window/sections.rs` verifica os dois idiomas, a preservação do rascunho e a ausência de comandos.

### Revisão de respostas por página · F07.01/F22 · #498 · #530 · IN_PROGRESS

A revisão aplica primeiro a origem e o tipo de aviso. A página apresenta até oito respostas, o intervalo de linhas e a posição no conjunto filtrado. Mudar de origem, categoria ou gravação repõe a primeira página. A opção de ocultar bytes para medições válidas mantém o contexto entre páginas. A regressão `recorded_pages_keep_warning_bytes_and_reset_after_filtering` verifica a última página incompleta, a ordem e os bytes das respostas negativas.

### Respostas VIN por ECU · F07.01/F22 · #498 · #530 · IN_PROGRESS

Veículo e Consola distinguem respostas VIN, ausências de resposta e suporte não indicado. Os rótulos dispensam a cor. O contraste mínimo do texto nos dois fundos é 5,34:1 no tema claro e 7,05:1 no escuro. A consola exige correspondência com o comando concluído e só 0902 pode contar VIN recebidos. A sessão já limpa observações anteriores. O teste injeta um estado incoerente e confirma que o resumo não contém o VIN.

Validação local conjunta (árvore `03c3428457c539609a28c5e802dab08cb09b07c0` antes das notas). No preview, `cargo test --locked --offline --features test-support` passou 402 testes no Windows e 407 no Linux. Passaram os 457 testes Python no Linux e cinco diálogos em ambiente isolado. A duplicação intermitente no AT-SPI não se reproduziu aqui. Evidência simulada. Faltam versão de produção, instalador, comparação de desempenho, revisão independente e aceitação com veículo.

### Mapa de comparação do modo 01 · F07.01/F22 · #498 · #530 · IN_PROGRESS

Cada uma das 31 posições de dados do bloco distingue as ECU que indicam suporte, ausência de suporte e informação desconhecida. O bit de continuação fica de fora. A seleção de uma coluna ou do código por teclado permite comparar as ECU. Os botões percorrem respostas positivas ou divergentes. Um bloco ausente nunca conta como divergência. O fundo do gráfico separa os segmentos e o contraste mínimo das marcas sobre esse fundo é 6,27:1 no tema claro e 9,61:1 no escuro. O teste `comparing_one_pid_keeps_unseen_blocks_distinct_and_never_queries_the_vehicle` seleciona uma coluna no ecrã, limpa a seleção e verifica as mudanças de bloco, tradução e desconexão.

Árvore conjunta `bb6b6ae8d21437c554a353bb02c85c0baaa83d9d` antes das notas. No preview, `cargo test --locked --offline --features test-support` passou 403 testes no Windows e 408 no Linux. Os 457 testes Python passaram no Linux. Dados simulados. Faltam compilações de produção, instaladores, desempenho comparativo, revisão e aceitação com veículo.

Após cancelar a pasta OEM, o mesmo botão surgiu em `application/0/3/2` e `application/0/4/2`. O leitor só descarta a travessia por deslocação após confirmar que a posição antiga mudou e a nova mantém o mesmo objeto. Preserva os limites e prazos. Duplicados estáveis e botões distintos repetidos continuam a falhar. O teste de inserção exercitou a recuperação. Os três ensaios finais passaram os cinco diálogos cada sem acionar a recuperação. Passaram os 459 testes dos scripts em Linux, incluindo duas novas regressões.

### Pesquisa entre secções do catálogo · F07.01/F22 · #498 · #530 · IN_PROGRESS

A pesquisa combina palavras dos nomes e valores apresentados nas seis secções. Limpar a pesquisa repõe a secção selecionada. Um filtro permite consultar apenas campos com valor único, incluindo zero. As mensagens distinguem dados ambíguos, ausentes, inválidos e ilegíveis. O contraste mínimo explícito dos resultados sobre o painel é 5,34:1 no tema claro e 7,05:1 no escuro. O teste `catalogue_search_tracks_language_section_and_missing_values_without_another_lookup` verifica alterações de idioma e valores originais, dados ocultos, pesquisa demasiado longa e filtragem local.

Árvore conjunta `6986ea5aa43872ef7786ccb4111caea834ecbda7` antes da atualização da evidência. Arranque e UI Automation passaram no Windows, incluindo a troca de vista aos 12 s sem avançar a gravação. Evidência simulada. Faltam compilações de produção, instalação limpa e atualização, reversão, desempenho comparativo, revisão e aceitação com veículo.

### Filtros da consola de leitura · F07.01/F22 · #498 · #530 · IN_PROGRESS

A consola cruza a categoria com a pesquisa nos 13 códigos sem alterar o rascunho nem enviar pedidos. O texto dos cartões usa fundos explícitos com contraste mínimo de 5,60:1 no tema claro e 7,23:1 no escuro. Os testes da consola verificam os dois idiomas e a mudança de fundo da descrição selecionada.

Árvore conjunta antes das notas finais. Dados simulados. Faltam produção, atualização, reversão, revisão e aceitação com veículo. 91376718b67baf9c982c16ff3e074fb68f5f28bb · cargo test --locked --offline --features test-support · Windows 404 · Linux 409.

### Origem dos códigos · #498 · #530 · F07.01/F22 · IN_PROGRESS

Diagnóstico, demonstração, gravações e consola identificam as ECU que comunicaram o código selecionado sem duplicar continuações nem atribuir respostas ausentes. As respostas sem identificação indicam origem desconhecida. Contraste de 10,12:1 no tema claro e 8,62:1 no escuro.

64967d812ae441326c8ae83837eee4f4ee72ef80 · cargo test --locked --offline --features test-support · Windows 404 · Linux 409 · Dados simulados. A aceitação F22.09 continua pendente.

### Prontidão por ECU · #498 · #530 · F07.01/F22 · IN_PROGRESS

O diagnóstico, as gravações e a consola permitem escolher uma ECU para ver em detalhe. As restantes mantêm os resumos, os monitores incompletos ou desconhecidos e os avisos de falta de resposta. A seleção inválida mostra todas as linhas. A origem desconhecida é explícita.

c641708c01c477b6029c68059becc3324939a6c2 · cargo test --locked --offline --features test-support · Windows 405 · Linux 410. O teste de arranque com --verify-upgrade preservou cinco ficheiros sintéticos e rejeitou uma cópia inconsistente nos dois sistemas. Compilação de desenvolvimento, sem instalação. A aceitação F22.09 continua pendente.

### Pesquisa de bytes nas gravações · #498 · #530 · F07.01/F22 · IN_PROGRESS

A pesquisa aceita de um a quatro bytes completos, conserva os filtros por origem e aviso e reinicia a paginação. A mudança de resposta limpa a pesquisa. O teste verifica entrada inválida, bytes originais e ausência de avanço na gravação.

c4431fc1d672f7c54b10787b8dc324487886cda5 · cargo test --locked --offline --features test-support · Windows 406 · Linux 411. Compilações locais de desenvolvimento. O ZIP portátil Windows preservou o perfil sintético. Em Linux, check_debian comparou com 27754595a4df5c2b27800ee27d4da56f270873b2, rejeitou uma atualização inválida e verificou instalação, atualização, recuperação por reinstalação e remoção. Faltam os pacotes de produção e a aceitação F22.09.

### Repor uma unidade · #498 · #530 · F07.01/F22 · IN_PROGRESS

Cada unidade pode voltar ao valor guardado sem perder outras alterações. A contagem anuncia o que falta guardar. O teste repõe uma de seis escolhas importadas e verifica as restantes sem gravar. O aviso sobre a superfície atinge 5,84:1 no tema claro e 9,57:1 no escuro.

d514bdafadbfca1a9f6aec422f2ee185645cb5c4 · cargo test --locked --offline --features test-support · Windows 406 · Linux 411 · Python 459. Pacotes locais otimizados verificados com scripts/ci/slint_package.py (ZIP e DEB privado). F22.09 continua pendente.

### Quadro 00 por ECU · #498 · #530 · F07.01/F22 · IN_PROGRESS

Os quadros manuais e gravados partilham a contagem de respostas a rever e o filtro opcional. A mudança de ECU ou de resultados limpa a seleção. As falhas sem origem continuam visíveis.

c51bc392907a7487c58efa2a4d30847d00455055 · cargo test --locked --offline --features test-support · Windows 406 · Linux 411 · Python 459. Pacotes locais otimizados verificados com scripts/ci/slint_package.py (ZIP e DEB privado). Windows UI Automation, AT-SPI (sete ecrãs), X11 e Wayland passaram localmente. F22.09 continua pendente.

### Limites do Modo 06 · #498 · #530 · F07.01/F22 · IN_PROGRESS

Quatro barras com contagens por ECU separam os resultados abaixo, dentro, acima e sem comparação. O filtro numérico combina-se com os avisos e reinicia ao mudar de origem. Limites numéricos não determinam aprovação.

86bb206cb56129b9e97ecec475eb5dc6dfead9e1 · cargo test --locked --offline --features test-support · Windows 407 · Linux 412 · Python 459. Pacotes locais otimizados verificados com scripts/ci/slint_package.py (ZIP e DEB privado). Windows UI Automation, AT-SPI, X11 e Wayland passaram localmente. F22.09 continua pendente.

### Análise OEM offline · #498 · #530 · F07.01/F22 · IN_PROGRESS

O acesso OEM nas gravações abre a análise por ECU. Os cabeçalhos dos perfis delimitam as origens. O filtro pode ocultar valores de comprimento verificado e preserva avisos gerais de truncagem e registos ilegíveis. Perfis em falta recebem um aviso explícito.

565cb9d8ee21cbf4dfa6d43fb8dbbdad6727055f · cargo test --locked --offline --features test-support · Windows 408 · Linux 413 · Python Linux 459. Python Windows (#531) 178 failures / 61 errors / 5 skipped. Pacotes locais otimizados verificados com scripts/ci/slint_package.py (ZIP e DEB privado). Windows UI Automation, AT-SPI, X11 e Wayland passaram localmente. Matriz automática de 817 capturas em Linux. F22.09 continua pendente.

### Pesquisa OEM e contraste dos campos · #498 · #530 · F07.01/F22 · IN_PROGRESS

Pesquisar por nome, DID ou unidade mantém os cabeçalhos e avisos globais. O contraste mínimo calculado dos contornos dos campos nas superfícies do tema é 3,75:1 em repouso e 5,60:1 com foco.

ced752fc1973d7f8a393f7eaacd977d2be2fbbef · cargo test --locked --offline --features test-support · Windows 408 · Linux 413 · Python Linux 460. Validação local em modo de desenvolvimento com Windows UI Automation, AT-SPI e X11. F22.09 continua pendente.

### Triagem de códigos e identificação · #498 · #530 · F07.01/F22 · IN_PROGRESS

A identificação distingue códigos confirmados de respostas sem códigos e permite rever alertas por ECU. Nos quatro painéis DTC, o filtro por código preserva respostas fragmentadas, em falta e não verificadas.

bb17a8c9d3ab0f0e48deeb7aa7ecbc105e306fb3 · cargo test --locked --offline --features test-support · Windows 409 · Linux 414 · Python Linux 460. Validação local em modo de desenvolvimento com Windows UI Automation, AT-SPI e X11. Uma falha inicial de gravação das unidades em Linux não se repetiu em dez execuções isoladas. Causa por confirmar. F22.09 continua pendente.

### Pesquisa, seleção de leituras e gravação de unidades · #498 · #530 · F07.01/F22 · IN_PROGRESS

A consola identifica a leitura escolhida e respeita a ordem dos bytes na pesquisa. Os nomes portugueses admitem pesquisa sem acentos na consola e nos perfis OEM. Em Linux foi reproduzido um bloqueio persistente com um descritor duplicado. A gravação das unidades liberta o bloqueio no fim da transação. Nove testes de preferências passaram em dez repetições, sem atribuir todas as falhas anteriores a esta causa.

74dfdabd757caa973c8ffd1fcdb440fa7ec1ce73 · cargo test --locked --offline --features test-support · Windows 409 · Linux 414 · Python Linux 460. Validação local em modo de desenvolvimento com Windows UI Automation, AT-SPI e X11. F22.09 continua pendente.

### Comparação da prontidão por monitor · #498 · #530 · F07.01/F22 · IN_PROGRESS

Diagnóstico, gravações e consola permitem comparar resultados diferentes por monitor entre ECUs identificadas. A lista completa mantém-se disponível. Os estados desconhecidos têm texto e destaque próprios.

2e647f62bcb1ffb1306d22488e0faf29a6704bc3 · cargo test --locked --offline --features test-support · Windows 409 · Linux 414 · Python Linux 460. Validação local em modo de desenvolvimento com Windows UI Automation, AT-SPI e X11. F22.09 continua pendente.

### Navegação e contraste dos seletores · #498 · #530 · F07.01/F22 · IN_PROGRESS

Page Up e Page Down percorrem os seletores. A altura inclui ambas as margens. As listas longas mostram a posição selecionada. Contraste calculado do texto selecionado de 10,12:1 em claro e 8,62:1 em escuro. Verificação local de limites nas sete páginas em PT e EN, temas claro e escuro, 1024×768 e 1440×880, sem validação de DPI físico.

8fd3bc1c54983bd5992da940e7a2cfe583258b2a · cargo test --locked --offline --features test-support · Windows 409 · Linux 414 · Python Linux 460. Validação local em modo de desenvolvimento com Windows UI Automation, AT-SPI e X11. F22.09 continua pendente.

### Suporte de PID por ECU · #498 · #530 · F07.01/F22 · IN_PROGRESS

A comparação mantém os totais globais e avisos de protocolo. Só agrupa diferenças de estado de um PID comunicado por ECU distintas identificadas. As escalas não verificadas usam a mesma cor de erro no resumo e no detalhe.

17bd2a789c58b03d68ef8567d0e92a2f6f458cb5 · cargo test --locked --offline --features test-support · Windows 410 · Linux 415 · Python Linux 460. Validação local em modo de desenvolvimento com Windows UI Automation, AT-SPI e X11. F22.09 continua pendente.

### Códigos comuns a várias ECU · #498 · #530 · F07.01/F22 · IN_PROGRESS

Nas quatro vistas DTC, o filtro de consulta considera apenas códigos válidos comunicados por várias ECU identificadas. As continuações da mesma resposta não duplicam origens e os totais permanecem disponíveis.

f04d01dfdf33f89f470611956378c90d5d79d465 · cargo test --locked --offline --features test-support · Windows 411 · Linux 416 · Python Linux 460. Validação local em modo de desenvolvimento com Windows UI Automation, AT-SPI e X11. F22.09 continua pendente.

### Filtros diretos nos testes gravados · #498 · #530 · F07.01/F22 · IN_PROGRESS

As barras do modo 06 indicam frações e permitem selecionar categorias por clique ou teclado. Um segundo acionamento repõe a categoria. Limpar os filtros preserva as ECU selecionadas. O teste usa a barra desenhada e confirma a lista resultante.

4b11f55908af000daf2e201a05830a342c5db3c2 · cargo test --locked --offline --features test-support · Windows 411 · Linux 416 · Python Linux 460. Validação local em modo de desenvolvimento com Windows UI Automation, AT-SPI e X11. F22.09 continua pendente.

### Posição dos bytes nas gravações · #498 · #530 · F07.01/F22 · IN_PROGRESS

A pesquisa pode restringir a sequência ao início da resposta. O destaque mostra a posição da primeira ocorrência a partir de 1 e conta sobreposições. Mantém a resposta original e os avisos.

215821b0030d1fd05bc7652d4e34c3c7decfb4df · cargo test --locked --offline --features test-support · Windows 411 · Linux 416 · Python Linux 460. Validação local em modo de desenvolvimento com Windows UI Automation, AT-SPI e X11. F22.09 continua pendente.

### Navegação por teclado · #498 · #530 · F07.01/F22 · IN_PROGRESS

As setas verticais, Home e End deslocam o foco entre os sete destinos do menu. A seta indica o destino e a barra assinala a página aberta. Enter ou Espaço confirmam a escolha.

2e40032fda138569ba570eb86b3d0381e2b42dd3 · cargo test --locked --offline --features test-support · Windows 412 · Linux 417 · Python Linux 461 · F22.09 IN_PROGRESS.

### Avisos partilhados · #498 · #530 · F07.01/F22 · IN_PROGRESS

Os avisos apresentam o mesmo nível de gravidade e texto localizado no ecrã e ao leitor de ecrã. Só o ícone usa a cor de gravidade. O teste visual verifica a separação entre ícone e texto.

b66598631f5343957f6b1891ec09de476565794e · cargo test --locked --offline --features test-support · Windows 413 · Linux 418 · Python Linux 461 · F22.09 IN_PROGRESS.
