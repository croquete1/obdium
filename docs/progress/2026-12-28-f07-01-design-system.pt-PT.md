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

Proponho avaliar **Inter Variable 4.1**, no ficheiro upright `InterVariable.ttf`, para empacotamento offline. O [site oficial](https://rsms.me/inter/) descreve mais de 2000 glifos para 147 idiomas, pesos 100–900, eixo óptico 14–32, números tabulares e zero cortado. Estes traços podem ajudar a separar caracteres e alinhar leituras OBD; a cobertura concreta das strings PT-PT ainda precisa de validação.

A [licença OFL-1.1 da versão 4.1](https://github.com/rsms/inter/blob/v4.1/LICENSE.txt) permite incorporar a fonte em software, desde que a fonte e eventuais derivados permaneçam sob OFL e as restrições de nome reservado sejam respeitadas. A proposta usa a fonte original sem alterações e conserva o ficheiro de licença e os avisos de copyright.

Manteria os tamanhos atuais: corpo 13 px/400, controlos e rótulos 13 px/500, títulos 18–20 px/600 e eixos do gráfico 12 px. Como o eixo óptico da versão variável começa em 14, a legibilidade dos rótulos de 12 px requer comparação visual. Preservar a família monoespaçada para comandos e valores crus; não incluir itálico enquanto a interface não o usar.

O impacto previsto é um único TTF variável upright mais o texto da licença, sem serviço de rede nem nova dependência Rust. O tamanho em bytes e a diferença nos pacotes Windows/Linux devem ser medidos a partir do artefacto oficial antes de o adicionar. Esta revisão não inclui o ZIP completo nem o binário de fonte.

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

## Atualização de 2026-12-28 — validação Linux e tokens de apresentação

- No HEAD `032444a3973bf6442b2940e9c5379770695742de`, os testes Python Slint passaram no Windows (142 testes) e Linux. As regressões encontradas eram asserções que ainda esperavam espessuras e espaçamentos literais após a adoção dos tokens; os critérios de contraste e altura mantiveram-se.
- No mesmo SHA, com Rust 1.100.0 num contentor Ubuntu isolado, passaram `cargo fmt --all -- --check`, `cargo metadata --locked`, `test-core-source.sh`, inventário de licenças, fronteira de dependências nativas, Clippy, `cargo test --locked --features test-support` e build release.
- No mesmo contentor passaram a suite `test_slint_*.py`, `test_slint_package.py`, `scripts/ci/slint_package.py`, smoke AT-SPI, janela X11, Wayland e a matriz visual Linux (197/197). O checkout veio do branch GitHub no SHA exato; o contentor e os renders temporários foram removidos sem adicionar capturas ao repositório.
- No SHA anterior `47379a161e37bd3c0315ff57a7e2da4c4b586b69`, a matriz nativa Windows já tinha passado 197/197. O commit `032444a` só atualiza asserções dos testes Python, sem mudar os assets ou layouts renderizados.
- No SHA de código/testes `032444a`, os contextos `ci-local/linux` e `ci-local/windows` estavam PENDING sem URL. No HEAD `94e4265`, de documentação apenas, a API devolveu zero contextos e não foram encontrados runs Actions `pull_request`. Na consulta posterior ao HEAD `683178f`, a API devolveu `ci-local/linux` e `ci-local/windows` como PENDING, ambos sem URL. A consulta ao HEAD documental atual `6219b5c3` devolveu zero contextos; também não há runs Actions `pull_request`. Não há CI verde nem evidência hospedada.
- A UI Automation Windows passou para expansão, seleções, seletor desativado, idioma persistido, unidades em rascunho e DTC sintético. MSI/NSIS não correram porque `makensis` e `wix` não estão instalados; falta o percurso completo por teclado e leitor de ecrã.
- C: tinha 33,97 GB livres antes da sequência de validação Linux e 29,81 GB no fecho. Os contentores próprios foram removidos; a operação não recuperou espaço visível no volume. Não foram removidos os volumes nem a cache Docker partilhados.
- F07.01/F22.06 continuam IN_PROGRESS e o PR #500 continua draft. Tauri continua em utilização; estes resultados não aprovam F22.09 nem a troca da interface de produção.
