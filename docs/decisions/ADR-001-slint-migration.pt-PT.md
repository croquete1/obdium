# ADR-001 — Migração da aplicação de computador para Slint nativo

[English · original](ADR-001-slint-migration.md) · [Documentação](../README.pt-PT.md)

Tradução do registo histórico. Os estados e referências à branch principal correspondem às datas indicadas.

Estado proposto para revisão independente. O proprietário autorizou a migração em 27/11/2026. Este PR não se aprova a si próprio nem altera a aplicação em execução. Base da main: 314fa378b4de35cd9c44a6bc2df2aab9dddefa11. No PR #13, revisão cc3046abfe1e5e7811ea8d8c7aed32178d7816bc, passaram a CI 45972903586 e as House Rules 45972903417. Manter separados os PRs existentes, integrar individualmente as correções revistas e atualizar a base antes de extrair código partilhado.

## Plataformas ativas em 01/12/2026

Windows e Linux são os alvos de desenvolvimento e aceitação. O desenvolvimento para macOS Intel/ARM, a validação em infraestrutura alojada e a distribuição de novas versões estão suspensos, sem aprovação nem remoção definitiva. Preservar o código portável e a evidência histórica. Após a sincronização, aplicar o mesmo âmbito à pré-visualização e ao núcleo extraído. Manter X11/Wayland e todos os critérios aplicáveis de segurança, licenciamento, paridade e instalação. Retomar macOS apenas através de uma alteração de âmbito dedicada e revista, com nova evidência de aceitação.

## Base verificada

- backend/Cargo.toml contém um pacote Rust com Tauri 2, tauri-build, extensões de shell, sistema de ficheiros e diálogos, SQLite, serialport, Tokio e outras bibliotecas do núcleo.
- frontend/index.html, os ficheiros CSS de layout e estilos e scripts/main.js, events.js, features.js e settings.js usam JavaScript simples, sem React. A árvore observada não contém package.json.
- backend/src/lib.rs é um ponto de partida para separar a lógica de diagnóstico. Ainda falta demonstrar que o núcleo compila sem Tauri. main.rs, bridge/events.rs, bridge/mod.rs e stats.rs integram eventos, janelas ou o ambiente de execução do Tauri. A inicialização dos dados VIN e a resolução de recursos dependem do arranque da aplicação. Os caminhos relativos do SQLite representam um risco conhecido.
- .github/workflows/ci.yml compila Rust em Linux/Windows/macOS e verifica JavaScript. publish.yml mantém o empacotamento anterior. Preservar as verificações obrigatórias. Até à sua substituição, os novos testes nativos complementam os existentes. Não fazer commits diretos na main.

## Decisão e âmbito

A solução prevista usa uma interface declarativa .slint compilada para Rust, serviços de aplicação tipados em Rust, o núcleo de diagnóstico existente, SQLite e os recursos atuais. Usar Winit nativo em Windows, macOS, X11 e Wayland, respeitando a suspensão indicada acima. Começar com renderização por software e avaliar a GPU apenas com medições. A interface nativa distribuída exclui Qt, WebView, React, Node e Python. Os scripts Python de manutenção não são dependências do produto. Sem rede, conta, subscrição ou telemetria obrigatórias. Manter GPL-3.0.

A versão candidata do Slint é 1.19.1, fixada exatamente para execução e compilação. Os metadados publicados indicam Rust 1.95 e a opção GPL-3.0-only. O Rust 1.100.0 da CI excede o mínimo indicado. Continuam obrigatórias as verificações das dependências transitivas, licenças, vulnerabilidades e compilações com lockfile fixo. Não adquirir licença comercial. Avaliar a árvore completa e as condições de distribuição antes da ativação.

