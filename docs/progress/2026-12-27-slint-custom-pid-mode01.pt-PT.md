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

A formatação Rust passou para `backend/Cargo.toml` e `experiments/slint-preview/Cargo.toml`; `git diff --check` também passou. Não executei localmente testes Rust nem compilações. As verificações alojadas do PR #474 estão pendentes. O commit documental avançará o HEAD do PR, pelo que só a CI da SHA final exata estabelecerá a validação.

## Limites e próximos gates

O PR #474 continua em rascunho até passarem, na SHA exata, a CI Windows e Linux, a instalação de pacotes, o núcleo headless, House Rules, a formatação e as restantes verificações aplicáveis, seguidas de auditoria final do diff. Se não houver revisor independente qualificado, a exceção limitada para um único maintainer em `AGENTS.md` exige registo explícito no PR; não dispensa nenhum outro gate. F22.05, a aceitação independente e a migração de produção F22.09 continuam incompletas. Não foi usado adaptador nem veículo. A validação física fica para o fim.
