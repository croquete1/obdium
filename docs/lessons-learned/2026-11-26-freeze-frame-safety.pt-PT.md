# Segurança na apresentação dos dados de freeze frame — 2026-11-26

[English](2026-11-26-freeze-frame-safety.md)

F04 / BUG-016, mitigação parcial. A interface de definições emitia use-freeze-frame mas a ponte escutava use-freeze-fram (faltava o e final). A interface apresentava por iniciativa própria uma faixa que indicava leituras históricas ativas sem confirmação do backend. Corrigir apenas a gralha seria inseguro. A biblioteca anterior redireciona globalmente pedidos tipados do modo 01 para o modo 02 sem índice explícito de captura e sem registar a origem histórica ou em tempo real. Desativar a caixa de seleção nativa com explicação acessível, retirar a faixa prematura, o envio da definição e o percurso anterior de configuração no backend. Preservar pesquisa, exportação e ligação normais. Quatro regressões estáticas Node. A alteração desativa deliberadamente uma função enganadora da interface sem implementar diagnóstico de freeze frame. Mantêm-se query_freeze_frame da biblioteca de baixo nível e os percursos arbitrários do terminal. A restrição a leitura ainda não é integral. Faltam identidade explícita do pedido, trama e ECU, apresentação histórica, resultados negativos e testes físicos. Sem novos comandos ao veículo. Na integração anterior 2961474, a CI 45875595379 passou as quatro tarefas com 65 testes Rust e 29 Node. Passaram House Rules 45875595389 e pré-visualização de dependências 45875595364. Sem revisão independente de #1. Nova CI pendente. Fazer coincidir os nomes de eventos é necessário mas insuficiente. Nunca inferir o estado de diagnóstico de uma caixa de seleção ou de um envio bem-sucedido. Exigir resultado verificado e proveniência dos dados.

## Proposta isolada de integração — 2026-11-29

Extraiu-se apenas esta mitigação do PR histórico #8 em `0eb25c1` para a main `50020deaf`. Preservaram-se as correções atuais de ligação, gráficos e limpeza de DTC. Reutilizaram-se as quatro regressões estáticas originais e acrescentou-se um passo separado de CI. O agente verificou asserções equivalentes no código de base e da proposta. As três primeiras eram falsas antes e verdadeiras depois. O controlo de ligação, pesquisa e exportação normais foi verdadeiro em ambas. Esta comparação não equivale à execução da bateria Node ou do Rustfmt oficial. Faltam CI no HEAD exato, revisão final e validação física da captura. Sem alterações à API de baixo nível ou terminal e sem acesso a veículos.

Seguimento da CI — na tarefa da interface 141403303497 da execução 46281126492, quatro testes de desligação existentes falharam na mesma asserção de limite dos dados de teste. A extração de código terminava na função freezeFrameDisclaimer entretanto removida. Nenhum dos quatro chegou a exercitar a desligação. Mover o limite final para a função sobrevivente imediatamente seguinte clearObdView, preservando todas as asserções de comportamento e nomes dos testes. Voltar a verificar toda a bateria da interface, além das novas proteções de segurança. Procurar referências a símbolos removidos nos dados de teste, incluindo delimitadores de extração de código sem relação aparente. Uma falha estrutural dos testes distingue-se de uma regressão em execução. Nova CI na revisão exata pendente.

## Quadro 00 com perfil CAN verificado, 26 de dezembro de 2026

O trabalho do [BUG-016 e F04.03](https://github.com/croquete1/obdium/issues/436)
prossegue após a [remoção do redirecionamento implícito](https://github.com/croquete1/obdium/pull/197).
O núcleo representa uma sequência explícita de observações históricas.
A sondagem do modo 01 identifica o perfil CAN e as origens. O mapa próprio
do modo 02 indica os parâmetros que cada ECU declara para o quadro 00.

O âmbito segue o
[AUTOSAR DCM R24-11, secções 7.4.3.4.1–3](https://www.autosar.org/fileadmin/standards/R24-11/CP/AUTOSAR_CP_SWS_DiagnosticCommunicationManager.pdf#page=229)
e a [estrutura dos pedidos e das respostas](https://x-engineer.org/obd-diagnostic-service-mode-02-request-powertrain-freeze-frame-data/).
O exemplo usa outro índice. O OBDium mantém o índice 00 em todos os passos.

1. Consultar o mapa com `02 00 00`. Avançar apenas após uma observação
   completa e validada. A falta de resposta, a recusa ou uma resposta
   pendente interrompem a sequência. Conservar os bytes observados por ECU.
2. Consultar `02 02 00` apenas para as origens que indicam suporte do PID 02.
   A indicação explícita `00 00` significa que não foi indicado um código
   guardado. Distinguir o silêncio de uma ECU do `NO DATA` do adaptador.
3. Consultar, no máximo, uma medição escolhida, apenas para as origens com
   suporte declarado e um código. As seis escalas fixas são as usadas pelo
   descodificador de gravações. Não inferir escalas de MAP ou MAF. A ECU
   pode substituir o quadro entre pedidos. Apresentar as observações separadas.

Num teste inicial, os espaços junto à mensagem de estado permitiam ultrapassar
o limite de tamanho do ISO-TP. Verificar os 64 KiB antes de reconhecer o estado.
Executar `cargo test --locked --manifest-path backend/core/Cargo.toml --lib freeze_frame`
para verificar limites, endereços, várias ECU e escalas. O modelo de transação
não acede à porta série. Uma sondagem gravada não autoriza operações no veículo.

## Sessão nativa e verificação humana final

O Slint utiliza a sonda 0100 atual para uma única leitura explícita.
A [transação](https://github.com/croquete1/obdium/pull/439) e a
[sessão](https://github.com/croquete1/obdium/pull/444) interrompem a
sequência quando faltam dados. A interface preserva cada resultado e a
origem. Uma consulta pode terminar sem que exista uma medição. O tempo
decorrido conta desde o início da consulta. A hora da ocorrência continua
desconhecida.

Na raiz do repositório, execute
`cargo test --locked --manifest-path experiments/slint-preview/Cargo.toml --features test-support vehicle_frame`.
Os testes com duas ECU abrangem diferentes ordens de resposta,
cancelamento, substituição da sessão, seleção inválida, mudança de
unidades e idioma e o estado apresentado após uma recusa. Nenhum teste
utiliza uma porta física.

A aceitação física mantém-se em aberto. No fim, uma pessoa autorizada
deve utilizar uma bancada aprovada ou um veículo imobilizado em condições
seguras, com uma referência conhecida de leitura. Registar o sistema
operativo, o adaptador e o protocolo sem identificadores pessoais.
Comparar o índice, a origem, o código e um valor suportado por ECU.
Confirmar que selecionar o parâmetro não envia pedidos e que a consulta
seguinte exige nova sonda. Registar os dados em falta. Nunca provocar
avarias, apagar códigos ou alterar o veículo para preencher o quadro.
Interromper em caso de dúvida.
