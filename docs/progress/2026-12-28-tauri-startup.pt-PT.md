# Arranque do Tauri e descoberta passiva de portas série

[English](2026-12-28-tauri-startup.en.md) · [Guia da aplicação](../desktop.pt-PT.md) · [Roadmap](../ROADMAP.md)

F03.03, F03.08 e F06.01 continuam em curso. A [PR #504](https://github.com/croquete1/obdium/pull/504), sobre a [#502](https://github.com/croquete1/obdium/pull/502), cobre partes de [BUG-014](https://github.com/croquete1/obdium/issues/21) e [BUG-009](https://github.com/croquete1/obdium/issues/503).

## O que mudou

O arranque podia perder os pedidos de portas e de estado antes de instalar os ouvintes. A espera fixa também podia iniciar outra ligação. Em `f532783e`, o backend confirma a página depois de instalar os ouvintes. A interface pode repetir apenas o anúncio da página. Um prazo de cinco segundos limita o arranque automático a uma tentativa numa página livre.

A consulta antiga tentava abrir cada porta a seis velocidades e reinicializava o adaptador. Em `2d22b94d`, a consulta usa o inventário passivo partilhado com o Slint. Se demorar três segundos, a interface termina a espera e permite uma atualização manual. A aplicação distingue ausência de portas, falha e excesso de resultados. Só uma ligação solicitada ou uma preferência explícita de arranque pode iniciar a abertura de uma porta. O modo de demonstração mantém-se disponível quando a enumeração falha.

## Migração de código

O único consumidor interno de `OBD::get_open_serial_ports()` era o ouvinte de portas do Tauri. A função foi retirada porque o sistema operativo não fornece a velocidade do adaptador. Para adaptar um consumidor externo da API Rust, segue estes passos.

1. Obtém `SerialPortInventory::discover()?` no módulo `adapter_discovery`. Mostra os nomes de `names()` sem alterar maiúsculas, espaços ou identificadores.
2. Pede a velocidade configurada entre as opções de `SERIAL_BAUD_RATES`. Valida a velocidade com `NonZeroU32` e o protocolo com `ProtocolSelection::try_from`.
3. Antes de abrir a porta, obtém um novo inventário e chama `select` com o nome exato, a velocidade e o protocolo. Recusa a ligação se a consulta falhar ou a porta tiver desaparecido. O Tauri recusa também inventários com mais de 256 portas ou algum nome acima de 512 bytes.

Não há alterações ao formato das preferências nem às gravações. A ligação automática preserva o protocolo selecionado. Registos antigos sem protocolo usam seleção automática. O nome da porta pode ser reutilizado por outro dispositivo.

## Evidência e limites

- Em Windows com Rust 1.100.0 passaram a formatação, Clippy com avisos tratados como erros e a compilação otimizada nos três pacotes. O core passou 1 081 testes e 16 de integração. O Tauri passou os mesmos 1 081 e 86 da aplicação. O Slint passou 216 com `test-support`. Passaram os 246 testes de interface.
- O Edge com eventos Tauri simulados reproduziu a perda dos dois pedidos e a ligação prematura. Depois da correção, 100 carregamentos produziram 100 listas e 100 consultas de estado. As 50 sessões existentes foram preservadas. Só as 50 páginas livres pediram ligação. Sem velocidade, o teclado levou o foco ao seletor. Após selecionar 38 400, Enter enviou um pedido.
- A combinação temporária com [#497](https://github.com/croquete1/obdium/pull/497) em `3f00cc14` passou 247 testes de interface, 1 212 de Rust e dois ensaios adicionais de reprodução sintética. A [PR #500](https://github.com/croquete1/obdium/pull/500) exige conciliar três ficheiros CSS herdados da base de #504.
- Sem ligação física. Permanecem pendentes a matriz integral Windows/Linux, revisão, integração, diagnóstico de permissões e testes com hardware autorizado.
