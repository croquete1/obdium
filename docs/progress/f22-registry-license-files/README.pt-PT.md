# F22 — Recuperação de licenças do registo — 2026-12-06

[English](README.md)

Estado REVIEW, evidência parcial sem aprovação de lançamento. HEAD de origem `bf754b27c6c364fb3fba6a2a421f136322ec947f`. Fluxo nativo [47658363521](https://github.com/croquete1/obdium/actions/runs/47658363521), tarefas Linux 146110082292 e Windows 146110082312 aprovadas, com 22 testes de inventário por plataforma. Passaram os sete fluxos. Resolveram-se 553/553 pacotes bloqueados com licença declarada. A pesquisa de licenças na raiz sinalizou 64. Nos 62 pacotes do registo, o SHA-256 efetivo dos arquivos em cache coincidiu com Cargo.lock em ambas as plataformas. Há 59 indicações VCS de árvore limpa, uma de árvore alterada ou desconhecida (skia-bindings) e duas sem informação VCS (pacotes de suporte GNU winapi). Os dois pacotes locais usam LICENSE GPLv3 da raiz do repositório. Ver em [provenance.json](provenance.json) as 64 linhas assinaladas, extraídas dos resultados coincidentes das duas tarefas (as funções no grafo podem variar por alvo). Não se copiou aqui nenhum arquivo original do registo.

## Onze pacotes externos prioritários

Estes pacotes apareceram nos registos anteriores de Compiling/Checking com sucesso (execução 47656258956). Analisámos a árvore pública de origem e o Cargo.toml de cada commit VCS exato, independentemente do ramo predefinido atual. Nome, versão e licença declarada de cada pacote coincidem com o inventário do registo. Um arquivo verificado com indicação VCS de árvore limpa e manifesto de origem correspondente fornece evidência de proveniência, sem comprovar que todos os ficheiros coincidem exatamente com a origem ou que todos os avisos estão presentes.

| Pacote | Repositório de origem e commit exato | Caminho do manifesto e blob Git | Licença declarada |
| --- | --- | --- | --- |
| accesskit 0.25.2 | [AccessKit/accesskit](https://github.com/AccessKit/accesskit/tree/f3026222559c7f5f46d8f25cb7404de68eb149f0) | accesskit/Cargo.toml `d8f39ef635650d2b563c8d6397b08b776618950a` | MIT OR Apache-2.0 (espaço de trabalho) |
| accesskit_consumer 0.39.2 | Mesmo commit AccessKit | accesskit_consumer/Cargo.toml `faeb46c097ec69b0fe8b2a0c12fe48b7ab6a112c` | MIT OR Apache-2.0 (espaço de trabalho) |
| accesskit_windows 0.35.2 | Mesmo commit AccessKit | adapters/windows/Cargo.toml `1d6e8a036a1213e715669a92435b75c517faaed3` | MIT OR Apache-2.0 (espaço de trabalho) |
| accesskit_winit 0.34.2 | Mesmo commit AccessKit | adapters/winit/Cargo.toml `0a8f296ebfd620f24088be1ba0ad6c8ddd643f09` | Apache-2.0 |
| clipboard-win 5.4.3 | [DoumanAsh/clipboard-win](https://github.com/DoumanAsh/clipboard-win/tree/ed27008ae5d1f10cfbb266de039f0fb35fd05a56) | Cargo.toml `3963175b9ce365b689f87ee60e0f447685f82780` | BSL-1.0 |
| lyon_algorithms 1.0.22 | [nical/lyon](https://github.com/nical/lyon/tree/db98d26a1a90076a7a894262dcb51117eef643c8) | crates/algorithms/Cargo.toml `e13af128224dab62716a1c1f183e093e37c0e5d3` | MIT OR Apache-2.0 |
| lyon_geom 1.0.20 | Mesmo commit lyon | crates/geom/Cargo.toml `e5e573351044a5223fd0d992c6b032ff3e2c41c1` | MIT OR Apache-2.0 |
| lyon_extra 1.1.0 | [nical/lyon](https://github.com/nical/lyon/tree/56219c95c658d4f39de7b190d98e57d5773ba241) | crates/extra/Cargo.toml `9069e3f14d2e0ea657d7be201d42fee46787dac1` | MIT OR Apache-2.0 |
| lyon_path 1.0.19 | Mesmo segundo commit lyon | crates/path/Cargo.toml `3668b11c6e64affcb0186f798774259f79b80279` | MIT OR Apache-2.0 |
| rspolib 0.1.2 | [mondeja/rspolib](https://github.com/mondeja/rspolib/tree/8170d99ebad29d894712ccb3dc6d0be2198d3055) | rust/Cargo.toml `cbd71a82b65a1cb5a792567bbb68bb78328029a6` | MIT |
| taffy 0.15.1 | [DioxusLabs/taffy](https://github.com/DioxusLabs/taffy/tree/0064bd54cbe38bf1d8bcd6ec6ab0704d45fb048a) | Cargo.toml `b39182794fd3d4203254faf67277269a4f500618` | MIT |

## Materiais de licença originais

Confirmaram-se as identidades dos blobs Git com as árvores completas de origem nos commits acima e com as cópias criadas para este registo. Preservar textos e avisos originais de direitos de autor, sem reclassificar ou substituir estes ficheiros. Os ficheiros de licença da raiz do AccessKit já existem em [the prior record](../f22-accesskit-license-files/README.md). Não os duplicar. Os dois commits Lyon têm blobs de licença idênticos. O ficheiro Apache do Lyon contém um aviso de direitos de autor e licença que remete para Apache-2.0, sem o texto integral da licença. Preservar o aviso e a licença integral aplicável em qualquer distribuição. Existe o aviso Chromium do AccessKit. Determinar a aplicabilidade efetiva por ficheiro.

| Ficheiro | Blob Git exato de origem |
| --- | --- |
| [AccessKit LICENSE-APACHE](../f22-accesskit-license-files/LICENSE-APACHE) | `1b5ec8b78e237b5c3b3d812a7c0a6589d0f7161d` |
| [AccessKit LICENSE-MIT](../f22-accesskit-license-files/LICENSE-MIT) | `31aa79387f27e730e33d871925e152e35e428031` |
| [AccessKit LICENSE.chromium](../f22-accesskit-license-files/LICENSE.chromium) | `a32e00ce6be3620adca152e53734f7de8fda38cf` |
| [clipboard-win LICENSE](clipboard-win/LICENSE) | `36b7cd93cdfbac762f5be4c6ce276df2ea6305c2` |
| [lyon LICENSE-APACHE](lyon/LICENSE-APACHE) | `47f4fd0e8982271e9b7662380fae36a1ac007cf1` |
| [lyon LICENSE-MIT](lyon/LICENSE-MIT) | `e6d4b179949c58d7a4143d661ccdfecabcebcf54` |
| [rspolib LICENSE](rspolib/LICENSE) | `4d8bcb91a6e404cfb3b421744c6edf5e934bfe3c` |
| [taffy LICENSE](taffy/LICENSE) | `f6b3d8f95569d0dfca076b6b24901b2a4a89aca8` |

## Aceitação pendente

- Rever os 51 pacotes restantes assinalados no registo (48 indicações VCS de árvore limpa e três em falta ou com alterações). A ausência dos registos de compilação não comprova exclusão. No primeiro seguimento, as árvores de origem de profiling, skia-safe e spirv apresentam possíveis ficheiros de licença. Os pedidos de árvore de drm-fourcc e os dois de gl-rs não devolveram árvores utilizáveis. Não os marcar como verificados sem rever o manifesto e o conteúdo.
- Determinar exatamente o que é compilado e empacotado para cada pacote distribuído e recurso incorporado. Preservar as obrigações de direitos de autor, licenças e avisos e o código correspondente. Manter as opções de licença originais sem presumir ou adquirir licenças comerciais. A compatibilidade prevista na secção 13 da GPL/AGPL não dispensa os termos AGPL. Verificar, conforme aplicável, obrigações MPL por ficheiro, avisos de tipos de letra e Chromium, recursos CC-BY-ND do compilador Slint, SQLite e dados OEM. Uma expressão no manifesto não substitui a revisão das licenças de todos os ficheiros.
- Estes ficheiros servem apenas de evidência de auditoria. Não constituem um conjunto completo de avisos de distribuição ou parecer jurídico. Sem alterações ao código Rust, bloqueio de dependências, código incorporado, fluxos, instalador ou operações no veículo. F22.08 continua REVIEW/IN_PROGRESS e F22.09 bloqueada. Instalação e atualização, recuperação, arranque sem rede, Wayland e acessibilidade, desempenho, aceitação física e revisão humana continuam a exigir validações obrigatórias próprias. Sem publicação ou transição.
