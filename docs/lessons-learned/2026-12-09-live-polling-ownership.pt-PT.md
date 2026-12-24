# Tarefas de leitura em tempo real associadas à sessão ativa — 2026-12-09

[English](2026-12-09-live-polling-ownership.md)

BUG-010 / F03.03 parciais. `track_data` inicia sete tarefas de leitura periódica por ligação. A maioria só parava quando a própria sessão indicava «sem ligação» e apenas na primeira etapa de cada ciclo. `custom_pid_calls` nunca parava. Após cada desligação consultava a sessão inativa a cada segundo, mantendo o bloqueio desta e o dos PID personalizados. Cada nova ligação acrescentava outra tarefa idêntica. Todas usavam ainda `lock().unwrap()` e `update_card` extraía diretamente o resultado da emissão. Um bloqueio comprometido ou uma janela fechada provocava pânico no ambiente de execução assíncrono.

Uma única função auxiliar, `bridge::lock_if_current`, bloqueia a sessão durante uma etapa de leitura apenas se esta continuar ativa e for a titular atual. Usa a mesma ordem de bloqueio OBD → ativo do temporizador de vigilância e devolve `None` se o bloqueio estiver comprometido, evitando pânico. Cada etapa de leitura, `once_calls` e o ciclo de PID personalizados usam esta função e terminam a tarefa se as condições falharem. Os erros de emissão são ignorados sem forçar a extração do resultado.

Os testes unitários genéricos abrangem titulares atuais e ativos, desligados, substituídos, retirados e com bloqueio comprometido. A E/S série síncrona continua a ocupar threads do executor assíncrono. Faltam um agendador único e controlo da pressão dos pedidos (restante BUG-010). Um valor lido imediatamente antes da retirada da sessão ainda pode ser publicado uma vez.
