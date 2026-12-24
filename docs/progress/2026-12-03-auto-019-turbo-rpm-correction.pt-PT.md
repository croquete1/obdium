# AUTO-019 — Correção da velocidade de rotação do turbocompressor (2026-12-03)

[English](2026-12-03-auto-019-turbo-rpm-correction.md)

IN_PROGRESS, rascunho #132. F03.08/F05.01, #21/#26/#33. Base da main b661da9930f1db7d139c3de1d0a53bee8aa0ff92. Ver [AUTO-019 evidence](../lessons-learned/2026-12-02-turbocharger-rpm-pid74.md).

Substituir o cálculo sobre os dois primeiros bytes pela validação dos cinco bytes exatos do PID 74, bits independentes de suporte e palavras big-endian multiplicadas por 10 rpm. Bloquear bits de suporte desconhecidos no perfil documentado. O canal escalar anterior devolve apenas A, nunca B em substituição. O novo método de consulta do par distingue zero válido de indisponibilidade para cada sensor. Preservar o nome do cartão anterior por compatibilidade. Faltam designações explícitas A/B e proveniência por ECU e sessão na integração nativa. Sem novos pedidos físicos, dependências ou sondagens automáticas.

A regressão criada com porta série simulada abrange valores A/B, zero válido, ausência do escalar anterior quando só B tem suporte, extremo aritmético superior, indicadores reservados, truncagem, NO DATA e sequência de comandos. Sem execução local. Regra 22 — Rust/rustfmt fixados e Docker indisponíveis. Usar formatação e CI remotas existentes e manter o rascunho até obter resultados e revisão. Coordenar com #96 (outros métodos de escape) e a migração nativa #26. Sem alterações aos ramos ativos, integração ou conclusão de itens do plano. Para reverter, desfazer o commit funcional e preservar a evidência.
