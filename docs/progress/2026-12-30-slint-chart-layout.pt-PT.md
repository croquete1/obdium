# #514 · Leitura dos gráficos Slint com a navegação da #498

F07.03 e F08 · Em curso na #531. O monitor e a reprodução usam os mesmos símbolos para o cursor, a última leitura válida e as lacunas. Nos gráficos por ordem, o destaque indica o número da posição. Ao comparar as ECU, indica o tempo observado em segundos. A marca substitui apenas as graduações que colidiriam com ela.

Os círculos vazios distinguem amostras reais em séries espaçadas. A interface limita este modelo a 60 posições e desenha os círculos quando há pelo menos 14 px entre posições. Séries mais densas mantêm o traçado, o cursor e as interrupções. Uma lacuna conserva a posição e não recebe um valor.

## Regressões reproduzidas

- A 960 × 540, o relógio de reprodução e os controlos de sessão cortavam a legenda. O painel adapta o espaçamento à altura restante e mantém os tempos, as quatro fontes e o cancelamento. Os testes de imagem em `panel_guide.rs` falharam antes da correção.
- A 1440 × 880, o menu mais largo da #530 e as leituras abertas retiravam espaço à segunda coluna. A grelha usa a largura disponível e reserva altura para um título de duas linhas antes de aumentar os gráficos.
- A seleção da página usava a mesma cor que os limites do histograma. A validação procura os dois limites na coluna da tabela. O teste conserva os casos negativos de limite ausente e valor repartido por duas linhas.

## Verificação

Usar os comandos abaixo na raiz da branch com Rust 1.100.0. Os dados são sintéticos. Para reverter a apresentação, reverter este lote na #531. Não há migração de dados, alterações de transporte nem comandos novos.

```powershell
$m = "experiments/slint-preview/Cargo.toml"
cargo fmt --manifest-path $m --all -- --check
cargo clippy --manifest-path $m --locked --all-targets --features test-support -- -D warnings
cargo test --manifest-path $m --locked --features test-support
cargo build --manifest-path $m --locked --features test-support
python -m unittest discover -s scripts/tests -p "test_slint*.py"
python scripts/capture_slint_visual_evidence.py experiments/slint-preview/target/debug/obdium-slint-preview.exe new-visual-output
python scripts/check_house_rules.py
git diff --check
```

Windows local, Rust 1.100.0, perfil de desenvolvimento sem símbolos de depuração, Cargo offline. Passaram o formatador, o Clippy, 335 testes Rust com test-support, 177 testes de scripts Slint, a compilação, 549 capturas e as verificações estruturais. A composição temporária com a #530 em 121be154 passou 179 testes de scripts Slint e 793 capturas, incluindo os dois temas e idiomas. A matriz foi dividida em quatro grupos com os mesmos validadores. A verificação automática não equivale à revisão humana de cada imagem. Ficam pendentes Linux, distribuição, CI e revisão independente desta revisão.

## Inspeção da comparação · #514 · #531

A legenda permite isolar a curva de uma ECU. O painel apresenta as estatísticas da janela e o gráfico assinala o valor observado nos dois eixos. A mudança de série redefine o cursor porque os instantes disponíveis podem mudar. Arrastar ou usar as setas percorre instantes distintos, incluindo lacunas, sem mover o relógio da gravação. Home e End saltam para os extremos. O gráfico de diferenças partilha estas ações e mantém o foco dentro da moldura.

A seleção pela legenda e o avanço pelo teclado falharam antes da alteração. Na composição local com a #530 passaram 352 testes Rust e o ensaio Windows UI Automation. A regressão dragging_the_recorded_cursor_keeps_the_playhead_paused confirma que a gravação permanece em pausa aos 42 s. Ficam pendentes Linux, CI e revisão independente.

## Extremos e distribuição · #514 · #531

Na curva isolada em inspeção, os atalhos usam os valores antes do arredondamento e o índice dos instantes distintos. Em caso de empate prevalece o instante mais recente. Uma leitura ambígua nesse instante desativa o salto. Uma curva constante não oferece dois destinos iguais. O teste isolated_recording_jumps_to_the_extreme_values_without_seeking verifica os dois botões e a posição da gravação.

Nos histogramas ampliados com altura suficiente, os traços sob as barras representam os valores observados. Leituras iguais coincidem. As barras contam repetições, a tabela calcula a fração sobre as amostras válidas e a ordem dentro do intervalo começa na leitura mais recente. A regressão histogram_visits_count_only_observations_in_the_selected_bin cobre lacunas e repetições.

A sincronização com a main em 757f6fd9 preservou powerfmt para time e removeu ppv-lite86, já sem consumidor. O Cargo validou a resolução offline com --locked. A composição Windows com a #530 passou 356 testes Rust. A integração dos PRs, Linux e revisão independente continuam pendentes.

## Referência nas tendências · #514 · #531

Na tendência manual ou gravada, selecionar um ponto válido e usar Fixar A ou a tecla A. Arrastar o cursor ou usar as setas para comparar outra leitura. O quadrado assinala a referência e o círculo assinala a leitura atual. A legenda inclui ambas as posições e os valores. A distância horizontal indica ordem de resposta. Uma lacuna não tem valor e interrompe a curva. Nas gravações, cada ECU calcula a diferença dentro da sua própria série, antes do arredondamento. Mudar a fonte manual, fechar o cursor ou substituir os dados elimina a referência.

