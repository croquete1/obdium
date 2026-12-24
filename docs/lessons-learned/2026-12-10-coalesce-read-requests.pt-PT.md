# Agrupamento de pedidos de leitura idempotentes — 2026-12-10

[English](2026-12-10-coalesce-read-requests.md)

BUG-010 parcial, na sequência de #202 e #203. Após #202, cada pedido da interface originava uma tarefa independente no conjunto de threads bloqueantes, sem limite. Premir dez vezes «Ler DTC» colocava dez pesquisas em fila no adaptador, cada uma com três serviços e um segundo de estabilização. O mesmo acontecia com a atualização da prontidão, do estado da ligação e das portas série. Cada tarefa em fila mantinha ainda a pausa nas leituras periódicas.

A correção usa `blocking::Coalescer`, uma variável atómica com três estados (inativa → em execução → repetir). A função `listen_coalesced` regista-a para pedidos cujo conteúdo é irrelevante — `get-dtcs`, `get-readiness-tests`, `get-connection-status` e `get-serial-ports`. Há no máximo uma execução em curso e uma repetição pendente, tratada pela mesma thread. Se o processador entrar em pânico, o agrupador regressa ao estado inativo. Os pedidos cujo conteúdo é relevante (ligação, comando de terminal, definições, unidades e VIN) permanecem separados porque descartá-los ou combiná-los eliminaria dados introduzidos pelo utilizador.

Testes
- `repeated_requests_while_busy_run_at_most_once_more` — dez pedidos durante uma execução originam exatamente uma repetição sem threads adicionais. O resultado é RED quando a transição para repetição também inicia uma tarefa (4 execuções em vez de 2) e GREEN com a alteração.
- `coalescer_accepts_new_requests_after_finishing_and_after_panic`.
- Um teste estrutural da interface verifica se os quatro eventos de leitura usam `listen_coalesced`.

Questões em aberto
- Os pedidos da interface continuam a coordenar-se com as leituras em tempo real através de `PAUSE_OBD_COUNT` e uma espera de 50 ms.
- Apenas o conjunto de threads bloqueantes limita os pedidos não idempotentes.
- Sem testes de ponta a ponta da WebView nem testes de hardware.
