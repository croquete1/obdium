# PR #88 — Sincronização da apresentação em Slint

[English](2026-12-05-slint-presentation-sync.md)

**Data** — 5 de dezembro de 2026. **Estado** — IN_PROGRESS, sem integração em `main`.

O ramo `feat/native-diagnostic-presentation` do PR #88 foi sincronizado com a revisão atual `6ea9f848a3495353a351344ade9fecd65ee36dbf` do PR #83 por integração normal `4ded9ffea8f9c8585adee6d53c99334d66c33bd3`. A diferença em relação a essa base continua limitada a dez caminhos de apresentação, acessibilidade e testes básicos do processo de trabalho sem ligação. Não se utilizou hardware ou veículo.

No HEAD exato `4ded9ffea8f9c8585adee6d53c99334d66c33bd3` passaram CI `47450353092`, House Rules `47450353060` e verificação prévia Rust format `47450353053`. Na pré-visualização Slint `47450353050` passaram as verificações de dependências Linux, Clippy, testes e compilação de distribuição. O teste da janela nativa Windows passou. AT-SPI Linux falhou imediatamente em `wait_for_window()` porque `application.clear_cache()` referenciou `application` antes de existir esse valor. O teste Linux X11 seguinte não foi executado após esta falha.

A correção proposta retira a chamada à cache fora do âmbito da variável. Passam localmente a compilação Python, a bateria Python do repositório (11/11), House Rules e `git diff --check`. A CI da revisão exata da correção continua pendente.

F22.04/F22.05 permanecem parciais. Faltam novos testes AT-SPI e X11 Linux, revisão independente, aceitação do foco visual e do leitor de ecrã completo, paridade da aplicação, migração de dados e evidência do instalador e da reversão. O PR #88 continua em rascunho e Tauri operacional.