Fontes: [perguntas frequentes](https://slint.dev/faqs), [funcionalidades Cargo](https://docs.slint.dev/latest/docs/rust/slint/docs/cargo_features/), [Winit](https://docs.slint.dev/latest/docs/slint/guide/backends-and-renderers/backend_winit/), [Slint 1.19.1](https://docs.rs/crate/slint/1.19.1/source/Cargo.toml) e [slint-build 1.19.1](https://docs.rs/crate/slint-build/1.19.1).

## Arquitetura e aceitação por etapas

| ID | Trabalho | Aceitação |
| --- | --- | --- |
| F22.01 | Governação e ADR | PR dedicado e revisto sem enfraquecer as regras. Coordenar F07/F12/F13 e os PRs abertos. |
| F22.02 | Prova isolada | Executável nativo separado, versões fixas de execução e compilação, lockfile versionado, fmt/clippy/test/build nos três sistemas do plano original, sem envio de comandos ao veículo. Demonstrar arranque e navegação por teclado. Preservar a compilação anterior. |
| F22.03 | Extração do núcleo | Separar o núcleo do binário e do script de compilação específicos de Tauri. Não duplicar lógica PID/DTC/protocolo. Confirmar com cargo tree a ausência de Tauri nas dependências do núcleo nativo. Preservar regressões e dados de teste SQLite. Coordenar #4–#13 antes de alterar fontes partilhadas. |
| F22.04 | Serviços da aplicação | Um processo de trabalho por sessão, comandos e eventos limitados, prazo monotónico, cancelamento e geração, estados e erros tipados. Não bloquear a interface. Testar reprodução determinística e respostas tardias. A interface nunca autoriza escritas. |
| F22.05 | Paridade de leitura | Descoberta de adaptadores, seleção dos nove protocolos com evidência, ligação e desligamento, valores e gráficos em tempo real, estados DTC, prontidão, quadro congelado, VIN, demonstração, reprodução, PIDs personalizados e terminal só de leitura. Manter capacidades reais, distinguir ausência e dados desatualizados de zero e identificar a demonstração. |
| F22.06 | Persistência e utilização | Raízes explícitas para dados e recursos em todos os sistemas. Reutilizar SQLite, gravações e definições. Migração transacional com cópia de segurança e restauro sem perda. PT-PT/EN, unidades, validação por teclado, foco e leitor de ecrã, contraste e adaptação ao tamanho da janela. |
| F22.07 | Operações sensíveis | Revisão independente, autorização no backend, confirmação explícita, condições prévias por destino e nenhuma repetição automática. Testar confirmações e erros. Sem ações físicas na CI. |
| F22.08 | Empacotamento e qualidade | Matriz nativa com lockfile fixo, verificação rápida de formatação, auditoria de segurança e licenças, instalação limpa e atualização em Windows/Linux, incluindo X11/Wayland. macOS suspenso. Diálogos nativos, arranque offline, comparação de arranque, RSS, CPU e atualização de gráficos, reversão. Não publicar sem autorização. |
| F22.09 | Transição | Verificar paridade funcional e de migração, revisão humana e testes físicos aplicáveis. Alterar a opção predefinida só após aceitação. Remover depois a compilação Tauri, extensões, IPC, WebView, frontend e verificações JS obsoletas num PR separado e revisto, com equivalentes nativos. Preservar a versão anterior e cópias dos dados sem reescrever o histórico. |

## Segurança, compromissos e riscos

Medir antes de declarar ganhos de desempenho. Slint fornece ferramentas de interface. Implementar e testar explicitamente os gráficos, instaladores, transporte série e migrações de bases de dados. Manter a interpretação de protocolos e a política em Rust, fora das expressões .slint. A interface recebe instantâneos limitados com identificação da sessão. Nunca apresentar amostras antigas como novas. Sem comandos em bruto ou operações sensíveis nas ECUs no protótipo. Testar leitores de ecrã e diálogos de ficheiros do sistema sem presumir paridade com WebView.

F13 é independente e requer transportes, permissões e testes próprios de cada plataforma móvel. Para permitir a reversão, preservar o executável anterior e os dados originais do utilizador. Não alterar silenciosamente os caminhos dos dados.

À data da proposta, as issues estavam desativadas no fork. O PR dedicado servia de reserva até à ativação pelo proprietário. A CI verde é necessária e não constitui aprovação independente. Esta decisão não autoriza lançamentos, serviços pagos, alterações à proteção de branches ou operação física de veículos.

## Atualização da evidência de 29/11/2026

A main `6c0ecbb472ee0c438c575404ed15cbc8761f5989` contém a experiência sem interface #49, independente desta decisão e autorizada pelas regras de testabilidade do núcleo. Na revisão `d554c1629c2435416f9a15a0d2c6f4cab7b64378` passaram a CI sem interface 46292887086, a CI de computador 46292887064/46292887124, Rustfmt e House Rules. Em Linux passaram 123 testes da biblioteca e dois de integração. Na main passaram a CI 46295138664, Rustfmt 46295138589 e House Rules 46295138554.

O resultado demonstra viabilidade parcial de F22.03. A extração canónica continua em aberto. O #39 foi substituído e encerrado, o #15 histórico continua em rascunho e a interface em execução mantém-se. A regra 33 exige revisão humana final pelo mantenedor e aprovação explícita deste diff de governação. A exceção de mantenedor único não se aplica. Sem aprovação física, de distribuição ou de transição.

## Atualização da prioridade de 30/11/2026

O mantenedor pediu expressamente que a migração nativa avançasse antes de outras correções específicas da aplicação anterior. F22 passa a ser o pré-requisito prioritário para concluir o empacotamento F01 e aceitar a CI nativa. Preservar o comportamento de leitura, as correções de segurança e as provas de regressão. Manter as verificações anteriores até à aceitação de F22.09 sem investir num novo processo de publicação para a aplicação anterior. Transportar para as fronteiras nativas tipadas as garantias de propriedade da sessão do #68 e as regressões de atualidade dos DTC e gráficos dos #70/#72. O pedido de migração por si só não justifica encerrar ou integrar esses PRs. Continuam obrigatórias a aprovação do diff final de governação, a CI nativa, a auditoria de dependências, a paridade, o empacotamento e a aceitação física aplicável.