dragging_the_recorded_curve_visits_a_gap_and_a_real_zero falhou antes da alteração e passou depois. Os testes cobrem o zero, falhas de resposta, perda da referência ao trocar de fonte e dois valores apresentados com o mesmo arredondamento. A captura recorded-chart-reference verifica a referência na segunda posição e a leitura na quinta. A guia pontilhada mantém a grelha legível quando a leitura está junto de uma linha horizontal. Validação local em Windows, sem veículo. Linux e revisão independente pendentes.

## Análise do intervalo · #514 · #531

Na leitura manual e nas gravações, fixe A e desloque o cursor em qualquer direção. A faixa selecionada inclui as duas posições. A média aritmética usa as medições disponíveis dessa ECU, incluindo zero, sem interpolação nem ponderação pelo tempo. O gráfico indica as posições dos extremos. Em caso de empate, mantém a primeira ocorrência na ordem das respostas. Se não houver espaço junto aos marcadores, consulte o resumo. Page Up e Page Down percorrem as lacunas sem enviar pedidos.

A regressão interval_follows_the_cursor_in_both_directions_and_keeps_real_zero verifica o exemplo 0, 42, lacuna, 31 e 50 km/h. A média é 30,75 km/h. A captura de referência também exige o marcador do mínimo interior na quarta posição entre A na segunda posição e o cursor na quinta. A verificação visual falhou sem o marcador no teste negativo. Evidência local em Windows com dados sintéticos. Linux e revisão independente pendentes.

### 30 de dezembro · Diferenças entre ECU · #514 / #531

Na sobreposição, duas curvas próximas escondiam o maior desvio. Para o mesmo PID e unidade, as barras com sinal, os círculos de igualdade e as cruzes de amostra sem par distinguem três situações. Pico seleciona o primeiro máximo absoluto não nulo antes do arredondamento. Page Up e Page Down percorrem diferenças não nulas entre pares válidos. A reprodução mantém a posição.

Em Windows, a automação confirmou a seleção aos 4 s sem deslocar a gravação. A regressão test_recorded_peak_marks_the_first_tie_at_four_seconds_instead_of_the_cursor verifica o guia tracejado separado do cursor aos 12 s. Passaram 453 testes de scripts em Linux. F08/F22 continua em curso, com validação gráfica em Linux e revisão independente pendentes.

### 30 de dezembro · Percentis nos histogramas · #514 / #531

As barras agrupam observações em intervalos e não identificavam a leitura correspondente a cada percentil. No histograma ampliado com quatro ou mais amostras, P25, P50 e P75 selecionam uma leitura real. A caixa entre P25 e P75 usa o eixo das barras. O traço central marca P50. Em alturas reduzidas, os botões continuam disponíveis mesmo quando a caixa não cabe.

Ordenam-se apenas as amostras válidas da janela. A posição é o arredondamento por excesso de n × p, a contar de um. Em caso de empate, o cursor seleciona a leitura mais recente com esse valor. O teste observed_percentiles_skip_gaps_keep_the_newest_tie_and_reject_other_offsets cobre empates, lacunas, valores constantes e destinos inválidos. A automação em Windows verifica P50 aos 18 s com a gravação parada aos 28 s. F08/F22 em curso, com validação gráfica em Linux e revisão independente pendentes.

### 30 de dezembro · Variação entre respostas · #514 / #531

Os extremos de uma série não identificam o maior salto entre duas leituras. Com o cursor ativo e sem referência, ↑ e ↓ fixam os extremos da maior subida ou descida em cada série manual ou gravada. O primeiro empate prevalece. Não há interpolação nem cálculo de taxas. Limpar A permite escolher outro segmento. A verificação estrutural falhou ao introduzir a camada de destaque e agora distingue a camada limitada dos dois traçados completos. O teste largest_steps_pin_only_consecutive_observations_and_keep_existing_references verifica os dois sentidos e a preservação da referência. F08/F22 em curso.

### 30 de dezembro · Média da janela · #514 / #531

O centro da escala vertical não representa necessariamente a média das leituras. No painel ampliado, uma guia tracejada acompanha a média aritmética dos valores observados. Os contadores acima, iguais e abaixo excluem as lacunas. Maior Δ seleciona a maior distância absoluta e apresenta a diferença com sinal. Em caso de empate prevalece a leitura mais recente. Uma série constante dispensa a guia e o botão.

O teste panel_deviation_selects_an_observation_without_seeking_the_file seleciona a leitura dos 0 s e mantém a gravação aos 14 s. O teste panel_deviation_uses_observed_values_and_can_select_the_newest_extreme verifica a projeção da média, a seleção da amostra mais recente e a rejeição de destinos inválidos. F08/F22 em curso.

### 30 de dezembro · Sequências por ECU · #514 / #531

Os totais acima e abaixo da média não mostravam se as leituras eram consecutivas. Nos painéis ampliados, duas faixas identificam as maiores sequências e os botões indicam as posições inicial e final. A seleção desloca o cursor para o início da sequência. A comparação usa os valores antes do arredondamento. Lacunas e leituras iguais à média interrompem a sequência. Em caso de empate prevalece a mais recente. A extensão representa observações, sem inferir duração.

