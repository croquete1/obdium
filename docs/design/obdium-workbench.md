# OBDium — bancada técnica nativa

[English](obdium-workbench.en.md)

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
- Janela preferencial 1440 × 850; mínimo candidato 1120 × 600 px. Inspeção manual em 1440 × 880 e 1120 × 600; não declarar aceitação noutros tamanhos ou DPI sem testes reais.

## Proveniência e segurança

Base #128 `196f8d5d03c86ff8b6be8708e31338df1b0a512d`, que contém o trabalho em gravações offline e os erros tipificados de #126. A branch remota da PR é `feat/slint-professional-workbench`; a candidata local de sincronização é `codex/slint-professional-workbench-sync2`. Reorganização do próprio ficheiro Slint (não uma maquete HTML); sem alteração de Rust, dependências, callbacks, modelos públicos, transporte ou dados. Comparação estrutural de `main.slint` contra #128: 149 declarações de propriedades públicas, 20 callbacks e 30 invocações `root` preservadas sem diferenças. Foram adicionadas 14 traduções PT-PT. Isto não prova por si só compilação, acessibilidade nem comportamento em veículo.

## Validação local e aceitação pendente

No commit de código `541579b8a2a0048ae6a6d8e04e9a4264c230b3d9`, Windows: 301 testes core + 9 bridge, 75 testes Slint, Clippy estrito backend/preview, Rustfmt, 13 testes Python, House Rules e smoke release nativo passaram. A validação Docker Linux do PR #127, sobre o mesmo snapshot de código, passou com 302 core + 9 bridge, 75 Slint, Clippy, Rustfmt, builds release, fronteiras de dependências, X11/Xvfb smoke e 13 testes Python/House Rules. `core-probe` ficou `SKIP` por manifest ausente; o aviso D-Bus do Xvfb não impediu o smoke. A janela foi inspecionada em 1440×880 e 1120×600; Tab mostrou foco visível e a troca para PT-PT atualizou a interface. Nenhuma operação de veículo foi iniciada.

Antes de integração continuam necessários CI hospedado no HEAD exato após push e revisão independente. A inspeção/aceitação ainda deve cobrir:

- seleção de porta/baud/protocolo após recolher e expandir o painel; sequência Tab/Shift+Tab e menus; controlos ocultos e desconexão/cancelamento durante sessão;
- estados desconectado, erro e sintético; importação offline, preferências legadas e recuperação de dados;
- tradução completa EN/PT-PT, temas claro/escuro/sistema, contraste de widgets e texto longo;
- DPI 100/125/150/200%, janelas maximizadas, leitor de ecrã e Wayland;
- instalação limpa, upgrade, preservação de dados e rollback em Windows/Linux.

Não houve testes físicos. A validação visual é parcial, não aprovação de acessibilidade nem aceitação global. Rollback: reverter os commits desta fatia de apresentação; Tauri continua operacional até paridade e aceitação completa da migração. Não introduzir dependências adicionais nem duplicar a interface final.
