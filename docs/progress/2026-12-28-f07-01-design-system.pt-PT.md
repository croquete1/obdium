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
- Foco de teclado visível e uniforme; as cores inativas da navegação passam a usar texto secundário legível.
- Atualização do estado F07.01 no roadmap, ligado à issue #498.

## Consulta tipográfica

Recomendo avaliar **Inter Variable** para empacotamento offline numa revisão seguinte. O [projeto de origem](https://github.com/rsms/inter) descreve uma altura-x elevada, números tabulares e zero cortado, úteis para leitura de valores e códigos OBD. A licença publicada é [SIL Open Font License 1.1](https://github.com/rsms/inter/blob/master/LICENSE.txt), que permite empacotamento com software, mantendo a fonte e derivados sob OFL. Antes de decidir, medir o tamanho comprimido, confirmar cobertura PT-PT, validar renderização em Windows/Linux e comparar o fallback atual. Preservar uma família monoespaçada para comandos e valores crus.

Esta revisão não troca a fonte: o CSS atual referencia Montserrat sem incluir um ficheiro local e uma troca altera a identidade visual. A decisão final deve acompanhar capturas comparativas no alvo 1024×768 e revisão do proprietário.

## Evidência e gates

- Capturas inline anteriores da UI própria Tauri/Slint foram inspecionadas; não foram guardadas como ficheiros, conforme a preferência do proprietário. A captura pós-alterações do Tauri abriu sem estilos no host estático local e não serve como evidência visual; não foi anexado screenshot ao PR.
- Não foi executada compilação nativa: no início, `C:` tinha 21,9 GB livres, abaixo do limiar de 25 GB; no fecho foram observados 59,3 GB livres. Não foi feita limpeza de disco por esta tarefa e o aumento não foi atribuído a uma ação nossa. O binário pré-existente não corresponde a esta revisão.
- Não foram executados testes. A verificação de compilação Slint, comportamento em 1024×768, fluxo de teclado e capturas da revisão atual ficam pendentes no PR draft.
- No HEAD `f3d311a319cba2d86f5a8d6415aae8481faca57f`, o status remoto `ci-local/linux` está em FAILURE (`2/9 · Falhou: rules`) e `ci-local/windows` está PENDING. Nenhum tem URL de execução e a consulta de workflow runs não devolveu Actions; a causa do status Linux não foi diagnosticada, embora o verificador estrutural local tenha passado.
- Sem validação física, transporte ou ECU: as alterações são exclusivamente de apresentação e não alteram comandos de diagnóstico.

## Próximos gates

1. Verificar no Windows e Linux os assets SVG, a compilação Slint, navegação por teclado e layout a 1024×768.
2. Anexar capturas da UI própria ao PR, sem adicionar imagens temporárias ao repositório.
3. Rever licença, cobertura de glifos, tamanho e renderização antes de aprovar a proposta Inter Variable.
