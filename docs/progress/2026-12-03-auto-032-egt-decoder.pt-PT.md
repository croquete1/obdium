# AUTO-032 — Evidência da temperatura dos gases de escape em várias tramas

[English](2026-12-03-auto-032-egt-decoder.md)

2026-12-03. IN_PROGRESS. F03.08/F05.01, #21/#23/#26/#33. Base da main b661da9930f1db7d139c3de1d0a53bee8aa0ff92.

A função existente exhaust_gas_temp() é provisória e indica ausência de dados. Acrescentar um descodificador isolado do modo 01 para os PID 78/79 sem o ativar nem mudar as leituras periódicas. No perfil histórico de nove bytes, A contém os bits de suporte 0..3 e B/C até H/I formam quatro palavras big-endian sem sinal distintas. A temperatura em décimas de grau Celsius corresponde à palavra original menos 400. Preservar o valor exato de vírgula fixa, máscara de suporte, bytes originais, PID da bancada e largura do identificador CAN. Rejeitar indicadores desconhecidos, cabeçalho, PID ou comprimento incorreto, falhas de transporte e lotes incompletos. Reutilizar a remontagem ISO-TP estrita de CAN clássico com endereçamento normal. Onze bytes de dados da aplicação exigem várias tramas CAN clássicas. Não misturar ECU, repetir a remontagem de dados já tratados pelo adaptador ou núcleo do sistema, inferir a localização física dos sensores ou presumir que todos os extremos aritméticos são fisicamente plausíveis.

Referências — https://obd2pid.com/pids/01-78 https://obd2pid.com/pids/01-79 https://phprell.github.io/obd-diag/en/technik/pids.html https://github.com/preobd/preOBD/blob/main/docs/reference/OBD2_PID_REFERENCE.md Comparar descrições independentes e delimitação do emulador. Sem importação de dados ou código externo nem alegação de conformidade normativa atual integral. Sem sondagem automática, recurso ao modo 02, nova dependência ou alteração de operações de segurança do veículo.

Três regressões escritas abrangem origens intercaladas de 11/29 bits, zero suportado, posições em falta, décimas com sinal, extremos aritméticos, preenchimento, PID, serviço ou comprimento incorreto, indicadores de suporte reservados, tramas incompletas e sequência errada. Preservar na integração as alterações distintas de #96 para EGR/catalisador/sobrealimentação e #132 para rotação do turbo. Sem Rust/rustfmt fixados ou Docker locais. Alternativa da regra 22 — verificação prévia remota e CI completa. Manter rascunho até revisão. Sem RED/GREEN local, testes físicos ou integração. Faltam adaptação nativa e correlação de sessão e origem. Pressão de escape do PID 73 em separado. Para reverter, desfazer o commit funcional.

## Estado do adaptador em 24 de dezembro de 2026

O descodificador verifica o limite de 64 KiB antes de remover linhas SEARCHING... completas. Distingue NO DATA de falhas de ligação, de BUFFER FULL e de erros ISO-TP. As correspondências exaustivas do erro público devem incluir a nova variante Adapter. A regressão falhou antes da correção e passou depois. Nenhuma operação de transporte foi alterada.
