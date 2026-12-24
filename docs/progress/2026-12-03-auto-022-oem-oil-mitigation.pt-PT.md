# AUTO-022 — Rejeição de medições de óleo do fabricante sem validação (2026-12-03)

[English](2026-12-03-auto-022-oem-oil-mitigation.md)

Estado IN_PROGRESS / rascunho #136. Parte de #21/#24/#26/#33, F03.07/F05.01/F10.01–03. Base da main b661da9930f1db7d139c3de1d0a53bee8aa0ff92. Ver [AUTO-022 evidence](../lessons-learned/2026-12-03-oem-did-provenance.md).

Os três métodos anteriores com identificadores fixos do fabricante devolviam medições de óleo presumidas sem perfis de ECU verificados. Desativar apenas os pedidos automáticos desses métodos e preservar a estrutura da API e dos eventos anteriores com escalares indisponíveis. Neste caso NoData indica medição indisponível sem comprovar falta de suporte da ECU. Preservar a temperatura do óleo normalizada 01/5C, agora com validação exata do cabeçalho positivo e de um único byte de dados. Sem novos comandos ao veículo, dependências, dados de perfis, permissões ou alterações ao transporte. A interface mantém a representação anterior de indisponibilidade. A apresentação tipada de perfil por verificar e o registo de fabricantes constituem trabalho separado.

Regressões criadas na simulação de porta série existente
- unverified_oem_oil_methods_do_not_dispatch_or_consume_replies verifica os três percursos públicos do fabricante, a ausência de escritas e consumo de respostas e uma leitura normalizada legítima de óleo posterior.

- standard_oil_temperature_requires_exact_positive_payload verifica zero válido, PID incorreto, dados em falta ou em excesso, ausência explícita de dados e bytes exatos do comando normalizado. Mantém-se a regressão de proveniência dos dois sensores.

Verificaram-se a main exata, a base do PR #136, o âmbito anterior de #80, a simulação existente e a API checked_pid_data. O ambiente local não dispõe de Rust 1.100.0, rustfmt ou Docker. A verificação prévia de formatação e CI remotas existentes constituem a alternativa autorizada e devem validar a proposta exata. Exceção da regra 22 — proposta apenas formatada manualmente, a manter como rascunho bloqueado. Sem execução local de RED/GREEN Rust, Clippy, compilação Windows/Linux ou testes de hardware. Sem alegações de revisão independente, integração ou conclusão de itens do plano. A origem é o núcleo atual da main. Transportar esta correção para a extração nativa partilhada antes de integrar. Nenhum ramo Codex alterado. O registo tipado nativo em tempo real não ativa medições de óleo específicas do fabricante. Excluir alternativas automáticas e reativação até rever a evidência do perfil do fabricante.

Reverter o commit da aplicação reporia as correspondências inseguras anteriores. Preferir uma substituição corrigida e revista a reativar essas correspondências. Preservar a nota técnica.
