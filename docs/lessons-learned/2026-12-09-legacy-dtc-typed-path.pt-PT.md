# Leitura de DTC com o descodificador tipado por ECU na interface anterior — 2026-12-09

[English](2026-12-09-legacy-dtc-typed-path.md)

F04.01 / BUG-002/003 parciais (problema #20). A aplicação nativa Slint já descodificava 03/07/0A com `decode_elm_dtc_transaction`, mas a ponte Tauri ainda chamava `get_trouble_codes`/`get_permanant_trouble_codes`, que dividiam o texto da resposta por `43`/`4A`, retiravam `00` e agregavam as ECU sem distinção. A existência de um descodificador revisto no pacote não comprova a sua utilização em produção. Testar o método público chamado pela ponte.

Reprodução (RED na main `35b9292`). Uma resposta `7E8 06 43 02 14 3C 01 43` de trama única (P143C, P0143) devolvia uma lista vazia através de `get_trouble_codes` porque a função auxiliar ISO-TP anterior descartava o primeiro byte de dados e a divisão do texto perdia depois os códigos.

A correção usa uma única função `OBD::read_trouble_codes(DtcService)` que envia exatamente 03, 07 ou 0A, lê a resposta com cabeçalho até ao indicador de espera de comandos e devolve resultados tipados por ECU ou `DtcReadError` (reprodução, transporte, NO DATA, descodificação). Os métodos de consulta anteriores `Vec<TroubleCode>` são projeções que conservam o estado e a ECU. A falha fica registada, mas continua a devolver uma lista vazia porque o contrato da ponte ainda não a consegue transmitir. `get_pending_trouble_codes` acrescenta o serviço 07 para a alteração posterior da ponte e da interface. Foram removidos o analisador de texto e `read_iso_tp_response`, que já não era utilizado.

Abrange apenas CAN clássico com cabeçalhos (ATH1, configurado por `init`). Protocolos diferentes de CAN, `SEARCHING...` e outros textos do adaptador são rejeitados sem tentar adivinhar códigos. A integração de 07 e a distinção entre falha e ausência na ponte e na interface dependem de #68/#70. Sem validação em hardware ou alterações aos percursos de escrita ou limpeza.
