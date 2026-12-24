# Um único agendador de leituras em tempo real por sessão — 2026-12-10

[English](2026-12-10-single-live-poll-scheduler.md)

BUG-010 parcial, na sequência de #202. Cada ligação iniciava sete grupos de leitura em sete threads que disputavam o bloqueio da sessão. Com um adaptador lento, os pedidos acumulavam-se e seguiam depois em sequência imediata, sobrecarregando o adaptador precisamente quando já tinha dificuldades. Um pedido da interface também tinha de aguardar pelos grupos que obtivessem primeiro o bloqueio. O grupo de PID personalizados mantinha a lista de PID monitorizados bloqueada durante as consultas ao adaptador. Adicionar ou remover um PID personalizado exigia esperar pela E/S série.

A correção introduz `backend/src/poll_schedule.rs`. Cada grupo passa a ser uma `PollJob` periódica ou de execução única. Um `PollSchedule` executa as tarefas numa única thread `obd-live-poll` por sessão, uma de cada vez, por ordem de prazo e, em caso de empate, de registo. Os períodos perdidos são ignorados segundo a mesma regra de `Ticker`. Durante a pausa não se envia nada. As tarefas periódicas são reagendadas e as de execução única voltam a ser tentadas após 250 ms. Quando uma tarefa deteta que a sessão foi retirada ou desligada, termina todo o agendamento. O grupo de PID personalizados copia a lista antes de consultar o adaptador. Se o bloqueio da lista estiver comprometido, apenas se omitem os PID personalizados.

Cinco testes determinísticos do agendador usam um relógio simulado sem esperas reais.
- Ordem de prazos sem sobreposição de etapas.
- Uma etapa lenta gera um único pedido de recuperação. O teste dá RED ao reagendar com `due + period` e GREEN com a regra que ignora períodos perdidos.
- Uma tarefa de execução única corre exatamente uma vez.
- A paragem termina todos os grupos.
- A pausa impede envios e mantém a tarefa de execução única.

Um teste estrutural da interface verifica a existência de uma única thread de leitura por sessão. O resultado é RED na versão anterior de `stats.rs`.

Questões em aberto
- Os pedidos da interface (DTC, prontidão e terminal) continuam a coordenar-se com as leituras através de `PAUSE_OBD_COUNT` e uma espera de 50 ms. Falta uma fila partilhada com capacidade limitada.
- Sem testes de ponta a ponta da WebView nem medição das frequências reais de leitura com hardware.
