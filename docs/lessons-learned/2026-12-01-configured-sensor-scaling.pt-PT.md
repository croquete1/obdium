# Escalas dos sensores por ECU

[English](2026-12-01-configured-sensor-scaling.md) · AUTO-013 · [#104](https://github.com/croquete1/obdium/pull/104) · [#21](https://github.com/croquete1/obdium/issues/21) · [#33](https://github.com/croquete1/obdium/issues/33)

Os mesmos bytes podem representar valores diferentes em duas ECU. Neste perfil histórico, o byte `7F` de pressão absoluta no coletor (MAP) corresponde a 127 kPa quando o máximo comunicado é zero e a cerca de 383,49 kPa quando o máximo é `4D`. Escolher a primeira resposta ou assumir uma escala por omissão pode produzir um valor plausível e incorreto.

O descodificador local reutiliza a análise do PID 4F do #103 e verifica os bytes reservados do PID 50. Associa cada medição ao identificador CAN exato, preserva os bytes originais e rejeita conjuntos incompletos ou duplicados. Uma mistura de respostas de 11 e 29 bits é incompatível com a seleção de um único protocolo OBD, mesmo quando todos os pares coincidem. As respostas negativas correlacionadas mantêm a origem e o código. Os testes cobrem estes casos, o zero, o sinal da corrente do sensor de oxigénio e os fatores de escala para pressão, caudal mássico de ar, tensão e razão de equivalência.

Quem utiliza o descodificador ainda tem de comprovar o veículo, a sessão, o protocolo e o perfil aplicável. A [proteção na interface nativa](2026-12-01-native-sensor-scale-provenance.pt-PT.md) mantém-se até existir essa prova. Estas funções não enviam pedidos. A validação física e a cobertura de edições mais recentes continuam por demonstrar.

A referência histórica é a [SAE J1979 de maio de 2007](https://saemobilus.sae.org/standards/j1979_200705-e-e-diagnostic-test-modes), [tabelas B60 e B61](https://yabb.autonerdz.com/yabbfiles/Attachments/1979v3.pdf#page=143). A implementação e os dados de teste são independentes. As tabelas não são distribuídas.
