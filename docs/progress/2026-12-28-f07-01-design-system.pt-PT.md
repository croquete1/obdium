# F07.01 — Auditoria e sistema visual

**Estado:** IN_PROGRESS

**Issue:** [#498](https://github.com/croquete1/obdium/issues/498)

**PR draft:** [#500](https://github.com/croquete1/obdium/pull/500)

**Base:** `37a70052468af6bf4869417f2d8451f5c23e35b4`

## Auditoria

Revistas as folhas CSS do Tauri, a navegação e os layouts partilhados da pré-visualização Slint. A auditoria encontrou espaçamentos de 3–28 px sem escala, vários raios de 3–12 px, componentes sem contorno e estados de foco aplicados apenas a alguns controlos. A barra lateral Tauri mostrava ícones sem rótulo persistente; o contraste dos ícones inativos era 2,05:1 sobre o fundo, abaixo do mínimo 3:1 para elementos gráficos.

O problema de descoberta é direto: o significado dos destinos dependia de reconhecer cada desenho ou esperar pelo tooltip. Os rótulos persistentes, o estado atual explícito e uma área de foco uniforme tornam as opções e a posição atual legíveis sem inferência.

## Alterações nesta revisão

- Tokens partilhados para cores, espaçamento de 4/8/12/16/24/32 px, contornos, raios e altura de controlo no Tauri e em Slint.
- Cartões, campos, barras laterais, notificações, separadores e scrollbars passam a usar os tokens aplicáveis.
- Navegação Tauri com ícones outline existentes, rótulos visíveis, semântica `<nav>` e `aria-current="page"` sincronizado com a seleção.
- Navegação Slint com ícones SVG outline próprios, rótulos visíveis mantidos e largura ajustada para acomodar nomes longos.
- Ícone OBDium original em SVG, sem texto e com conector OBD-II estilizado e pulso diagnóstico. O mesmo SVG alimenta a janela e a marca no cabeçalho Slint; os PNG, ICO e ICNS do bundle Tauri foram regenerados com a paleta existente.
- Foco de teclado visível e uniforme; as cores inativas da navegação passam a usar texto secundário legível.
- Atualização do estado F07.01 no roadmap, ligado à issue #498.

## Consulta tipográfica

Recomendo avaliar **Inter Variable** para empacotamento offline numa revisão seguinte. O [projeto de origem](https://github.com/rsms/inter) descreve uma altura-x elevada, números tabulares e zero cortado, úteis para leitura de valores e códigos OBD. A licença publicada é [SIL Open Font License 1.1](https://github.com/rsms/inter/blob/master/LICENSE.txt), que permite empacotamento com software, mantendo a fonte e derivados sob OFL. Antes de decidir, medir o tamanho comprimido, confirmar cobertura PT-PT, validar renderização em Windows/Linux e comparar o fallback atual. Preservar uma família monoespaçada para comandos e valores crus.

Esta revisão não troca a fonte: o CSS atual referencia Montserrat sem incluir um ficheiro local e uma troca altera a identidade visual. A decisão final deve acompanhar capturas comparativas no alvo 1024×768 e revisão do proprietário.

## Evidência e gates

- A captura inline do preview nativo Slint foi observada em 1440×880: os sete destinos de navegação têm nomes visíveis e o estado desconectado identifica claramente que não houve comunicação com o veículo. A imagem não foi guardada. A tentativa de observar a vista compacta foi interrompida após a janela detetar interação do utilizador; 1024×768 e PT-PT/inglês permanecem por rever. A captura pós-alterações do Tauri abriu sem estilos no host estático local e não serve como evidência visual; não há captura Tauri válida anexada ao PR.
- Não foi executada compilação nativa: no início, `C:` tinha 21,9 GB livres, abaixo do limiar de 25 GB; no fecho foram observados 59,3 GB livres. Não foi feita limpeza de disco por esta tarefa e o aumento não foi atribuído a uma ação nossa. O binário pré-existente não corresponde a esta revisão.
- Nesta continuação, no Windows com Cargo/Rust 1.100.0 e código do HEAD `0ddc1f977489c543ca975ec827783f4f42f9dad9`, passaram `cargo build --manifest-path experiments/slint-preview/Cargo.toml --release --locked`, `cargo fmt --manifest-path experiments/slint-preview/Cargo.toml --all -- --check` e `cargo test --manifest-path experiments/slint-preview/Cargo.toml --locked` (169/169). É validação local de Windows; não demonstra Linux, teclado completo, leitor de ecrã nem layout compacto.
- `python -B scripts/ci/slint_package.py` passou no Windows. O ensaio privado verificou subsistema GUI, hashes do payload portátil, arranque nativo e migração/validação de perfil sintético num diretório temporário. Não valida MSI, upgrade real, dependências de máquina limpa, Linux nem dados de utilizadores.
- Nesta continuação, `C:` passou de 58,3 GB livres no início a 47,1 GB no fecho. A tarefa não limpou nem reclamou espaço; a redução coincidiu com os builds, e os artefactos ficaram no checkout ativo.
- A compilação Slint e a suite local já passaram. Comportamento em 1024×768, navegação por teclado, comparação PT-PT/inglês e capturas adicionais ficam pendentes no PR draft.
- No HEAD `f3d311a319cba2d86f5a8d6415aae8481faca57f`, o status remoto `ci-local/linux` está em FAILURE (`2/9 · Falhou: rules`) e `ci-local/windows` está PENDING. Nenhum tem URL de execução e a consulta de workflow runs não devolveu Actions; a causa do status Linux não foi diagnosticada, embora o verificador estrutural local tenha passado.
- No HEAD `47532b787e410ad9736b3f6e2b52d5103d808c36`, ambos `ci-local/linux` e `ci-local/windows` estão PENDING, sem URL e sem workflow run de pull_request. O verificador estrutural House Rules passou localmente neste HEAD. Estes estados não são validação hospedada.
- Sem validação física, transporte ou ECU: as alterações são exclusivamente de apresentação e não alteram comandos de diagnóstico.

## Atualização de 2026-12-28 — ícone OBDium

- `backend/icons/obdium.svg` é a fonte vetorial única. A arte é original, sem dependências nem ficheiros externos; mostra dezasseis contactos e usa `#173B46`, `#F2F7F7` e `#79CAD2`.
- Os formatos Tauri existentes foram atualizados: PNG de 32, 128 e 256 px, ICO com 16/32/48/64/128/256 px e ICNS com 16/32/64/128/256/512/1024 px. A configuração Tauri já referenciava esses caminhos e não mudou.
- O preview Slint usa o mesmo SVG como ícone da janela e junto à marca no cabeçalho. A compilação completa tentou substituir `obdium-slint-preview.exe` que estava aberto e falhou com Windows `Acesso negado (os error 5)`; a janela existente não foi fechada nem manipulada.
- Validação do asset: SVG XML válido; dimensões das três PNG verificadas; cabeçalhos, offsets e frames PNG dos seis tamanhos ICO e sete tamanhos ICNS verificados. Não foi executado o empacotador Tauri, que não está instalado neste ambiente.
- Após a alteração do ícone, passaram `cargo check --manifest-path experiments/slint-preview/Cargo.toml --release --locked`, `cargo fmt --manifest-path experiments/slint-preview/Cargo.toml --all -- --check` e `cargo test --manifest-path experiments/slint-preview/Cargo.toml --locked` (169/169). Isto valida a integração compilada e os testes do preview, mas não substitui nem confirma visualmente a janela que já estava aberta.
- `python -B scripts/check_house_rules.py` passou. A suite geral `python -B -m unittest discover -s scripts/tests -p 'test_*.py' -v` não passou: 416 testes, 188 falhas, 60 erros e 5 ignorados. Casos representativos exigem WSL `/bin/bash` e `sha256sum`, ausentes neste Windows; não foi possível classificar a suite completa como baseline.
- O ícone não conclui F07.01 nem F22.09. Continuam pendentes Linux, CI hospedada, teclado/leitor de ecrã, 1024×768 e validação de pacote Tauri.

## Próximos gates

1. Verificar no Windows e Linux os assets SVG, a compilação Slint, navegação por teclado e layout a 1024×768.
2. Anexar capturas da UI própria ao PR, sem adicionar imagens temporárias ao repositório.
3. Rever licença, cobertura de glifos, tamanho e renderização antes de aprovar a proposta Inter Variable.
