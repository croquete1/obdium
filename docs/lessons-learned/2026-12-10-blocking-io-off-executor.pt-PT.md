# Transferência do trabalho bloqueante da sessão para fora do executor assíncrono — 2026-12-10

[English](2026-12-10-blocking-io-off-executor.md)

BUG-010 parcial. O Tauri executa `emit` da interface como comando assíncrono, pelo que os processadores Rust de `window.listen` correm em threads assíncronas. Dez processadores (ligar, desligar, pesquisar DTC, prontidão, terminal, definições, preferências de unidades, estado da ligação, portas série e descodificação do VIN) faziam E/S série, obtinham o bloqueio da sessão, consultavam SQLite ou chamavam `thread::sleep` diretamente nesse contexto. Os sete ciclos de leitura em tempo real, o monitor de desligação e o pedido de detalhes do veículo eram tarefas `async_runtime::spawn` que faziam o mesmo entre pontos `.await`. Enquanto qualquer tarefa aguardava o adaptador, a thread não conseguia entregar outros eventos, mensagens IPC ou temporizadores. A espera pelo bloqueio da sessão também conta, pois cada leitura mantém o bloqueio durante todo o pedido ao adaptador.

A correção introduziu o módulo `backend/src/blocking.rs`. A função `listen_blocking` copia os dados e executa o processador no conjunto de threads para operações bloqueantes (`dispatch_blocking`). Os ciclos prolongados usam threads identificadas do sistema operativo (`spawn_polling_thread`) com um `Ticker` monotónico. O `Ticker` ignora intervalos perdidos para evitar sobrecarregar um adaptador lento com pedidos em atraso. A consulta dos detalhes do veículo deixou de provocar pânico perante um bloqueio comprometido ou uma janela fechada e termina sempre a pausa nas leituras.

Testes
- `blocking_request_does_not_stall_single_thread_executor` — RED com execução direta (o temporizador de vigilância dispara após 5 s) e GREEN com a alteração.
- Testes puros de prazos para `Ticker`.
- Testes estruturais da interface verificam que os processadores de sessão usam `listen_blocking` e que nenhum ciclo de leitura é uma tarefa assíncrona. RED no código anterior e GREEN agora.

Questões em aberto
- Os pedidos são agora encaminhados de forma independente. Dois eventos rápidos do mesmo tipo podem terminar por ordem diferente da de envio. Isto já era possível entre threads assíncronas.
- Falta um agendador único por sessão com fila limitada para controlar a pressão dos pedidos. Mantém-se a coordenação por `PAUSE_OBD_COUNT` e espera.
- Sem testes de ponta a ponta da WebView nem testes de hardware.
