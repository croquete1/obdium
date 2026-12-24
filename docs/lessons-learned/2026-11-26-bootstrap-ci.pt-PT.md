# 2026-11-26 — Configuração inicial da CI, formatação e valores provisórios de diagnóstico

[English](2026-11-26-bootstrap-ci.md)

## Evidência

- [Baseline CI run 45793443189](https://github.com/croquete1/obdium/actions/runs/45793443189), tarefa Linux 139817978883 — 14 blocos de diferenças do rustfmt oficial em cmd.rs e obd.rs. Clippy rejeitou 19 avisos do compilador. Observou-se Rust 1.100.0.
- [Dependency CI run 45793531502](https://github.com/croquete1/obdium/actions/runs/45793531502), tarefa Windows 139818263441 — falhas idênticas por avisos. cargo test e a compilação de distribuição passaram, mas o registo mostra **zero testes**. O sucesso de uma bateria vazia não comprova comportamento correto.
- [Dependency preview 45792986407](https://github.com/croquete1/obdium/actions/runs/45792986407) terminou com sucesso, incluindo resolução, verificação Linux e comando de testes. A pré-visualização usou o código anterior à correção.

## Causas e correções

- O código existente não tinha sido formatado com o formatador configurado. Aplicaram-se diretamente os 14 blocos da saída oficial sem adivinhar a formatação.
- As API do modo 06 eram interfaces públicas provisórias com todo!(), importações e parâmetros inutilizados e um campo MID privado sem método de acesso. Devolver erros explícitos Mode06Unavailable evita pânico ou falso sucesso. Não se alega suporte efetivo do modo 06. Os parâmetros deliberadamente ignorados até à implementação conservam o significado. Os tipos públicos de retorno passam a Result. Os consumidores no repositório têm de compilar na CI e os externos devem tratar erros. Removeu-se também a importação std::default inutilizada detetada pela mesma verificação inicial.
- Acrescentaram-se dois testes unitários efetivos. Um verifica os dezasseis pontos de entrada indisponíveis do modo 06 e outro confirma limites inclusivos e identidade MID. À data do registo, os testes estavam escritos mas ainda sem sucesso confirmado.
- Fixar a versão das ferramentas Rust observada na CI. Em caso de falha, disponibilizar artefactos com diferenças do formatador oficial sem alterar o código submetido nem ocultar a falha.
- Para desbloquear a CI estrita inicial, incluir uma correção limitada da base no PR de infraestrutura #3 como exceção explícita de arranque, em commits separados. Separar no futuro as correções funcionais das alterações de CI.

## Prevenção

Executar cargo fmt antes dos commits e rever a saída do formatador em todos os ficheiros. Rejeitar percursos de sucesso inalcançáveis ou provisórios e estruturas de API inutilizadas em produção. Examinar quantos testes correram efetivamente e acrescentar testes úteis de comportamento real. Verificar os mesmos erros na base e na proposta de dependências antes de atribuir falhas a pacotes atualizados. Não enfraquecer -D warnings, contornar testes ou considerar uma repetição bem-sucedida como prova. Rever o HEAD final, a revisão independente e a matriz completa antes da integração. F05 modo 06 continua aberto, sem validação de hardware nem alegação de compatibilidade com fabricantes.

## Seguimento — segunda execução de CI

[Run 45795237255](https://github.com/croquete1/obdium/actions/runs/45795237255), revisão exata 3c4cc19b97e3eede4b8186cd4ca5dd141142b633. A sintaxe da interface passou, tal como os passos de teste em Windows/macOS. Falharam o rustfmt Linux e os três passos Clippy. À data da inspeção, as tarefas Rust completas ainda estavam ativas e a consulta de registos devolvia BlobNotFound. O artefacto 15105241732 continha uma correção oficial de um bloco para o vetor de cinco elementos do teste. Aplicou-se o bloco exato. A causa da falha de Clippy continua desconhecida. Evitar presumir que todos os avisos foram resolvidos. Durante a preparação inicial, manter as execuções de CI ativas e publicar registos de falhas de Clippy por plataforma com pipefail para disponibilizar diagnósticos antes de terminarem compilações demoradas. Limitar artefactos rustfmt às falhas reais de formatação. Nenhum critério dispensado. A nova revisão precisa de validação.

## Próxima tarefa de segurança do diagnóstico em fila

BUG-004 / F04.04 — confirmou-se novamente que frontend/scripts/features.js:15–33 anuncia indevidamente a limpeza dos DTC antes da confirmação, limpa a interface e atualiza prematuramente. backend/src/bridge/events.rs:365–371 ignora o Result da operação. backend/src/pid/diagnostics.rs:256–268 verifica apenas igualdade formatada com 44. Preservar a evidência de diagnóstico anterior, exigir confirmação explícita e avisos, propagar resultados tipados verificado/falhado/parcial/incerto ligados à sessão atual, reconciliar apenas com atualização de leitura e nunca repetir automaticamente escritas incertas. Acrescentar regressões determinísticas em simulador e validação física autorizada quando aplicável. Ainda sem implementação. O GitHub rejeitou a criação do problema (410, Issues desativado no fork). Manter o trabalho pendente no plano até o proprietário ativar Issues.

## Terceira execução — aviso revelado após resolver os anteriores

[CI 45797534369](https://github.com/croquete1/obdium/actions/runs/45797534369), HEAD exato 636d422073a39965d6ea3f9714d8e4705395be59. Rustfmt Linux passou. Linux e Windows executaram com sucesso dois testes unitários e concluíram compilações de distribuição e verificações do ficheiro de bloqueio. A sintaxe da interface passou. Ambos falharam em Clippy estrito apenas por for_kv_map em stats.rs:562. A tarefa macOS foi cancelada e ficou por repetir. Os avisos anteriores do compilador ocultavam esta ocorrência. O ciclo usa apenas valores de PID, pelo que deve percorrer pids.values() em vez de pares chave-valor. Preservam-se iteração, bloqueios e pedidos de diagnóstico, sem alegação de melhoria mensurável de desempenho. Sem supressão de avisos. A pré-visualização de dependências 45797534533 passou. Continua a exigir-se CI no novo HEAD. A alteração equivalente do iterador mantém o comportamento. As regressões gerais de agendamento e concorrência de PID personalizados continuam em F03.08.
