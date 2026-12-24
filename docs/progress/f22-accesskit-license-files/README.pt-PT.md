# Material de licenciamento do AccessKit

[English](README.md)

Os arquivos do registo de `accesskit_unix 0.24.1` e
`accesskit_atspi_common 0.21.1` omitem os ficheiros de licença da raiz, embora os
manifestos Cargo normalizados declarem `MIT OR Apache-2.0`. Ambos os arquivos identificam
o mesmo commit de origem em `.cargo_vcs_info.json`.

`AccessKit/accesskit` no commit `f3026222559c7f5f46d8f25cb7404de68eb149f0`

Os ficheiros abaixo foram copiados sem alterações da raiz do repositório nesse commit.
Os identificadores de blob Git foram conferidos com a árvore do GitHub nesse commit.
A ferramenta `prepare_f22_migration.py` verifica os valores SHA-256 antes de incluir os ficheiros num pacote em preparação.

| Ficheiro | Aplica-se a | Blob Git | SHA-256 |
| --- | --- | --- | --- |
| `LICENSE-APACHE` | Ambos os pacotes | `1b5ec8b78e237b5c3b3d812a7c0a6589d0f7161d` | `62c7a1e35f56406896d7aa7ca52d0cc0d272ac022b5d2796e7d6905db8a3636a` |
| `LICENSE-MIT` | Ambos os pacotes | `31aa79387f27e730e33d871925e152e35e428031` | `23f18e03dc49df91622fe2a76176497404e46ced8a715d9d2b67a7446571cca3` |
| `LICENSE.chromium` | `accesskit_atspi_common` | `a32e00ce6be3620adca152e53734f7de8fda38cf` | `845022e0c1db1abb41a6ba4cd3c4b674ec290f3359d9d3c78ae558d4c0ed9308` |

O código comum AT-SPI remete explicitamente para `LICENSE.chromium` no caso do código de acessibilidade
derivado do Chromium. O ficheiro acompanha esse pacote para preservar o aviso BSD
juntamente com os termos MIT/Apache do pacote.
