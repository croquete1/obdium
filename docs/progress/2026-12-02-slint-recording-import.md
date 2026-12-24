# Importação de gravações no Slint — 2026-12-02

[English](2026-12-02-slint-recording-import.en.md)

**Estado:** IN_PROGRESS (candidata F22.06)

**PR draft:** [#128](https://github.com/croquete1/obdium/pull/128)

**Claim:** [issue #26](https://github.com/croquete1/obdium/issues/26#issuecomment-7344516825)

**Branch/commit:** `codex/slint-recording-summary` / `57e23b45be202ec4530087ad5561c3b5fc512e93`

**Base empilhada:** PR #126, HEAD `0410f5b42090604f6b6cc905e178cc2b6c821943`
**Main observado:** `b661da9930f1db7d139c3de1d0a53bee8aa0ff92`; não é antecessor desta stack.

## Alteração

A pré-visualização Slint importa, por escolha explícita do utilizador, uma gravação JSON existente. O parser valida estritamente o esquema já escrito pelo core, aceita os cinco `request_type` atuais, limita a leitura a 16 MiB e a 100.000 entradas e conta incrementalmente, sem guardar a coleção de registos. A interface mostra apenas o total de registos e quantos campos `response` estão vazios ou não vazios, em inglês ou PT-PT.

A importação não altera nem copia o ficheiro, não persiste conteúdo, não mostra pedidos/respostas/VIN/identificadores de adaptador, não ativa replay e não abre comunicação com adaptadores ou ECUs. Não foi adicionada dependência. Tauri permanece a aplicação operacional e a via de rollback.

## Regressões e validação local

No Windows, no commit de código acima:

- `cargo fmt --manifest-path experiments/slint-preview/Cargo.toml --all -- --check` — passou.
- `cargo clippy --manifest-path experiments/slint-preview/Cargo.toml --locked --all-targets -- -D warnings` — passou.
- `cargo test --manifest-path experiments/slint-preview/Cargo.toml --locked` — 71 testes passaram, incluindo limites, esquema inválido, tipos de comando, privacidade e preservação byte a byte da gravação.
- `cargo build --manifest-path experiments/slint-preview/Cargo.toml --release --locked` — passou.
- Executável release com `--smoke-test` — passou; janela e rótulos bilingues, sem seletor de ficheiro, enumeração de hardware ou operação automóvel.
- `git diff --check` — passou.

Validação Linux local pelo contentor Docker, com snapshot de código read-only e Cargo offline:

- Backend: 285 testes de biblioteca, 9 testes bridge e build release passaram.
- Slint: 71 testes, build release, fronteira de dependências e smoke X11/Xvfb passaram.
- House Rules: 10 testes e checker estrutural passaram.
- O Xvfb registou aviso de D-Bus de sessão indisponível ao observar definições de desktop; o smoke da janela terminou com sucesso.

CI hospedada de #128 aguarda conclusão no HEAD exato. Nenhum ensaio com adaptador ou veículo foi executado.

## Aceitação ainda aberta

Esta entrega cobre uma fatia de F22.06, não paridade ou cutover. Ficam pendentes revisão independente, CI hospedada exata, acessibilidade por teclado/leitor de ecrã, inspeção visual autenticada, layout de recursos empacotados, migração de SQLite/histórico VIN/PIDs personalizados, instalação/upgrade e ensaio de rollback. Coordenar a stack com o `main` atual antes de qualquer promoção. Não remover Tauri nem marcar F22 como concluída.

## Seguimento — checks hospedados e inspeção Windows (HEAD `9d93320`)

Os checks hospedados terminaram com sucesso no HEAD exato `9d93320e2249377eb767ab97a84b49bcaea89acb`: CI `46880800009` (Windows, Linux e sintaxe JavaScript), Slint preview `46880564974` (Windows, Linux e formato), Governance contract `46880565251` e Rust format preflight `46880800182`. Estes resultados não incluem commits posteriores.

Na janela real do preview Windows, a navegação por Tab chegou ao seletor de idioma e ao botão da demonstração sintética. Enter iniciou e parou apenas dados sintéticos; a sessão nativa permaneceu desligada. PT-PT e inglês alternaram e o inglês foi restaurado. O leitor de ecrã não foi testado. A amostra de rotação sem valor continuou a mostrar `Unavailable` neste HEAD.

O seletor nativo de gravações abriu, mas não foi possível concluir a seleção/importação manual do ficheiro sintético. Portanto, o fluxo interativo do importador permanece por validar; a evidência continua limitada aos testes do parser e ao smoke release, que não abre o diálogo. A inspeção não abriu portas, não enviou pedidos ao veículo e não usou adaptador físico.

O PR permanece draft. A stack ainda não foi reconciliada com `main`; revisão independente, migração de dados históricos, aceitação de leitor de ecrã, recursos empacotados, instalação/upgrade e rollback continuam pendentes.
