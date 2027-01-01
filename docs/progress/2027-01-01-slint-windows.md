# F22.08 · Windows · 2027-01-01

**IN_PROGRESS** · [#26](https://github.com/croquete1/obdium/issues/26) · [#498](https://github.com/croquete1/obdium/issues/498) · [#514](https://github.com/croquete1/obdium/issues/514)

## Gráficos

A regressão de captura deixou de se reproduzir nas duas dimensões testadas.
A área principal reutiliza o fundo da janela. A moldura do gráfico usa um
recorte retangular e uma cor que contrasta com o painel e com o fundo do
gráfico. As medições comparam o conjunto das alterações. Não isolam o custo
de cada uma.

| Janela | Antes (ms) | Depois (ms) | Redução |
| --- | ---: | ---: | ---: |
| 960×540 | 4,696 | 4,323 | 7,9% |
| 1440×810 | 9,588 | 8,710 | 9,2% |

Mediana das medianas da atualização e captura da janela inteira com o
renderizador por software. Em cada escala (1 e 1,5), executar
`obdium-slint-preview.exe --chart-benchmark` na ordem ABBAAB e depois
BAABBA. A representa o executável anterior e B o candidato. Cada uma das
24 execuções verificou 45 atualizações, nove traçados distintos e a retenção
das 60 leituras mais recentes de 61. O tempo de apresentação pelo compositor
fica fora da medição. O ensaio usa dados sintéticos e não compara com o Tauri.

| Janela | A · medianas por execução (ms) | B · medianas por execução (ms) |
| --- | --- | --- |
| 960×540 | 4,697 · 4,695 · 4,689 · 4,682 · 4,784 · 4,730 | 4,338 · 4,320 · 4,325 · 4,327 · 4,267 · 4,250 |
| 1440×810 | 9,597 · 9,535 · 9,620 · 9,579 · 9,573 · 9,604 | 8,706 · 8,735 · 8,734 · 8,648 · 8,714 · 8,670 |

Em PT-PT a 960×540, comparar as capturas dos dois temas com
`--visual-evidence`. Em `chart` e `recorded-chart` só mudou a moldura.
Os píxeis interiores coincidiram. As capturas de `monitor-session-changes`
e `playback-session-cards` coincidiram na íntegra. O contraste da moldura
com o painel passou de 2,84 para 4,69 no tema escuro e de 2,71 para 3,75
no claro. A marca preenchida distingue a opção aplicada da pré-visualização.

## Composição e pacotes portáteis

Usar Rust 1.100.0, `cargo build --release --locked --offline` no projeto
Slint e diretórios de destino separados para a revisão histórica e as
compilações atuais. Combinar [#531](https://github.com/croquete1/obdium/pull/531)
e [#530](https://github.com/croquete1/obdium/pull/530) por esta ordem com
`main` em `104253ee4bf739e08e7485df14a1a5cc4af94b55` e
[#490](https://github.com/croquete1/obdium/pull/490) em
`829e35e682d95e7eda454119911fc4f3772421ff`.

| Versão | #531 | #530 |
| --- | --- | --- |
| A | `a00833b63b23ef822709211a626562fb45a26d08` | `6a7ecc3e5343ffe67bd4878cf801bef1569a3558` |
| B | `636b09a8c0cccb0ddac2e44c26fef9ffefc30025` | `400b938068d59e41e8c5378adc867bff8f4fdf93` |

| Versão | SHA-256 do executável |
| --- | --- |
| A | `2ce692beed396c9eb5921a426005435d6a3aaa9363a1e7a9fdd16b1442db9f8c` |
| B | `fb3f3804443e066471821499c02869f736f53d5b9fc6d153a5eca98d7160eb02` |
| #396 | `25f49cad51b710ccb2bb4d75b3493758794694032c717fc90ed618158ba0bcd2` |

O executável histórico #396 (`57447fe3ad83543dc9c9b4b498ac9ce1ff7db7a3`)
foi rejeitado por `verify_windows_gui_subsystem`. Não entrou no ciclo ZIP.
A compatibilidade Windows com essa revisão continua por demonstrar.

O ensaio local usou o mesmo perfil sintético em quatro extrações ZIP
distintas, na ordem A, B, A e B. A verificação de integridade passou antes e depois de cada arranque.
A versão B também rejeitou a cópia inconsistente de um perfil separado.
Dois testes de interação falharam inicialmente ao procurar a cor da grelha
no contorno. Agora medem segmentos contínuos da moldura nas duas variantes,
mantendo as verificações de dimensões, foco, lacunas e valores zero.
Passaram 515 testes Rust em release, Clippy, UI Automation e os testes dos
contadores Windows. No diretório Slint, repetir com
`cargo test --release --locked --offline --features test-support` e
`cargo clippy --release --locked --offline --all-targets --features test-support -- -D warnings`.

Para repetir o ciclo a partir da raiz da composição B, preparar duas pastas
`before` e `after` dentro de uma pasta de trabalho indicada em
`sys.argv[1]`. Cada uma deve conter `LICENSE`, `backend/data` e o executável
correspondente em `experiments/slint-preview/target/release/`. Criar também
uma pasta vazia `tmp` ao lado dessas duas pastas.

```python
from pathlib import Path
import sys, tempfile
sys.path.insert(0, str(Path('scripts/ci').resolve()))
import slint_package as sp
root = Path(sys.argv[1]).resolve(strict=True)
exe = sp.NAME + '.exe'
with tempfile.TemporaryDirectory(dir=root / 'tmp') as tmp:
    work = Path(tmp)
    profile = sp.UpgradeProfile.create(work)
    digests = set()
    for i, stage in enumerate(['before', 'after', 'before', 'after']):
        base = work / str(i)
        base.mkdir()
        files = sp.inventory(root / stage, exe)
        digests.add(files[exe].sha256)
        sp.verify_windows_gui_subsystem(files[exe].source)
        installed = sp.portable(base, files)
        sp.smoke(work, installed, files, profile, negative_control=i == 1)
        print(stage, files[exe].sha256.hex())
    assert len(digests) == 2
    profile.verify()
```

A validação local não inclui instalação MSI ou NSIS, comparação do arranque
num executor descartável, aprovação independente, assinatura ou ensaio
físico. A interface anterior mantém-se operacional.

## Grelha e recuperação ZIP entre compilações

Na mesma composição com `main` e #490, comparar o estado anterior
(#531 `13813ef19bcba0079b74d56516f1dc1fccbc4bbe`,
PR #530 `400b938068d59e41e8c5378adc867bff8f4fdf93`) com a revisão
PR #531 `a47a008df36692dfa3674a38dd2466841815c9d3` e #530 `2bea4b1e5463ce4137faa670f4ab0e0eb4176f8c`. Os SHA-256 dos executáveis
são `7e941d65663f3d4b7f7d188e742ba7022e275ee38f0d455ab85098d00457c753`
e `f0efa2133b2eb1e1e32dca35cccb5ffc34b301c31a3d1293700709ae4bf90a25`,
respetivamente.

### Legibilidade e desempenho

O traço fino da grelha ficava repartido por duas filas de píxeis.
As três guias usam agora a posição das etiquetas, com uma marca curta na
escala. A 960×540 e escala 1, medir em cada guia a cor dominante entre
x=110 e x=899 na fila central e nas duas adjacentes. Comparar a de maior
contraste com o fundo da área de desenho. Nos exemplos PT-PT em direto
e gravados, obtiveram-se os mesmos resultados.

| Tema | Guia central anterior | Guias exteriores anteriores | Três guias atuais |
| --- | ---: | ---: | ---: |
| Claro | 1,68 | 2,30 | 3,18 |
| Escuro | 1,78 | 2,53 | 3,49 |

O teste de legibilidade rejeitou as oito capturas anteriores a 960×540 e
1440×880. As 24 capturas atuais passaram em PT-PT e inglês, com ambos os
temas, as duas origens e uma terceira dimensão de 1024×768. O teste verifica
a cobertura opaca e o alinhamento das três guias. Em separado, o monitor
a 1440×880 perdia um cursor no teste quando a linha pontilhada e o valor
tapavam o fundo. O teste conta também as cores do texto e da moldura na
área pintada, mantendo a exigência de continuidade vertical do cursor.
O controlo negativo interrompe a coluna do cursor em ambos os temas.

Repetindo a sequência de 24 execuções descrita acima, as medianas de
atualização e captura passaram de 4,330 para 4,277 ms a 960×540 e de
8,722 para 8,659 ms a 1440×810. A diferença é pequena. As 1080 atualizações
foram verificadas. Estes resultados não medem a apresentação no monitor.

### Repetição em Windows

O ciclo ZIP acima está agora disponível diretamente. Preparar a versão
anterior compilada numa pasta real `.baseline` na raiz da revisão atual.
Cada árvore precisa do seu próprio executável gráfico em
`experiments/slint-preview/target/release/`, da licença e dos dados da
respetiva revisão. Usar apenas compilações locais de confiança.

- `python -B scripts/ci/slint_package.py` verifica uma extração limpa.
- `python -B scripts/ci/slint_package.py --compare-baseline` verifica quatro
  extrações com o mesmo perfil externo. As duas imagens têm de ser gráficas
  e distintas antes de qualquer arranque. O candidato deve ainda rejeitar
  uma cópia inconsistente num perfil separado.

Os dois comandos passaram. Passaram também os 515 testes Rust e o Clippy
com os comandos acima, os testes dos contadores Windows e
`scripts/tests/slint_windows_choices.ps1 -Executable <executável>`.
Passaram 532 testes de scripts em Linux na composição conjunta.

A matriz de `scripts/capture_slint_visual_evidence.py` gerou 1425 imagens
distintas por nome. Conferiram-se os nomes previstos e os SHA-256 dos PNG.
Foram 714 cenários em PT-PT e 711 em inglês, distribuídos por gravações
(508), tempo real (445), diagnóstico (231), definições (97), veículo (84),
consola (36) e demonstração (24). Trata-se de validação automática com
inspeção manual de uma amostra.

Para repetir, executar
`python -B scripts/capture_slint_visual_evidence.py <executável> <pasta-nova>`
sem outras janelas a disputar o foco. Na execução local, o primeiro ensaio
paralelo perdeu a moldura de foco de `custom-anchor`. As 24 variantes desse
cenário foram executadas em série e as restantes em quatro grupos, com os
mesmos validadores. A captura sem foco continua a ser rejeitada.

O ensaio ZIP não instala aplicações no sistema. MSI, NSIS, comparação do
arranque num executor descartável, revisão independente e validação física
continuam pendentes.

## Pacotes MSI e NSIS e histórico de PID

**IN_PROGRESS** · F22.08 · [#26](https://github.com/croquete1/obdium/issues/26)
· [#498](https://github.com/croquete1/obdium/issues/498)
· [#514](https://github.com/croquete1/obdium/issues/514)

Composição Windows x64 com as mesmas revisões de `main` e #490 acima.
A referência combina #531 `6b0d13bbe0f231252a24a67d296769d9687fee5e`
e #530 `2bea4b1e5463ce4137faa670f4ab0e0eb4176f8c`.
O candidato combina #531 `18a72eea7c3c747287232df3ccf545cb85a38692`
e #530 `0224ab66cbef3b9affc2c10ef13f31cc085afbd2`. Os SHA-256 dos executáveis são
`85a8ffe1f4a155b46f1446dab0a8452b365e59a7a2ece793613973d23f5c4999`
e `c255c5369e46602d0239da42d754751714647ea12ab79260f222c95e08e16196`, respetivamente.

### Compilar e observar sem instalar

Usar uma árvore local de confiança com o executável de release e os recursos
do mesmo código. No PowerShell 7, definir `WIXBIN` com a pasta de Candle e
Light, `NSIS_COMPILER` com o caminho de makensis e `EXTRACTOR` com o caminho
de 7z.exe. Os três caminhos devem ser absolutos. Executar na raiz do projeto
`python -B scripts/ci/slint_windows_payload.py`.

O ensaio local usou as ferramentas temporárias de
[WiX 3.14.1](https://github.com/wixtoolset/wix3/releases/tag/wix3141rtm)
e [NSIS 3.13](https://github.com/tauri-apps/binary-releases/releases/tag/nsis-3.13).
Os SHA-256 dos arquivos verificados antes da extração foram
`6ac824e1642d6f7277d0ed7ea09411a508f6116ba6fae0aa5f2c7daa2ff43d31`
e `ba63dffc4410ee89193e1cb5a41989991bd77c61068da17e3156d136b7b0b3d8`.
Nenhuma ferramenta foi adicionada à aplicação.

- O teste compila ambos os pacotes. A entrada do compilador NSIS é UTF-8
  explícito para preservar a mensagem em português.
- O MSI guarda identificadores planos no arquivo interno. O primeiro
  ensaio falhou ao tratá-los como nomes de destino. A leitura das tabelas
  em modo só de leitura permite reconstruir os caminhos e rejeitar ficheiros
  inesperados, repetidos ou em pastas erradas.
- Cada extração deve reproduzir os seis ficheiros esperados, incluindo o
  executável gráfico e as quatro bases ou ficheiros de dados. Verificar os
  hashes antes e depois do arranque. Testar um perfil sintético válido e
  outro com uma cópia inconsistente.
- Noutro perfil vazio, iniciar a aplicação sem `OBDIUM_RESOURCE_DATA_DIR`,
  verificar a janela e abrir as Definições por UI Automation. Os tempos
  contam desde a criação do processo. O segundo valor já inclui o primeiro.

| Origem do executável | Janela (ms) | Definições (ms) |
| --- | ---: | ---: |
| Referência MSI | 143,05 | 262,65 |
| Referência NSIS | 157,21 | 266,31 |
| Candidato MSI | 137,24 | 248,85 |
| Candidato NSIS | 171,52 | 270,73 |

Uma observação por pacote e versão, com compilação concorrente. Estes
valores demonstram arranque funcional. Não estabelecem uma comparação
estatística nem substituem o ensaio Slint/Tauri em máquina descartável.
Os pacotes temporários do candidato tinham SHA-256
`4dfc1b7148844912ac101cdfc64ea56556e0fa044613efdfe56e518776ea65bb` (MSI)
e `391f1e135b25c3a791021c482b3513cfe835935978a9cd5682cb94c270c7c1c4` (NSIS). As compilações incluem
metadados variáveis. Não foram publicados instaladores.

### Escalas e dados em falta

O histórico de PID personalizado usa as divisões do eixo temporal do
monitor. Na demonstração, a escala de 0 a 64 s passa a 4 a 50 s após
ampliação. A referência mantém-se relativa à origem da sessão. As etiquetas
intermédias adaptam-se à largura. As guias opacas mantêm-se alinhadas com os
valores e as marcas deixam espaço para o sinal e os algarismos.
A linha de zero da diferença requer pelo menos um par válido. Uma diferença
real de zero continua visível. As faixas de lacunas continuam disponíveis.

Passaram 516 testes Rust em release, Clippy, os dois ensaios de pacotes
e a sequência ZIP entre as duas versões. A automação adicional com
`scripts/tests/slint_windows_choices.ps1 -Executable <executável> -IncludePreferenceMigration -IncludeVehicleExport`
verificou o catálogo privado, o cancelamento, as unidades e os dois
ficheiros de exportação com dados sintéticos. Em Linux passaram 535 testes
de scripts na composição conjunta.

A verificação das cinco guias e cinco marcas temporais rejeitou as duas
capturas antigas a 960×540. A matriz atual passou nos 1425 cenários,
incluindo 192 de PID personalizado. A execução usou a mesma divisão em
grupos descrita acima. Conferiram-se os nomes e os hashes. Os testes
`zoom_limits_both_ecus_gap_navigation_and_statistics_to_the_same_requests`
e `difference_baseline_distinguishes_unpaired_history_from_a_real_zero`
cobrem a origem temporal e a distinção visual entre zero e falta de pares.

Ficam por validar em máquina descartável a instalação, atualização,
interrupção, reversão e remoção MSI, a instalação e recusa de destino
ocupado NSIS e o ensaio formal de arranque. Esta prova local não altera as
restrições dos instaladores, a configuração da CI ou o estado da revisão.
A validação física permanece no fim.

## Transação MSI, proteção NSIS e comparação entre ECU

**IN_PROGRESS** · F22.08 · [#26](https://github.com/croquete1/obdium/issues/26)
· [#498](https://github.com/croquete1/obdium/issues/498)
· [#514](https://github.com/croquete1/obdium/issues/514)

Composição de #530 `0224ab66cbef3b9affc2c10ef13f31cc085afbd2` com #531
`2f25c818521af6c45b580ce883695a9b66e714b4`, mantendo as bases de Windows indicadas acima.
Referência do lote anterior recompilada a partir da árvore
`64fc2f49d59548b94ec5684d5f137fc158018671`.
A compilação de referência e a nova produziram, respetivamente, os SHA-256
`9309732c8dac2fdc938862ecae0ce5d82f614eb444b5cc79eeba69cdcc918bb7`
e `33f5dcab93bd59cf16681673f7a707e9e0d9b470089b82849b61219ebe955ddd`.

### Verificação local sem executar os instaladores

Com as ferramentas acima e a versão anterior em `.baseline`, executar
`python -B scripts/ci/slint_windows_payload.py --compare-baseline --samples 5`.
A comparação exige binários diferentes. O MSI 0.0.9 tem também um marcador
independente no ficheiro de licença. A verificação abre os três MSI em modo
de leitura e verifica a família, as versões e os identificadores distintos.
A remoção da versão anterior deve ficar entre o início da transação e a
instalação dos ficheiros. A ação de interrupção deve ocorrer após a remoção,
só durante uma atualização e apenas no pacote de ensaio. Uma tabela válida
não demonstra a reversão dos ficheiros em execução.

O teste NSIS na máquina descartável passa a verificar dois destinos ocupados.
O primeiro contém apenas um ficheiro do utilizador. O segundo contém a
aplicação instalada. Exige o código de recusa e confere o conteúdo antes
e depois. O ensaio simulado rejeitou uma recusa que alterava o ficheiro.
A composição com #490 detetou que um ficheiro avulso não pode ser verificado
como uma aplicação completa. A verificação do ficheiro passou a ser autónoma.

Confirmaram-se os seis ficheiros de cada uma das quatro extrações.
Os pacotes temporários MSI normal e NSIS tinham os SHA-256
`74588ca30c63702aaa1ae3250a735f4e057ecd5f875f8a38fed9544c61481784`
e `6c7b2dc7c55e570d0b43da01f89be9e16b822df13cb6003b56cdc38cb8405b85`.
Cada linha resume cinco arranques com perfil novo. A segunda medição parte
da criação do processo e inclui a apresentação da janela.

| Origem | Mediana até à janela (ms) | Mediana até às Definições (ms) |
| --- | ---: | ---: |
| MSI extraído | 207,92 | 385,42 |
| NSIS extraído | 240,22 | 479,23 |

Os dois pacotes contêm o mesmo executável. Foram testados por ordem,
com compilação e capturas concorrentes. Os tempos verificam a resposta
da aplicação, sem permitir atribuir diferenças de velocidade ao formato.

### Legibilidade dos gráficos de diferenças

A grelha segue o número real de divisões temporais. A vista ampla dispõe de
uma escala legendada quando há espaço vertical. O intervalo da maior variação
tem uma linha própria, separada dos símbolos de amostras sem par e inversões
de sinal. Na interseção das duas regiões sombreadas, o contraste calculado
da guia vertical subiu de 2,10 para 3,47 no tema escuro e de 2,20 para 3,05
no tema claro. O teste de contraste usa a composição das duas cores.
A captura da gravação de 42 s a 960×540 exige cinco marcas opacas
equidistantes. As capturas de referência falharam nos dois temas e as novas
passaram.

Passaram os 516 testes Rust, a formatação, Clippy, os 499 testes de scripts
da #531 e os 540 da composição em Linux. A primeira execução Rust identificou
uma terceira linha na vista de cobertura. O teste
`the_difference_plot_visits_real_unpaired_instants_and_equal_values` exige
agora a divisória central entre as duas ECU nessa vista e apenas as duas
bordas na vista das diferenças. A matriz visual passou nos 1425 cenários,
incluindo 48 de comparação por ECU. Os nomes e hashes foram verificados.

Em Windows, na composição, executar dentro de `experiments/slint-preview`

```powershell
cargo fmt --all -- --check
cargo test --release --locked --offline --features test-support -j4
cargo clippy --locked --offline --all-targets --release --features test-support -j4 -- -D warnings
```

Repetiu-se o ensaio de atualização e captura descrito acima. Depois das
24 execuções fez-se uma segunda série invertendo a ordem dos executáveis e
das escalas. As 48 execuções validaram 45 atualizações cada. Valores em ms,
medianas de 12 execuções por resolução e versão, sem compilação concorrente.

| Resolução | Anterior | Nova | P95 anterior | P95 novo |
| --- | ---: | ---: | ---: | ---: |
| 960×540 | 4,531 | 4,491 | 4,853 | 4,716 |
| 1440×810 | 8,804 | 8,870 | 9,452 | 9,377 |

A mediana subiu 0,065 ms a 1440×810. Os resultados variam com a escala e
não demonstram uma melhoria geral. Este ensaio mede o gráfico em tempo
real e não isola a vista de diferenças entre ECU.

Continuam pendentes o ciclo efetivo dos instaladores em Windows descartável,
a comparação formal de arranque Slint/Tauri, a CI completa e a revisão.
A validação física continua reservada para o fim.

## Gráficos a 1440×810 e segundo arranque do preview

**IN_PROGRESS** · F22.08 · [#26](https://github.com/croquete1/obdium/issues/26)
· [#498](https://github.com/croquete1/obdium/issues/498)
· [#514](https://github.com/croquete1/obdium/issues/514)

Composição Windows x64 de #530 `b3afa33dd9ea92a1ed584b2124b1934a62a00180` e #531 `fc3a1d4e7a23b3148eb0d82d7869fa0ff2053b98`.
Mantiveram-se as bases anteriores. A árvore de referência foi
`a19700b3ec7e6dd0fb76598695cddcf7f38c9de1`. Os SHA-256 de referência e
candidato foram, respetivamente,
`99ca27b4a7c84532030b51e4654237c1ed4fb61a3eb9bd5dbb94560607734634`
e `9c9f98bd55511537bebc66ecf43839c2e71ddf26afa5b6887440d234db17bb76`.

### Desempenho e contraste das tendências

A comparação com a versão anterior mede a atualização do modelo e a captura
da janela inteira. Em 1440×810 uma variante com fundo transparente e
separador levou cerca de 9,91 ms, contra 8,73 ms na referência. Foi
descartada. A superfície opaca com uma única moldura interior ficou em
9,463 ms contra 8,707 ms. Com os mesmos ecrãs e uma unidade de geração
de código para o renderizador por software, o tempo voltou ao nível da
referência. A configuração afeta apenas a compilação de release dessa
dependência e pode reduzir o paralelismo da compilação. As versões das
dependências e o ficheiro de bloqueio mantiveram-se.

Repetir o protocolo de `--chart-benchmark` descrito acima, primeiro com
escala 1,5 e depois 1. Inverter as escalas e trocar A por B na segunda
série. A primeira comparação usou a opção temporária de Cargo
`--config 'profile.release.package.i-slint-renderer-software.codegen-units=1'`.
A compilação normal com o perfil no manifesto deu o mesmo SHA-256.
Repetiram-se as duas séries. As 96 execuções confirmaram 45 atualizações,
nove traçados e a retenção de 60 leituras. Cada célula indica a mediana
de 24 execuções em ms, por versão e dimensão.

| Resolução | Anterior | Nova | P95 anterior | P95 novo |
| --- | ---: | ---: | ---: | ---: |
| 960×540 | 4,2952 | 4,2756 | 4,5049 | 4,5070 |
| 1440×810 | 8,6352 | 8,6368 | 8,9317 | 8,8776 |

Em 1440×810 a diferença de +0,0016 ms na mediana ficou abaixo da variação
entre séries. A diferença anterior de +0,065 ms não se reproduziu nesta
dimensão. O P95 desceu 0,0541 ms. Não é uma medição de apresentação do
compositor nem um ensaio comparativo com o Tauri.

Uma marca do eixo que coincide com uma lacuna passa a mostrar × e a expor
a descrição localizada. A primeira tentativa reutilizou a cor do marcador
de ausência e o ensaio detetou três marcas em vez de uma. A legenda tem
agora cor própria com contraste mínimo testado de 4,5:1. O verificador
do traçado permanece inalterado. A verificação visual rejeitou as duas
capturas de referência a 960×540 e aceitou as duas novas.

### Windows Installer e persistência de preferências

O ensaio em máquina descartável confere os produtos registados na família
MSI antes e depois de cada operação. Uma interrupção deve preservar a
versão anterior sem registar o candidato. Os testes simulados rejeitam
produtos adicionais, códigos ausentes e estados divergentes. A leitura
local do Windows Installer verificou o estado vazio antes e depois da
extração. Não houve uma instalação real neste computador.

O teste de janela após a extração e o teste de instalação partilham a
mesma sequência de UI Automation. A aplicação fecha, reabre o perfil
isolado e volta às Definições. A língua gravada tem de permanecer intacta
e a alteração de unidades não guardada não pode passar para o disco.

Com os caminhos de ferramentas indicados acima, executar
`python -B scripts/ci/slint_windows_payload.py --compare-baseline --samples 5`.
O ensaio local verificou os seis ficheiros em cada uma das quatro extrações,
cinco perfis por formato e dois arranques por perfil. Os vinte arranques
chegaram às Definições e terminaram normalmente. Os tempos contam desde a
criação do processo. As compilações e capturas concorrentes impedem uma
comparação de velocidade entre formatos.

| Executável extraído | Janela (ms) | Definições (ms) | Nova janela (ms) | Novas Definições (ms) |
| --- | ---: | ---: | ---: | ---: |
| MSI | 233,35 | 359,94 | 202,90 | 268,04 |
| NSIS | 212,43 | 369,84 | 188,70 | 231,91 |

Os pacotes temporários MSI e NSIS do candidato tiveram os SHA-256
`11e1a1225ffee31c90c39489645d963dad503e3e2a0a8479e2c0c09102bf3dd6`
e `072d869236a1ba4e819f490bc5f0c98fe9158433256173994a6fd1d1f68e6c49`.

Repetiram-se os comandos Rust indicados acima. Passaram os 516 testes,
Clippy e a formatação na composição conjunta. Passaram 431 testes de
scripts na #530, 504 na #531 e 545 na composição em Linux. A matriz
visual passou nos 1425 cenários. Conferiram-se os nomes e os hashes.
Os testes incluem `test_msi_rollback_requires_only_previous_registration`,
`test_failed_upgrade_checks_registration_before_accepting_the_abort`,
`test_reopening_requires_a_separate_observation` e
`test_missing_slot_requires_label_below_the_gap_band`.

O ambiente local não autoriza acesso à máquina virtual Hyper-V e o
GitHub Actions está desativado no repositório. Continuam pendentes o
ciclo MSI real, a instalação e recusa de destino ocupado NSIS, o ensaio
formal de arranque Slint/Tauri, a CI completa e a revisão independente.
Mantém-se a interface anterior. A validação física fica para o fim.

## Lote 61 · Lacunas nas gravações e provas dos instaladores

Composição local Windows x64 de #530 `b3afa33dd9ea92a1ed584b2124b1934a62a00180`,
PR #531 `900665e61cd5789fa6529c8dbe42ea0a957017a9`, main
`104253ee4bf739e08e7485df14a1a5cc4af94b55` e #490
`829e35e682d95e7eda454119911fc4f3772421ff`.
A árvore `2b53b2f02abc5e24278471bd3ab394a1b06b587a` foi comparada com
`7308648449f0942f69fe74b5b01c2156fb7e3ae0`. Os SHA-256 dos executáveis
de referência e candidato foram
`e7e50355daba0e9a12c99df0c11dc7517eac7ab0dc96369be0f62bbf94f9c3d3`
e `beebf5de82948bfb0790355eced59e39c4fd81667f14a731c3dbced0a3ab1382`.

### Eixo das observações

A gravação de oito respostas só numerava as posições 1, 5 e 8.
A verificação das posições sem leitura 3 e 7 falhou na referência em
960×540, 1024×768 e 1440×880. Na nova escala cada posição recebe um
rótulo se houver espaço, até 12 posições. As falhas mostram o índice
e ×, com contraste de 8,10:1 no tema claro e 12,36:1 no escuro.
Os históricos longos mantêm as divisões principais. As 1425 capturas
passaram com nomes distintos e SHA-256 conferidos. A verificação de
gravações mede os dois lados de cada rótulo em cinco ou mais linhas e
considera a suavização das diagonais. O teste em direto mantém a exigência
anterior de píxeis opacos.

Uma variante com marcas adicionais demorou 9,902 ms a 1440×810 e foi
descartada. O candidato reutiliza a escala existente. Repetiram-se
as 24 execuções de `--chart-benchmark` descritas no início e mais 24
invertendo as escalas e a ordem A/B. As 2160 atualizações verificaram
nove traçados por execução e a retenção de 60 leituras. A mediana
aumentou cerca de 0,047 ms nas duas resoluções.

| Janela | Mediana antes (ms) | Mediana depois (ms) | P95 antes (ms) | P95 depois (ms) |
| --- | ---: | ---: | ---: | ---: |
| 960×540 | 4,315 | 4,362 | 4,534 | 4,625 |
| 1440×810 | 8,653 | 8,699 | 8,898 | 9,039 |

Cada valor é a mediana das 12 estatísticas correspondentes, sem
compilações concorrentes.

### Instaladores e arranque

Repetiu-se `python -B scripts/ci/slint_windows_payload.py --samples 5 --compare-baseline`.
O verificador anterior aceitou duas cópias de ensaio alteradas, uma sem
a deteção de versões posteriores e outra com uma ação de erro incorreta.
O novo rejeitou ambas e aceitou os três MSI originais. Também verifica
que o erro ocorre durante a ação esperada e distingue falhas na consulta
do registo. O NSIS verifica o destino antes da extração. O ensaio de
instalação inclui agora um ficheiro no lugar do diretório, uma pasta só
com uma subpasta, uma pasta nova e outra já criada mas vazia.

| Conteúdo extraído | Janela inicial | Definições iniciais | Janela ao reabrir | Definições ao reabrir |
| --- | ---: | ---: | ---: | ---: |
| MSI | 303,21 | 503,71 | 196,52 | 286,17 |
| NSIS | 227,35 | 343,22 | 181,44 | 262,48 |

Medianas em ms de cinco perfis isolados por formato. Havia outros testes
a decorrer. Os tempos comprovam a abertura e a interação com a aplicação.
Não servem para comparar os formatos. SHA-256 do MSI e do NSIS temporários
`bd145153fb28bab9154c626a1be26695ceacee00ea653b725deac8524838e6e0`
e `916b8b4fd596f02098ad67e9f3d51c847b4b1a4c950ff4ca128feed6ddcdd0d1`.

Passaram os mesmos comandos de formatação, Clippy e testes Rust em
release (516 testes). Em Linux passaram 509 testes de scripts na #531
e 550 na composição. A consulta elevada do Hyper-V não encontrou VM
registada localmente. Faltam o ciclo real de instalação, recuperação e
remoção MSI, a execução do NSIS, o arranque comparativo Slint/Tauri, a
CI completa e revisão independente. O Tauri continua disponível e a
validação física fica para o fim.

## Lote 62 · Preferências entre versões em Windows

Composição local x64 `a994d5ae4f1e8e5a59d3e6d145d5fb30bbdb1a9b`,
com #530 `ee297339984a85d3b02e193332ac38d148eaef94` e
PR #531 `6cf74219ea31dfcbd5fbbd3d5dd7987287998c20`. Mantiveram-se main e
PR #490 do lote 61. As alterações incidem na validação. Os binários foram
compilados em release, com `--offline --locked`. A referência fixada pelo
fluxo Slint é `57447fe3ad83543dc9c9b4b498ac9ce1ff7db7a3`. Os SHA-256
da referência e do candidato foram
`a01a0ad539dd04ae5e035550593e7f473777fc675cdf07a6b82a1ab71ef21873` e
`bf3f757947908a073bf3f0f2e4d0ee3241760377177b92b5234877b1eee3c8d4`.

### Cobertura do perfil

A verificação de alterações por guardar consultava apenas
`preferences.json`. O Slint escreve em `display-units.json`.
Os controlos negativos detetaram cada um destes ficheiros e também
`preferences.json.bak`. A comparação rejeitou executáveis iguais.
O teste `test_transfer_requires_its_own_completed_observation` rejeita
a ausência e duplicação do resultado e alterações em ambos os pacotes.

Na versão histórica, o seletor de velocidade expôs o valor mas não
aplicou a seleção via UI Automation. A prova começa por isso com um
perfil sintético de versão 1. O programa histórico leu km/h e °F sem
alterar o ficheiro. O candidato abriu o mesmo perfil e guardou mph pela
interface. Confirmaram-se a mensagem de sucesso, o documento de versão 2
e a temperatura preservada. Depois de reabrir, a edição para km/h sem
guardar manteve o SHA-256 intacto. A versão histórica voltou a mostrar
mph e °F. O percurso passou também com a referência do lote 61.

A automação `slint_windows_choices.ps1` com `-IncludePreferenceMigration`
e `-IncludeVehicleExport` confirmou o restauro de seis unidades, a
renovação do consentimento, o cancelamento do seletor nativo e as duas
exportações com dados sintéticos. Passaram 431 testes de scripts na
PR #530, 510 na #531 e 551 na composição, em Linux.

### Arranque dos conteúdos extraídos

Executou-se `python -B scripts/ci/slint_windows_payload.py --samples 5 --compare-baseline`
com os mesmos pré-requisitos dos lotes anteriores. As medianas em ms
correspondem a cinco perfis por formato. Os quatro arranques de cada
prova de transferência são independentes destas medições.

| Formato | Janela | Definições | Janela ao reabrir | Definições ao reabrir |
| --- | ---: | ---: | ---: | ---: |
| MSI | 154,33 | 254,40 | 164,99 | 205,24 |
| NSIS | 168,70 | 272,88 | 161,62 | 198,79 |

SHA-256 dos pacotes temporários MSI e NSIS
`dfbe6fcbb9f65647c6571a4a6c7336355d93996d017953ff3518bf74712076dd`
e `a952e07902fccf8421f08415ebf637f3362d13cbef79c926e5e159ee05ac68f7`.

O Windows Sandbox exigiu reinício para concluir a ativação. Foi reposto
o estado inicial desativado sem reiniciar. Não se executaram instaladores
no anfitrião. Continuam pendentes instalação, atualização, recuperação e
remoção MSI, instalação e recusas NSIS e o ensaio Slint/Tauri em Windows
descartável. A CI completa, a revisão e a validação física continuam em
aberto. Não se retirou a interface anterior.
