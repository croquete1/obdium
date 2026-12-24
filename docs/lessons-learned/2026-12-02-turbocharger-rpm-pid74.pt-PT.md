# AUTO-019 — PID 74, rotação do turbocompressor e suporte dos campos

[English](2026-12-02-turbocharger-rpm-pid74.md)

Data de 2026-12-02. Estado REVIEW (apenas conhecimento). A correção na aplicação mantém-se IN_PROGRESS em F03.08/F05.01, #21/#33. Coordenar com #96 e #26/#122. Prioridade P0 pela integridade do diagnóstico, sem alegações sobre segurança ou cobertura de veículos.

## Divergência confirmada no código

- [Main b661da99, exhaust.rs:59–67](https://github.com/croquete1/obdium/blob/b661da9930f1db7d139c3de1d0a53bee8aa0ff92/backend/src/pid/exhaust.rs#L59-L67) pede 0174 e calcula 256*A+B. Usa o byte de suporte como velocidade e omite o fator de escala.
- [Native candidate c2672480, exhaust.rs:59–67](https://github.com/croquete1/obdium/blob/c26724803bc8d517cc03ed9ac46956fe0597eac2/backend/core/src/pid/exhaust.rs#L59-L67) mantém a mesma implementação. Existe risco de regressão na migração, mas falta comprovar a apresentação da leitura na pré-visualização Slint.
- [Main stats.rs:60–69](https://github.com/croquete1/obdium/blob/b661da9930f1db7d139c3de1d0a53bee8aa0ff92/backend/src/stats.rs#L60-L69) consome o resultado anterior sob a designação genérica Turbocharger RPM.
- #96 também mantém este método. Coordenar no âmbito da validação de escape e sobrealimentação já prevista nesse PR, sem acrescentar um segundo PR de implementação dependente.

## Evidência e contrato corrigido

Consultas de 2026-12-02 — [DashLogic J1979 PID listing, PID 74](https://www.dashlogic.com/docs/technical/obdii_pids), [Pelican J1979 parameters TCA_RPM and TCB_RPM](https://pelican.clutch.engineering/cars/saej1979/parameters) e [SAE J1979 MAY2007 edition metadata](https://saemobilus.sae.org/standards/j1979_200705-e-e-diagnostic-test-modes). As duas referências HTML mantidas de forma independente coincidem nos campos de velocidade e no fator. Conferir o perfil histórico com a edição aplicável antes de alegar conformidade atual. Não se redistribuem tabelas de especificações nem implementações de terceiros.

Numa resposta positiva do modo 01 ao PID 74, exigir exatamente cinco bytes de dados após 41 74. Na estrutura documentada, as máscaras 0x01 e 0x02 de A indicam suporte dos turbos A e B, respetivamente. B/C e D/E são as respetivas palavras big-endian sem sinal, cada uma com fator de 10 rpm. Preservar zeros reais, nunca calcular a velocidade a partir de indicadores de suporte e não publicar campos sem suporte mesmo quando os bytes são diferentes de zero. Os bits superiores estão reservados neste perfil. Rejeitar bits inesperados ou indicar explicitamente perfil sem suporte em vez de inventar significados. Verificar a regra dos bits reservados por perfil antes de alargar o suporte a outras edições.

Usar checked_pid_data::<5> apenas após confirmar a correspondência do serviço positivo e do PID e validar o transporte. Um descodificador isolado pode devolver duas medições tipadas opcionais. Não selecionar silenciosamente o turbo B quando A não tiver suporte. Até à revisão, o consumidor escalar existente pode ficar limitado ao turbo A explicitamente identificado (NoData se A não tiver suporte). Não ampliar pedidos nem anunciar suporte para dois turbos até implementar a apresentação e a associação à sessão. Preservar identidade da ECU, largura do endereço CAN, geração, idade e evidência em bruto em publicações de várias ECU. A função auxiliar anterior de validação dos dados por si só não garante estas propriedades. O modo 02 de freeze frame tem contrato próprio e não é aceite como resposta em tempo real do modo 01.

## Vetores sintéticos de regressão independentes

Dados calculados de forma independente, sem capturas de veículos. Aplicar separadamente a delimitação válida do transporte. Os valores esperados são inteiros exatos.

| Resposta positiva (hex) | A rpm | B rpm |
| --- | ---: | ---: |
| 41 74 03 27 10 4E 20 | 100000 | 200000 |
| 41 74 01 00 00 FF FF | 0 | Indisponível |
| 41 74 02 FF FF 00 01 | Indisponível | 10 |
| 41 74 03 FF FF FF FF | 655350 | 655350 |
| 41 74 00 27 10 4E 20 | Indisponível | Indisponível |

Testar como controlos negativos 41 74 03 27 10 4E truncado, dados após os cinco bytes, serviço incorreto 42, PID incorreto 75, texto não hexadecimal, NO DATA explícito e indicadores 04 segundo o contrato documentado de bits reservados. Rejeitar entradas malformadas e distinguir ausência ou falta de suporte de zero. Incluir ECU distintas com diferentes capacidades A/B, geração desatualizada e resultados após desligar. Verificar que o consumidor real das estatísticas ou da interface nunca apresenta uma velocidade inventada. No primeiro vetor, o cálculo anterior dá 807, diferente das duas velocidades.

## Lições relacionadas e limites

- O mapa de suporte interno de um PID é independente do mapa de descoberta de PID. Um PID suportado pode ter campos de medição ausentes. Auditar individualmente os restantes PID compostos (73, 75, 76 e campos relacionados). Não generalizar a estrutura ou a escala do PID 74.

- Distinguir a temporização da porta série do computador, erros de transporte ISO-TP e espera na aplicação de diagnóstico. [Linux ISO-TP documentation](https://kernel.org/doc/html/latest/networking/iso15765-2.html) distingue prazo de receção excedido, sequência incorreta, erro de preenchimento, prazo de controlo de fluxo excedido e excesso de dados. Uma ligação SocketCAN ISO-TP entrega dados já remontados, ao contrário das tramas CAN em bruto. Evitar remontagem dupla. As limitações documentadas pertencem à implementação e não constituem regras universais da norma. Esta informação complementa AUTO-010/ADV-07 sem implementar um novo controlador nem exigir alterações a #97/#123/#125.

## Verificação e continuidade

Apenas inspeção estática das revisões exatas e aritmética independente. Sem alterações Rust, novas dependências, execução de testes, acesso a hardware, importação de licenças ou aceitação em produção. Implementar os vetores propostos e executá-los nos consumidores reais corrigidos das versões anterior e nativa, com rustfmt fixado, Clippy, testes e CI Windows/Linux. Coordenar com #96 e #21/#26 antes de alterar a aplicação. Manter em aberto os critérios do plano oficial. Esta nota separada evita conflitos com a edição em curso do plano. Para reverter, desfazer apenas a documentação.
