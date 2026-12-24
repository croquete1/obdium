# Registos de monitorização em CAN bruto no modo 06 — 2026-12-01

[English](2026-12-01-mode06-raw-monitor-records.md)

AUTO-014 / F05.04 / BUG-007, parte de #33. Base 4ba62051.
Estrutura conferida com [obd-diag protocol documentation](https://phprell.github.io/obd-diag/en/api/protocol.html) e [I CAN Hack OBD-II reference](https://icanhack.nl/knowledge-base/diagnostics/obd-ii/). Código e tramas sintéticas de autoria independente.

- A resposta positiva CAN do serviço 46 contém registos de nove bytes com MID, TID, UASID, valor bruto, mínimo bruto e máximo bruto. Usar o analisador ISO-TP existente para a remontagem. Preservar identidade da ECU, todos os registos, escalas desconhecidas e identificadores repetidos.
- Rejeitar pedidos de mapas de bits de suporte, serviço ou MID incorreto, registos incompletos ou malformados e respostas negativas. Preservar padrões de bits originais sem presumir sinal, escala ou conclusão do monitor. Evitar resultados falsos de aprovação ou reprovação.
- Seis novas regressões testam integração do analisador, dados em bruto, identificadores repetidos, várias ECU, truncagem, respostas negativas e separação dos mapas de bits de suporte.
- Apenas descodificação CAN sem ligação. Os métodos de monitorização em tempo real permanecem explicitamente indisponíveis. Faltam formatos anteriores, descoberta de MID, tabela verificada de unidades e escalas, associação à sessão, hardware e apresentação.
- Sem novas dependências, escritas ou alterações ao transporte. Pendentes formatação oficial com versão fixada, CI e Clippy em Windows/Linux, RED/GREEN compilados e revisão independente.

## Seguimento — páginas de capacidades e subconjunto inicial de escalas

- Em 23ef7a55 foram acrescentadas quatro funções de regressão das páginas de suporte. Cobrem mapas por ECU, continuação, limites da última página, serviço ou página incorreta, dados incompletos e resposta negativa.
- Escalas iniciais — 0A (0,122 mV/bit), 0C (0,01 V/bit), 10 (1 ms/bit sem sinal), 16 (0,1 °C/bit menos 40 °C), 24 (contagens) e 90 (1 ms/bit com sinal). Preservam-se os dados originais do valor e de ambos os limites. Informação conferida com [GM GMLAN Mode 06 definitions, page 1](https://gsi.ext.gm.com/gmspo/mode6/pdf/GM%20CAN%20mode%20%2406%20data%20final_dm.pdf#page=1) e [obd2-rs UAS documentation](https://docs.rs/obd2-rs/latest/src/obd2_rs/units.rs.html). Não se importaram código nem catálogos de terceiros. Este subconjunto não constitui a tabela SAE J1979-DA completa.
- A relação numérica não determina aprovação ou reprovação, pois não comprova limites aplicáveis, conclusão do monitor ou sessão ativa. Escalas desconhecidas ou ainda por implementar devolvem None. Limites invertidos são comunicados separadamente. Cinco novas funções de regressão cobrem unidades, desvios, sinal das três palavras, limites inclusivos, escalas por implementar e evidência desde a análise à aplicação da escala. Total de 15 novas funções de teste neste PR.
- Continua limitado ao funcionamento sem ligação. Faltam descoberta sequencial, tabela completa de escalas verificada, significado dos limites e da conclusão por monitor, E/S em tempo real, Slint, validação física, nova CI no HEAD exato e revisão.

## Regressão no Clippy 1.100.0

Na execução sem interface 46741468252, tarefa Linux 142979721528, chunks_exact_to_as_chunks bloqueou a revisão anterior devido à largura constante de nove bytes por registo. Substituir a iteração dinâmica por as_chunks::<9>(), rejeitar explicitamente resto não vazio e vetor de registos vazio e decompor diretamente os registos de tamanho fixo. Mantiveram-se os casos de comprimento inválido e de vários registos. Sem supressão de avisos. Falta validar a nova revisão exata. Os avisos anteriores do manifesto sem relação com a alteração foram preservados.

## Seguimento — descoberta sequencial limitada

- Acrescentar um inventário de monitores sem ligação. Começar pelo MID 00 e aceitar apenas a página seguinte indicada e exatamente as ECU que anunciaram continuação. Rejeitar respostas em falta ou adicionais e páginas incorretas sem alterar evidência anterior. Os monitores por consultar permanecem desconhecidos. Máximo de oito páginas, sem regresso ao início em E0. Cabe ao chamador garantir explicitamente a origem na mesma sessão. Sem envio automático ou alegação de ligação em tempo real.
- Três funções de regressão abrangem continuação independente por ECU, falha atómica e nova tentativa e limites da última página. Total de 18 novos testes em #98. Reutilizar os princípios do inventário de PID existente sem importar outra implementação. A revisão anterior 846fb9ec passou Headless Core em Windows/Linux. A nova revisão exige evidência atualizada.
