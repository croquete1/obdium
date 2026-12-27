# F22.08 — Medição parcial dos gráficos em direto

**Estado:** IN_PROGRESS · issue [#462](https://github.com/croquete1/obdium/issues/462) · sem validação física

## Sequência e percurso

As duas provas usam `scripts/benchmarks/fixtures/live-chart-parity.csv`: nove posições de uma ECU CAN 7E8, sete valores RPM observados, um zero válido e duas lacunas sem dados. Cada interface faz um ciclo de aquecimento e cinco ciclos medidos, totalizando 45 atualizações. Cada execução verifica os valores, as etiquetas de tempo e as lacunas apresentados; qualquer divergência invalida a série.

- **Chart.js:** servidor de loopback serve o frontend de produção. `trackGraph()` recebe eventos sintéticos por um stub local do IPC Tauri. O benchmark mede a chamada síncrona a `Chart.update()` e lê o canvas apenas duas vezes, antes e depois da trace, para verificar alteração de píxeis sem cronometrar a leitura.
- **Slint:** o modo `--chart-benchmark` executa `LiveHistory`, `observed_live_chart` e o modelo nativo usado pela UI. `Window::take_snapshot()` mede o desenho de toda a janela pelo renderer de software.

## Resultado local

Windows 11 Pro x86-64, build 26200, Rust 1.100.0, Intel Core Ultra 9 185H.

| Renderer e área | Medição | Mediana (ms) | p95 (ms) |
| --- | --- | ---: | ---: |
| Chart.js Canvas2D, navegador Chrome 159, canvas 326 × 163 px | `Chart.update()` | 2,4 (2,4–2,6) | 3,35 (3,1–3,6) |
| Slint software renderer, janela 1 440 × 810 px, escala 1,5 | Atualização do modelo e UI | 0,0516 (0,0502–0,0681) | 0,0825 (0,0782–0,0891) |
| Slint software renderer, janela 1 440 × 810 px, escala 1,5 | `take_snapshot()` | 14,2030 (14,1652–15,1699) | 15,9473 (15,9233–30,8574) |
| Slint software renderer, janela 1 440 × 810 px, escala 1,5 | Atualização mais snapshot | 14,2600 (14,2097–15,2298) | 16,0133 (15,9752–30,9033) |

Cada valor é a mediana das execuções repetidas; o intervalo entre parênteses mostra os mínimos e máximos das medianas ou dos p95 de cada execução. Houve quatro carregamentos de página no navegador e três lançamentos nativos Slint. Cada execução mediu 45 atualizações após um ciclo de aquecimento. O browser leu os píxeis apenas antes e depois da sequência, sem cronometrar as leituras. O Chrome pode emitir um aviso Canvas2D não fatal sobre essas leituras de diagnóstico; as opções do contexto de produção não foram alteradas. O navegador correu a 960 × 540 píxeis CSS e escala 1. O canvas tinha 326,896 × 163,458 píxeis CSS e 326 × 163 píxeis de desenho. O snapshot Slint cobriu toda a janela física. As duas áreas e as fronteiras medidas não coincidem. `take_snapshot()` não prova a apresentação pelo compositor. O percurso Tauri usa um stub e não corre num WebView2 empacotado. A sequência não ultrapassa nove posições, pelo que o limite de 60 posições por ECU do histórico Slint não foi exercitado.

As medições são evidência parcial de custo local. Não suportam uma comparação direta de desempenho, uma alegação geral nem conclusões sobre outros computadores. A capacidade e o tempo de apresentação visualmente equivalentes continuam em aberto.

## Repetição

Navegador, sem dependência de rede ou veículo:

```powershell
node scripts/benchmarks/serve-live-chart-browser.mjs
```

Abrir `http://127.0.0.1:4173/?benchmark=1` em Edge ou Chrome. O servidor só escuta em `127.0.0.1`; o stub local não envia comandos ao adaptador. O resultado aparece como uma linha `OBDIUM_CHART_BENCHMARK` na consola.

Slint, build de distribuição:

```powershell
cargo run --manifest-path experiments/slint-preview/Cargo.toml --release --locked -- --chart-benchmark
```

O modo termina depois de imprimir o resultado e confirmar que os píxeis da janela mudam com a sequência. Nem a prova do navegador nem a Slint usam um adaptador físico.

## Verificação local

- `cargo fmt --manifest-path experiments/slint-preview/Cargo.toml --all -- --check` — PASS.
- `cargo clippy --manifest-path experiments/slint-preview/Cargo.toml --all-targets --locked --features test-support -- -D warnings` — PASS.
- `cargo test --manifest-path experiments/slint-preview/Cargo.toml --locked --features test-support` — PASS, 204/204.
- `cargo run --manifest-path experiments/slint-preview/Cargo.toml --release --locked -- --chart-benchmark` — PASS em três lançamentos; 45 atualizações em cada série.
- `node --test frontend/tests/graph-samples.test.mjs` — PASS, 20/20.
- `node --check` nos quatro scripts JavaScript do benchmark, `python3 scripts/check_house_rules.py` e `git diff --check` — PASS.
- O harness browser passou três lançamentos e verificou os valores, etiquetas, lacunas e alteração dos píxeis. Método POST recusado (405) e tentativa de traversal recusada (404).
- `python3 -m unittest discover -s scripts/tests -p 'test_*.py' -v` — NÃO PASSOU: 415 testes, 178 falhas, 62 erros e 5 ignorados. Os testes Linux chamam WSL; a distribuição disponível respondeu `execvpe(/bin/bash) failed: No such file or directory`. Este ambiente não permite atribuir esses resultados ao patch Slint.

Não foi feita validação física. Nenhum adaptador foi ligado e nenhum comando ECU foi enviado.
