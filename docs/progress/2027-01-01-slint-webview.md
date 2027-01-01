# F22.08 · Tauri nativo, estabilidade e gráficos

IN_PROGRESS · [#26](https://github.com/croquete1/obdium/issues/26) ·
[#462](https://github.com/croquete1/obdium/issues/462) ·
[#498](https://github.com/croquete1/obdium/issues/498).

## Gráficos em Windows x64

A referência junta #530 em `d0072e54`, #531 em `a26881d9`, a base
`104253ee` e #490 em `829e35e6`. A árvore Git é
`1b374f24dd90b0626f076a8bf760e9e98b3f30bb`. O candidato usou a árvore
`4f857f4d8eec86917146a2c74df837874649fbb2`, antes deste relatório.
Rust 1.100.0, Slint 1.19.1, compilação de distribuição. SHA-256 dos executáveis
Windows, pela mesma ordem, `8da408bb49eb59939864fc05b4eb77ee01acb196e39e749830cff72d9ee8e4d7`
e `5b4c4377f2b72b123c5c68c10436341763b81950f1b891c659bfc9aac64c4451`.

O eixo calcula a distância mínima entre etiquetas uma vez por gráfico.
Nas zonas estreitas evita medir referências que não cabem. O leitor
de ecrã conserva a referência completa. As cores das faixas incorporam
diretamente a transparência e os marcadores permanecem opacos.

Usou-se `--chart-benchmark` em 96 lançamentos sem compilações concorrentes
desta tarefa. Para cada escala, três blocos ABBA e três BAAB, depois a
ordem inversa. A é a referência e B é o candidato. Cada lançamento verificou
45 atualizações, nove máscaras e retenção de 60 em 61 posições.
Medianas dos 24 valores por versão e dimensão, em ms, para atualização
e captura da janela inteira por software.

| Píxeis | Mediana A | Mediana B | p95 A | p95 B |
| --- | ---: | ---: | ---: | ---: |
| 960 × 540 | 4,408 | 4,417 | 4,682 | 4,717 |
| 1440 × 810 | 8,772 | 8,798 | 9,147 | 9,161 |

A diferença observada de 0,247 ms a 960 × 540 no
[lote anterior](2027-01-01-slint-paridade.md) não se repetiu com esta
referência. A diferença atual foi +0,009 ms. Em sete dos doze blocos
a média de B foi inferior à de A. Os resultados variam por lançamento
e não demonstram uma aceleração geral.

## Entrega nativa

A [prova WebView2](../../scripts/benchmarks/README.pt-PT.md#gráfico-nativo-em-webview2)
corre com `python -B scripts/benchmarks/native_chart.py` em Windows.
O exemplo Tauri emite os eventos Rust para o listener de produção,
verifica as leituras e etiquetas e inspeciona os píxeis em cada atualização.
Não inclui o controlador de veículo. O perfil é temporário e a janela
de teste tem um mínimo próprio. Não se alteram as políticas do WebView.
SHA-256 do exemplo `bc840239c225f43c29edd6bbad3da7314c5fb3b5c4fe8b90e0d5d769300ee39c`.

WebView2 159, quatro arranques por escala, 115 eventos por arranque,
incluindo aquecimento e retenção. Medianas por grupo, em ms.

| Escala | Chart.update | p95 | Até duas chamadas de animação | p95 |
| --- | ---: | ---: | ---: | ---: |
| 100% | 1,30 | 2,00 | 5,65 | 6,20 |
| 150% | 1,25 | 1,85 | 5,80 | 8,70 |

A injeção é sintética e o ensaio controla a cadência. A janela tem
960 × 540 píxeis lógicos. A segunda medição inclui a atualização e
duas chamadas de animação. Nenhum destes tempos confirma apresentação
pelo compositor. O ensaio WebView2 e a captura Slint têm fronteiras
diferentes. Falta a medição de latência visível equivalente.

## Falhas intermitentes

- A consulta inicial pode reler o catálogo inteiro. O ensaio mantém
  cinco segundos sem progresso. Só renova o prazo ao detetar leitura
  de pelo menos 1 MiB pelo processo da janela em estado de verificação.
  Há um limite total de 90 segundos. Seis sequências de teste cobrem
  sucesso rápido e lento, ausência de estado, bloqueio, contador inválido
  e limite total. Não repete a consulta. O contador é do processo inteiro.
- Uma captura mostrava a página Live com o foco no botão de abertura
  do monitor. Impedir o ciclo de eventos quebrou as escalas 125%, 150% e
  200%. Essa variante foi descartada. O cenário estático de sessão ignora
  a ação Voltar durante a captura e rejeita a imagem se o monitor fechar.
  O teste `session_evidence_ignores_back_only_during_synthetic_capture`
  verifica a diferença face à navegação normal. Não se conhece a origem
  do evento inicial.

Na composição final passaram as 1 425 capturas de Windows numa execução
e `slint_windows_choices.ps1 -IncludePreferenceMigration -IncludeVehicleExport`
com instalação privada, consulta em 1,47 s, cancelamento, exportação,
consentimento, restauro e reinício. No Linux passaram 524 testes Rust
com `cargo test --release --locked --offline --features test-support`,
X11, Wayland e AT-SPI nos sete ecrãs. No backend Windows passaram
1 167 testes e Clippy. As suites de scripts passaram com 446 testes na
PR #530, 511 na #531 e 555 na composição antes do relatório.

A revisão técnica local cobriu a entrega ordenada, ausência de interpolação
nas falhas, limites de espera, leitura de ficheiros e isolamento dos casos
sintéticos. A auditoria dos três ficheiros de dependências em ambas as
branches passou com cargo-audit 0.23.0 e RustSec
`34fdd88ab2b0b18f5b04ff9b38e8c6100351d9ee`. Os testes de instalação MSI
e NSIS anteriores não certificam estas revisões. A aprovação independente,
a CI integral e a aceitação de F22.09 são verificações separadas.
Manter o Tauri e a validação física para a última fase com operador.
