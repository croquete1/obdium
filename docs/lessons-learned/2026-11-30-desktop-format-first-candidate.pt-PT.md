# Avaliação da formatação como pré-requisito da matriz de CI da aplicação de computador (F01.03) — 2026-11-30

[English](2026-11-30-desktop-format-first-candidate.md)

Estado de proposta em [PR #77](https://github.com/croquete1/obdium/pull/77), com base na main ddc48a2, ainda sem integração. Ver [F01.03 issue #27](https://github.com/croquete1/obdium/issues/27) e [macOS incident #71](https://github.com/croquete1/obdium/issues/71).

## Causa e conceção

Na revisão de migração 873901b, a CI da aplicação de computador 46489885793 continuou a compilar após falhar o Rustfmt em Linux. Clippy, testes e compilação de distribuição consumiram 299 segundos de execução em Linux (79/55/165), 440 em Windows (120/91/229) e 144 em macOS (36/28/80), num total de 883 segundos de executor. Estes dados forneceram evidência de diagnóstico independente. Não medem custos evitáveis nem tempo total decorrido.

Transferir a verificação de formatação da aplicação e a recuperação da correção oficial para uma pequena tarefa Linux obrigatória antes da matriz. Manter a verificação prévia independente, permissões de leitura, versões fixadas das ferramentas e ações, tarefa independente da interface e os três comandos de compilação e teste existentes na matriz. Uma falha de formatação deve reprovar o fluxo e impedir o arranque da matriz dispendiosa. Exigir uma correção não vazia e aplicável antes do envio. O fluxo nativo continua a verificar a formatação exclusiva do Slint. As contrapartidas são a espera adicional de arranque e fila em revisões válidas e a perda de evidência inicial de compilação nas inválidas.

## Controlos no ambiente remoto

- Controlo positivo dd5a40db2db71a9a61ee65d1249da65c3b7ea9ce — [CI 46501916170](https://github.com/croquete1/obdium/actions/runs/46501916170), formatação 19 s, interface 8 s, Linux 282 s, Windows 577 s, macOS 401 s. Tudo passou. São durações individuais observadas, sem ensaio comparativo emparelhado.
- Controlo negativo isolado apenas com espaços em branco ea78d8cd8053fc0688a64e8e63a500d6c83cfc46 — [CI 46504685301](https://github.com/croquete1/obdium/actions/runs/46504685301). Rustfmt falhou como previsto. A recolha e o envio passaram após confirmar conteúdo não vazio e git apply --check. A matriz da aplicação não correu e a interface passou. A verificação prévia independente 46504685489 e a verificação do núcleo 46504685918 também rejeitaram o código malformatado. Sem repetição da matriz completa.
- Recuperação dos artefactos — foram transferidos o artefacto da aplicação 15418199882 e o da verificação prévia 15420455615. A inspeção detalhada e a comparação do código original com o reposto estão em [issue #27 evidence](https://github.com/croquete1/obdium/issues/27#issuecomment-7291361222).
- O engine.rs original foi reposto integralmente em a9a6f400135f813eb988dba2201002c2118b574a (blob 5ce539c097b0d6ee6a8160ddfa5f43dbf7f4a267). A diferença funcional final limita-se à CI. Os dados intencionais de teste foram retirados. Em [CI 46506409413](https://github.com/croquete1/obdium/actions/runs/46506409413) passaram formatação, Linux, Windows e interface. A tarefa macOS 142157954175 foi cancelada sem passos executados. Passaram a verificação prévia independente, House Rules e Main push evidence. Falta comprovar o sucesso final nas três plataformas.

## Prevenção reutilizável

Verificar a formatação antes de publicar alterações funcionais sempre que as ferramentas fixadas estejam disponíveis. Na sua ausência, manter o rascunho, obter a saída verificada do formatador oficial para a revisão exata que falhou e inspecionar as diferenças antes de repor e validar novamente. Testar casos positivos e negativos para cada novo pré-requisito da CI, incluindo tarefas independentes e artefactos de recuperação. Distinguir tarefas omitidas por conceção, cancelamentos de infraestrutura e falhas no código. Não repetir falhas esperadas, ocultar verificações obrigatórias ou alegar poupanças com base numa única comparação histórica. Registar SHA exato, execução, plataforma e resultado. O sucesso num SHA anterior não valida a revisão final.

## Aceitação pendente

Nova CI na revisão exata após esta alteração documental, auditoria da base atual, revisão pela regra 33 e validação macOS exigida. Sem poupança líquida medida, instalação em produção, serviços pagos, alteração de permissões ou operações em veículos. Para desfazer a alteração, abandonar a proposta ou reverter apenas a sua alteração. Manter a verificação prévia independente e os critérios das três plataformas.
