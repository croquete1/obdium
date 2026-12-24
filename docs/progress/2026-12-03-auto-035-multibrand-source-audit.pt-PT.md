# Conhecimentos de diagnóstico multimarca — auditoria das fontes, 2026-12-03

[English](2026-12-03-auto-035-multibrand-source-audit.md)

Apenas investigação e plano de aceitação. Relacionado com #24/#33 (AUTO-035) e #26 (F22.05). Não se estabeleceu compatibilidade com veículos, autorização de redistribuição de dados ou autorização de transporte.

## Arquitetura partilhada

Manter Rust e Slint com prioridade ao funcionamento sem rede. Distinguir serviços normalizados OBD-II de emissões de serviços de diagnóstico específicos de fabricantes. O mesmo DID pode ter significados distintos entre ECU e versões de firmware. Nunca escolher uma definição apenas pela marca, WMI/VIN, endereço lógico ou identificador CAN que responde. Um perfil de leitura genérico não autoriza acesso em tempo real. Preservar origem, unidades, bytes originais, identidade exata da sessão e ECU e incerteza. A ausência de unidade não prova que uma grandeza é adimensional. Usar nos metadados normalizados uma unidade adimensional explícita e verificada (por exemplo «1»), sem inventar unidades físicas.

Um futuro importador neutro deve associar origem, versão, hash, direitos de redistribuição, veículo, mercado, plataforma, identificadores de hardware, software e calibração da ECU, serviço e identificador do pedido e resposta, tipo de endereçamento, barramento, protocolo, capacidades suportadas pelo adaptador, restrições exatas dos dados, escala, desvio, sinal, ordem dos bytes e unidade. Apenas leituras explicitamente selecionadas com correlação de sessão verificada. Manter definições não identificadas, ambíguas, sem suporte ou por validar indisponíveis para leituras em tempo real. Excluir descoberta automática por enumeração arbitrária de DID, evasão da gateway, codificação, reposição, testes de atuadores e escritas. Sem ambiente Python específico da fonte.

## Fontes candidatas como referências de comportamento, sem bases de dados incluídas

- DDT4All — https://github.com/cedricp/ddt4all — Renault/Dacia e veículos selecionados da aliança, esquema XML/JSON e conceitos de identidade. A licença do código não concede direitos sobre a base de dados OEM. Já se usa um importador restrito.
- OBDb — https://github.com/obdb e esquema https://github.com/OBDb/.schemas — Conjuntos comunitários de sinais por veículo e modelo de várias marcas. Inspecionar versão exata do esquema, proveniência e licença em cada repositório. Respeitar atribuição e partilha nos mesmos termos quando aplicável e verificar compatibilidade com a distribuição GPL antes de distribuir. O OBDb pede aos distribuidores de produtos que contactem o projeto. Não se incluíram dados nem se efetuou qualquer contacto. Um possível adaptador local requer limites seguros de JSON, validação estrita do serviço de leitura e gramática deliberadamente restrita de fórmulas e bits. Rejeitar comandos ou fórmulas sem suporte, sem aproximações.
- ODXTools — https://github.com/mercedes-benz/odxtools — Descrições ODX/PDX podem codificar significados de serviços e variantes, conversões de parâmetros e parâmetros de comunicação. Estudar apenas descrições obtidas legalmente. Manter a implementação Rust separada da ferramenta Python. Antes de qualquer importação, limitar XML, tratar entidades e validar arquivos.
- EDIABASLib — https://github.com/uholeschak/ediabaslib — Comportamento dos protocolos BMW/VAG. Não presumir direitos de redistribuição dos ficheiros de tarefas BMW ou dados de fabricantes.
- KW1281Test — https://github.com/gmenounos/kw1281test — Comportamento da linha K em VAG anteriores. A negociação por blocos KW1281 difere do diagnóstico genérico de emissões OBD ISO 9141-2. Exigir simulador específico do protocolo e adaptador adequado antes de oferecer suporte.

## Trabalho de cobertura, sem validação de fabricantes nesta fase

| Famílias candidatas | Prioridade de investigação e aceitação |
| --- | --- |
| Renault, Dacia, Nissan, Infiniti | Variantes DDT quando aplicáveis, identidade OEM independente, CAN/KWP/UDS. Não inferir suporte Nissan a partir da Renault |
| VW, Audi, SEAT, Skoda, CUPRA | KW1281/TP2.0 anteriores, UDS/ODX modernos e hardware específico da plataforma |
| BMW, MINI | Variantes de linha K/D-CAN e Ethernet/DoIP, adaptador efetivo e identidade da ECU |
| Mercedes-Benz, Smart | Variantes ODX/UDS e DoIP |
| Peugeot, Citroen, DS, Opel/Vauxhall | Variantes KWP/UDS, distinguindo plataformas GM anteriores e PSA posteriores |
| Fiat, Alfa Romeo, Abarth, Jeep, Chrysler | Perfis de plataforma e restrições da gateway, sem evasão |
| Ford, Lincoln | HS-CAN/MS-CAN, capacidade do adaptador, região e ECU exatas do veículo |
| Toyota, Lexus | Perfis híbridos, elétricos e do grupo motopropulsor, sem pressupostos com base em OBD genérico |
| Hyundai, Kia, Genesis | Identidades de híbridos, elétricos e grupos motopropulsores por geração |
| Honda, Acura, Mazda, Mitsubishi, Subaru, Suzuki | Evidência por plataforma de endereço, resposta e escala |
| Chevrolet, GMC, Cadillac | Identidades específicas das plataformas GM |
| Volvo, Polestar, Tesla | Dados de elétricos e acesso ao diagnóstico por plataforma, sem pressupor suporte OBD-II |

Começar com dados sintéticos sem ligação e um modelo normalizado comum. Exigir correspondência única e exata da identidade, controlos positivos e negativos, entradas malformadas ou excessivas, distinção explícita entre valores ausentes e adimensionais, rejeição de escalas não finitas, bytes originais e proveniência por fonte. Registar apenas compatibilidade observada por veículo, mercado, ECU, protocolo, adaptador e sistema operativo, com registos lícitos e testes de hardware por pessoas autorizadas. Estas famílias são candidatas, sem promessa de cobertura. Sem novas dependências de execução ou lançamento neste seguimento.
