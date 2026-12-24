# F23.02/04/06/08 — Perfis OEM com evidência gravada no Slint

[English](2026-12-04-slint-oem-profiles.md)

Estado IN_PROGRESS (parcial). Issue #161. Sobre #160, incorpora #152, #153, #163, #164 e #166 em `backend/core`.

| Nível | Estado |
| --- | --- |
| Implementação | Registo único para definições OBDb, ODX e PDX com seleção por VIN, endereço de resposta da ECU e versão de software (DID F189) |
| Integração | Na página «Gravações offline» do Slint, o utilizador escolhe uma pasta com `registry.json` e os ficheiros de definições |
| Validação simulada | Gravações sintéticas, 16 valores de respostas de ECU gravadas por colaboradores da OBDb (Ford, Volkswagen, Chevrolet) e um arquivo PDX de terceiros. Fontes e licenças dos dados de teste em `backend/core/tests/fixtures/README.md` |
| Validação física | Nenhuma. BLOCKED por #28 |

- O avaliador não dispõe de transporte. Não envia pedidos OEM ao veículo nem permite leituras em tempo real através destes perfis.
- Sem VIN ou com VIN contraditórios, nenhum perfil é selecionado. Só um perfil que declare explicitamente `"*"` (todas as versões) admite a ausência da versão de software. Versões contraditórias implicam sempre evidência incompleta.
- Só se extrai o ano do modelo do VIN para VIN norte-americanos.
- Não se distribuem definições OEM. O registo incluído referencia 327 modelos OBDb de 33 marcas (todos os repositórios OBDb cujo modelo tem padrões vPIC), incluindo ECU CAN de 29 bits (Honda, Acura), 21 modelos elétricos ou híbridos e 32 com regras de VIN europeus. O gerador remove padrões sobrepostos entre perfis nos mesmos anos. O utilizador fornece os ficheiros.
- Os padrões de VIN provêm da vPIC da NHTSA. Os VIN norte-americanos indicam diretamente o ano do modelo. Para VW, Audi e Porsche, cada regra europeia declara o código do modelo nas posições 7-8 e o ano na posição 10. O intervalo de anos do perfil resolve o ciclo de 30 anos. Outros VIN europeus ainda não selecionam perfis.
- A OBDb não restringe versões de software, pelo que essas entradas declaram todas as versões. A seleção não comprova compatibilidade.
- Faltam o endereçamento estendido (BMW), comandos de 29 bits com prioridade ou equipamento de teste não predefinidos e marcas sem padrões vPIC (Renault, Dacia, Peugeot, Citroën).
- Só são legíveis respostas gravadas com cabeçalhos CAN e espaços. O endereçamento estendido não é suportado.

## Revisão de robustez — 2026-12-19

- **Analisador ODX/PDX** — Reutilizou-se o analisador reforçado do #166. Os booleanos XML de ordem dos bytes admitem `true`, `false`, `1` e `0`. Rejeitam-se antes da descompressão valores malformados, campos ou espaços de nomes XML ambíguos e intervalos PDX sobrepostos.
- **Pasta de perfis** — Normaliza a raiz escolhida, limita entradas de diretório, ficheiros e bytes, rejeita ligações simbólicas e abre ficheiros regulares sem seguir ligações Unix ou pontos de reanálise Windows. A abertura não bloqueante em Unix impede que a substituição por FIFO bloqueie a importação.
- **Evidência de software** — Um perfil explícito `"*"` permite versão ausente. Rejeitam-se versões contraditórias da mesma ECU antes da correspondência genérica. Perfis específicos continuam a exigir uma versão exata.
- **Apresentação** — A tabela offline termina o percurso no limite de linhas e constrói apenas as que cabem. A última disponível indica a truncagem.
- **Validação local** — `cargo test --manifest-path backend/Cargo.toml --locked` passou (562 núcleo, 12 aplicação), a pré-visualização registou 89 testes aprovados, Clippy com `-D warnings` e Rustfmt passaram no núcleo e na pré-visualização e passaram House Rules e 94 testes Python.
- **Limite da plataforma** — O Windows local não permite criar ligações simbólicas (erro Win32 1314). O cenário terminou antecipadamente embora o executor indicasse sucesso. A CI Linux tem de executar as asserções reais. O Windows valida os restantes casos.
- **Aceitação** — Mantém-se IN_PROGRESS e em rascunho sobre #160. Faltam revisão independente e integração das bases. Validação física bloqueada por #28. Sem novos transportes ou escritas no veículo.

## Seguimento da regressão na CI — 2026-12-19

- A verificação do núcleo falhou em Linux e Windows em `real_pdx_archive_is_read_without_approximating_its_services`. O arquivo ODX 2.2 válido repete `UNIT-REF` em `UNIT-REFS` e `CODED-VALUE` em `CODED-VALUES`. A proteção contra duplicados tratava ambos os membros de listas como campos únicos.
- A proteção considera agora o elemento pai e exclui apenas esses dois pares. Continuam a rejeitar-se campos únicos duplicados noutros locais. O teste de integração existente com PDX real cobre a regressão.
- Após a correção passaram localmente os testes do núcleo (562 unitários, 2 sem interface, 4 de integração OEM), 89 testes da pré-visualização Slint, Clippy do núcleo e da pré-visualização com `-D warnings`, Rustfmt e `git diff --check`. O manifesto do núcleo deixou de listar as dependências diretas inutilizadas `time` e `once_cell`. O ficheiro de bloqueio remove-as e aos pacotes transitivos inutilizados.
- A CI anterior em `c893959` continua com falha na verificação do núcleo em Linux e Windows. É necessária nova CI no commit corrigido. O Windows local continua sem poder criar ligações simbólicas, pelo que a asserção real depende da CI Linux.
- **Aceitação** — IN_PROGRESS e em rascunho sobre #160. Faltam integração das bases e validação física bloqueada por #28. Sem alterações ao transporte ou escritas no veículo.
