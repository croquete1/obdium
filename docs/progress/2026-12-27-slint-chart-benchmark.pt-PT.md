# F22.08 — Medição parcial dos gráficos em direto

**Estado:** IN_PROGRESS · issue [#462](https://github.com/croquete1/obdium/issues/462) · sem validação física

## Percursos e dados

As duas provas cronometradas usam `scripts/benchmarks/fixtures/live-chart-parity.csv`: nove posições de uma ECU CAN 7E8, sete observações RPM, um zero válido e duas lacunas sem dados. Cada interface faz um ciclo de aquecimento e cinco ciclos medidos, totalizando 45 atualizações. O navegador confirma os valores apresentados, as etiquetas de tempo e as lacunas. O Slint compara os valores, instantes e lacunas exatos do histórico e verifica a origem, unidade, contagens, extremos, comandos do gráfico e etiquetas do eixo no modelo da interface. O gráfico Slint não apresenta uma etiqueta de tempo por amostra.

Uma segunda sequência, `scripts/benchmarks/fixtures/live-chart-capacity.csv`, contém 61 observações RPM da mesma ECU, incluindo um zero válido. Fora da série cronometrada, o percurso legado e o Slint verificam os 61 valores e instantes de entrada e a janela final exata de 60 valores e etiquetas; o zero inicial é preservado como observação válida antes de sair da janela. O Slint confirma também que o snapshot nativo do gráfico cabe na janela visível. O percurso legado foi corrigido de um limite de nove para 60 amostras por gráfico, alinhando-o com a capacidade por série do histórico nativo.

- **Chart.js:** servidor local serve o frontend de produção. `trackGraph()` recebe eventos sintéticos por um stub do IPC Tauri. O ensaio captura e chama deterministicamente a função de intervalo de produção para cada evento, mede apenas `Chart.update()` e exclui o agendamento. Lê o canvas antes e depois das sequências cronometrada e de capacidade para confirmar ambas as alterações visíveis.
- **Slint:** `--chart-benchmark` executa `LiveHistory`, `observed_live_chart` e o modelo nativo de tendências usado pela interface. `Window::take_snapshot()` mede uma captura de toda a janela pelo mecanismo de desenho por software.

## Resultados locais

Windows 11 Pro x86-64, compilação 26200, Rust 1.100.0, Intel Core Ultra 9 185H. O Chrome 159 usou uma janela de 1 440 × 810 píxeis CSS e escala do dispositivo 1; o canvas tinha 518 × 260 píxeis de desenho. A janela Slint capturada tinha 1 440 × 810 píxeis físicos, à escala 1,5. A interface Slint desenha através de uma área e fronteira de renderização diferentes.

| Percurso | Medição | Mediana (ms) | p95 (ms) |
| --- | --- | ---: | ---: |
| Chart.js Canvas2D | Chamada síncrona a `Chart.update()` | 1,7 (1,5–1,9) | 2,5 (2,2–2,7) |
| Mecanismo de desenho por software Slint | Histórico e atualização do modelo da interface | 0,0429 (0,0389–0,0446) | 0,0732 (0,0656–0,0775) |
| Mecanismo de desenho por software Slint | Captura da janela inteira | 12,2963 (11,9289–13,3301) | 13,7796 (13,3235–14,6515) |
| Mecanismo de desenho por software Slint | Atualização mais captura da janela inteira | 12,3552 (11,9661–13,3606) | 13,8309 (13,3632–14,7130) |

Os valores das linhas Slint são medianas de seis lançamentos nativos. Os do navegador são medianas de quatro carregamentos de página com a versão determinística final do ensaio. Os intervalos entre parênteses mostram os mínimos e máximos das medianas ou dos p95 de cada lançamento. No Slint, os seis pares mediana/p95 foram: modelo 0,0417/0,0775, 0,0440/0,0772, 0,0442/0,0771, 0,0389/0,0656, 0,0446/0,0693 e 0,0409/0,0678 ms; captura 12,0433/13,6724, 11,9289/13,7946, 12,5492/13,7646, 13,3301/14,6515, 13,0476/14,2741 e 12,0370/13,3235 ms; atualização mais captura 12,1150/13,7439, 11,9661/13,8586, 12,5954/13,8031, 13,3606/14,7130, 13,1074/14,3074 e 12,0909/13,3632 ms. Os resultados do navegador por lançamento foram 1,9/2,7 ms, 1,6/2,2 ms, 1,8/2,4 ms e 1,5/2,6 ms (mediana/p95). Uma versão anterior do ensaio, que aguardava o temporizador real de 1 s, falhou intermitentemente no limite de 3 s da atualização 7. A versão final chama o mesmo callback de produção deterministicamente; passou quatro lançamentos, cada um com 61 entradas, 60 linhas retidas e alteração verificada no canvas. As atualizações Slint abrangeram `LiveHistory`, o cálculo do gráfico, a conversão para tendências nativas e o setter do modelo Slint. As verificações exatas das sequências ficaram fora do tempo medido.

`take_snapshot()` não mede apresentação pelo compositor. O navegador usa um stub Tauri e não corre num anfitrião empacotado com WebView2. As verificações de capacidade comprovam retenção exata e saída nativa visível, não latência de apresentação equivalente. Estes dados são evidência local parcial; não sustentam uma comparação direta nem uma alegação geral de desempenho.

## Identificadores de reprodução

- Base consultada antes do trabalho: `origin/main` `688323735a9eb2a2106954ec8da01d746273389a`.
- Revisão do código medida: `c5e300deaa8e3d5f8d9901cd5949abc250f73f5f`, sobre a série de benchmark `e4cf6231059e2a86e212c7c2a716674140ca7124`.
- Executável Slint de distribuição: SHA-256 `42e49df81c0dbb89068ae1437ec809dc230e176597fa7c6935e67ea851699bba`.
- Sequência de nove linhas: SHA-256 `4666769e089dbab59fe5cb5c88b46c485d658c756f224566b3d0a74b69ca45c8`.
- Sequência de capacidade com 61 linhas: SHA-256 `d5b2ffd8a84a0a7d82f31dcdd19578f4dbd2d2c1a2e2f0845b7ca6f8010cbc39`.
- `frontend/scripts/features.js`: SHA-256 `2bef3334b2e315cb832a11764010dfdcdfad3775ac7130a7c3798ed0a796e413`.
- `scripts/benchmarks/live-chart-browser.mjs`: SHA-256 `ebff36cdf75443e528c9816de9cdb2fdda08cbcfa5dc777285df2591772396ca`.

## Repetição

Iniciar o servidor local do navegador:

```powershell
node scripts/benchmarks/serve-live-chart-browser.mjs
```

Abrir `http://127.0.0.1:4173/?benchmark=1` no Edge ou Chrome. O servidor só escuta em `127.0.0.1`; o stub local não envia comandos ao adaptador.

Executar o ensaio Slint de distribuição:

```powershell
cargo run --manifest-path experiments/slint-preview/Cargo.toml --release --locked -- --chart-benchmark
```

## Verificação local

- `cargo fmt --manifest-path experiments/slint-preview/Cargo.toml --all -- --check` — PASS.
- `cargo clippy --manifest-path experiments/slint-preview/Cargo.toml --all-targets --locked --features test-support -- -D warnings` — PASS.
- `cargo test --manifest-path experiments/slint-preview/Cargo.toml --locked --features test-support` — PASS, 204/204.
- `node --test frontend/tests/graph-samples.test.mjs` — PASS, 21/21, incluindo regressão das 61 entradas para as 60 mais recentes.
- RED/GREEN: com `frontend/scripts/features.js` do commit base, a regressão falhou ao encontrar 9 linhas em vez das 10 esperadas na 10.ª observação; restaurado o código corrigido, o teste passou dentro da suite 21/21.
- `node --check` nos três scripts `.mjs` do benchmark, `tauri-stub.js` e `frontend/scripts/features.js`, `python3 scripts/check_house_rules.py` e `git diff --check` — PASS.
- A série Slint de distribuição passou em seis lançamentos; o ensaio do navegador passou em quatro carregamentos e as verificações de retenção passaram nos dois percursos.
- `python3 -m unittest discover -s scripts/tests -p 'test_*.py' -v` — NÃO PASSOU anteriormente: 415 testes, 178 falhas, 60 erros e 5 ignorados. Os testes Linux chamam WSL, cuja distribuição respondeu `execvpe(/bin/bash) failed: No such file or directory`; esse resultado não é prova de falha introduzida pelo patch nem uma suite aprovada.

Não foi feita validação física. Nenhum adaptador foi ligado e nenhum comando ECU foi enviado.
