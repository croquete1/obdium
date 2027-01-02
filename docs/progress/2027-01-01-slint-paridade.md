# F22.08 · Paridade dos gráficos e revisão de preferências

Estado IN_PROGRESS em [#26](https://github.com/croquete1/obdium/issues/26).
Trabalho de [#530](https://github.com/croquete1/obdium/pull/530) e
[#531](https://github.com/croquete1/obdium/pull/531) sobre os pontos
de partida `ee297339` e `b910988f`. A composição local inclui
`main` em `104253ee` e a compatibilidade de dados em `829e35e6`.
Os testes combinados não certificam cada PR isolada.

## Leitura e contraste

Na interface anterior, a linha não desenhava leituras isoladas porque
os pontos tinham raio zero. O ensaio aceitava até um gráfico totalmente
transparente. Agora o raio adapta-se ao espaço entre leituras e o ensaio
verifica o estado de cada lacuna, coordenadas e píxeis de cada leitura.
Com opacidade zero falha. Sem marcadores falhou na primeira leitura.

No Slint, a posição continua ordinal. Os rótulos usam o instante observado
na janela, o tempo do ficheiro ou o número da entrada, conforme a fonte.
Uma lacuna aparece com ×, sem inventar tempo ou valor. A legenda acessível
conserva a unidade e a referência quando falta espaço para mostrar ambas.
O modelo usa a janela validada e formata os pontos pedidos pelo eixo.

Para [#498](https://github.com/croquete1/obdium/issues/498), as linhas
da escala têm uma cor própria. Com a seleção A, a faixa interquartil e
uma lacuna sobrepostas, o contraste calculado subiu de 2,31 para 3,38
no tema escuro e de 2,42 para 3,40 no claro. O teste cobre 16 combinações
e exige pelo menos 3:1. A moldura é verificada pela cor do componente.

## Medição local

No Edge 159 em Windows x64, quatro carregamentos por escala (100% e 150%)
com 960 × 540 píxeis lógicos. Cada execução de
`node scripts/benchmarks/serve-live-chart-browser.mjs` com `?benchmark=1`
confirmou as mesmas nove imagens por amostragem em cinco ciclos,
45 atualizações e as últimas 60 de 61 posições. As medianas das medianas
e dos p95 de `Chart.update()` foram 0,90 e 1,70 ms a 100% e 0,95 e 1,80 ms
a 150%. A leitura de píxeis fica fora do intervalo. IPC simulado.

No Windows x64, Rust 1.100.0, Slint software, executar
`obdium-slint-preview.exe --chart-benchmark` em release com
`SLINT_SCALE_FACTOR` 1 e 1.5. Em cada escala, alternar referência A e
candidato B em três blocos ABBA e três BAAB. Repetir na ordem inversa.
Sem compilações desta tarefa em paralelo. Cada um dos 96 lançamentos
validou 45 atualizações, nove máscaras distintas e a janela de capacidade.
Medianas dos 24 valores por versão e dimensão, em ms, para atualização
mais captura da janela inteira com `take_snapshot()`.

| Píxeis | Mediana A | Mediana B | p95 A | p95 B |
| --- | ---: | ---: | ---: | ---: |
| 960 × 540 | 4,888 | 5,135 | 6,043 | 6,140 |
| 1440 × 810 | 9,291 | 9,208 | 10,333 | 10,105 |

A 1440 × 810 descartou-se uma variante com uma propriedade extra de
largura (9,995 contra 8,640 ms). A função pura calcula a diferença quando
consultada. Não se demonstrou uma causa única para a variação do desenho.
As duas séries finais deram 9,372 e 9,143 ms na referência e 9,310 e
9,115 ms no candidato. A 960 × 540 subsiste um custo adicional. Não se
comparam diretamente estes tempos com os do navegador.

Árvores Git de referência e candidata antes da documentação final,
`5bbfa2db16d928e08cea9f4a9aa93b60e7e5ddec` e
`d39e7549ace0d7f62f360c8f6e9035e9b5042639`. SHA-256 dos executáveis Windows
`ca083269bcb1ff846f837ef307cae6edcbdfa98a33768c1642a25ce6e3863aef`
e `24fd7512de02ce32420c97ce6bb58a6bb9e2126b2915eb641f31ca860c7e4db7`.
Linux x64 final
`1b822350c6264c949539c641103940cd6806d39205ebdf51e5c02525279e6762`.

## Revisão e limites

Na revisão de preferências a 960 × 540, o Linux reproduziu 28 px de
excesso horizontal em português. Os contadores de conflitos e unidades
agora podem ocupar mais de uma linha. O teste
`migration_review_keeps_the_six_rows_and_decision_buttons_visible_in_a_compact_window`
mede a largura explicitamente e verifica as seis linhas, os avisos, o
consentimento e as decisões em inglês e português na importação e restauro.

No Windows, o ensaio adicional de exportação falhou uma vez ao procurar
o aviso de catálogo parcial no disco USB. Numa execução instrumentada
observou-se a verificação em curso e a resposta aos 1,74 s. No executável
final passou o ensaio original com o prazo intacto, incluindo instalação
privada, consulta, cancelamento, exportação, consentimento e reinício.
A causa da primeira falha permanece por determinar.

No diretório `experiments/slint-preview`, passaram
`cargo fmt --all -- --check`,
`cargo test --release --locked --offline --features test-support`
(518 em Windows, 523 em Linux) e
`cargo clippy --release --locked --offline --all-targets --features test-support -- -D warnings`.
Em Linux passaram a fronteira de dependências nativas, X11, Wayland e
AT-SPI nos sete ecrãs. Em Windows, `slint_windows_choices.ps1` com
`-IncludePreferenceMigration -IncludeVehicleExport`. Das 1 425 capturas,
uma execução paralela a 1440 × 880 mostrou o monitor fechado em
`monitor-session-lanes`. O validador rejeitou a imagem. Passaram os 350
cenários do grupo em série e os 1 075 dos restantes grupos. Não ficou
esclarecida a causa do fecho.

Na raiz, `node --test frontend/tests/*.test.mjs` em #530 (170 testes),
`python3 scripts/check_house_rules.py` e
`python3 -m unittest discover -s scripts/tests -p 'test_*.py'` em Linux
(431 em #530, 511 em #531 e 552 na composição).

A revisão técnica local cobriu a origem temporal, zeros, lacunas, limites
da janela, acessibilidade, consentimento e preservação dos dados. Nenhuma
alteração ao transporte, operações de veículo, persistência ou permissões.
É possível reverter os commits de apresentação mantendo os perfis.

A [validação anterior dos instaladores](2027-01-01-slint-windows.md)
pertence a outra revisão. Faltam CI integral das PRs, revisão independente,
a comparação com Tauri nativo e latência visível equivalente para
[#462](https://github.com/croquete1/obdium/issues/462). Manter a interface
anterior até à aceitação de F22.09. Validação física no fim, com operador.
