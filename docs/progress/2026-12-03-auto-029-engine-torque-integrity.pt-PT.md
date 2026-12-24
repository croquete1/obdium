# AUTO-029 — Integridade das leituras de binário do motor

[English](2026-12-03-auto-029-engine-torque-integrity.md)

2026-12-03. IN_PROGRESS. F03.08/F05.01, #21/#26/#33. Base da main b661da9930f1db7d139c3de1d0a53bee8aa0ff92.

PID 61/62 — um byte sem sinal menos 125, em percentagem do binário indicado de referência. PID 63 — palavra big-endian sem sinal em Nm. PID 64 — cinco pontos percentuais de binário independentes por ordem, sem constituírem série temporal. Os métodos de consulta anteriores aceitavam componentes em falta como zero. A subtração produzia então leituras aparentes de -125%. Exigir SID positivo, PID e comprimento exatos nos quatro métodos e preservar zeros legítimos e valores com sinal. Rejeitar integralmente um conjunto de cinco pontos malformado. Os extremos aritméticos não comprovam que todos os veículos ou perfis usem todos os valores codificados. Sem novos pedidos físicos, dependências, alterações à estrutura da API ou ativação na interface.

Referências (descrições públicas secundárias dos perfis) — https://www.dashlogic.com/docs/technical/obdii_pids https://www.csselectronics.com/pages/obd2-pid-table-on-board-diagnostics-j1979 https://obd2pid.com/pids https://pelican.clutch.engineering/cars/saej1979/parameters

Não interpretar a percentagem de binário como binário medido nas rodas, posição do acelerador ou carga calculada do PID 04. A carga absoluta do PID 43 é distinta e pode exceder 100% nos perfis aplicáveis. Não limitar o binário com sinal a 0..100. Um cálculo futuro em Nm exige binário de referência correlacionado da mesma ECU e sessão, perfil compatível, dados atuais e unidades canónicas. Não inferir potência às rodas nem resultados de banco de ensaio. Preservou-se o descodificador validado do PID 04. A edição moderna e a regra dos valores reservados exigem evidência normativa adicional.

Três funções de regressão exercitam as funções auxiliares reais do descodificador partilhado chamadas pelos métodos anteriores. Abrangem extremos com sinal, zero, palavra de referência sem sinal, dados malformados, curtos ou excessivos, serviço ou PID errado e ordem dos cinco pontos. Sem Rust/rustfmt fixados ou Docker locais. A regra 22 exige verificação prévia e CI remotas alternativas. Manter o rascunho. Sem RED/GREEN local ou hardware. Não duplicar os métodos do motor de #135/#136. Coordenar a integração no mesmo ficheiro e a adaptação ao núcleo nativo de #73. Sem alterações às revisões ativas ou integração. Para reverter, desfazer o commit funcional e preservar a evidência.
