# F22.08 · Gráficos em janelas nativas

IN_PROGRESS · [#462](https://github.com/croquete1/obdium/issues/462),
[#498](https://github.com/croquete1/obdium/issues/498) e
[#26](https://github.com/croquete1/obdium/issues/26).

## Correções e revisão técnica

Nos quatro gráficos Tauri a interpolação cúbica gerava extremos entre
leituras iguais. O Chart.js incluído devolveu a ordenada 18,6094 no
meio do patamar 20 da sequência 80, 20, 20, 80. Com segmentos retos
devolve 20. Os testes cobrem ambas as direções, zero e lacunas.
O traçado Slint em `chart_slots` já usa segmentos retos e reinicia
o caminho após uma lacuna.

O preto a 10% herdado do Chart.js sobre a superfície #151515 dava
cerca de 1,02:1. Os eixos e guias usam agora a borda forte partilhada
(4,53:1). A série e os pontos têm 3,69:1 contra as guias e, tal como os
rótulos, 16,71:1 contra o painel. São rácios nominais das cores, sem
descontar antialiasing. A revisão não certifica a acessibilidade de
todos os ecrãs.

## Método e alcance

Árvore de validação `dd736138fe0f96b7c702ea65832be65a773a8c82` antes
desta nota. Composição temporária da #531 em `88df23c6` com o candidato
da #530 sobre `37c85dea`, main `104253ee` e #490 `829e35e6`. Nenhuma
integração na main. Windows 11 Pro 10.0.26200 x64, Core Ultra 9 185H,
Rust 1.100.0, Python 3.14.4, MSVC 2022. Compilações release offline,
com dependências bloqueadas. Ver [reprodução](../../scripts/benchmarks/README.pt-PT.md#comparar-as-duas-janelas-nativas-em-windows-462).

O observador usa QPC imediatamente antes de libertar cada amostra e a
marca de tempo do Windows Graphics Capture para a primeira imagem da
última sequência contínua com a assinatura final. Observa o cartão de
tendência Slint e a tela Chart.js, com dimensões próprias dentro da mesma
janela útil. A área inclui texto. A comparação exige também os testes
internos do traçado e dos píxeis de cada aplicação. As assinaturas são
comparadas entre repetições da mesma aplicação. Entre aplicações
comparam-se os dados esperados, incluindo o zero e as duas lacunas da
ECU sintética 7E8. Num ensaio separado em cada arranque, 61 entradas
deixam 60 leituras, de 810 a 1400 RPM nos extremos da janela.

Cada escala alterna ST TS TS ST, S para Slint e T para Tauri. Cada
arranque aquece com nove atualizações e mede 5 × 9. O cartão Slint
cresceu de 296 para 340 píxeis no aquecimento a 100%. A geometria e
a imagem de referência são fixadas em conjunto na primeira passagem
medida e verificadas nas quatro seguintes. Na execução inicial,
a última imagem chegou 1,43 ms antes da marca de tempo, numa sequência
com intervalos de 16,7 ms. Após a recolha de 120 ms o observador aguarda
apenas a diferença até à marca, limitada a 1/60 s. Rejeita desvios
maiores, marcas ainda futuras, repetições, inversões e imagens
inalteradas. Não ajusta os tempos observados.

## Resultados locais

Duas séries de 16 arranques com os mesmos binários, sem compilações
simultâneas deste ensaio. 360 atualizações por linha. Mediana e p95 em
ms, com o p95 na posição 342 da série ordenada de 360 observações.
As duas últimas colunas são os intervalos de medianas e p95 do custo
interno dos oito arranques por linha.

| Janela | Aplicação | 1.ª mediana / p95 | 2.ª mediana / p95 | Total mediana / p95 | Medianas internas | p95 internos |
|---|---|---|---|---|---|---|
| 960×540 | Slint | 16,85 / 26,71 | 15,24 / 27,62 | 16,13 / 27,02 | 0,036–0,126 | 0,182–0,312 |
| 960×540 | Tauri | 12,96 / 28,84 | 11,28 / 31,00 | 11,89 / 30,02 | 1,1–1,2 | 1,2–2,1 |
| 1440×810 | Slint | 17,60 / 30,47 | 20,73 / 43,86 | 19,35 / 35,05 | 0,044–0,326 | 0,188–0,418 |
| 1440×810 | Tauri | 17,68 / 31,97 | 16,42 / 32,78 | 17,24 / 32,14 | 1,1–1,8 | 1,2–2,8 |

Na resolução menor, o Slint teve maior mediana e menor p95 nas duas
séries. Na maior, as onze observações Slint acima de 40 ms ocorreram
nos dois últimos arranques da segunda série. O pico de 103,44 ms na
atualização 29 foi mantido. A máquina era partilhada com outras tarefas.
A causa da variabilidade continua em aberto.

SHA-256 dos executáveis e da biblioteca de observação

- Slint `d3bc4b66a9f479d2d9a18af04e3c57f7d1cf41eb098cdb5314c230eaf12192dc`
- Tauri `a0016cd82e5ef3aff07867790d982c5dddc51b111343cdd580d9b1e1fd4ebd0d`
- Observador `3fcec8f765681be02f50587e6809b1c4acdccb6d5964f1330d29e16a832d766a`

O relógio inclui escalonamento, entrega e instrumentação. A captura
pode perder imagens intermédias. Estas medições não representam o
varrimento do painel, uma aquisição contínua ou o tempo de resposta de
uma ECU. Os custos internos têm âmbitos distintos. O Slint mede a
atualização do modelo e o Tauri a chamada síncrona ao Chart.js.
Não comparar diretamente esses dois custos ou usar esta série para
declarar uma regressão resolvida em todos os equipamentos.

## Validação e limites de integração

Falhas reproduzidas antes das correções e cobertas por
`node --test frontend/tests/legacy-content-policy.test.mjs` e
`python -B -m unittest scripts.tests.test_presented_frames`.
A invocação integral de `window_frames.py` nas árvores anteriores
detetou a geometria de aquecimento e a entrega antecipada. Uma série
com compilações concorrentes excedeu o prazo de arranque do WebView2
e foi descartada. O prazo mantém-se. Para as séries acima reutilizaram-se
os binários release instrumentados e a função `benchmark` num processo
isolado, após recompilar o Tauri com as cores finais. A invocação integral
desde uma árvore limpa ainda requer repetição com todas as correções.

Revisão técnica pelo próprio autor, sem aprovação independente. O
[executor Windows da #531](https://github.com/croquete1/obdium/runs/164886011057)
arrancou a aplicação mas encontrou zero janelas visíveis na sessão 0.
A validação de definições por UI Automation requer que o executor
externo inicie o trabalho numa sessão gráfica interativa da VM
descartável. Confirmar `[Environment]::UserInteractive`, sessão diferente
de zero e janela visível do processo lançado. Repetir
`python -B scripts/ci/slint_windows_install.py nsis` e a variante `msi`
com os mesmos critérios. Uma verificação de processo não substitui a
interação. O repositório não controla o serviço que inicia essa VM.

Sem alterações de transporte, persistência, permissões ou empacotamento.
A instrumentação só entra nas cópias de ensaio. A correção visual e o
ensaio podem ser revertidos separadamente. Manter Tauri operacional até
à aceitação de F22.09. Validação física no fim com operador autorizado.
