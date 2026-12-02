# OBDium — bancada técnica nativa

Estado: **IN_PROGRESS (candidata)**, F22.06 / #26. Direção visual escolhida pelo mantenedor em 02/12/2026: proposta C (bancada técnica), navegação compacta da A, cores próprias, painel de ligação recolhível. Sem estética de dashboard web genérico.

## Identidade e componentes

A fonte de verdade da paleta é `experiments/slint-preview/ui/workbench-theme.slint`, com o global `WorkbenchTheme` e o componente `WorkbenchHeading`. Widgets padrão mantêm o estilo nativo Slint, incluindo foco e estados desativados. Sem gradientes, neon, sombras decorativas, emojis ou dependências web.

| Função | Escuro | Claro |
|---|---|---|
| Cabeçalho | #173B46 | #173B46 |
| Área de trabalho | #1B2227 | #F5F7F8 |
| Painéis | #242E34 | #E7EEF0 |
| Separadores | #3B4B53 | #CAD6DB |
| Texto | #E5EDF0 | #25323A |
| Destaque e gráfico | #79CAD2 | #166675 |
| Resposta observada | #8DD4AB | #24613D |
| Aviso | #F2BF75 | #87551D |
| Falha | #F2A5A4 | #A43838 |

O seletor Aspeto em Definições permite Sistema/Claro/Escuro via Palette.color-scheme; não é uma preferência persistente. Estilos que não comuniquem o esquema usam a paleta nativa em vez de inferir contraste; a compatibilidade efetiva depende do backend/estilo. Referências: https://docs.slint.dev/latest/docs/slint/reference/std-widgets/globals/palette/ e https://docs.slint.dev/latest/docs/slint/reference/std-widgets/basic-widgets/button/. Verde indica resposta observada, não saúde do veículo nem comunicação atual garantida. Cores são complementares ao texto; valores desconhecidos, erros, zero e dados sintéticos permanecem distintos.

## Organização

- Cabeçalho azul-petróleo e estado nativo sempre visível, incluindo falhas tipificadas.
- Desconectar e cancelar permanecem disponíveis na barra superior quando permitidos pela sessão, mesmo com painel recolhido.
- Ligação: seleção explícita de porta, velocidade e protocolo, validação, ligar e sondar. O painel mantém os componentes instanciados quando oculto, preservando escolhas; os controlos ocultos recebem uma condição adicional de desativação.
- Seis áreas: dados em tempo real, diagnóstico (DTC/readiness), veículo e ECUs (capacidades/VIN), demonstração sintética, gravações offline, definições (aparência/idioma/preferências). Gravações não ativam replay.
- Janela preferencial 1440 × 850; mínimo candidato 1120 × 600 px. Não declarar aceitação em ecrãs pequenos ou DPI elevado sem teste real.

## Proveniência e segurança

Base #128 `dd4aea3651bab05f85c5b5f297a00077b499c948`, que contém o trabalho do Codex em gravações offline e os erros tipificados de #126. Branch `feat/slint-professional-workbench`. Reorganização do próprio ficheiro Slint (não uma maquete HTML); sem alteração de Rust, dependências, callbacks, modelos públicos, transporte ou dados. Verificação estrutural: 14 âncoras de reorganização, 144 declarações de propriedades públicas idênticas, 20 callbacks idênticos, 30 invocações root preservadas, 23 widgets nas áreas/painel com condição adicional de visibilidade, 14 novas traduções e 229 chaves @tr com msgid correspondente. Esta verificação não prova compilação, foco, acessibilidade, tradução em execução nem comportamento físico.

## Validação exigida antes de integração

Utilizar worktree isolado. O Codex pode reutilizar o ambiente Docker de #127, se disponível na base de tooling, e o Windows nativo. Com as versões fixadas pelo projeto:

```powershell
cargo fmt --manifest-path experiments/slint-preview/Cargo.toml --all -- --check
cargo clippy --manifest-path experiments/slint-preview/Cargo.toml --locked --all-targets -- -D warnings
cargo test --manifest-path experiments/slint-preview/Cargo.toml --locked
cargo run --manifest-path experiments/slint-preview/Cargo.toml --locked
```

Além do CI exato, verificar os seis destinos, seleção de porta/baud/protocolo após recolher/expandir painel, foco Tab/Shift+Tab e menus popup, impossibilidade de ativar controlos ocultos, desconexão/cancelamento sempre visíveis, ausência de comandos automáticos, estado desconectado/erro/sintético, importação offline, PT-PT/inglês, temas claro/escuro/sistema, contraste real dos widgets, texto longo sem truncagem, DPI 100/125/150/200%, 1120×600 e 1440×850 e janelas maximizadas em Windows/Linux. Guardar capturas reais sem VINs/dados pessoais; não confundir capturas conceptuais com evidência. Aceitação com leitor de ecrã, Wayland e instalação/rollback segue F22.

Sem testes físicos, sem compilador Slint/Cargo local no ambiente que publicou o candidato; CI e aceitação visual pendentes. Não alterar branches ativas do Codex nem integrar sem reconciliar a stack atual. Rollback: reverter os commits desta fatia de apresentação; Tauri continua operacional até paridade e aceitação da migração. Não introduzir dependências adicionais nem duplicar a interface final.
