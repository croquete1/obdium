# Inspecionar uma leitura e comparar ECU no Slint

F07.03 · F08.01–02/05–06 · F22.06 · IN_PROGRESS

[#514](https://github.com/croquete1/obdium/issues/514) · [PR #529](https://github.com/croquete1/obdium/pull/529) · [2f7654b5](https://github.com/croquete1/obdium/commit/2f7654b592715e8bc95fa89397393cd90849cd34)

## Reproduzir com o exemplo local

1. Abrir o monitor sintético, pausar e escolher **010D por ECU** em **Vista dos gráficos**. Comparar os 41 e 39 km/h aos 42 s. Aos 12 s falta a segunda leitura. As duas curvas partilham a escala quando correspondem ao mesmo PID e à mesma unidade.
2. Nos painéis, escolher uma posição diretamente no gráfico ou com os botões do cursor. Ampliar uma série e voltar à grelha. A posição é uma amostra na ordem de leitura. A comparação temporal usa o instante da medição. Na reprodução, a inspeção mantém a imagem apresentada mesmo entre dois avanços do relógio.
3. Ampliar o histograma. Conferir os limites de cada intervalo, a contagem e a percentagem. As lacunas interrompem a linha e ficam fora das estatísticas. Uma leitura válida de zero permanece no gráfico.
4. Exportar só o gráfico atual e comparar com a exportação completa. Uma série isolada aproveita a altura do PNG. O filtro por ECU, a página e a seleção mantêm o âmbito pedido.

## Regressões observadas

- `comparison_keeps_equal_speeds_level_and_uses_only_visible_peers` detetou velocidades iguais a alturas diferentes. `chart_rulers_put_the_numeric_limits_on_the_actual_extrema` e `histogram_edges_do_not_collapse_to_identical_labels_for_close_readings` expuseram extremos desalinhados e sete limites com o mesmo texto. Os três testes passaram após a correção.
- `expanded_playback_panel_uses_the_same_recorded_slots_and_never_resumes_on_close` reproduziu a perda da seleção e um salto de 14 para 16 s. `the_expanded_panel_inspects_a_gap_and_a_real_zero_at_the_rendered_positions` usa o ponteiro no componente real. `expanded_panel_and_distribution_export_only_the_requested_ecu` verifica o âmbito exportado.
- Em Linux, a unidade de tempo do cabeçalho ficava sozinha numa linha. Valor, origem e intervalo passaram a distribuir o espaço por linha. A grelha suavizada podia esconder parte do traço no teste da captura. `test_connected_playback_requires_a_cursor_across_the_antialiased_grid` aceita a mistura exata da grelha e rejeita o mesmo exemplo com o cursor interrompido. Os limites de altura e a exigência de uma coluna contínua mantêm-se.

## Verificação local

Código `2f7654b592715e8bc95fa89397393cd90849cd34`, Rust 1.100.0. Comandos Cargo em `experiments/slint-preview`, restantes na raiz com o binário de cada plataforma.

- `cargo +1.100.0 fmt --all -- --check`
- `cargo clippy --locked --offline --all-targets -- -D warnings`
- `cargo clippy --locked --offline --all-targets --features test-support -- -D warnings`
- `cargo test --locked --offline --features test-support`
- `cargo build --locked --offline --release`
- `python -B -m unittest discover -s scripts/tests -p "test_slint*.py" -q`
- `python -B scripts/capture_slint_visual_evidence.py <binary> <empty-directory>`
- `python -B scripts/ci/slint_package.py`
- `git diff --check`

- Windows x64, 301 testes Rust, 159 testes dos scripts Slint, `--smoke-test`, UI Automation com `pwsh -NoProfile -File scripts/tests/slint_windows_choices.ps1 -Executable <binary>` e pacote portátil.
- Linux x64 isolado, 306 testes Rust, AT-SPI com `scripts/tests/slint_atspi_smoke.py`, X11, Wayland com Weston e instalação, atualização inválida, recuperação e remoção do DEB em diretório privado.
- Em cada sistema, 389 capturas validadas, incluindo 136 do monitor e 120 da reprodução. Os exemplos do PR usam dados sintéticos. As janelas variam de 960 × 540 a 1440 × 880. O aumento de escala cobre casos selecionados.

## Limites e reversão

Este trabalho prolonga [#528](https://github.com/croquete1/obdium/pull/528). A combinação temporária com [#500](https://github.com/croquete1/obdium/pull/500) é possível. A integração da cadeia com a atualização de dependências de [#518](https://github.com/croquete1/obdium/pull/518) ainda exige conciliar o ficheiro de bloqueio herdado de [#512](https://github.com/croquete1/obdium/pull/512).

Sem alteração de transporte, protocolo, ficheiros de utilizador ou autorização de leituras. A reversão dos dois commits funcionais repõe a apresentação anterior. Continuam pendentes a revisão independente, a CI, os instaladores Windows, a avaliação humana de acessibilidade e a validação em equipamento real.