O teste panel_runs_stop_at_equal_values_and_gaps_and_prefer_recent_ties cobre a seleção e rejeita posições fora do início da sequência. F08/F22 em curso.

### F08/F22 · #514 · #531 · IN_PROGRESS

O painel ampliado usa um cursor acessível com foco visível e arrastamento. As setas percorrem amostras, Home e End escolhem os extremos, PgUp e PgDn procuram lacunas e Esc fecha a inspeção sem retomar a aquisição. A posição mais recente pode ser inspecionada explicitamente.

the_expanded_panel_inspects_a_gap_and_a_real_zero_at_the_rendered_positions cobre o rato, o teclado e a ausência de pedidos ao adaptador. Passaram 373 testes Rust em conjunto com a #530 no Windows e 453 testes de scripts desta branch em Linux. A interface Linux continua por validar.

### Média e extremos da seleção · F08/F22 · #514 · #531 · IN_PROGRESS

As curvas de leituras manuais e gravadas mostram a média entre A e o cursor e a distribuição abaixo, igual e acima da média. Os cálculos usam as observações antes de arredondar. As lacunas interrompem a curva e ficam fora da média. Shift+↑ e Shift+↓ deslocam o cursor para o máximo e mínimo da seleção. Os botões mostram as posições.

A captura anterior falhou a verificação de 41 km/h entre as posições 2 e 5. A versão compacta passou a matriz de 805 capturas. O teste largest_steps_pin_only_consecutive_observations_and_keep_existing_references detetou a colisão das setas sem modificador. Após a correção passaram os 374 testes Rust com #530 em Windows e 453 testes de scripts desta branch em Linux. A interface Linux continua por validar.

### Diferenças entre ECU · F08/F22 · #514 · #531 · IN_PROGRESS

O gráfico de diferenças do monitor e das gravações mostra a média com sinal a tracejado e uma faixa simétrica em torno de zero com a diferença absoluta média. São médias por par de observações, sem ponderação temporal. Leituras iguais contam como zero. Os instantes sem par único ficam excluídos.

O teste the_difference_plot_tracks_signed_pairs_zeros_and_unpaired_instants_without_inventing_gap_times verifica 0, +2 e −4, com média de −0,667 e diferença absoluta média de 2. A imagem anterior falhou a verificação do tracejado. O teste de altura detetou uma regressão corrigida mantendo 100 px no painel lateral. Passaram 375 testes Rust com #530 em Windows e 453 testes de scripts em Linux. A interface Linux continua por validar.

### Distribuição acumulada · #514 · #531 · F08/F22 · IN_PROGRESS

O histograma ampliado permite alternar entre contagens e percentagens acumuladas com quatro ou mais amostras e vários intervalos. Na vista compacta, Σ % abre a distribuição acumulada e n repõe as contagens. Os degraus usam os mesmos limites da tabela. Intervalos vazios mantêm a percentagem anterior e as lacunas não entram no denominador. A tabela e a exportação mantêm as contagens por intervalo.

compact_cumulative_step_ends_at_full_share_without_changing_the_cursor verifica os degraus, a posição e a ausência de pedidos. A automação Windows alterna a vista numa gravação. Passaram 377 testes Rust em conjunto com #530, 453 testes de scripts Linux e 805 capturas automáticas. A interface Linux continua por validar.

### Segmentos de leituras consecutivas · F08/F22 · #514 · #531 · IN_PROGRESS

Com o cursor ativo, S seleciona o segmento delimitado pelas lacunas vizinhas e Shift+S seleciona da primeira à última leitura, incluindo lacunas. A marca no topo da curva mostra o segmento disponível. Os extremos têm de ser leituras reais. O resumo mostra Δt apenas se ambos tiverem tempos observados e ordenados. Os números de registo não representam segundos.

segment_selection_stops_at_gaps_and_only_live_offsets_supply_elapsed_time e recorded_segment_selection_keeps_file_entries_separate_from_elapsed_time verificam os dois percursos. Passaram 380 testes Rust no Windows em conjunto com #530, 453 testes de scripts Linux e 805 capturas automáticas. Validação da interface Linux pendente.

### Séries de diferenças entre ECU · F08/F22 · #514 · #531 · IN_PROGRESS

No gráfico de diferenças, ↑ e ↓ levam ao início da série anterior ou seguinte. A faixa assinala os pares consecutivos com o mesmo sinal antes do arredondamento. Igualdades formam séries próprias e lacunas interrompem a contagem. A duração usa os instantes observados. O título acessível mantém-se separado da duração.

runs_split_on_gaps_equality_and_unrounded_reversals, navegação por teclado e reprodução passaram nos 382 testes Rust conjuntos com a #530. Passaram Windows UI Automation, 805 capturas automáticas e 453 testes de scripts Linux. Falta validar a interface Linux.

### Distribuição no intervalo selecionado · F08/F22 · #514 · #531 · IN_PROGRESS

A partir de quatro leituras, a linha contínua marca a mediana e a faixa violeta vai do primeiro ao terceiro quartil. A média continua tracejada. A seleção de ordens interpola em (n − 1) × p. Não há interpolação temporal nem substituição de lacunas por zero. O resumo textual fica junto aos valores globais do histórico.

