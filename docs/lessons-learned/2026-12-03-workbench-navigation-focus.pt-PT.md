# Foco da navegação na bancada — 2026-12-03

[English](2026-12-03-workbench-navigation-focus.md)

F22.06 / #26 / PR #131. Na captura Windows do utilizador, após ativar Diagnóstico e clicar em Veículo e ECUs, este último fica azul e o conteúdo muda, mas Diagnóstico mantém o contorno preto de foco. A seleção já é única (workbench-page). O foco do teclado é independente.

O botão Fluent do Slint 1.19.1 encaminha o foco para o seu FocusScope. Como este tem largura zero, os cliques não lhe dão foco automaticamente. O callback clicked só atualizava workbench-page. Atribuir identificadores estáveis aos seis botões e chamar focus() no botão ativado dentro de clicked após atualizar a página. O teclado e a acessibilidade usam o mesmo callback. Preservar o contorno nativo e a navegação por Tab. Um Tab posterior pode focar legitimamente um botão não selecionado sem criar outra seleção.

Regressão local — Reconstituiu-se o excerto exato de navegação do ficheiro obtido. O original falha os seis subtestes das páginas e a contagem de chamadas de foco. A candidata passa. É uma verificação estrutural, sem renderização ou compilação. Sem alterações à execução Rust, localização, callbacks de diagnóstico, dependências, transporte ou operações de ECU.

Antes da integração, executar a CI no HEAD exato, compilar o Slint nativo e realizar testes rápidos em Windows e Linux. Na aplicação real sem veículo ligado, usar Tab até Diagnóstico, ativar com Enter, clicar em Veículo e ECUs e percorrer todas as restantes secções também em sentido inverso. Confirmar página única selecionada, foco no controlo ativado, desaparecimento do contorno anterior, foco visível com Tab/Shift+Tab, ativação por Espaço/Enter e nomes disponíveis ao leitor de ecrã. Repetir nos dois temas e em PT-PT/inglês. Verificar no tamanho mínimo suportado. Dispensa equipamento. Manter em rascunho até validar a apresentação real. Após coordenação e validação no HEAD exato, propagar apenas esta alteração e regressão para #141/#122 e descendentes, preservando as alterações de acessibilidade e diagnóstico.

Consultar https://github.com/slint-ui/slint/blob/v1.19.1/internal/compiler/widgets/fluent/button.slint e https://docs.slint.dev/latest/docs/slint/guide/development/focus/ .
