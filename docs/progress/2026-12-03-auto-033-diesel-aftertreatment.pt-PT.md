# AUTO-033 — Descodificadores de dados de pós-tratamento diesel

[English](2026-12-03-auto-033-diesel-aftertreatment.md)

2026-12-03. IN_PROGRESS. F03.08/F05.01, #21/#23/#26/#33. Base b661da9930f1db7d139c3de1d0a53bee8aa0ff92.

Descodificador isolado do modo 01 para os perfis históricos documentados
- 7A/7B usam os bits 0..2 da máscara, pressão diferencial big-endian com sinal e pressões de entrada e saída sem sinal, todas a 0,01 kPa por incremento. O PID determina a bancada.

- 7C tem quatro posições de temperatura suportadas, entrada e saída da bancada 1 seguidas da entrada e saída da bancada 2. Palavra big-endian sem sinal menos 400 em décimas de grau Celsius.

- 85 usa bits 0..3, caudais médio e solicitado de reagente em 0,005 L/h, nível do depósito igual ao valor bruto /255 ×100% e tempo de funcionamento com aviso em segundos u32 exatos.

- 8B usa bits 0..6 para suporte e bits 0..3 de B para estado. Limiar normalizado igual ao valor bruto /255 ×100%, tempo médio em minutos e distância média em km. O tipo ativo ou passivo comunicado por si só não comprova regeneração ativa.

Conferir as tabelas HTML de referência https://www.dashlogic.com/docs/technical/obdii_pids https://pelican.clutch.engineering/cars/saej1979/parameters https://obd2pid.com/pids (a descrição de 7B contradiz a estrutura detalhada). A DashLogic numera primeiro o bit menos significativo. A Pelican indica deslocamentos a partir do bit mais significativo de cada byte. Não copiar deslocamentos como máscaras. Para 85, a designação de suporte do bit 3 na DashLogic refere minutos, enquanto o campo de dados e a Pelican indicam segundos. Usar segundos nesta estrutura documentada e conservar o contador original exato. Outras edições exigem evidência autorizada do perfil.

Separar a pressão das estimativas de fuligem e cinzas. A pressão depende do caudal de escape, condições de funcionamento, tubos de pressão e estado do sensor. Não há limiar universal de substituição ou regeneração. O limiar normalizado não indica massa de fuligem nem percentagem de obstrução. Os intervalos médios de regeneração não indicam a distância ou o tempo desde a última regeneração. Distinguir caudal e solicitação de reagente. O nível não indica autonomia restante nem qualidade comprovada. Não inferir eficiência SCR a partir de sensores NOx sem correspondência. PID 88/94, concentrações NOx, contadores de fuligem e cinzas do fabricante e intervenções de manutenção continuam em estudo separado. Sem regeneração forçada, reposição de restrições, adaptação, codificação ou novos pedidos automáticos. Apenas análise de leitura.

Reutilizar o analisador ISO-TP limitado, exigir serviço, PID e comprimento exatos e máscaras reservadas estritas do perfil histórico. Preservar largura da origem e bytes e rejeitar lotes incompletos. Seis regressões escritas incluem origens mistas de 11/29 bits, pressão com sinal, zero real e ausência, u32 exato, tramas malformadas, estado de regeneração e ordem das bancadas. Sem alterações de dependências ou transporte. Sem Rust/rustfmt fixados ou Docker locais. Usar formatação e CI remotas segundo a regra 22. Manter rascunho até verificações na revisão exata e revisão independente. Sem hardware, ativação em tempo real, adaptação nativa ou integração. Preservar #148 e #96/#132. Para reverter, desfazer o commit funcional.