interval_follows_the_cursor_in_both_directions_and_keeps_real_zero verifica seleção inversa, quartis, lacunas e localização. O cenário recorded-chart-distribution detetou um cartão demasiado alto a 960 × 540 antes da mudança de posição do resumo. Passaram 817 capturas após a correção e 453 testes de scripts Linux. Validação gráfica Linux pendente.

### Inspeção de lacunas · F08/F22 · #514 · #531 · IN_PROGRESS

No histórico manual e gravado, G visita a primeira lacuna mais longa. Shift+Page Up e Shift+Page Down percorrem grupos de posições sem medição. O marcador superior identifica o grupo. B compara os dois limites observados ou seleciona a única leitura vizinha numa extremidade. Nenhuma posição ausente se torna referência.

gap_runs_keep_edge_absences_and_never_promote_missing_values_to_endpoints e trend_inspection_visits_a_live_gap_without_converting_it_to_zero passaram em Windows. Passaram 355 testes Rust isolados, 384 com #530, 817 capturas e 453 testes de scripts Linux. As provas de arranque Linux não substituem a avaliação de acessibilidade e desempenho.

### Desvios em torno da média · F08/F22 · #514 · #531 · IN_PROGRESS

Com uma curva visível, a linha tracejada identifica a média das amostras e a legenda indica a unidade. As áreas mudam de cor na interseção e terminam nas lacunas. A comparação de várias curvas mantém o fundo livre.

