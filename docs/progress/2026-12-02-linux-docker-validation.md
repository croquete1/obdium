# F22.08 — Validação Linux com Docker

[English](2026-12-02-linux-docker-validation.en.md)

Data: 02/12/2026. Estado: IN_PROGRESS, evidência parcial.

## Âmbito

Foi preparado um ambiente local Ubuntu 24.04 com Rust 1.100.0 para executar os manifests Cargo existentes a partir de worktrees Windows. Antes de iniciar Docker, o wrapper cria uma cópia temporária filtrada; só essa cópia fica montada em leitura. O contexto da imagem inclui apenas o Dockerfile e o entrypoint, sem enviar a worktree inteira ao daemon. A validação fica sem rede durante compilação, testes e smoke. A busca inicial transfere dependências Cargo bloqueadas pelos lockfiles versionados. O fluxo valida backend, core-probe, preview Slint, fronteiras de dependências/fontes e House Rules quando os respetivos ficheiros existem.

## Evidência

- A implementação foi publicada no commit `7c2db1c268f1ec1e9a6cdc720051656dc0d71790`, no PR draft [#127](https://github.com/croquete1/obdium/pull/127), sobre `main` `b661da9930f1db7d139c3de1d0a53bee8aa0ff92`.
- O branch `codex/docker-linux-dev-env` foi validado com Docker Desktop em modo Linux; o estado Git da worktree de origem permaneceu inalterado.
- No candidato Slint #120 (`f880c863f55fa246f81d4b8e933244b234e48d58`), `backend/Cargo.toml` e `experiments/slint-preview/Cargo.toml` passaram metadata locked, Rustfmt, Clippy, testes e build release. Foram aprovados 277 testes da biblioteca backend, 9 testes bridge e 62 testes Slint. As verificações de fronteira de dependências e fonte canónica passaram.
- O smoke da janela Slint passou sob X11/Xvfb, incluindo guards desconectados, repetição, cancelamento, restart, dados obsoletos e shutdown.
- House Rules passou no candidato #120. O checker reportou 10 testes Python aprovados.
- No branch de trabalho sincronizado com `main` em `b661da9930f1db7d139c3de1d0a53bee8aa0ff92`, backend, core-probe, verificações de manifest/fonte e House Rules terminaram com código zero. Backend passou 166 testes de biblioteca e 7 bridge; core-probe passou os testes de biblioteca e headless. Este run foi local no Docker, não CI hospedada.
- A repetição final, após trocar a montagem da worktree por uma cópia temporária filtrada, aprovou o teste PowerShell dos filtros e confirmou que o estado Git da worktree não mudou. No branch de infraestrutura passaram 166 testes backend, 7 bridge, 166 testes core-probe, 2 headless e 11 House Rules. No candidato #120 passaram 277 backend, 9 bridge, 62 Slint e 10 House Rules, além das fronteiras e do smoke X11/Xvfb.

## Limites e trabalho pendente

Esta validação local não é CI hospedada nem prova de paridade funcional. Abrange Linux/X11/Xvfb; não valida Wayland, acessibilidade, interação real de utilizador, instalação limpa, upgrade, rollback do produto, macOS, adaptador físico ou segurança/licença completa do conjunto de dependências. O smoke em Xvfb registou aviso de ausência de sessão D-Bus para definições de desktop; a aplicação concluiu o smoke nativo com sucesso. O manifest de `core-probe` reportou dependências não usadas (`once_cell`, `regex`, `tokio`, `xz2`); os avisos foram preservados e não fazem parte deste âmbito.

A implementação Slint continua em draft e a aplicação Tauri permanece operacional. F22.08 e o cutover não estão concluídos. Ver [#26](https://github.com/croquete1/obdium/issues/26).

## Seguimento — cache de artefactos nativos

No candidato Slint #122, HEAD `2ff549ee61ea2bbdc40234729ae734a4620c327d`, a validação com o volume Cargo reutilizado falhou ao ligar a preview a uma versão anterior de `DiagnosticSessionNotice`. A mesma árvore passou num volume `target` novo. A repetição identificou dois perfis persistentes (`debug` e `release`); limpar apenas `debug` fez passar Clippy e os 76 testes Slint, mas o build release continuou a usar o artefacto antigo.

O wrapper agora limpa, antes das verificações Slint, apenas os artefactos do pacote de caminho `obdium-core-probe` nos perfis debug e release. A correção está no commit `47e7c54cbe09f9a128dbff56cdfa1ddd32ff3f00`, publicado no PR draft #127. O volume mantém as caches do registo/git; a limpeza observada removeu 891 ficheiros/261,0 MiB no perfil debug e 20 ficheiros/32,3 MiB no perfil release.

Após a correção, a validação completa com o volume partilhado passou no candidato #122: backend 305 testes + bridge 9, preview Slint 76, Rustfmt, Clippy estrito, builds release, fronteiras de dependências/fontes, smoke X11/Xvfb e 13 testes House Rules, além do checker estrutural. O smoke registou aviso de sessão D-Bus ausente no Xvfb e terminou com sucesso. `experiments/core-probe/Cargo.toml` estava ausente e foi corretamente ignorado. O snapshot continha 196 ficheiros e excluiu 3 entradas; o mount de origem ficou read-only e a worktree não mudou. A execução foi local, com fetch Cargo bloqueado seguido de validação offline, não CI hospedada.

Não foi medida uma comparação de duração; não se afirma poupança de tempo quantificada. Continua pendente a validação hospedada do novo HEAD do #127, além de instalação, upgrade, Wayland, acessibilidade, rollback e cutover do produto.

## Seguimento — testes de manutenção local

A main `4489f69c9051211abc8ff0541d4acbbe14d1cdc3` acrescentou a suite dev-maintenance ao workflow House Rules. A validação Docker offline passa a executar a mesma descoberta unittest quando a pasta está presente; se faltar o teste base, falha explicitamente, e em branches antigas sem a pasta indica SKIP. A fase fetch permanece inalterada. Cinco casos de regressão exercitam o fluxo com Cargo simulado: sucesso, falha, suite incompleta, ausência e isolamento da fase fetch. Sem execução de comandos de limpeza no host, sem dependências nem alteração dos volumes ou política de rede. Validação real Docker/PowerShell e CI deste commit pendentes.
