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
