# Resultados da leitura de DTC por serviço na interface anterior — 2026-12-09

[English](2026-12-09-dtc-scan-outcomes.md)

F04.01/F04.05, BUG-003/BUG-008 parciais (problema #20). Após #195, o núcleo lê 03/07/0A com resultados tipados por ECU. Contudo, a ponte ainda emitia uma lista única de códigos 03+0A. A interface marcava todos os códigos não permanentes como «PENDING», interpolava texto do veículo e da base de dados em `innerHTML` e anunciava «Scanned» antes de receber resultados.

A ponte passou a pedir 03, 07 e 0A e a emitir `{codes, services}`. Cada serviço devolve `read` (com o número de ECU que responderam), `no-data`, `unavailable` (reprodução) ou `failed` (com o texto do erro tipado). Cada código inclui o estado do serviço e o cabeçalho da ECU. A interface valida todos os dados recebidos, exigindo que cada código provenha de um serviço lido com sucesso. Usa marcação estática e `textContent`. Só apresenta «NONE REPORTED BY n ECUS» quando os três serviços foram lidos. Nos restantes casos apresenta «PARTIAL: …» ou «UNAVAILABLE». A gravação automática exige uma pesquisa completa. As linhas são removidas a cada mudança de ligação.

Para indicar ausência de códigos é preciso obter evidência de todos os serviços pedidos. Uma lista vazia é insuficiente. Incluir o resultado no contrato evita inferências na interface.

Reutiliza ideias de #70 (apresentação literal, limpeza nas mudanças de ligação e publicação em lote), que depende de #48, bloqueado. Abrange apenas CAN clássico com cabeçalhos. Em veículos antigos, NO DATA em 07/0A pode significar «serviço sem suporte» e é apresentado como resultado parcial, sem assinalar falha. Sem validação em hardware ou alteração dos percursos de limpeza e escrita.
