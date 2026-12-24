# Compatibilidade de veículos e adaptadores

[English](compatibility.md) · **Português (Portugal)**

[Guia da aplicação](desktop.pt-PT.md) · [Plano de desenvolvimento](ROADMAP.md#6-roadmap-operacional) · [Comunicar um resultado](https://github.com/croquete1/obdium/issues/new)

**Posso usar o meu adaptador?** A aplicação destina-se a adaptadores série compatíveis com ELM327 em Windows e Linux. Ver uma porta apenas confirma que o sistema operativo a conseguiu listar. Valida separadamente o adaptador, o protocolo e cada serviço. A tabela ainda não contém registos de validação física de combinações específicas de veículo e firmware.

## Cobertura por tipo de evidência

As ligações apontam para casos de teste da [revisão adce734b](https://github.com/croquete1/obdium/commit/adce734b6f0fe4d30adc24b5710f695e281e3bf2). A existência de um teste não garante que tenha passado ou que o respetivo controlo esteja disponível na interface.

| Interface ou protocolo | Operação | Evidência e limites |
| --- | --- | --- |
| Aplicação sem adaptador | [Demonstração](desktop.pt-PT.md#modo-de-demonstração) | Respostas simuladas a partir de uma gravação local, sem ligação física. |
| Seleção de adaptador série | [Escolha do protocolo](https://github.com/croquete1/obdium/blob/adce734b6f0fe4d30adc24b5710f695e281e3bf2/backend/core/src/adapter_connection.rs#L538) | O transporte sintético verifica que a seleção é enviada uma única vez. A negociação física está por validar. |
| CAN de 11 bits | [Modo 01, PID 00](https://github.com/croquete1/obdium/blob/adce734b6f0fe4d30adc24b5710f695e281e3bf2/backend/core/src/adapter_connection.rs#L376) | As respostas sintéticas mantêm separadas as duas ECUs de origem. |
| CAN de 29 bits | [Modo 01, PID 0D](https://github.com/croquete1/obdium/blob/adce734b6f0fe4d30adc24b5710f695e281e3bf2/backend/core/src/adapter_connection.rs#L363) | A velocidade zero de uma ECU distingue-se da ausência de resposta da outra. |
| CAN de 11 bits | [Serviços DTC 03, 07 e 0A](https://github.com/croquete1/obdium/blob/adce734b6f0fe4d30adc24b5710f695e281e3bf2/backend/core/src/adapter_connection.rs#L405) | Os pedidos de códigos confirmados, pendentes e permanentes verificam o comando de leitura. [Respostas em falta](https://github.com/croquete1/obdium/blob/adce734b6f0fe4d30adc24b5710f695e281e3bf2/backend/core/src/adapter_connection.rs#L425) não provam que a lista esteja vazia. |
| ISO 9141 | [Limites do leitor CAN](https://github.com/croquete1/obdium/blob/adce734b6f0fe4d30adc24b5710f695e281e3bf2/backend/core/src/adapter_connection.rs#L389) | O leitor CAN rejeita dados do protocolo anterior. O teste não avalia um adaptador dedicado a esse protocolo. |

## Validação física

A [matriz F12.04](ROADMAP.md#6-roadmap-operacional) acompanha a aceitação do equipamento. Regista Windows e Linux separadamente. A validação em macOS encontra-se suspensa. Não extrapoles resultados entre modelos, versões de firmware, serviços ou sistemas operativos.

Para cada ensaio autorizado em bancada ou com o veículo imobilizado, regista os seguintes dados sem identificadores pessoais.

- **Compilação** — commit completo, aplicação ou núcleo, versão e arquitetura do sistema operativo.
- **Equipamento** — modelo do adaptador, firmware, transporte e protocolo, incluindo a largura do identificador CAN quando aplicável.
- **Veículo** — família, geração e motorização apenas com autorização. Exclui VIN, matrícula, números de série, dados de clientes e capturas em bruto.
- **Âmbito** — serviço, PID ou DID, função da ECU, resultado esperado e respetiva fonte.
- **Resultado** — observado, parcial, sem suporte, tempo esgotado ou por testar. Inclui data, limitações e ligação à evidência revista.

Limita o diagnóstico à leitura. Não apagues avarias, não aciones atuadores nem tentes escrever no veículo para verificar a compatibilidade. Comunica problemas de segurança em privado.
