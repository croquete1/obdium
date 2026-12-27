# F22.05 — PIDs personalizados Mode 01 sujeitos ao inventário

**Estado:** IN_PROGRESS · [issue #26](https://github.com/croquete1/obdium/issues/26) · [PR #474](https://github.com/croquete1/obdium/pull/474) (rascunho) · sem validação física

## Âmbito

A interface antiga aceita PIDs personalizados Mode 01 e DIDs Mode 22. A pré-visualização nativa e o núcleo tipado partilhado só suportavam Mode 22. Esta fatia acrescenta Mode 01 à leitura individual e ao monitor temporário existente.

Uma leitura Mode 01 só fica disponível após um inventário completo de PIDs na sessão de diagnóstico atual. A sessão seleciona apenas ECUs cujo inventário indique explicitamente suporte para o PID escolhido. Os identificadores reservados aos blocos de suporte (`00`, `20`, `40`, `60`, `80`, `A0`, `C0`, `E0`) não são aceites como PIDs de dados. Uma nova verificação de capacidades invalida a evidência do inventário; a pré-visualização explica que as leituras personalizadas Mode 01 usam o inventário concluído e que as outras leituras exigem nova verificação. Mode 22 continua a exigir a verificação CAN clássico atual.

O tipo do comando fixa o serviço e a largura do identificador. A resposta exige o cabeçalho exato `41 PID` ou `62 DID`, a quantidade esperada de bytes e uma origem autorizada. As respostas negativas conservam o NRC; as pendentes falham sem repetição. Os nomes, as fontes, as fórmulas e as escalas introduzidos pelo utilizador não são verificados. O monitor mantém o limite de 32 definições, serializa os pedidos e não guarda definições nem resultados.

## Regressões acrescentadas

- Largura do identificador Mode 01, identificadores dos blocos reservados e avaliação da fórmula.
- Confirmação exata do PID, rejeição de PID diferente e tratamento de resposta negativa ou pendente.
- Formato fixo do comando, gate do inventário atual, seleção de suporte por ECU e separação da verificação atual.
- Preservação do inventário durante leituras personalizadas e identidade de definições nos dois modos.
- Validação do formulário Slint e estados bilingues do inventário e do suporte.

## Verificação

No Windows local passaram `cargo fmt --manifest-path backend/Cargo.toml --all -- --check`, `cargo fmt --manifest-path experiments/slint-preview/Cargo.toml --all -- --check`, `git diff --check`, `cargo test --manifest-path experiments/slint-preview/Cargo.toml --locked --features test-support` (214 testes, zero falhas) e `cargo build --manifest-path experiments/slint-preview/Cargo.toml --locked --features test-support`. A smoke local da janela Slint passou com um perfil de atualização sintético temporário; `UpgradeProfile.verify()` confirmou que os dados de teste não mudaram.

No commit de implementação `59dd4985629f7bfca59b26bb7482f3c85ecd6d2c`, passaram a [CI Windows/Linux](https://github.com/croquete1/obdium/actions/runs/52093795848), a [pré-visualização Slint em Windows/Linux](https://github.com/croquete1/obdium/actions/runs/52093795830), a [instalação DEB/RPM](https://github.com/croquete1/obdium/actions/runs/52093795786), o [núcleo headless](https://github.com/croquete1/obdium/actions/runs/52093795717), [House Rules](https://github.com/croquete1/obdium/actions/runs/52093795736), a [formatação Rust](https://github.com/croquete1/obdium/actions/runs/52093795777) e a [evidência da main](https://github.com/croquete1/obdium/actions/runs/52093795897). A smoke Slint passou nos dois sistemas; em Linux passou também AT-SPI, X11 e Wayland, e em Windows passaram NSIS, MSI e UI Automation.

O HEAD anterior `5f7102a541044d62c01be24159f0d2b734bc7012` expôs uma expectativa PT-PT obsoleta no teste de resposta pendente do modo 22. A mensagem já era genérica para PIDs personalizados; a expectativa foi alinhada em `59dd4985`. A alteração documental atual continua sujeita aos gates no HEAD final do PR.

## Limites e próximos gates

O PR #474 permanece em rascunho até a CI do HEAD final e a auditoria final do diff. A exceção limitada de mantenedor único em `AGENTS.md` exige registo explícito da indisponibilidade de revisor independente, auditoria, evidência, limitações e reversão; não dispensa nenhum outro gate. F22.05, a aceitação independente e a migração de produção F22.09 continuam incompletas. Não foi usado adaptador nem veículo. A validação física fica para o fim.
