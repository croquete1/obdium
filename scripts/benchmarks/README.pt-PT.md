# F22.08 · Arranque em Linux e Windows

[English](README.md) · [#416](https://github.com/croquete1/obdium/issues/416) · [ADR-001](../../docs/decisions/ADR-001-slint-migration.md)

Em Linux, a 26 de dezembro de 2026, com a base vPIC já instalada, a mediana até abrir as Definições foi de 164 ms no Slint e 1 177 ms no Tauri. Os resultados dizem respeito a este ambiente virtual, com um ecrã X11 privado, sem rede nem adaptadores. O [ensaio em Windows](#windows) foi realizado num executor diferente. A [prova parcial do gráfico](#medições-parciais-dos-gráficos-em-direto) verifica agora a mesma sequência e a retenção de 60 posições nas duas interfaces. A latência visível equivalente e o anfitrião Tauri nativo continuam em aberto.

## Resultados em Linux

Cada célula mostra a mediana de cinco execuções e o intervalo entre o mínimo e o máximo.

| Perfil | Aplicação | Janela (ms) | Definições (ms) | CPU inicial (s) | RSS (MiB) | CPU em repouso (%) |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Vazio | Slint | 59,56 (59,01–59,65) | 164,81 (137,97–171,12) | 0,09 (0,09–0,10) | 42,13 (41,29–42,48) | 0,00 (0,00–0,20) |
| Vazio | Tauri | 87,94 (87,17–126,60) | 1077,04 (1013,79–1237,52) | 15,27 (15,16–17,41) | 561,68 (560,84–561,99) | 0,20 (0,00–2,80) |
| Preparado | Slint | 59,13 (58,73–63,79) | 163,53 (163,16–215,29) | 0,09 (0,09–0,11) | 42,03 (41,82–42,30) | 0,20 (0,20–0,40) |
| Preparado | Tauri | 89,17 (87,47–206,27) | 1176,96 (1037,66–1420,59) | 2,43 (2,37–2,95) | 555,00 (554,24–556,19) | 0,00 (0,00–0,20) |

Cada execução começa com uma pasta de utilizador descartável. O perfil preparado contém apenas a base vPIC verificada. O Tauri instala automaticamente a base num perfil vazio e verifica o ficheiro se já existir. O Slint espera por uma ação do utilizador. Esta diferença faz parte do custo inicial de CPU. A preparação do perfil, a verificação externa dos ficheiros e o encerramento ficam fora da medição. As caches do sistema podem estar quentes.

## O que se mede em Linux

- **Janela** conta o tempo desde o lançamento do processo até o X11 mostrar uma janela OBDium visível desse processo. A pesquisa é feita a cada 25 ms, acrescidos do tempo de consulta.
- **Definições** conta o tempo desde o mesmo início até confirmar o efeito de uma única ativação pelo AT-SPI. O seletor de idioma do Slint ou o botão de exportação de preferências do Tauri tem de ficar visível e disponível. O ensaio não exporta dados. As duas árvores de acessibilidade têm custos de leitura diferentes.
- **CPU inicial** soma o tempo de utilizador e de sistema até à amostra dos 15 s. Com dois processadores virtuais, a soma pode ultrapassar 15 s. **CPU em repouso** mede a diferença até aos 20 s em percentagem de um núcleo. Com 100 impulsos por segundo e uma janela de 5 s, a resolução é cerca de 0,2 pontos percentuais. Um valor de zero pode refletir esse limite.
- **RSS** soma as páginas residentes aos 20 s, com 4 096 bytes por página neste sistema. O valor de [proc_pid_stat](https://man7.org/linux/man-pages/man5/proc_pid_stat.5.html) é aproximado. As páginas partilhadas podem contar várias vezes. A soma inclui o processo do Slint ou os três processos do Tauri, incluindo os dois do WebKit. Exclui o servidor gráfico, o observador e os processos que terminaram antes da primeira amostra.

As 20 execuções tiveram êxito, sem recuperação de leituras AT-SPI. A primeira amostra ficou entre 15,0008 e 15,0017 s e o intervalo seguinte entre 4,9992 e 5,0001 s. Uma alteração do conjunto de processos entre as amostras invalida a medição. O identificador do processo é combinado com a hora de arranque no núcleo do sistema.

## Repetir em Linux

Identidades da árvore, dos executáveis e da imagem local de teste. Os resumos dos executáveis são SHA-256.

- [main a1c3f040](https://github.com/croquete1/obdium/commit/a1c3f040194fa6d1020e44a9ea30381de84342cf) · Git `fcb83174e30f6d596fdd85f497a2817791aafe94`
- Slint `e6b83404a3d5a857f26cdffcbf925e5528b087ba959607e52bcb20676385ab1e`
- Tauri `372f1ff6f3dfa0cee23c68fe3f48b353a721e5daee83ea8ae6871f56252ed2ab`
- Docker `sha256:0cf1f0df0b8c91fb3874ba07bc2f6bcae2ead0619f3c53d07dce0fb44e65b492`
- Ubuntu 24.04 x86-64 · Rust 1.100.0 · Python 3.12.3 · WebKitGTK 2.52.6 · AT-SPI 2.52.0 · Xvfb 21.1.12 · 1920 × 1200

Usar duas compilações de produção da mesma árvore revista e uma pasta de compilação dedicada. A cache de dependências deve estar pronta. O Tauri precisa dos recursos da interface integrados. Manter a estrutura `target/release/data` com os quatro recursos de `backend/data`. Outra localização pode impedir o Tauri de encontrar a base. O ensaio recusa esse resultado.

~~~sh
export CARGO_TARGET_DIR="$PWD/target"
cargo build --release --locked --offline --manifest-path backend/Cargo.toml --features custom-protocol
cargo build --release --locked --offline --manifest-path experiments/slint-preview/Cargo.toml
sha256sum "$CARGO_TARGET_DIR/release/obdium" "$CARGO_TARGET_DIR/release/obdium-slint-preview"
~~~

Na raiz da revisão que contém os ensaios, definir `CARGO_TARGET_DIR` para a pasta acima e `IMAGE` para a imagem local revista. A imagem deve conter as bibliotecas dos dois executáveis, Python 3.12, python3-gi, gir1.2-atspi-2.0, at-spi2-core, dbus, busctl, xvfb, xauth e xdotool. Não montar pastas pessoais, dispositivos nem sockets do computador. Definir `APP` como `slint` ou `tauri`, `PROFILE` como `empty` ou `prepared` e `SHA256` como o resumo esperado do executável escolhido.

~~~sh
docker run --pull=never --rm --init --network none --read-only \
  --memory 5g --shm-size=256m --pids-limit 192 --cpus 2 --cap-drop ALL \
  --security-opt no-new-privileges --tmpfs /tmp:rw,exec,nosuid,nodev,size=3300m \
  --user 10001:10001 --entrypoint /usr/bin/timeout \
  --mount "type=bind,source=$CARGO_TARGET_DIR/release,target=/bench/target/release,readonly" \
  --mount "type=bind,source=$PWD/scripts,target=/probe,readonly" \
  "${IMAGE:?}" --kill-after=5 80 bash -euc '
    umask 077
    mkdir /tmp/user /tmp/runtime-private
    cd /tmp/user
    exec env -i HOME=/tmp/user OBDIUM_PRIVATE_ATSPI_BUS=1 PATH=/usr/bin:/bin \
      LC_ALL=C.UTF-8 XDG_RUNTIME_DIR=/tmp/runtime-private \
      xvfb-run -a -s "-screen 0 1920x1200x24" dbus-run-session -- \
      /usr/bin/python3 -B /probe/benchmarks/slint_startup_linux.py "$@"
  ' measure "${APP:?}" "${PROFILE:?}" "${SHA256:?}"
~~~

Usar a linha JSON apenas se o processo terminar com código zero. Nas rondas 1, 3 e 5, correr primeiro Tauri e depois Slint com a base preparada, seguidos de Slint e Tauri com o perfil vazio. Nas rondas 2 e 4, inverter a ordem dos perfis, mantendo a ordem das aplicações por posição. Guardar os desvios e investigar qualquer recusa antes de iniciar uma nova série. Os testes determinísticos correm com `python3 -B -m unittest discover -s scripts/tests -p 'test_slint_startup_linux.py'`.

## Windows

Em [12 arranques](https://github.com/croquete1/obdium/actions/runs/51939786226/job/160587570334) da [mesma revisão](https://github.com/croquete1/obdium/commit/babfde80a31fd0c836c84aa7c7dc236d85322ffc), a janela do Tauri apareceu primeiro e o Slint permitiu usar as Definições mais cedo nos cinco pares preparados. O tempo até se ver uma janela, por si só, seria insuficiente para comparar a primeira interação.

| Medição | Slint | Tauri |
| --- | --- | --- |
| Janela identificada (ms) | 99,22 (84,35–106,89) | 54,68 (38,26–70,76) |
| Definições (ms) | 127,15 (123,80–134,14) | 846,83 (834,79–875,64) |
| CPU inicial (s) | 0,1250 (0,1094–0,1562) | 3,3906 (3,2500–3,4688) |
| Memória residente (MiB) | 51,58 (51,56–51,64) | 334,41 (331,90–334,96) |
| Memória privada (MiB) | 18,56 (18,50–18,61) | 113,15 (111,63–113,55) |
| CPU em repouso (% de um núcleo) | 0,000 (0,000–0,626) | 0,000 (0,000–0,314) |

Cada célula indica a mediana de cinco execuções e os extremos observados. O ensaio alternou a ordem das duas aplicações no mesmo perfil descartável. O primeiro par ficou separado. O Slint iniciou sem instalar o catálogo e abriu as Definições em 477,58 ms. O Tauri preparou automaticamente o vPIC e chegou às Definições em 8 059,67 ms. Nesse par, as leituras foram aos 45 e 50 s. Os cinco pares seguintes partiram do catálogo instalado e verificado. O estado das caches do sistema não foi reposto.

O relógio começa antes da criação do processo. O observador identifica a janela pelo título e pelo processo. Ativa as Definições uma vez por UI Automation e confirma a presença do seletor de idioma no Slint ou do botão de exportação de preferências no Tauri. Não ativa a exportação.

O ensaio soma o [tempo de CPU](https://learn.microsoft.com/en-us/dotnet/api/system.diagnostics.process.totalprocessortime?view=netframework-4.8.1) aos 15 s e observa a diferença durante os cinco segundos seguintes. A mediana em repouso ficou abaixo da resolução do contador em ambas as aplicações. Aos 20 s soma os [conjuntos de trabalho](https://learn.microsoft.com/en-us/dotnet/api/system.diagnostics.process.workingset64?view=netframework-4.8.1) e a [memória privada](https://learn.microsoft.com/en-us/dotnet/api/system.diagnostics.process.privatememorysize64?view=netframework-4.8.1) dos processos. O primeiro total pode contar páginas partilhadas mais de uma vez. Foram observados dois processos no Slint e sete no Tauri, incluindo seis processos WebView2.

### Repetir no Windows

Usar a opção `windows_startup` na execução manual de [CI](../../.github/workflows/ci.yml) numa revisão revista do repositório de desenvolvimento. Usar apenas um executor Windows descartável alojado pelo GitHub. [slint_startup_windows.ps1](slint_startup_windows.ps1) recusa um perfil preexistente. O fluxo valida os contadores, compila os dois executáveis em modo de distribuição com dependências fixadas, verifica as cópias e usa `CreateNoWindow`. Uma consola separada fica fora do ensaio. A rede do executor não foi isolada. Este ensaio não estabelece o arranque offline do Windows.

Aceitar a série apenas se a tarefa terminar com êxito e produzir as 12 linhas `OBDIUM_STARTUP` pela ordem prevista. Confirmar a revisão, os executáveis, os processos auxiliares, os intervalos, o catálogo e o encerramento. Os testes dos contadores podem correr separadamente com `pwsh -NoProfile -File scripts/tests/test-slint-windows-metrics.ps1` a partir da raiz.

Resumos SHA-256 dos executáveis medidos em [babfde80](https://github.com/croquete1/obdium/commit/babfde80a31fd0c836c84aa7c7dc236d85322ffc)

- Slint `f6dc26932a8e5e428698dbcb81906dbe36962fc3b3a459eaf48842808217dcd8`
- Tauri `9e5478c2eeffe3ab289473f69c1d91672d7214dd254a32c60a0e714bc6c1a286`

## Medições parciais dos gráficos em direto

A issue [#462](https://github.com/croquete1/obdium/issues/462) continua aberta; a latência visível equivalente e o anfitrião Tauri nativo ainda não foram demonstrados.

As duas provas usam [a mesma sequência sintética de nove linhas](fixtures/live-chart-parity.csv): sete observações RPM, um zero válido e duas lacunas sem dados, de uma ECU. Cada uma faz um ciclo de aquecimento e cinco ciclos medidos (45 atualizações). O navegador verifica os valores, as etiquetas de tempo e as lacunas apresentados. O Slint verifica os valores, os instantes e as lacunas exatos no histórico e compara o modelo nativo, os comandos do gráfico e as etiquetas do eixo com a mesma sequência. O gráfico nativo apresenta agora o intervalo decorrido medido entre a amostra observada mais antiga e a mais recente de cada ECU; os pontos mantêm a ordem de leitura e não se atribui um instante às lacunas. Continua sem etiquetas de tempo por amostra. Uma [sequência separada de 61 linhas](fixtures/live-chart-capacity.csv) inclui um zero válido e confirma que ambos retêm exatamente os 60 valores e etiquetas mais recentes depois de descartarem a linha mais antiga.

| Prova | Medição | Mediana (ms) | p95 (ms) |
| --- | --- | ---: | ---: |
| Chart.js Canvas2D | Chamada síncrona a `Chart.update()` | 1,7 (1,5–1,9) | 2,5 (2,2–2,7) |
| Mecanismo de desenho por software Slint | Atualização do histórico e do modelo da interface | 0,0429 (0,0389–0,0446) | 0,0732 (0,0656–0,0775) |
| Mecanismo de desenho por software Slint | Captura da janela inteira (`take_snapshot()`) | 12,2963 (11,9289–13,3301) | 13,7796 (13,3235–14,6515) |
| Mecanismo de desenho por software Slint | Atualização mais captura da janela inteira | 12,3552 (11,9661–13,3606) | 13,8309 (13,3632–14,7130) |

Cada valor é a mediana das execuções repetidas; o intervalo entre parênteses mostra os mínimos e máximos das medianas ou dos p95 por execução. O Slint teve seis lançamentos nativos e o navegador quatro carregamentos de página. Cada série medida abrangeu 45 atualizações após um ciclo de aquecimento. O ensaio do navegador captura e chama de forma determinística a função de atualização por intervalo de `trackGraph` para cada evento sintético; mede a chamada síncrona a `Chart.update()` e exclui o agendamento do temporizador. Esta alteração eliminou um tempo-limite intermitente na automação do navegador, mantendo o listener, o amostrador e o percurso de atualização de produção. Os resultados do navegador por lançamento foram 1,9/2,7 ms, 1,6/2,2 ms, 1,8/2,4 ms e 1,5/2,6 ms (mediana/p95). Além disso, ambos os percursos verificaram 61 entradas e a janela retida exata de 60 linhas, fora da série cronometrada. A sequência de capacidade inclui um zero válido; ambos os percursos preservam-no como observação de entrada antes de a janela descartar a linha mais antiga. O intervalo medido no Slint inclui `LiveHistory`, o cálculo do gráfico, a conversão para tendências nativas e a atualização do modelo Slint; as verificações exatas ficam fora do intervalo. Os píxeis do canvas foram lidos antes e depois das duas sequências (quatro leituras por página), fora dos intervalos cronometrados, para confirmar que cada percurso alterou o gráfico visível. O Chrome pode emitir um aviso Canvas2D não fatal sobre leituras de diagnóstico; o ensaio mantém inalteradas as opções do contexto de produção. Os ensaios em Windows 11 Pro x86-64 usaram Rust 1.100.0 num Intel Core Ultra 9 185H. O Chrome 159 usou uma janela de 1 440 × 810 píxeis CSS, escala do dispositivo 1 e canvas de desenho de 518 × 260 píxeis. A captura Slint cobriu 1 440 × 810 píxeis físicos, à escala 1,5. A página do navegador usa o frontend e o Chart.js reais; um stub local do IPC Tauri fornece eventos sintéticos. O Slint usa `LiveHistory`, `observed_live_chart`, o modelo nativo de tendências de produção e o mecanismo de desenho por software.

Estes valores são medições separadas, não uma comparação direta de desempenho. As áreas desenhadas e as fronteiras de renderização diferem. `take_snapshot()` não mede a apresentação pelo compositor. O ensaio do navegador não corre num anfitrião Tauri/WebView2 empacotado. A verificação da capacidade confirma a retenção dos dados e a saída visível Slint, não a latência de apresentação. Estes números não sustentam uma alegação geral de desempenho.

Identificadores de reprodução: SHA-256 do executável Slint de distribuição `42e49df81c0dbb89068ae1437ec809dc230e176597fa7c6935e67ea851699bba`; sequência de nove linhas `4666769e089dbab59fe5cb5c88b46c485d658c756f224566b3d0a74b69ca45c8`; sequência de capacidade com 61 linhas `d5b2ffd8a84a0a7d82f31dcdd19578f4dbd2d2c1a2e2f0845b7ca6f8010cbc39`; frontend `features.js` `2bef3334b2e315cb832a11764010dfdcdfad3775ac7130a7c3798ed0a796e413`; harness do navegador `live-chart-browser.mjs` `ebff36cdf75443e528c9816de9cdb2fdda08cbcfa5dc777285df2591772396ca`.

### Repetir as medições locais

Iniciar o ensaio do navegador, limitado ao endereço local, com `node scripts/benchmarks/serve-live-chart-browser.mjs` e abrir `http://127.0.0.1:4173/?benchmark=1` no Edge ou Chrome. A página injeta um stub Tauri exclusivo do ensaio e regista uma linha JSON `OBDIUM_CHART_BENCHMARK` após cinco ciclos medidos, seguida da verificação de capacidade separada. Não envia comandos ao adaptador nem liga a um veículo.

Executar a prova Slint de distribuição com `cargo run --manifest-path experiments/slint-preview/Cargo.toml --release --locked -- --chart-benchmark <largura-canvas-px> <altura-canvas-px>`. Indicar as dimensões físicas do canvas Tauri, por exemplo `359 206` para a execução alojada registada. A prova abre a interface nativa, desenha a mesma sequência no componente de gráfico de produção, confirma alterações de píxeis na janela inteira e no gráfico isolado, escreve um resultado JSON e termina. O tempo de `take_snapshot()` continua distinto da apresentação pelo ecrã.

### Prova gráfica Tauri/WebView2 alojada

A execução manual do workflow `CI` com `windows_startup=true` também corre
`scripts/benchmarks/tauri-live-chart.mjs`. A prova exige o perfil Windows
descartável criado pelo ensaio de arranque anterior e verifica os executáveis
de distribuição e os hashes das sequências. Inicia o Tauri com uma porta de
depuração WebView2 limitada ao endereço local, confirma que a ligação automática
está desligada e que a interface está desconectada, e emite apenas eventos
sintéticos `update-graphs`. Usa `features.js`, a API de eventos Tauri, o
intervalo de amostragem de um segundo e o motor Canvas2D do Chart.js. O
invólucro instala um valor temporário de política WebView2 na máquina,
restrito ao nome do executável desta aplicação. Os agentes Windows alojados
correm com privilégios elevados e o WebView2 ignora as opções de depuração
definidas no ambiente e na política `HKCU` para processos elevados
([documentação oficial](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/security)).
A política `HKLM` fica limitada ao endereço local e é removida no fim. Se a prova falhar, é
carregado um relatório JSON limitado. Não solicita ligação de adaptador nem
comandos de diagnóstico.

A prova verifica cada valor e etiqueta de tempo apresentados, a janela retida
de 60 pontos e a alteração dos píxeis do canvas. Regista separadamente o custo
de atualização do Chart.js, a latência do evento à atualização e a latência do
evento à leitura dos píxeis. Executa também a prova gráfica Slint no mesmo
agente alojado e regista os hashes dos executáveis e das sequências. A prova
Slint desenha o componente de produção `WorkbenchChart` numa segunda janela,
com as mesmas dimensões físicas, em píxeis, do canvas Chart.js, e regista essa
captura separadamente da janela inteira. A prova falha se as dimensões pedidas
e capturadas do gráfico forem diferentes. A igualdade dimensional torna as
áreas comparáveis quanto ao tamanho, mas não torna equivalentes os mecanismos
de desenho por software. A leitura do canvas e a captura Slint medem
superfícies da aplicação; nenhuma mede o instante de apresentação pelo
compositor do ambiente de trabalho. O relatório mantém explícito este limite e
não generaliza os resultados de um único computador alojado. O evento gráfico
do Tauri não tem campo de identidade da ECU; esta sequência de uma ECU não
demonstra paridade multimódulo. F22.08 continua parcial até serem resolvidas as
restantes lacunas de apresentação e dados.

A comparação rejeita também contagens incompletas, tempos em falta ou
desordenados, falta de alteração dos píxeis do gráfico isolado e extremos
incompatíveis da janela de capacidade. O Slint tem de produzir um único
relatório JSON inequívoco. Se as dimensões físicas divergirem, não é publicado
um JSON nem um marcador de sucesso; o relatório de falha permanece separado.
Estas verificações não substituem uma nova medição nativa.

Não executar esta prova num computador pessoal. Só corre a partir do workflow
manual num agente Windows alojado e descartável do GitHub.