`isolated_deviation_areas_split_at_the_mean_and_stop_at_missing_responses` passou nos testes Rust de Windows (356 nesta branch, 386 com a #530). Passaram 453 testes de scripts em Linux. A atualização, reversão e nova atualização entre dois executáveis Slint de desenvolvimento preservaram o perfil sintético em Windows. Faltam instaladores, paridade com Tauri e revisão independente.

### Interrupções no gráfico e comparação por ECU · F08/F22 · #514 · #531 · IN_PROGRESS

A banda entre leituras indica o tempo entre observações confirmadas. Falhas consecutivas podem produzir um único marcador. Não se infere o número de pedidos perdidos. `gap_bands_require_two_observed_boundaries_and_keep_flat_zeroes` cobre zeros, lacunas consecutivas e limites sem leitura.

No Linux, as legendas e os títulos longos cortavam o gráfico ampliado a 960 × 540 e a reprodução a 1024 × 768. O resumo por ECU em português também deslocava os controlos inferiores. Os testes de enquadramento falharam antes e passaram após compactar os rótulos e reservar altura para o título. Os nomes acessíveis mantêm o significado dos símbolos. Passaram 456 testes de scripts com a #530. A aceitação de distribuição permanece pendente.

### Instalação privada Debian · F22.08 · #530 e #531 · IN_PROGRESS

`slint_package.check_debian` passou em Linux sem privilégios com executáveis Slint de desenvolvimento distintos (SHA-256 anterior `bbb55ab225bf3b9fb0bd46e98a342f797e62437204dfb63add755dce83487afd`, atual `05af3a55738870982eb31614bdeb8b4707de3b67a4da2897cdc237ce47026dcc`). Verificou arranque, perfil sintético, rejeição de atualização inválida, atualização, recuperação por reinstalação e remoção com preservação de ficheiros externos. A distribuição final e o instalador Windows carecem de validação própria.

### Identificação de duas curvas · F08/F22 · #514 · #531 · IN_PROGRESS

Os símbolos da legenda repetem-se nas curvas e no cursor. Cada série utiliza até seis leituras reais em intervalos alternados do eixo temporal. Não há interpolação de marcadores. As vistas isoladas conservam a média e as lacunas.

`coincident_pair_symbols_stagger_real_samples_without_annotating_gaps` verifica as posições de duas curvas coincidentes, incluindo um zero e uma lacuna. Com a #530 passaram 395 testes Rust, 457 testes de scripts e 817 capturas Linux. A atualização privada Debian entre executáveis de desenvolvimento, a rejeição de atualização inválida e a recuperação por reinstalação passaram. Faltam os pacotes finais, a validação Windows e a aceitação independente.

### Diferença no eixo temporal · F08/F22 · #514 · #531 · IN_PROGRESS

A etiqueta temporal mostra a diferença entre as duas fontes na ordem da legenda. Δ × indica ausência de par único. As linhas verticais unem apenas valores diferentes no mesmo instante. A partir de 212 px de altura com régua comum, uma faixa selecionável partilha o eixo e os símbolos da vista de diferenças. O contraste mínimo da grelha é 3,18:1.

`paired_difference_requires_unambiguous_contemporaneous_peers_in_display_units` verifica a geometria, igualdade, duplicados e tempos distintos. Com a #530 passaram 396 testes Rust e 457 testes de scripts em Linux. Em Windows passaram 178 testes de scripts. A aceitação nativa em Windows e a revisão independente continuam pendentes.

### Percentis na série ampliada · F08/F22 · #514 · #531 · IN_PROGRESS

Com pelo menos quatro leituras e espaço suficiente, o gráfico de linha mostra a faixa P25–P75 e a mediana. Os botões selecionam a ocorrência mais recente de cada valor observado. Os intervalos sem resposta mantêm-se vazios. A vista compacta mantém a altura do gráfico.

`enlarged_panel_quartiles_follow_the_trace_and_skip_gaps` verifica as coordenadas com a margem real do gráfico, os empates e a seleção. A verificação de largura falhou em 1024 × 768 nos dois idiomas e temas. O limite de largura dos botões passou a aplicar-se apenas quando a legenda ocupa o espaço livre.

### Extremos por sentido · F08/F22 · #514 · #531 · IN_PROGRESS

A comparação identifica o maior valor positivo com um quadrado e o mais negativo com um círculo. Shift+↑ e Shift+↓ selecionam os instantes correspondentes nas curvas ou nas diferenças. A vista de diferenças com espaço suficiente mostra os valores, a unidade e o tempo do cursor. A ordem das ECU determina o sinal.

O teste `the_difference_plot_visits_real_unpaired_instants_and_equal_values` usa o teclado com uma sessão simulada em pausa e confirma que não há pedidos ao adaptador. As regressões da projeção verificam os dois sentidos, empates a zero e pares em falta. A aceitação nativa Windows e a revisão independente estão pendentes.

### Ordem de leitura no histograma · F08/F22 · #514 · #531 · IN_PROGRESS

A faixa no histograma ampliado mostra o intervalo de cada leitura da mais antiga à mais recente. Um × marca uma lacuna. A altura indica o intervalo e o contorno localiza a amostra. A ordem mantém os empates e os zeros. A faixa usa o histórico existente e fica oculta na impressão ou se faltar altura.

A primeira implementação aceitava uma ação de outro gráfico e pausava a aquisição. A regressão `selecting_a_slot_pauses_the_live_plot_without_turning_gaps_into_readings` expôs o erro. A ação própria valida a série e a posição antes de pausar. A aceitação da migração continua em aberto.

### Sequências no histograma · F08/F22 · #514 · #531 · IN_PROGRESS

O histograma ampliado sublinha a sequência mais longa de leituras seguidas no mesmo intervalo. O botão alterna entre a primeira e a última amostra. Uma lacuna termina a sequência e, em caso de empate, prevalece a mais recente. A contagem mede leituras, não duração. Os testes cobrem lacunas, zeros, empates, intervalos sem repetição e a posição do ficheiro durante a inspeção.

### Variação entre pares de ECU · F08/F22 · #514 · #531 · IN_PROGRESS

O painel de leituras ocultava o botão Diferenças na vista ampliada. Agora é possível comparar as curvas mantendo o painel aberto quando há largura suficiente. O gráfico assinala a maior variação absoluta da diferença com sinal entre pares consecutivos. O comando alterna entre os dois instantes. A duração usa os tempos observados e uma falha interrompe a comparação. Os testes cobrem inversões de sinal, empates, intervalos irregulares e pares ausentes.

### Distribuição temporal do ficheiro · F08/F22 · #514 · #531 · IN_PROGRESS

Com espaço disponível, a reprodução mostra a distribuição dos instantes distintos do ficheiro em até 36 intervalos iguais. O cursor tem contorno contrastante sobre barras e zonas vazias. O botão pausa e alterna entre os extremos do maior intervalo, com os tempos originais. A ausência de observações não identifica uma falha da ECU. Os testes cobrem limites, empates, descarga do ficheiro e navegação sem arredondamento pelo seletor.

### Validação nativa conjunta · F22 · #530 · #531 · IN_PROGRESS

Árvore de código `1061347760fd5f94d06a0e4c8015950b9f3dd0fd`, Rust 1.100.0. Na pasta do preview, `cargo test --locked --offline --features test-support` passou nos 400 testes Windows e nos 405 Linux. Evidência local com perfis isolados, sem veículo.

- Windows MSVC, `cargo build --offline --locked`, SHA-256 `1ff961ed245a68a9b94ee7bc15c1d133e771c00bcd706f690e149a20c367f3f5`. Passaram `--smoke-test` e `scripts/tests/slint_windows_choices.ps1`, incluindo histogramas, cursores, reprodução e confirmação de cópia.
- Linux, desenvolvimento com test-support, SHA-256 `0a4866360aabc2b7aecce56126dd9ca25e53ff1dafe13adf2500b2573f3c2f12`. Passaram X11, Wayland, AT-SPI, cinco diálogos e o ciclo DEB privado. A navegação para Definições após cancelar a pasta OEM expôs botões duplicados numa execução anterior e também na versão de referência. Causa por confirmar.

Continuam pendentes a matriz de distribuição, os instaladores Windows em ambiente descartável, a comparação de desempenho, a revisão e os restantes critérios da ADR-001.

### Ordem de leitura em histogramas compactos · F08/F22 · #514 · #531 · IN_PROGRESS

O histograma ampliado permite ver a sequência dos intervalos. Cada posição tem a mesma largura, independentemente do tempo decorrido. As cruzes indicam lacunas e um traço destaca as leituras do intervalo selecionado. A 960 × 540, a primeira versão deslocava o gráfico e as margens dos botões cortavam a última ação no Linux. O rodapé compacto centra os rótulos dos percentis sem alterar as áreas de clique nativas. O teste seleciona o centro de 29 posições e verifica a continuidade do cursor sem novos pedidos.

Validação local conjunta (árvore `03c3428457c539609a28c5e802dab08cb09b07c0` antes das notas). No preview, `cargo test --locked --offline --features test-support` passou 402 testes no Windows e 407 no Linux. Passaram os 457 testes Python no Linux e cinco diálogos em ambiente isolado. A duplicação intermitente no AT-SPI não se reproduziu aqui. Evidência simulada. Faltam versão de produção, instalador, comparação de desempenho, revisão independente e aceitação com veículo.

### Localizar interrupções · F08/F22 · #514 · #531 · IN_PROGRESS

A ordem de leitura do histograma permite saltar para a interrupção anterior e voltar ao início. Um contorno separa o intervalo selecionado do cursor. Só duas observações reais permitem indicar os segundos decorridos. O primeiro teste assumia uma posição por pedido sem resposta. O histórico em direto agrupa ausências consecutivas num marcador. O gráfico conta interrupções e marcadores sem inferir pedidos. O teste `histogram_gap_navigation_visits_runs_without_counting_a_real_zero_as_missing` verifica o agrupamento, posições vazias adjacentes, uma lacuna final, zero real e intervalos de dois e três segundos.

Árvore conjunta `bb6b6ae8d21437c554a353bb02c85c0baaa83d9d` antes das notas. No preview, `cargo test --locked --offline --features test-support` passou 403 testes no Windows e 408 no Linux. Os 457 testes Python passaram no Linux. Dados simulados. Faltam compilações de produção, instaladores, desempenho comparativo, revisão e aceitação com veículo.

### Disponibilidade de leituras por instante · F08/F22 · #514 · #531 · IN_PROGRESS

O botão ECU mostra duas linhas na mesma escala temporal, com símbolos para leitura única, ausente ou múltipla. Só leituras únicas simultâneas entram na diferença. Durante a inspeção, o botão mudava de posição num instante sem par. O resumo reserva agora essa linha e o gráfico mantém os atalhos das sequências e extremos. O teste `the_difference_plot_visits_real_unpaired_instants_and_equal_values` alterna as vistas perante uma leitura em falta e verifica a navegação por teclado e o zero real.

Árvore conjunta `6986ea5aa43872ef7786ccb4111caea834ecbda7` antes da atualização da evidência. Arranque e UI Automation passaram no Windows, incluindo a troca de vista aos 12 s sem avançar a gravação. Evidência simulada. Faltam compilações de produção, instalação limpa e atualização, reversão, desempenho comparativo, revisão e aceitação com veículo.

### Navegação por ECU · F08/F22 · #514 · #531 · IN_PROGRESS

Na vista ECU, cada botão indica quantas leituras faltam e quantas são múltiplas nessa origem. Avança para a próxima ocorrência e regressa à primeira no fim. Sem outro destino, os totais aparecem como texto de alto contraste. Os testes de comparação verificam o percurso de 44 s para 12 s e de volta a 44 s e a separação de duplicados e ausências.

Árvore conjunta antes das notas finais. Dados simulados. Faltam produção, atualização, reversão, revisão e aceitação com veículo. 91376718b67baf9c982c16ff3e074fb68f5f28bb · cargo test --locked --offline --features test-support · Windows 404 · Linux 409.

### Ordem das leituras · #514 · #531 · F08/F22 · IN_PROGRESS

A vista expandida representa os valores observados, separa 25 e 30 km/h no mesmo intervalo e interrompe a linha nas lacunas. A faixa e os quadrados identificam o intervalo selecionado.

64967d812ae441326c8ae83837eee4f4ee72ef80 · cargo test --locked --offline --features test-support · Windows 404 · Linux 409 · Dados simulados. A aceitação F22.09 continua pendente.

### Maior variação entre leituras · #514 · #531 · F08/F22 · IN_PROGRESS

O histograma destaca o par de leituras consecutivas com a maior variação absoluta. O botão alterna entre os dois pontos, mantendo o sinal e a unidade. As lacunas interrompem a comparação. Nos empates vence o par mais recente. O teste compacto percorre os extremos de uma subida de 870 RPM em 2 s.

c641708c01c477b6029c68059becc3324939a6c2 · cargo test --locked --offline --features test-support · Windows 405 · Linux 410. O teste de arranque com --verify-upgrade preservou cinco ficheiros sintéticos e rejeitou uma cópia inconsistente nos dois sistemas. Compilação de desenvolvimento, sem instalação. A aceitação F22.09 continua pendente.

### Variações consecutivas · #514 · #531 · F08/F22 · IN_PROGRESS

A vista Ver variações mostra diferenças entre leituras consecutivas. O eixo zero separa aumentos e descidas. O cursor distingue zero real de ausência de par e indica o tempo entre amostras. O teste compacto verifica as barras negativas e a preservação da seleção.

c4431fc1d672f7c54b10787b8dc324487886cda5 · cargo test --locked --offline --features test-support · Windows 406 · Linux 411. Compilações locais de desenvolvimento. O ZIP portátil Windows preservou o perfil sintético. Em Linux, check_debian comparou com 27754595a4df5c2b27800ee27d4da56f270873b2, rejeitou uma atualização inválida e verificou instalação, atualização, recuperação por reinstalação e remoção. Faltam os pacotes de produção e a aceitação F22.09.

### Subidas e descidas · #514 · #531 · F08/F22 · IN_PROGRESS

A vista das variações apresenta a escala simétrica e localiza os dois extremos da maior subida e da maior descida. As lacunas interrompem os pares e os empates favorecem o mais recente. O primeiro teste clicava na subida ao procurar a descida. A captura a 960 × 540 permitiu corrigir o alvo e verificar os quatro saltos.

d514bdafadbfca1a9f6aec422f2ee185645cb5c4 · cargo test --locked --offline --features test-support · Windows 406 · Linux 411 · Python 459. Pacotes locais otimizados verificados com scripts/ci/slint_package.py (ZIP e DEB privado). F22.09 continua pendente.

### Histograma do intervalo · #514 · #531 · F08/F22 · IN_PROGRESS

O botão Histograma e a tecla H alternam a vista manual ou gravada mantendo os extremos. As cinco faixas excluem lacunas e incluem o máximo na última. Valores constantes usam uma só faixa. A vista substitui a curva para caber em 960 × 540. Um teste verifica a visibilidade da contagem acima da coluna selecionada.

c51bc392907a7487c58efa2a4d30847d00455055 · cargo test --locked --offline --features test-support · Windows 406 · Linux 411 · Python 459. Pacotes locais otimizados verificados com scripts/ci/slint_package.py (ZIP e DEB privado). Windows UI Automation, AT-SPI (sete ecrãs), X11 e Wayland passaram localmente. F22.09 continua pendente.

### Inversões entre ECUs · #514 · #531 · F08/F22 · IN_PROGRESS

Setas e R ou Shift+R percorrem inversões entre diferenças consecutivas de sinais opostos. Igualdade ou ausência de par interrompem a comparação. No ensaio visual isolado com dados sintéticos diferentes dos habituais, o maior salto mudou de 2 para 14 s. Verificaram-se os novos extremos e os saltos de 42 para 48 e 22 s. Linux x86_64 · Xvfb 960 × 540 · --chart-benchmark · SHA-256 af0531386d4ad4d929c1317801b9dbaa9ceb5e3dcd840587b4413de9bb9cd32d · 3 × 45 · ms (p50/p95) · modelUpdateMs 0.0203/0.0311, 0.0290/0.0370, 0.0260/0.0379 · wholeWindowSnapshotMs 4.991/5.321, 5.314/5.631, 5.170/5.570 · 61 → 60. A captura exclui apresentação física e comparação Tauri (#462).

86bb206cb56129b9e97ecec475eb5dc6dfead9e1 · cargo test --locked --offline --features test-support · Windows 407 · Linux 412 · Python 459. Pacotes locais otimizados verificados com scripts/ci/slint_package.py (ZIP e DEB privado). Windows UI Automation, AT-SPI, X11 e Wayland passaram localmente. F22.09 continua pendente.

### Localizar amostras da faixa · #514 · #531 · F08/F22 · IN_PROGRESS

Selecionar uma barra ou premir 1 a 5 no histograma realça na curva as leituras da faixa. As lacunas mantêm a posição e os limites usam os valores antes do arredondamento. A comparação inicial de toda a janela oscilou em Windows. A regressão compara os píxeis da área do gráfico, o cursor e a referência, com cinco repetições adicionais em Windows. A reprodução compacta reserva espaço para os botões mesmo quando as médias ocupam duas linhas.

565cb9d8ee21cbf4dfa6d43fb8dbbdad6727055f · cargo test --locked --offline --features test-support · Windows 408 · Linux 413 · Python Linux 459. Python Windows (#531) 178 failures / 61 errors / 5 skipped. Pacotes locais otimizados verificados com scripts/ci/slint_package.py (ZIP e DEB privado). Windows UI Automation, AT-SPI, X11 e Wayland passaram localmente. Matriz automática de 817 capturas em Linux. F22.09 continua pendente.

### Percorrer sequências da faixa · #514 · #531 · F08/F22 · IN_PROGRESS

As setas para cima e para baixo percorrem sequências consecutivas na faixa escolhida. O indicador mantém as lacunas e o quadrado identifica a sequência ativa. A regressão mede a curva separadamente da barra de médias e verifica as entradas 11 e 17. A regressão compara os píxeis da área do gráfico, o cursor e a referência, com cinco repetições adicionais em Windows.

ced752fc1973d7f8a393f7eaacd977d2be2fbbef · cargo test --locked --offline --features test-support · Windows 408 · Linux 413 · Python Linux 460. Validação local em modo de desenvolvimento com Windows UI Automation, AT-SPI e X11. F22.09 continua pendente.

### Inspecionar pontos na faixa · #514 · #531 · F08/F22 · IN_PROGRESS

Os botões Ponto e Shift+←/→ deslocam o marcador sem mover a referência nem o cursor. A regressão verifica leituras seguidas e o salto de uma lacuna nos dois sentidos. A comparação exclui a barra de deslocamento animada e identifica o quadrado separadamente da etiqueta do eixo. Cinco repetições em Windows passaram.

bb17a8c9d3ab0f0e48deeb7aa7ecbc105e306fb3 · cargo test --locked --offline --features test-support · Windows 409 · Linux 414 · Python Linux 460. Validação local em modo de desenvolvimento com Windows UI Automation, AT-SPI e X11. Uma falha inicial de gravação das unidades em Linux não se repetiu em dez execuções isoladas. Causa por confirmar. F22.09 continua pendente.

### Comparar metades da seleção · #514 · #531 · F08/F22 · IN_PROGRESS

No histograma, C alterna entre totais e comparação. A primeira metade inclui a posição central. Os zeros entram nas médias e as lacunas permanecem nas posições originais. A diferença usa as médias antes do arredondamento e exige dados nas duas metades. As barras sólidas e de contorno têm contraste mínimo calculado de 7,36:1.

74dfdabd757caa973c8ffd1fcdb440fa7ec1ce73 · cargo test --locked --offline --features test-support · Windows 409 · Linux 414 · Python Linux 460. Validação local em modo de desenvolvimento com Windows UI Automation, AT-SPI e X11. F22.09 continua pendente.

### Distribuição percentual das leituras · #514 · #531 · F08/F22 · IN_PROGRESS

Nos histogramas manuais e de ficheiro, P alterna entre contagens e percentagens. Cada metade usa as próprias leituras válidas. As lacunas são indicadas à parte. Uma metade sem leituras mostra um travessão.

2e647f62bcb1ffb1306d22488e0faf29a6704bc3 · cargo test --locked --offline --features test-support · Windows 409 · Linux 414 · Python Linux 460. Validação local em modo de desenvolvimento com Windows UI Automation, AT-SPI e X11. F22.09 continua pendente.

### Variação da distribuição · #514 · #531 · F08/F22 · IN_PROGRESS

Na comparação percentual de gravações e leituras manuais, D mostra a diferença por faixa em pontos percentuais. A linha central marca zero. A comparação exige leituras em ambas as metades.

8fd3bc1c54983bd5992da940e7a2cfe583258b2a · cargo test --locked --offline --features test-support · Windows 409 · Linux 414 · Python Linux 460. Validação local em modo de desenvolvimento com Windows UI Automation, AT-SPI e X11. F22.09 continua pendente.

### Máximos e mínimos locais · #514 · #531 · F08/F22 · IN_PROGRESS

Com o cursor ativo e sem referência, T e Shift+T percorrem extremos locais nos dois sentidos. Um patamar fica marcado na primeira leitura após confirmação da inversão. Uma lacuna interrompe a sequência.

17bd2a789c58b03d68ef8567d0e92a2f6f458cb5 · cargo test --locked --offline --features test-support · Windows 410 · Linux 415 · Python Linux 460. Validação local em modo de desenvolvimento com Windows UI Automation, AT-SPI e X11. F22.09 continua pendente.

### Seleção direta de intervalos · #514 · #531 · F08/F22 · IN_PROGRESS

Shift com arrasto ou setas horizontais seleciona um intervalo nas curvas manuais e gravadas. Uma lacuna não inicia a seleção. A referência existente mantém-se. A navegação entre ocorrências de uma faixa mantém prioridade.

f04d01dfdf33f89f470611956378c90d5d79d465 · cargo test --locked --offline --features test-support · Windows 411 · Linux 416 · Python Linux 460. Validação local em modo de desenvolvimento com Windows UI Automation, AT-SPI e X11. F22.09 continua pendente.

### Histograma acumulado nos dois sentidos · #514 · #531 · F08/F22 · IN_PROGRESS

O histograma ampliado permite acumular desde o máximo. Cada degrau inclui o intervalo indicado e todos os superiores. A referência de 50% e a direção não alteram a posição do cursor. A amostra de teste produz 7, 6, 5, 4, 3 e 2 observações.

4b11f55908af000daf2e201a05830a342c5db3c2 · cargo test --locked --offline --features test-support · Windows 411 · Linux 416 · Python Linux 460. Validação local em modo de desenvolvimento com Windows UI Automation, AT-SPI e X11. F22.09 continua pendente.

### Limites e contagens no histograma acumulado · #514 · #531 · F08/F22 · IN_PROGRESS

O resumo distingue a contagem do intervalo e o total acumulado. A faixa assinala os intervalos incluídos e o eixo destaca o limite. O sentido descendente inclui o limite inferior. No sentido ascendente só o intervalo final inclui o limite superior.

215821b0030d1fd05bc7652d4e34c3c7decfb4df · cargo test --locked --offline --features test-support · Windows 411 · Linux 416 · Python Linux 460. Validação local em modo de desenvolvimento com Windows UI Automation, AT-SPI e X11. F22.09 continua pendente.

### Comparação de intervalos · #514 · #531 · F08/F22 · IN_PROGRESS

Os histogramas ampliados comparam as leituras abaixo, dentro e acima do intervalo selecionado. O texto complementa a faixa proporcional. Nos dois temas, o contraste mínimo é de 5,34:1 nas marcas e 11,21:1 no texto. Os gráficos baixos mantêm a disposição anterior.

2e40032fda138569ba570eb86b3d0381e2b42dd3 · cargo test --locked --offline --features test-support · Windows 412 · Linux 417 · Python Linux 461 · F22.09 IN_PROGRESS.

### Contagem de variações consecutivas · #514 · #531 · F08/F22 · IN_PROGRESS

O gráfico de variações distingue subidas, leituras iguais, descidas e pares interrompidos. Um marcador vazio identifica a igualdade mesmo no zero. Não se comparam leituras separadas por lacunas.

b66598631f5343957f6b1891ec09de476565794e · cargo test --locked --offline --features test-support · Windows 413 · Linux 418 · Python Linux 461 · F22.09 IN_PROGRESS.
