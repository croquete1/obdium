# Por publicar · Unreleased

[Histórico · Changelog](README.md) · [English](#english)

## Português

Seleção de alterações já integradas em `main`.

### Aplicação

- Ao mudar de veículo, a vista Tauri limpa os dados anteriores. A opção de ocultar parte do VIN passa a ter efeito imediato. [#356](https://github.com/croquete1/obdium/pull/356)
- Os gráficos e o suporte de PID acompanham a ligação ativa. [#377](https://github.com/croquete1/obdium/pull/377)
- Pode acompanhar a tensão e a razão de equivalência dos sensores de oxigénio em gráficos separados. As respostas incompletas deixam uma lacuna. [#380](https://github.com/croquete1/obdium/pull/380)
- **Gráficos** — ao mudar de sensor, o eixo passa a indicar a unidade do novo sensor. [#247](https://github.com/croquete1/obdium/pull/247)
- **Preferências** — a aplicação recupera de definições inválidas e verifica a velocidade da porta série antes da ligação automática. [22fbaa26](https://github.com/croquete1/obdium/commit/22fbaa26)
- **Segurança** — a interface Tauri passou a aplicar uma política de segurança de conteúdos (CSP). [#217](https://github.com/croquete1/obdium/pull/217)

### Núcleo de diagnóstico

- As leituras de massa de ar conservam os dados válidos que se parecem com um cabeçalho CAN e rejeitam respostas ambíguas. [#391](https://github.com/croquete1/obdium/pull/391)
- A escala de base do caudal de ar deixou de aparecer como um limite máximo de zero. [#399](https://github.com/croquete1/obdium/pull/399)
- Os contadores de distância e tempo rejeitam respostas CAN incompletas ou ambíguas. [#438](https://github.com/croquete1/obdium/pull/438)
- Os sensores de oxigénio convencionais preservam a tensão válida quando a correção de combustível está indisponível ou os dados se parecem com um cabeçalho CAN. [#388](https://github.com/croquete1/obdium/pull/388)
- A leitura do VIN rejeita respostas incompletas ou ambíguas. Após uma perda de ligação, o adaptador nativo exige nova sondagem antes de usar as capacidades das ECU. [#354](https://github.com/croquete1/obdium/pull/354) · [#360](https://github.com/croquete1/obdium/pull/360)
- A leitura de uma sonda de oxigénio de banda estreita conserva a tensão válida quando o campo de correção de combustível não é utilizado. [#95](https://github.com/croquete1/obdium/pull/95)
- O núcleo ganhou uma sessão de diagnóstico só de leitura sem interface gráfica e um importador limitado de definições ODX/PDX. A cobertura depende do perfil e da validação de cada veículo. [#190](https://github.com/croquete1/obdium/pull/190) · [#166](https://github.com/croquete1/obdium/pull/166)

## English

Selected changes merged into `main`.

### Desktop

- When you switch vehicles, the Tauri view clears the previous vehicle’s details. VIN masking changes now take effect immediately. [#356](https://github.com/croquete1/obdium/pull/356)
- Charts and PID support now follow the active connection. [#377](https://github.com/croquete1/obdium/pull/377)
- You can chart oxygen sensor voltage and equivalence ratio separately. Incomplete replies leave a gap. [#380](https://github.com/croquete1/obdium/pull/380)
- **Graphs** now update the axis unit when you switch sensors. [#247](https://github.com/croquete1/obdium/pull/247)
- **Preferences** recover from invalid settings. Automatic connections check the serial speed before use. [22fbaa26](https://github.com/croquete1/obdium/commit/22fbaa26)
- **Security** — the Tauri interface now enforces a Content Security Policy (CSP). [#217](https://github.com/croquete1/obdium/pull/217)

### Diagnostic core

- Mass airflow readings preserve valid data bytes that resemble a CAN header and reject ambiguous replies. [#391](https://github.com/croquete1/obdium/pull/391)
- The default airflow scale no longer appears as an explicit maximum of zero. [#399](https://github.com/croquete1/obdium/pull/399)
- Distance and time counters now reject incomplete or ambiguous CAN replies. [#438](https://github.com/croquete1/obdium/pull/438)
- Conventional oxygen sensors retain valid voltage readings when fuel trim is unavailable or data bytes resemble a CAN header. [#388](https://github.com/croquete1/obdium/pull/388)
- VIN reads reject incomplete or ambiguous replies. After a lost connection, the native adapter requires a new probe before using ECU capabilities. [#354](https://github.com/croquete1/obdium/pull/354) · [#360](https://github.com/croquete1/obdium/pull/360)
- Narrowband oxygen sensor readings retain valid voltage when the fuel trim field is unused. [#95](https://github.com/croquete1/obdium/pull/95)
- The core now includes a headless, read-only diagnostic session and a restricted ODX/PDX definition importer. Coverage depends on the profile and vehicle validation. [#190](https://github.com/croquete1/obdium/pull/190) · [#166](https://github.com/croquete1/obdium/pull/166)
