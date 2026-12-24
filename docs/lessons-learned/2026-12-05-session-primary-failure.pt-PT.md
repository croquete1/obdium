# Preservar a falha de diagnóstico durante o encerramento

[English](2026-12-05-session-primary-failure.md)

Uma resposta negativa da ECU podia perder a identificação da origem e o código de resposta negativa (NRC) quando a tarefa em segundo plano falhava ao desligar. O registo de uma falha de infraestrutura preserva agora a causa inicial do diagnóstico. O estado e o aviso de encerramento continuam a indicar que a tarefa está indisponível.

Se o envio do pedido já tiver revogado a tarefa, a limpeza não volta a pedir o encerramento. Como antes, iniciar explicitamente uma nova operação válida limpa a falha.

Os testes sintéticos abrangem as quatro falhas de envio durante a limpeza, a falha ao consultar o resultado e a receção de um resultado que não corresponde ao pedido. Verificam também a remoção dos dados da sessão, a ausência de pedidos adicionais e o bloqueio da religação até à confirmação do encerramento.

Não foram introduzidos comandos para o veículo nem alterações de dependências. À data do registo, não estavam disponíveis localmente o Rust, o formatador e a execução inicial do teste para reproduzir a falha. O rascunho aguardava CI no commit exato e revisão. Coordenar este comportamento com #122 e #126 para evitar duplicação.
