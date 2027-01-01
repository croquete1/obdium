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
