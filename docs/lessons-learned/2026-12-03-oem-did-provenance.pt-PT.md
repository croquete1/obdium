# AUTO-022 — Proveniência dos DID do fabricante e leituras incorretas da vida útil do óleo

[English](2026-12-03-oem-did-provenance.md)

Data de 2026-12-03. Estado REVIEW (apenas conhecimento). Problema P0 de integridade do diagnóstico em F03.07/F05.01/F10.01–03, relacionado com #21/#24/#26/#33. Permanecem em aberto a mitigação na aplicação e a validação para o veículo e perfil aplicáveis.

## Observações verificadas no código

Foram analisados [main b661da99](https://github.com/croquete1/obdium/blob/b661da9930f1db7d139c3de1d0a53bee8aa0ff92/backend/src/pid/engine.rs#L195-L259) e [native #133 345f4966](https://github.com/croquete1/obdium/blob/345f49661c4318695527b56690ceb0ec0a3af811/backend/core/src/pid/engine.rs#L191-L255). Ambas as versões mantêm os seguintes métodos.

- engine_oil_temp(Mode22) envia 221154 e subtrai 40 ao primeiro byte de dados para obter graus Celsius.
- engine_oil_pressure() envia 221470 e multiplica o primeiro byte de dados por 3,985 para obter kPa.
- engine_oil_life() envia 221940 e apresenta diretamente o primeiro byte como percentagem.

O componente anterior [stats producer](https://github.com/croquete1/obdium/blob/b661da9930f1db7d139c3de1d0a53bee8aa0ff92/backend/src/stats.rs) chama estes métodos nas linhas 108, 317 e 588 e publica medições identificadas. Antes de aplicar a fórmula, os métodos não exigem um perfil validado do fabricante nem verificam o DID da resposta e a largura exata dos dados. Command::new_arb constrói uma mensagem arbitrária sem estabelecer identidade de diagnóstico ou autorização. A presença dos métodos nativos não comprova a sua utilização nos ecrãs Slint atuais.

Esta situação contraria F03.07/F10.03 do plano, que excluem sondagens indiscriminadas de fabricantes e exigem perfis de leitura e endereçamento documentados. Uma resposta positiva por si só não comprova o significado ou as unidades de um DID.

## Conhecimento externo e qualidade da evidência

Fontes consultadas em 2026-12-03

- [py-uds 5.0.0, DID classification](https://uds.readthedocs.io/en/latest/pages/knowledge_base/did.html) — a classificação ISO 14229-1:2020 reserva 0100–A5FF para os fabricantes. Os três DID pertencem a esse intervalo. O número do serviço, por si só, não identifica o perfil de diagnóstico nem o transporte usado pelo veículo.

- [RealDash GM LS example](https://github.com/janimm/RealDash-extras/blob/master/OBD2/realdash_obd2_gm_ls.xml) — uma configuração comunitária associa 1154 e 1470 à temperatura e pressão do óleo num contexto específico da GM. É uma pista a investigar. Falta validar todas as variantes de ECU, fórmulas, larguras em bytes e direitos de redistribuição.

- [python-OBD issue #287](https://github.com/brendan-w/python-OBD/issues/287) identifica 1940 como temperatura do fluido da transmissão num Chevrolet específico. [Independent community implementation](https://github.com/jeffcaldwellca/elm327-obd) e [Torque community discussion](https://torque-bhp.com/community/main-forum/transmission-temperature-2/) também associam 1940 à temperatura da transmissão em perfis GM. A última fonte documenta uma fórmula que subtrai 40 ao primeiro byte. Estas indicações da comunidade são coerentes entre si, mas não demonstram uma interpretação universal. O conflito invalida a interpretação universal como vida útil do óleo sem estabelecer uma definição alternativa para todos os veículos.

- [SAE J1979 May 2025 edition metadata](https://saemobilus.sae.org/standards/j1979_202505-e-e-diagnostic-test-modes) e [DashLogic J1979 PID index](https://www.dashlogic.com/docs/technical/obdii_pids) — o PID normalizado anterior 01/5C mede separadamente a temperatura do óleo do motor. Validar o byte único de dados, o serviço positivo e o PID no perfil aplicável. Não inferir disponibilidade a partir de um DID do fabricante.

- [udsoncan 1.26.1 service documentation](https://udsoncan.readthedocs.io/en/latest/udsoncan/services.html) descreve a configuração do descodificador por DID e comprimentos inválidos. Adotar o princípio de engenharia sem copiar a implementação Python nem o descodificador de recurso para identificadores desconhecidos. A tolerância da biblioteca ao preenchimento não constitui regra universal. Remover o preenchimento do transporte segundo o contrato verificado de delimitação das tramas antes de validar os dados da aplicação.

Não se importaram código de terceiros, dados proprietários ou tabelas de especificações. Não se obteve documentação do fabricante que determine a aplicabilidade exata. Nunca ativar uma definição de fabricante apenas com base nestas ligações.

## A. Mitigação imediata e limites dos perfis

1. Se o veículo, a ECU ou o perfil estiver por identificar, impedir o envio automático destes três pedidos do fabricante e devolver um resultado tipado UnverifiedProfile ou equivalente. Se a API escalar anterior for mantida, devolver indisponível e indicar a limitação sem alegar falta de suporte da ECU.

2. Manter independente o percurso normalizado 01/5C. Exigir o serviço e o PID pedidos, a estrutura da trama e o comprimento dos dados. O modo 02 de freeze frame constitui uma transação separada. query() reescreve alguns pedidos de PID, mas deixa intactos pedidos arbitrários do modo 22 (main obd.rs:1017–1024). Nunca apresentar silenciosamente uma amostra em tempo real do fabricante como dados de freeze frame.

3. Não substituir automaticamente 1940 por outro DID da comunidade nem pesquisar intervalos de identificadores do fabricante. Excluir pedidos arbitrários da descoberta e nunca os usar em substituição de compatibilidade verificada.

4. Qualquer descodificador futuro do fabricante exige um perfil autorizado com versão, associado ao veículo real, à identidade de hardware e software da ECU, ao protocolo, ao endereçamento, à sessão e ao DID pedido. O prefixo do VIN ou o identificador CAN isolados são insuficientes. Verificar a estrutura exata dos dados, ordem dos bytes, sinal, fórmula, grandeza física, unidades, indicadores de validade e valores reservados.

5. Para um perfil com resposta de DID único ao estilo UDS, exigir SID positivo 62, repetição exata dos dois bytes do DID e comprimento exato definido no perfil. Validar transporte, ECU de origem, largura do endereço, correlação com o pedido e geração antes de descodificar. Distinguir respostas negativas de pendentes e não retransmitir automaticamente.

6. O âmbito limita-se a um perfil documentado de leitura. Esta lição não autoriza alterações de sessão de diagnóstico, acesso de segurança, codificação, acionamentos, reinicializações ou outras operações sensíveis.

7. Nas importações de DDT4All ou outros catálogos, preservar origem, versão, hash e direitos de redistribuição. Manter desativadas definições desconhecidas ou contraditórias. Nunca escolher uma definição só porque o valor descodificado parece plausível. Exigir seleção explícita e revista do perfil, invalidação ao restabelecer a ligação ou mudar de identidade e dados sintéticos independentes.

## B. Propostas de regressões sintéticas independentes

Todos os exemplos usam dados sintéticos da aplicação, sem registos de veículos. Os cálculos ilustram o perfil comunitário citado. Não representam um novo descodificador de produção nem suporte verificado de veículos.

| Condição | Resultado esperado |
| --- | --- |
| Perfil desconhecido, método anterior de vida útil do óleo invocado | Sem envio ao fabricante, resultado tipado de perfil por verificar ou indisponível |
| Perfil desconhecido, pedido de pressão ou temperatura alargada do óleo | Mesma proteção, sem comando arbitrário |
| 62 19 40 64, sem perfil verificado | Não publicar percentagem de vida útil do óleo nem temperatura |
| 62 19 40 64, perfil hipotético de temperatura verificado com A−40 | Temperatura da transmissão de 60 °C, nunca 100% de vida útil do óleo |
| 62 19 40 00, mesmo perfil hipotético | Resultado aritmético de −40 °C se válido nesse perfil, nunca 0% de vida útil do óleo |
| 62 19 41 64 em resposta ao pedido de 1940 | Rejeitar por divergência de DID |
| 62 19 40 ou 62 19 40 64 00, perfil hipotético de um byte | Rejeitar dados da aplicação truncados ou em excesso |
| 7F 22 31 / 7F 22 78 | Preservar o NRC associado, sem resultado numérico ou retransmissão automática |
| 41 5C 64, perfil normalizado válido | Temperatura do óleo do motor de 60 °C |
| 41 5C 00, perfil normalizado válido | −40 °C, sem classificação automática como indisponível |
| Mesmo DID em duas identidades de ECU ou perfil distintas | Não reutilizar fórmulas entre perfis |
| Resposta positiva da sessão anterior após nova ligação | Descartar sem atualizar gráficos, gravação ou interface |
| Vista de freeze frame, perfil do fabricante indisponível | Não substituir por um valor em tempo real do fabricante |

Testar os percursos reais de envio e publicação com transporte simulado, incluindo o cartão de estatísticas, Slint, gravação e reprodução quando aplicável. Confirmar que a indisponibilidade de um perfil não aumenta o número de pedidos. Testar controlos positivos para o PID normalizado e qualquer perfil do fabricante revisto separadamente.

## Continuidade e limites

Coordenar a mitigação em #21/#26 com o catálogo de fabricantes de #24. Manter F10.01–03 em aberto. Evitar duplicar a migração nativa ativa ou introduzir sondagens automáticas de fabricantes. Este documento complementa AUTO-019/020/021 e ADV-10/11/18 no plano existente.

Apenas comparação estática do código, conflito de interpretação sustentado por fontes e aritmética sintética. Não se reivindicam alterações Rust, testes da aplicação, resultados de CI, operações físicas, conformidade normativa ou integração. Executar o formatador fixado, Clippy, regressões do percurso de produção e CI ativa Windows/Linux na revisão exata da correção. Para reverter a documentação, desfazer apenas esta nota.
