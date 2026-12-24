# Verificação da ascendência real dos ramos encadeados antes de iniciar trabalho dependente — 2026-11-30

[English](2026-11-30-stacked-base-preflight.md)

F01.03 / problema de integração #29. A revisão original 439f458 do PR #78 não continha a revisão corrigida 5e65f1e de #76, embora a validação do PR pudesse passar sobre uma integração sintética. O PR #80 herdou essa árvore e o teste da janela Linux falhou em WorkerProbe(1). As sincronizações d5eb7d9 e 3b1fc8f, sem envio forçado, repuseram os conteúdos exatos da interface de origem sem alterar as diferenças funcionais de cada PR. Ambos os testes Linux passaram depois (142203946932 e 142204024477). O resultado valida a cadeia reposta, sem excluir todos os defeitos de temporização da interface.

Antes de criar um ramo a partir de um PR dependente, sincronizar a revisão real com a base prevista. Obter os SHA imutáveis atuais da base e do ramo, usar uma cópia completa e executar o comando seguinte.

    bash scripts/check-stacked-base.sh <base SHA> <head SHA>

O código 0 indica que a base é antepassada da revisão ou igual a esta. O código 1 indica uma cadeia desatualizada ou divergente. O código 2 indica dados inválidos, objetos ausentes ou que não são commits, histórico incompleto ou erro de verificação. Parar em ambos os casos de resultado diferente de zero. Voltar a consultar as revisões remotas antes de publicar e comparar os caminhos exatos e os conteúdos. Esta verificação de leitura não atualiza nem bloqueia referências remotas e não comprova correção semântica ou aceitação por revisão e CI. Não força atualizações nem integra alterações.

Regressão local com bash -n nos dois scripts e depois bash scripts/tests/test-stacked-base.sh em Git 2.47.3. Passaram nove casos com repositórios sintéticos. Sem novas dependências de execução ou alterações aos critérios e fluxos de CI. Após revisão, ponderar uma verificação inicial exclusiva para ramos encadeados, incluindo a obtenção do fork e o significado das verificações obrigatórias. Evitar penalizar PRs comuns apenas por estarem atrás da main durante o desenvolvimento.

## Reforço posterior

Reproduziram-se os nove casos originais localmente com Git 2.47.3 e os conteúdos exatos publicados. Acrescentaram-se integração sintética com revisão real desatualizada, integração genuinamente sincronizada e preservação de alterações locais, referências de substituição, enxertos antigos e rejeição fora do repositório. RED — com git replace --graft, o verificador original aceitou incorretamente uma revisão divergente (código 0 em vez de 1). GREEN — após desativar objetos de substituição e rejeitar enxertos antigos não vazios, passaram localmente ambas as verificações bash -n e os 15 casos de códigos de saída, incluindo preservação do HEAD e das alterações locais. Estes repositórios Git sintéticos isolados não comprovam a segurança de ambientes ou referências arbitrários não fidedignos. Continuar a obter as revisões reais imutáveis do PR e da base sem recorrer ao SHA de uma integração sintética. Sem alterações aos fluxos ou proteções.

## Proposta de integração da regressão na CI

Nova execução local dos conteúdos publicados do script e testes (7cf61505bd1e14f2cf91d9590d8e29b26167707c / 43cd7aeef9b9ee6e02bb38e3e94827876fe8a662). Passaram ambas as verificações bash -n e 15/15 casos. Uma medição local registou 0,198 s, sem medir a CI remota. Acrescentar apenas um passo de regressão à tarefa Linux existente das House Rules, sem novo executor nem alterações à profundidade do histórico, permissões do token, acionamento, nome da tarefa, prazo ou verificações obrigatórias. O YAML proposto foi analisado localmente e o comando exato acrescentado foi executado com sucesso. Este passo exercita a função auxiliar em repositórios sintéticos completos, sem impor uma verificação da ascendência real do PR. Manter a verificação manual antes de criar ramos e confirmar os SHA remotos atuais. Validação remota e revisão independente pendentes. Sem alegação de integração na main.
