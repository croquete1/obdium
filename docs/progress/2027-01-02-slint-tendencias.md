# F22.08 · Atualização de tendências e validação Windows

**IN_PROGRESS** · [#26](https://github.com/croquete1/obdium/issues/26) ·
[#462](https://github.com/croquete1/obdium/issues/462) ·
[#498](https://github.com/croquete1/obdium/issues/498).

## Utilização

Em cada atualização do diagnóstico, a janela reconstruía o modelo de
tendências mesmo quando o histórico não mudava. O evento de substituição
apagava a seleção. A prova falhou ao voltar à posição zero após selecionar
a leitura 58 e atualizar a mesma sessão.

A versão nova conserva o modelo enquanto coincidirem PID, número e ordem
das ECU e unidades. Só notifica as linhas alteradas depois de atualizar o
conjunto. Compara os valores, instantes, unidades e lacunas de cada linha,
sem depender de texto arredondado. Retém uma cópia adicional da janela
limitada de amostras por série. A idade pode avançar sem perder a seleção.
Uma mudança no histórico limpa a seleção e a âncora para evitar associar a
posição anterior a outra leitura após a saída da primeira amostra.
A alteração de unidade e a desconexão continuam a substituir o modelo.

A 0,01 g/s, o resumo do gráfico mostrava 0,0. A apresentação de valores
fracionários de caudal e pressão passa a usar a precisão da tabela.
As regras de verificação da escala por ECU mantêm-se. As alterações não
enviam pedidos, não modificam dados gravados nem mudam a sessão.

## Comparação nativa

Windows 11 x64 10.0.26200, Core Ultra 9 185H, Rust 1.100.0 MSVC,
Python 3.14.4, Slint 1.19.1, compilações release offline com Cargo.lock.
A ordem de composição foi #531, #530 em `fc7e1234`, main em `104253ee` e
[PR #490](https://github.com/croquete1/obdium/pull/490) em `829e35e6`. A usa #531 em `88df23c6` e a árvore
`1515f05b7a06247dd3a11d368edb7270415642ae`. B usa a árvore
`62d50a057b4595d85f39df188c3dc0f491e2fcf0`. A composição final
com #531 em `35712d73` apenas corrige a preparação do teste Rust de
idades em relação a B. Os binários instrumentados são privados do ensaio.

Para repetir, seguir a [medição das janelas](https://github.com/croquete1/obdium/blob/fc7e1234/scripts/benchmarks/README.pt-PT.md#comparar-as-duas-janelas-nativas-em-windows-462).
Compilar as duas variantes com `frame_stage.build`, guardar os executáveis
Slint e usar o mesmo executável Tauri e a mesma DLL nas duas. Em quatro
execuções de `window_frames.benchmark`, alternar o executável passado a
`run` apenas nas quatro chamadas Slint de cada escala. Usar as ordens
ABBA, BAAB, BAAB e ABBA. Manter a ordem intercalada do Tauri, a validação
dos píxeis, do zero, das lacunas e da capacidade, as pastas isoladas e os
limites originais. Cada arranque mede cinco ciclos de nove atualizações
após o aquecimento. Sem compilações do projeto em simultâneo.

64 arranques e 2 880 atualizações. Tempos observados em ms desde a
libertação da leitura até ao fotograma estável da janela. Mediana das
amostras e p95 na posição 342 de 360 ou 684 de 720, em ordem crescente.

| Dimensão | Versão | N | Mediana | p95 | Máximo |
|---|---|---:|---:|---:|---:|
| 960×540 | Slint A | 360 | 15,866 | 29,146 | 34,311 |
| 960×540 | Slint B | 360 | 15,966 | 27,354 | 36,681 |
| 960×540 | Tauri | 720 | 13,736 | 31,030 | 38,649 |
| 1440×810 | Slint A | 360 | 17,644 | 30,434 | 38,165 |
| 1440×810 | Slint B | 360 | 16,101 | 29,767 | 38,075 |
| 1440×810 | Tauri | 720 | 18,453 | 32,854 | 42,633 |

O p95 desceu nas duas escalas. A 960×540, a mediana subiu 0,10 ms
face a A e ficou 2,23 ms acima do Tauri. A 1440×810, a mediana de B
ficou 1,54 ms abaixo de A, embora o primeiro par de séries tenha dado
17,50 ms em B e 16,95 em A. Nenhuma amostra Slint excedeu 40 ms,
incluindo em A. Isto não explica o pico anterior de 103,44 ms.

A notificação das linhas passou a ocorrer dentro da atualização. A
mediana das medianas desse custo interno subiu de 0,047 para 0,149 ms
a 100% e de 0,048 para 0,119 ms a 150%. A chamada Chart.js tem um âmbito
diferente. A verificação interna Slint usa uma captura que também invalida
a cache de desenho parcial. A captura externa observa a janela composta,
sem medir a resposta do painel físico. Evitar extrapolar estes resultados
para aquisição contínua, outro computador ou um veículo.

SHA-256 dos ficheiros usados na comparação

- A `50682ea707b4043eab6fcbf613dd6bfef1b5981a5ce398a02531ac08781357ab`
- B `a4238bce70e53d9cb023e699032c19ffaf6be31701da1de7587108b6c041ad13`
- Tauri `ef58ecab5cc44c9859054c06505eb22cc8100a4fb6099abfa413ab8dd3669b01`
- Observador `6b60fcf54927f7f1278fef407613e483517575c3011eecf249afb6659bee4991`

## Windows e verificação funcional

A #531 isolada usou a árvore `8a4706d92ef25ef9af7b42ddc2b2eaf5ec996fa6`
para a compilação de produção. Só difere de `35712d73` no teste Rust
de idades. Executável SHA-256
`80a96dd7b57acb8b7909bdbc2f1dd36dee5faf4e5f1951102f5c13e30de3b473`.
Repetir com as [ferramentas de empacotamento](2027-01-01-slint-windows.md#pacotes-msi-e-nsis-e-histórico-de-pid)
e `python -B scripts/ci/slint_windows_payload.py --samples 3`.
WiX 3.14.1 e NSIS 3.13 com os hashes documentados e 7-Zip 26.01.
Medianas em ms de três arranques e três reinícios por pacote extraído.

| Pacote | Janela | Definições | Reinício | Definições após reinício |
|---|---:|---:|---:|---:|
| MSI | 245,91 | 307,01 | 226,71 | 253,74 |
| NSIS | 255,63 | 322,64 | 247,52 | 275,67 |

Passaram a verificação de conteúdo, perfis, arranque e persistência.
Passou `pwsh -NoProfile -File scripts/tests/slint_windows_choices.ps1 -Executable <exe>`.
Esta alternativa local não instala os pacotes, não verifica a transação
de reversão nem substitui o executor Windows da #531 em sessão 0.

Em `experiments/slint-preview`, passaram `cargo fmt --all -- --check`,
`cargo clippy --release --locked --offline --all-targets --features test-support -- -D warnings`
e `cargo test --release --locked --offline --features test-support` (430).
Os testes `live_updates_keep_cards_and_expire_only_changed_inspection_data`
e `trend_labels_preserve_air_flow_hundredths_and_low_configured_values`
falharam antes das correções. A simulação final volta a verificar capacidades
antes da leitura e entrega a resposta até ao instante de receção.

Revisão técnica própria. A aceitação continua dependente da CI completa,
da revisão independente e da paridade. Reverter separadamente os commits
de precisão e atualização se necessário. Manter o Tauri e reservar a
validação física para o fim com operador autorizado.
