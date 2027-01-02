# F22.08 · Validação Linux de 1 de janeiro de 2027

**IN_PROGRESS** · [#26](https://github.com/croquete1/obdium/issues/26). A atualização e a recuperação passaram num ambiente Linux preparado, com dados sintéticos. O Tauri continua em produção.

## Versões e reprodução

| Input | Git SHA |
| --- | --- |
| [#531](https://github.com/croquete1/obdium/pull/531) | `4e993837a079d7996b7b16641997291c348345d6` |
| [#530](https://github.com/croquete1/obdium/pull/530) | `2daf1d53fa6355a457f5163d65ad430e54e251aa` |
| main | `104253ee4bf739e08e7485df14a1a5cc4af94b55` |
| [#490](https://github.com/croquete1/obdium/pull/490) | `829e35e682d95e7eda454119911fc4f3772421ff` |
| Git tree | `cf4d069c9e43ae3f2221ae6716f26294c67ae3b1` |
| [#396](https://github.com/croquete1/obdium/pull/396) | `57447fe3ad83543dc9c9b4b498ac9ce1ff7db7a3` |

| Release | SHA-256 |
| --- | --- |
| Slint | `bc80248b4002cd4b2f554458f5605b000e291f22156827a0a077ffb2195d5bb1` |
| #396 | `a30639280734d891cdd3ca41dcc97f8aa01083159e43811e1211627f90a27b22` |

Compor as primeiras quatro revisões pela ordem indicada, sem alterar as branches. Usar a árvore resultante e a #396 em `.baseline`, cada uma com o seu diretório de compilação. Em Ubuntu 24.04.5 x86-64, Rust 1.100.0, executar `cargo build --release --locked --offline` em cada `experiments/slint-preview`. Colocar os binários em `target/release` dentro de cada projeto Slint. A #490 fornece verificações adicionais do pacote. Os resultados aplicam-se à combinação.

## Resultados

- Executar `python3 -B scripts/ci/slint_package.py` na raiz e repetir com `--compare-baseline`. Ambos os ciclos passaram com dpkg privado sem privilégios. Verificaram instalação, rejeição de um pacote inválido, atualização, remoção, reinstalação da versão anterior e preservação do perfil e do ficheiro externo. O aviso de diretório não vazio é esperado. A recuperação exige reinstalação explícita.
- Em X11, `slint_atspi_smoke.py` passou nos sete ecrãs com teclado e reprodução simulada. `slint_import_dialogs.py` passou na importação, cópia, consentimento e restauro. Com `--vehicle`, confirmou a exportação JSON, o cancelamento e a reposição da escolha do VIN. O teste Weston falhou inicialmente por faltar a pasta de dados na cópia de teste. Com `data/` junto ao executável e o utilizador da imagem, `slint_wayland_smoke.py` passou.
- O inventário de licenças cobriu 557 dependências, com 443 no grafo Linux e 351 no Windows. `cargo audit --no-fetch` passou com a base local de 28 de dezembro de 2026. A revisão de redistribuição continua pendente.
- Passaram os testes dos contadores Windows. MSI, NSIS e medições Windows exigem o executor autorizado. Faltam ainda aceitação em máquinas limpas, dados reais, revisão independente e ensaios físicos aplicáveis. Os fluxos desativados mantiveram-se desativados.

## Desempenho local

Seguir o [procedimento isolado](../../scripts/benchmarks/README.pt-PT.md) com dois processadores virtuais e limite de 5 GiB. Alternar perfis vazios e preparados com vPIC. Os tempos contam desde o lançamento. CPU inicial em segundos e CPU em repouso em percentagem de um núcleo. A última coluna conta recuperações AT-SPI.

| Perfil | Janela (ms) | Definições (ms) | RSS (MiB) | CPU inicial (s) | Repouso (%) | AT-SPI |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| empty 1 | 59.67 | 165.93 | 54.63 | 0.1 | 0.4 | 0 |
| empty 2 | 59.69 | 165.77 | 54.45 | 0.11 | 0.2 | 0 |
| empty 3 | 58.94 | 164.33 | 54.94 | 0.11 | 0.4 | 0 |
| empty 4 | 59.41 | 167.76 | 55.04 | 0.11 | 0.2 | 0 |
| empty 5 | 59.2 | 172.56 | 54.65 | 0.11 | 0.2 | 0 |
| **empty p50** | 59.41 | 165.93 | 54.65 | 0.11 | 0.2 | 0 |
| prepared 1 | 58.87 | 162.07 | 54.27 | 0.1 | 0.4 | 0 |
| prepared 2 | 58.99 | 159.85 | 54.72 | 0.1 | 0.2 | 0 |
| prepared 3 | 59.83 | 161.74 | 55.13 | 0.11 | 0.2 | 0 |
| prepared 4 | 60.18 | 173.74 | 54.54 | 0.11 | 0.2 | 0 |
| prepared 5 | 66.47 | 205.14 | 55.54 | 0.13 | 0.2 | 0 |
| **prepared p50** | 59.83 | 162.07 | 54.72 | 0.11 | 0.2 | 0 |

Uma execução de `--chart-benchmark` a 960×540 confirmou 45 atualizações em cinco ciclos, nove imagens distintas e as últimas 60 de 61 leituras. Atualização e captura da janela tiveram mediana de 5,22 ms e p95 de 5,63 ms. O teste não mede a apresentação no monitor nem estabelece vantagem sobre o Tauri.
