# F10.01–03 / F23.04 — Importador local de comandos OBDb

[English](2026-12-03-obdb-offline-command.md)

Estado IN_PROGRESS (parcial, #161, #24, #33). Depende de #153 e não oferece suporte em tempo real. Manter o estado do plano oficial até à integração coordenada.

## Revisão das fontes (2026-12-03)

- Esquema de sinais OBDb — https://github.com/OBDb/.schemas/blob/main/signals.json (blob Git b6e845beb8eca05106d01bb1c24467f971072bb1). Campos de comando selecionados — hdr, rax, cmd, freq, signals. O formato numérico inclui bix, len, blsb, sign, min/max, mul/div/add e unit. Encaminhamento adicional, sessão, filtros, enumerações, limiares de valor nulo e valores sintéticos ficam fora desta implementação.
- Documentação de formato Pelican — https://pelican.clutch.engineering/handbook/obd/extended-pids/format — A ordem de conversão é raw * mul / div + add, diferente da do DDT. Rejeitar valores fora do intervalo em vez de os limitar para apresentação como descrito na fonte, evitando fabricar evidência de diagnóstico.
- README SAEJ1979 de OBDb, blob 235a77052741419d6956cc430480375759b8b06f. A indexação começa nos dados do parâmetro (exemplo de RPM normalizado). Sem redistribuição nesta alteração. Antes da utilização em tempo real, confirmar cada posição e ordem de bytes do fabricante com dados de teste verificados independentemente.
- Conjunto de sinais Ford Mustang observado (https://github.com/OBDb/Ford-Mustang/blob/main/signalsets/v3/default.json, blob ef01bc7be940340d4c35106a4675390af5981614) com 297 objetos de comandos do modo 22, incluindo filtros, sessão, controlo de fluxo e tratamento de enumerações e valores nulos. Toyota bZ4X (https://github.com/OBDb/Toyota-bZ4X/blob/main/signalsets/v3/default.json, blob 52fe7731b2544c0150dadbc8cd49697704f00160) com 69 objetos do modo 22, incluindo endereçamento alargado e metadados sintéticos. As contagens descrevem os ficheiros de origem sem indicar comandos ou veículos suportados. O OBDb pede aos distribuidores de produtos que contactem o projeto. Rever direitos, atribuição, compatibilidade e proveniência por repositório antes de distribuir. Sem distribuição de definições, licenças ou ficheiros de dados copiados nem contactos externos.

## Âmbito e próxima integração

Apenas JSON estrito do comando selecionado, identificadores explícitos de origem e destino de 11 bits, um DID UDS de leitura, campos alinhados por byte de 8/16/24/32 bits (com sinal limitados a 8/16 bits por #153), comprimento exato independente da resposta, metadados limitados e descodificação correlacionada com a origem. Reutilizar ReadProfile para inteiro bruto, identidade, comprimento da resposta e estado negativo. Preservar ordem de conversão e símbolo da unidade da fonte sem limitar valores aos extremos. Rejeitar campos sem suporte, incluindo filtros de ano, comandos adicionais de sessão, opções de leitura periódica e campos parciais de bits. Ainda sem extração do conjunto completo de sinais, garantia de licença ou identidade exata, transporte ou agendamento. O identificador CAN é fornecido pelo chamador e não comprova a origem real. Apenas dados sintéticos. Seguem-se o contexto do ficheiro completo e a validação de versões e filtros, proveniência e correspondência exata da variante de ECU, extensão do tratamento de bits, sinal, valores nulos e enumerações apenas com exemplos verificados e adaptação ao núcleo nativo canónico quando a integração F22 o permitir.

Não se utilizaram ferramentas Rust oficiais locais ou veículos, sem alegação de RED/GREEN. Exigir Rustfmt, Clippy e testes remotos e revisão independente. Sem integração na main ou passagem à margem de #153/#155. Para reverter, desfazer os commits isolados de importação e registo.

## Seguimento — estrutura completa limitada do conjunto de sinais e levantamento multimarca

HEAD inicial do importador 016ec9ee702228d8d3dce170a309582c7f1980eb. Passaram a verificação remota do núcleo [47226090490](https://github.com/croquete1/obdium/actions/runs/47226090490), Rustfmt [47226090432](https://github.com/croquete1/obdium/actions/runs/47226090432) e House Rules [47226090462](https://github.com/croquete1/obdium/actions/runs/47226090462) — A CI completa 47226090545 ainda decorria à data da observação. O novo commit de código c934cb1b9e8a7fa93855001db5ec29c824eb9692 exige novas verificações na revisão exata.

O novo seletor local limita a entrada a 4 MiB e 4096 comandos. Valida a unicidade das chaves dos objetos JSON antes da conversão em Value, incluindo objetos aninhados e não selecionados. Exige identificador CAN11 explícito de pedido, identificador de resposta, DID e comprimento da resposta determinado independentemente. Rejeita diagnosticLevel na raiz e chaves raiz desconhecidas. Ignora apenas avisos, descrições de ECU, grupos de sinais e elementos sintéticos não executados (sem cálculos ou integração na interface). Candidatos com cabeçalho de pedido e DID duplicados são ambíguos mesmo que um tenha outro endereço de resposta ou filtro. Não escolher o primeiro nem inferir um veículo pelo nome do ficheiro do catálogo. O objeto selecionado passa pelo importador estrito anterior, mantendo a rejeição de encaminhamento, sessão, enumerações e filtros sem suporte. Excluir explicitamente F190 pela restrição de privacidade do esquema OBDb. A leitura normalizada de VIN tem percurso próprio existente. Sete regressões sintéticas adicionais (14 no total), sem execução local.

Inspeção adicional dos ficheiros default.json de OBDb v3 (contagens de objetos de comando, sem indicar medições suportadas)

| Repositório em https://github.com/OBDb/ | Comandos | Modo 22 | Blob Git | Características observadas a validar |
| --- | ---: | ---: | --- | --- |
| Volkswagen-ID.4 | 251 | 251 | 6fb2097a4f556760bf42ba7861494f32489c9a8b | Endereços de prioridade e do equipamento de teste, filtros e enumerações |
| BMW-i3 | 43 | 43 | 14ec8aea7421a512eaa4ccd95fe223ec97a33ba5 | Endereçamento alargado e limiares de valor nulo |
| Hyundai-IONIQ-5 | 39 | 38 | b6a4aab934d8508dbfa9908fb0eff1d452456ee5 | Controlo de fluxo, filtros e limiares de valor nulo |
| Kia-EV6 | 39 | 38 | 654c427413d76a7918bd47e1ee4c2d35adec9aea | Controlo de fluxo, filtros e limiares de valor nulo |
| Chevrolet-Bolt-EV | 294 | 294 | 8cdcae30ebda5683ee41d8717cae1e7a2ff2cbd3 | Filtros e enumerações |
| Nissan-LEAF | 43 | 34 | 839237052a45d7e656275d23909eef67f37e888f | diagnosticLevel na raiz e outros serviços |
| Honda-Civic | 266 | 266 | 9f92d7725ec1861f96d0ccaa5176dda61392e7bc | Filtros, limiares de valor nulo e enumerações |
| Tesla-Model-3 | 0 | 0 | 6c87afd4224c8ad52552e9e21bf99585dfb47903 | Fonte vazia, sem alegação de cobertura |

Caminho de origem em cada caso — signalsets/v3/default.json. Com o levantamento anterior do Ford Mustang e Toyota bZ4X, totalizam-se 10 repositórios e 1341 objetos de comando (1330 do modo 22). Sem importação de dados no repositório ou comprovação de compatibilidade com veículos. O OBDb pede contacto aos distribuidores antes do lançamento. Rever direitos e obrigações relativas às fontes por conjunto de dados. Trabalho futuro — evidência versionada de origem, veículo e ECU, significado documentado dos filtros, testes independentes de unidades, escalas e ordem de bytes, seguidos de percursos suportados de 29 bits e endereçamento alargado. Sem leitura automática em tempo real, nova dependência ou integração. Manter rascunho até CI oficial e revisão.

## Seguimento — metadados de comandos encontrados em conjuntos de sinais publicados

Uma verificação estrutural de 33 repositórios públicos de modelos OBDb (regras reproduzidas num script descartável, sem executar o importador Rust) encontrou rejeições nos 5980 objetos de comandos do modo 22, quase sempre devido a `dbg` ou `dbgfilter`. Os dados sintéticos não continham estas chaves. O importador aceita agora `fcm1`, `dbg` e `dbgfilter` e preserva-as no perfil. A fonte [command documentation](https://pelican.clutch.engineering/handbook/obd/extended-pids/command) descreve `fcm1` como ativação do controlo de fluxo e `dbg` apenas como depuração de respostas. `dbgfilter` não tem significado documentado. Nenhuma chave de depuração é interpretada como suporte do veículo.

Excluindo Nissan-Leaf (diagnosticLevel na raiz), estima-se que 3199 de 5946 objetos de 21 modelos sejam estruturalmente compatíveis. Não corresponde a cobertura do OBDium. Continuam a ser rejeitados `filter` de ano-modelo, endereçamento alargado ou de 29 bits, campos de bits, enumerações e limiares de valor nulo. O OBDb não fornece o comprimento exato de resposta exigido pelo importador. A utilização automática depende de outra fonte verificada.

## Seguimento — endereçamento, campos de bits, marcadores de valor nulo e seleção do ano

Comparou-se o comportamento com o descodificador de referência do OBDb e respetivos testes (`python/can/signals.py`, `test_receive_address.py`, `test_null_bounds.py` em OBDb/.schemas, CC-BY-SA-4.0). Sem cópia de código ou dados.

- Identificadores de pedido e resposta de 29 bits e endereçamento alargado ISO-TP. Identificadores de 11 e 29 bits nunca são iguais. O byte de extensão integra o endereço da ECU.
- Campos de bits de até quatro bytes, começando pelo bit mais significativo e reutilizando a janela de bits de `ReadProfile`.
- `nullmin`/`nullmax` produzem ausência explícita de valor, distinta de zero e de erros de intervalo. A omissão de `min` passa a equivaler a zero, como no formato de origem.
- `select_reads` enumera as leituras para um endereço de ECU e ano-modelo, indicando o motivo de rejeição de cada definição. Um ano desconhecido nunca seleciona uma variante filtrada.

Duas diferenças deliberadas em relação à referência — os valores fora do intervalo geram erros sem limitação aos extremos e um filtro com `from` e `to` iguais corresponde apenas a esse ano.

A mesma verificação estrutural dos 33 repositórios estima agora 5306 dos 5980 objetos do modo 22 em 29 modelos. O suporte de veículos continua por validar. Rejeitam-se ainda endereços de resposta ausentes, mudanças de sessão, enumerações, campos com sinal acima de dois bytes e prazos personalizados.

A seleção automática permanece parcial. A escolha do conjunto de sinais pela identidade verificada do VIN e ECU pertence a F23.02 e o comprimento exato da resposta ainda exige fonte verificada. Esta alteração exclui importação ODX/PDX e DoIP.

## Seguimento — comprimento observado da resposta

O OBDb não publica comprimentos exatos de resposta. `ObdbRead::bind_observed` usa o comprimento dos dados completos remontados pelo transporte e continua a rejeitar dados mais curtos do que os campos declarados. Isto remove o bloqueio de comprimento para leituras automáticas, mas constitui evidência de variante mais fraca do que um comprimento exato verificado. Para este último continua disponível `bind`.
