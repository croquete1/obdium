# AUTO-021 — Caudal mássico de combustível, significado do tempo de funcionamento e precisão dos contadores

[English](2026-12-03-engine-rate-counter-integrity.md)

Data de 2026-12-03. Estado REVIEW (apenas conhecimento). A correção em execução permanece em aberto em F03.08/F05.01, #21/#26/#33. Coordenar com a migração nativa existente, sem criar um ramo concorrente. Sem operações em veículos reais ou novas dependências.

## Evidência

Foram analisados [main b661da99](https://github.com/croquete1/obdium/blob/b661da9930f1db7d139c3de1d0a53bee8aa0ff92/backend/src/pid/engine.rs#L127-L194) e [native #133 b1c45092](https://github.com/croquete1/obdium/blob/b1c45092dcb82300a2e6fe4eb332e014e262cb6e/backend/core/src/pid/engine.rs#L123-L190). Os três métodos anteriores permanecem nas duas versões. A sua disponibilidade nos ecrãs Slint atuais continua por demonstrar.

- engine_fuel_rate pede 019D mas lê apenas A em g/s. O produtor de estatísticas anterior apresenta o valor como Engine Fuel Rate (stats.rs:107–117).

- engine_runtime seleciona 017F para ignição por compressão e 011F nos restantes casos. Em stats.rs:397–413 ambos aparecem como Engine Runtime (Session). O descodificador de 7F ignora o byte de suporte e os outros dois contadores.

- odometer e engine_runtime_diesel acumulam palavras de 32 bits em f32. Scalar.value é f32 (scalar.rs:123), perdendo-se o valor bruto exato do contador. A versão anterior de stats.rs:35–38 também arredonda todos os valores dos cartões.

- Os métodos de acesso à resposta sem validação podem substituir componentes ausentes por zero. Ver AUTO-020 (#134). A análise estática identifica um risco. A aceitação de dados malformados de ponta a ponta continua por demonstrar.

## A. PID 9D — dois caudais mássicos

Referências consultadas em 2026-12-03 — [Pelican, SAE J1979 FUEL_RATE_ALT and VFUEL_RATE](https://pelican.clutch.engineering/cars/volvo/s60/parameters) e [OBD PID formula listing](https://consultadecarro.com/obd2/pids/). Ambas documentam dois valores de 16 bits com escala de 1/50 g/s. Estas fontes secundárias não comprovam conformidade com a edição normativa atual. Antes da aceitação em produção, verificar o perfil aplicável, os valores reservados ou sentinela e o suporte efetivo da ECU. Não generalizar a partir do exemplo de um veículo.

Neste perfil, exigir 41 9D seguido de exatamente quatro bytes de dados. Caudal mássico do motor = u16::from_be_bytes([A,B]) / 50. Caudal mássico do veículo = u16::from_be_bytes([C,D]) / 50. Manter observações distintas e identificadas e conservar as palavras em bruto. Não somar os valores nem substituir um pelo outro. O PID 5E representa outra grandeza (caudal volumétrico, L/h). A conversão exige densidade do combustível verificada e unidades coerentes, sem presumir um fator universal.

Controlos aritméticos sintéticos

| Dados | Motor g/s | Veículo g/s | Método anterior, apenas A |
| --- | ---: | ---: | ---: |
| 41 9D 01 F4 03 E8 | 10 | 20 | 1 |
| 41 9D 00 01 00 32 | 0.02 | 1 | 0 |
| 41 9D 00 00 00 00 | 0 | 0 | 0 |
| 41 9D FF FF FF FF | 1310.7* | 1310.7* | 255 |

*Apenas limite aritmético. Verificar a regra aplicável aos valores reservados antes de aceitar o resultado como observação física válida.

Rejeitar dados em falta ou em excesso, serviço ou PID incorreto, hexadecimal inválido e ausência de resposta. Nunca gerar uma observação zero a partir de bytes ausentes. Testar a aquisição real e o percurso de eventos e gravação, além da função auxiliar.

## B. PID 1F e 7F — significados distintos dos contadores

Referências — [DashLogic J1979 PID index](https://www.dashlogic.com/docs/technical/obdii_pids) e [Pelican J1979 PID index](https://pelican.clutch.engineering/cars/saej1979). O PID 1F indica o tempo de funcionamento desde o arranque do motor, sem acumular toda a vida útil. O PID 7F devolve contadores acumulados numa resposta composta com 13 bytes de dados. O byte A indica suporte dos contadores de tempo total, ao ralenti e com a tomada de força (PTO) ativa (bits 0, 1, 2). As três palavras de 32 bits sem sinal em ordem big-endian B–E, F–I e J–M exprimem segundos. Os restantes bits estão reservados nesta estrutura. Rejeitar estruturas desconhecidas ou assinalar explicitamente o perfil sem suporte, sem inventar significados. Nenhum destes contadores equivale à duração da sessão medida pelo relógio. O tipo de ignição por si só não permite inferir o suporte de um PID. Conferir o significado e as regras de saturação e reposição na edição aplicável.

Dados de teste isolados propostos (respostas positivas da aplicação, sem tramas CAN em bruto)

| Dados | Resultado esperado |
| --- | --- |
| 41 1F 00 3C | 60 s desde o arranque |
| 41 7F 07 00 00 0E 10 00 00 00 78 00 00 00 1E | Total 3600 s, ralenti 120 s, PTO 30 s |
| 41 7F 02 FF FF FF FF 00 00 00 00 FF FF FF FF | Total indisponível, ralenti 0 válido, PTO indisponível |
| 41 7F 01 01 00 00 01 00 00 00 00 00 00 00 00 | Total 16777217 s, restantes campos indisponíveis |

Os controlos negativos incluem dados truncados em várias tramas, bytes em excesso, serviço ou PID errado, máscara reservada 08 neste perfil, NO DATA explícito e suporte independente por ECU. Usar designações e observações tipadas distintas para 1F e 7F. Indicar explicitamente a falta de suporte de 1F sem o substituir por 7F. Esta nota não introduz pedidos automáticos adicionais nem declara suporte. Testar a remontagem no transporte separadamente e depois verificar o serviço, o comprimento, o suporte e a associação por ECU e sessão. Preservar o comportamento existente apenas quando o significado estiver correto.

## C. Precisão dos contadores

[PID A6 public reference](https://github.com/evrenonur/obd2-elm327-pid-reference/blob/master/OBD2_Complete_PID_Reference_EN.md) descreve o valor sem sinal de quatro bytes do conta-quilómetros com escala de 0,1 km. Verificar a edição e os valores reservados antes de ampliar o suporte. Conservar a palavra original de 32 bits e aplicar a escala em f64 ou numa representação decimal exata ou de vírgula fixa. IEEE-754 binary32 não representa todos os inteiros u32. A precisão inteira exata limita-se a 24 algarismos binários significativos. Evitar alterações indiscriminadas a todos os valores Scalar. Conceber uma representação específica de contadores exatos e auditar serialização, gráficos, preferências, eventos, Slint e retrocompatibilidade de gravação e reprodução.

Reprodução numérica independente com Math.fround de ECMAScript (binary32), sem executar o OBDium

| Palavra original | Inteiro binary32 | Conta-quilómetros exato em km | Valor convertido em binary32, km |
| ---: | ---: | ---: | ---: |
| 16777216 | 16777216 | 1677721.6 | 1677721.625 |
| 16777217 | 16777216 | 1677721.7 | 1677721.625 |
| 4294967295 | 4294967296 | 429496729.5 | 429496736 |

Por exemplo, 41 A6 00 12 D6 87 = 123456.7 km. Não arredondar o valor guardado para um inteiro só para caber num cartão. A apresentação pode arredondar intencionalmente se preservar a evidência original. Testar palavras adjacentes no limite da precisão, zero, palavra máxima exata (apenas aritmética), comprimento ou serviço incorreto e conservação dos valores na apresentação e exportação. Uma medição isolada da ECU ou uma divergência entre contadores não permite inferir fraude no conta-quilómetros nem o estado físico do veículo.

## Continuidade e aceitação

Coordenar com #21/#26 e o trabalho de integridade de PID em curso (#132/#134). Consultar os ramos ativos antes de editar. As regressões devem usar valores esperados independentes, dados de teste do percurso de aquisição de produção, ausência tipada distinta de zero real, identidade e geração independentes por ECU e verificação do comportamento da gravação e apresentação. Exigir aprovação do rustfmt fixado, Clippy, testes Rust e CI Windows/Linux na revisão exata da correção. Esta nota não comprova correção em execução, validação física, integração ou conclusão de critérios do plano. Para desfazer a alteração documental, reverter apenas esta nota.
