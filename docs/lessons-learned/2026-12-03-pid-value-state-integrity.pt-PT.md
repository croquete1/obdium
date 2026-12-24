# AUTO-020 — Distinção entre valores de PID válidos, campos indisponíveis e respostas em falta

[English](2026-12-03-pid-value-state-integrity.md)

Data de 2026-12-03. Estado REVIEW (apenas conhecimento). Correções na aplicação em aberto em F03.08/F05.01/F05.02 e #21/#26/#33. Coordenar com os ramos existentes de extração nativa e validação de PID sem criar uma implementação paralela.

## Evidência no código

Em 2026-12-03 foram analisadas a main em [b661da99](https://github.com/croquete1/obdium/tree/b661da9930f1db7d139c3de1d0a53bee8aa0ff92) e a proposta de reprodução nativa #133 em [b1c45092](https://github.com/croquete1/obdium/tree/b1c45092dcb82300a2e6fe4eb332e014e262cb6e). As conclusões referem-se aos métodos mantidos no núcleo. A apresentação destes PID na pré-visualização nativa continua por demonstrar.

- [Main diagnostics.rs:452–455](https://github.com/croquete1/obdium/blob/b661da9930f1db7d139c3de1d0a53bee8aa0ff92/backend/src/pid/diagnostics.rs#L452-L455) e [native diagnostics.rs:442–445](https://github.com/croquete1/obdium/blob/b1c45092dcb82300a2e6fe4eb332e014e262cb6e/backend/core/src/pid/diagnostics.rs#L442-L445) — `warm_ups_since_codes_cleared` atribui Unit::NoData a medições válidas. [Scalar Display](https://github.com/croquete1/obdium/blob/b661da9930f1db7d139c3de1d0a53bee8aa0ff92/backend/src/scalar.rs#L128-L135) apresenta essa unidade como NO DATA. O cartão de estatísticas anterior emite separadamente o texto da unidade e o valor numérico arredondado (stats.rs:29–39, 582–596). Assim, a contagem fica mal classificada mesmo quando a interface mostra o número. Unit::Unknown também não representa uma contagem válida.

- [Main fuel.rs:59–69, 105–119](https://github.com/croquete1/obdium/blob/b661da9930f1db7d139c3de1d0a53bee8aa0ff92/backend/src/pid/fuel.rs#L59-L119) e [native fuel.rs](https://github.com/croquete1/obdium/blob/b1c45092dcb82300a2e6fe4eb332e014e262cb6e/backend/core/src/pid/fuel.rs#L59-L119) — FuelSystemStatus interpreta 0 como certeza de motor desligado e extrai A/B sem validação após confirmar apenas que o tamanho dos dados é diferente de zero.

- [Main air.rs:147–175](https://github.com/croquete1/obdium/blob/b661da9930f1db7d139c3de1d0a53bee8aa0ff92/backend/src/pid/air.rs#L147-L175) e [native air.rs:147–175](https://github.com/croquete1/obdium/blob/b1c45092dcb82300a2e6fe4eb332e014e262cb6e/backend/core/src/pid/air.rs#L147-L175) — o cálculo composto de MAF está correto, mas a extração dos bytes carece de validação. O comentário indica incorretamente que sensores sem suporte devolvem zero, embora a implementação inicialize os valores como NoData.

- [Response::get_component](https://github.com/croquete1/obdium/blob/b661da9930f1db7d139c3de1d0a53bee8aa0ff92/backend/src/response.rs#L275-L293) substitui um componente ausente por zero numérico e pode provocar pânico numa conversão inválida. Existe risco para consumidores ainda sem validação. Nem todas as respostas malformadas chegam necessariamente a esta função auxiliar.

## Fontes e limites das edições

Consultas de 2026-12-03 — [DashLogic PID listing](https://www.dashlogic.com/docs/technical/obdii_pids), [Pelican J1979 parameters](https://pelican.clutch.engineering/cars/saej1979/parameters), [CSS Electronics PID overview](https://www.csselectronics.com/pages/obd2-pid-table-on-board-diagnostics-j1979), [python-OBD command reference](https://python-obd.readthedocs.io/en/latest/Command%20Tables/). Apenas para contexto histórico, [ISO 15031-5:2006 metadata](https://www.iso.org/standard/38271.html) e a definição histórica B.36 indexada publicamente descrevem o contrato do contador com saturação. A aplicação atual depende da verificação da edição e do perfil. Não se importaram código, tabelas, bases de dados de terceiros ou registos de veículos.

As referências do PID 03 divergem na cobertura dos estados reservados ou alargados. Não estender silenciosamente o descodificador histórico de cinco estados aos códigos modernos por bancada de cilindros sem uma definição aplicável. A referência mais abrangente interpreta zero como ausência de estado comunicado (sistema parado ou ausente). A lista mais restrita não apresenta zero como estado normal de controlo. Ambas justificam evitar a conclusão de que o motor está desligado.

## A. PID 30 — contagem de aquecimentos

A resposta positiva do modo 01 deve conter 41 30 e exatamente um byte sem sinal. Representar uma contagem válida com unidade explícita de contagem ou medição inteira tipada, distinta de NoData e Unknown. Preservar o inteiro e a ECU sem conversão por preferência de unidades. O contador transmitido satura em 255, pelo que a contagem real pode ser superior. Não inferir retorno a zero nem tempo decorrido exato. A contagem não demonstra que determinada pessoa apagou um DTC ou que foi apagado um DTC específico. Auditar separadamente unidades, regras de reposição e saturação e comprimentos dos contadores 21/31/4D/4E.

Resultados sintéticos esperados calculados de forma independente

| Dados | Resultado |
| --- | --- |
| 41 30 00 | 0 válido |
| 41 30 0A | 10 válido |
| 41 30 FE | 254 válido |
| 41 30 FF | 255 válido com saturação (255 ou mais) |
| 41 30 | Comprimento inválido |
| 41 30 01 00 | Comprimento inválido |
| 41 31 01 / 42 30 01 / 41 30 GG | Cabeçalho ou hexadecimal inválido |
| NO DATA | Indisponível, distinto de zero |

Para aceitação, verificar tipo descodificado, valor, apresentação, cartão emitido ou observação nativa, serialização e desserialização e tratamento da ausência. Ao acrescentar uma variante à enumeração Unit, rever correspondências exaustivas, conversões de preferências, configuração de PID personalizados, reprodução, gravação e definições antigas serializadas. Preferir uma representação específica e retrocompatível sem novas dependências.

## B. PID 03 — estado do sistema de combustível

Na estrutura documentada de dois bytes, exigir 41 03 e dois bytes de estado completos. Verificar o perfil antes de admitir outros comprimentos. Descodificar cada byte separadamente. Zero indica ausência de estado ativo comunicado, sem comprovar que o motor está desligado. Conservar o zero original. Os códigos históricos 01/02/04/08/10 representam estados distintos da malha de controlo. Tipar como tal os valores desconhecidos, reservados ou específicos de perfis recentes e preservar o byte em bruto. Não deduzir estados de padrões arbitrários de bits. Distinguir ausência de dados, entrada malformada, PID sem suporte e campo zero válido. Não deduzir a bancada de cilindros pelo índice do sistema sem evidência do perfil.

Aceitação com dados sintéticos
- 41 03 02 00 → sistema 1 em malha fechada, sistema 2 sem estado ativo comunicado.
- 41 03 00 04 → sistema 1 sem estado ativo, sistema 2 em malha aberta devido às condições de condução.

- 41 03 00 00 → dois estados zero, funcionamento do motor desconhecido.
- 41 03 01 / 41 03 02 GG / 41 04 02 00 / NO DATA → falha ou ausência tipada, nunca um campo zero inventado.

- 41 03 20 80 → conservar os bytes como desconhecidos no perfil histórico. Aplicar significados mais recentes apenas com perfil verificado de forma independente.

## C. PID 66 — valores compostos dos sensores MAF

A resposta documentada contém 41 66 e cinco bytes. As máscaras 01 e 02 do byte A indicam suporte de MAF A/B. B/C e D/E são palavras big-endian sem sinal, cada uma dividida por 32 para obter g/s. Neste perfil, os seis bits superiores estão reservados. Verificar as regras do perfil e rejeitar estruturas desconhecidas sem inventar indicações de suporte. A escala difere da do PID 10 e do respetivo contrato de configuração pelo PID 50 (AUTO-013, #104/#124). Não aplicar essa configuração a 66 sem evidência específica. Não selecionar ou combinar sensores silenciosamente.

| Dados | MAF A (g/s) | MAF B (g/s) |
| --- | ---: | ---: |
| 41 66 03 04 00 08 00 | 32 | 64 |
| 41 66 01 00 00 FF FF | 0 | Indisponível |
| 41 66 02 FF FF 00 20 | Indisponível | 1 |
| 41 66 03 FF FF FF FF | 2047.96875 | 2047.96875 |
| 41 66 00 04 00 08 00 | Indisponível | Indisponível |

Rejeitar 41 66 03 04 truncado, bytes em excesso, serviço ou PID errado, hexadecimal inválido e máscaras reservadas neste perfil. Os bytes de campos sem suporte não constituem medições mesmo quando diferentes de zero. Usar checked_pid_data::<5> apenas depois de validar transporte e sessão. Verificar cada ECU separadamente, incluindo a largura do identificador CAN e a atualidade dos dados. Não inferir a origem de dados agregados. Os testes unitários devem abranger o percurso real de aquisição com transporte simulado, além das funções auxiliares isoladas.

## Continuidade e limites

Coordenar as alterações da aplicação em #21/#26 com os contadores F05.02 e a validação de PID F05.01. #124 é uma proposta independente para a escala de PID 0B/10. #132 aborda o erro análogo na estrutura dos campos do PID 74. Voltar a pesquisar trabalho aberto e encerrado antes de editar. Auditar métodos de acesso semelhantes sem validação, sem presumir impacto idêntico em todos os consumidores. Excluir repetições automáticas, novas operações no veículo e novas dependências. O valor escalar de recurso anterior não comprova aceitação efetiva de tramas malformadas sem reprodução pelo percurso de produção.

Apenas inspeção estática e aritmética independente. Os testes enumerados são propostas ainda por executar. Sem alegações de compilação da aplicação, validação em hardware, integração ou conclusão de itens do plano. Continuam obrigatórias a revisão e a CI no HEAD exato. Para reverter, desfazer apenas esta documentação.
