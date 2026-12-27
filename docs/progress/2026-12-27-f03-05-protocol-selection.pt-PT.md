# F03.05.01–02 — seleção e confirmação de protocolo

**Estado:** DONE para os critérios de software. A aceitação física de F03.05.12 mantém-se BLOCKED.

**Base auditada:** main `37a70052468af6bf4869417f2d8451f5c23e35b4`.

## F03.05.01 — seleção e inicialização

- `ProtocolSelection` separa seleção automática de seleção manual e mapeia 0–9 para os comandos AT SP correspondentes.
- A seleção só é guardada depois da inicialização e da confirmação exata `OK`.
- Uma falha de inicialização ou seleção termina a ligação e limpa protocolo, inventário PID 00, versão do adaptador e estado pendente.
- Os testes cobrem o mapeamento de 0–9, ACK exato, respostas falsas, falha de inicialização e limpeza da sessão.
- O [PR #11](https://github.com/croquete1/obdium/pull/11) foi integrado em `122af44d577ba210cbbe222c86373a715e2ceeff`. CI de push [46268765289](https://github.com/croquete1/obdium/actions/runs/46268765289) e House Rules [46268765296](https://github.com/croquete1/obdium/actions/runs/46268765296) passaram nesse SHA.

## F03.05.02 — configuração reportada e ECU observada

- O núcleo mantém separados a seleção pedida (`ProtocolSelection`), a configuração devolvida pelo adaptador (`ReportedProtocol`) e a evidência correlacionada de resposta ECU (`ProtocolEvidence`/inventário PID 00).
- O probe só consulta AT DPN depois de uma resposta PID 00 validada. A confirmação exige correspondência entre seleção, resposta DPN, largura CAN quando aplicável e origem/conteúdo da resposta.
- Seleções manuais divergentes, configuração automática divergente, resposta ausente ou malformada e mudanças de protocolo falham sem fallback. Falhas de atualização invalidam a evidência anterior.
- Os caminhos de leitura nativa que exigem confirmação revalidam AT DPN antes de publicar o resultado. O [PR #336](https://github.com/croquete1/obdium/pull/336) integrou a preservação de `NO DATA` na consulta AT DPN em `35ad5fda1d0b024237d7eb36b1702bb835fbc885`; CI [51831155936](https://github.com/croquete1/obdium/actions/runs/51831155936), probe headless [51831155942](https://github.com/croquete1/obdium/actions/runs/51831155942), Slint, formato e House Rules passaram nesse SHA.
- O [PR #334](https://github.com/croquete1/obdium/pull/334) distingue na apresentação a seleção pedida do protocolo reportado. O débito CAN continua identificado como reportado pelo adaptador; não é uma medição física.

## Limites

Esta auditoria confirma contratos de software e regressões sintéticas. Não demonstra compatibilidade física universal, débito medido, tempos de inicialização nem cobertura de cada serviço em veículos reais. Esses pontos permanecem no âmbito de F03.05.03–12, sobretudo F03.05.12, que exige validação humana autorizada em veículo ou bancada apropriada. Não foram enviados comandos de escrita nem usados veículos.
