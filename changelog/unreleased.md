# Por publicar · Unreleased

[Histórico · Changelog](README.md) · [English](#english)

## Português

Seleção de alterações já integradas em `main`. Ainda sem versão atribuída.

### Aplicação

- **Gráficos** — ao mudar de sensor, o eixo passa a indicar a unidade do novo sensor. [#247](https://github.com/croquete1/obdium/pull/247)
- **Preferências** — a aplicação recupera de definições inválidas e verifica a velocidade da porta série antes da ligação automática. [22fbaa26](https://github.com/croquete1/obdium/commit/22fbaa26)
- **Segurança** — a interface Tauri passou a aplicar uma política de segurança de conteúdos (CSP). [#217](https://github.com/croquete1/obdium/pull/217)

### Núcleo de diagnóstico

- A leitura de uma sonda de oxigénio de banda estreita conserva a tensão válida quando o campo de correção de combustível não é utilizado. [#95](https://github.com/croquete1/obdium/pull/95)
- O núcleo ganhou uma sessão de diagnóstico só de leitura sem interface gráfica e um importador limitado de definições ODX/PDX. A cobertura depende do perfil e da validação de cada veículo. [#190](https://github.com/croquete1/obdium/pull/190) · [#166](https://github.com/croquete1/obdium/pull/166)

## English

Selected changes merged into `main` and awaiting a release version.

### Desktop

- **Graphs** now update the axis unit when you switch sensors. [#247](https://github.com/croquete1/obdium/pull/247)
- **Preferences** recover from invalid settings. Automatic connections check the serial speed before use. [22fbaa26](https://github.com/croquete1/obdium/commit/22fbaa26)
- **Security** — the Tauri interface now enforces a Content Security Policy (CSP). [#217](https://github.com/croquete1/obdium/pull/217)

### Diagnostic core

- Narrowband oxygen sensor readings retain valid voltage when the fuel trim field is unused. [#95](https://github.com/croquete1/obdium/pull/95)
- The core now includes a headless, read-only diagnostic session and a restricted ODX/PDX definition importer. Coverage depends on the profile and vehicle validation. [#190](https://github.com/croquete1/obdium/pull/190) · [#166](https://github.com/croquete1/obdium/pull/166)
