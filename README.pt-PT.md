# OBDium

[English](README.md) · **Português (Portugal)**

Diagnóstico OBD-II para Windows e Linux, com funcionamento offline. Liga um adaptador série ELM327 compatível para consultar avarias e acompanhar sensores em gráficos. Podes consultar um VIN localmente sem adaptador.

[Experimentar a demonstração](docs/desktop.pt-PT.md#modo-de-demonstração) · [Novidades](changelog/README.md) · [Documentação](docs/README.pt-PT.md) · [Compilar](docs/development.pt-PT.md)

[Desenho da bancada Slint](https://github.com/croquete1/obdium/blob/04c40d484bbe52410009426cc1727ce5d3ec53b6/docs/design/obdium-workbench.md) · [Capturas da interface Slint](docs/desktop.pt-PT.md#capturas-da-interface)

## Primeiros passos

Experimenta a aplicação sem veículo. Em **Connection**, seleciona **DEMO MODE** na lista de portas e escolhe **Connect**. Confirma o aviso de demonstração antes de explorar o painel. Consulta o [guia da aplicação](docs/desktop.pt-PT.md).

## Funcionalidades

| Tarefa | Painel | O que verificar |
| --- | --- | --- |
| Investigar uma avaria | DTC | Um código isolado não identifica uma peça defeituosa. |
| Acompanhar um sensor | OBD Dashboard e Graphs | Confirma o suporte e as unidades. Uma leitura em falta não equivale a zero. |
| Consultar monitores de emissões | Readiness | A conclusão dos testes não certifica a conformidade das emissões nem a segurança do veículo. |
| Identificar um veículo | VIN Decoding | O catálogo vPIC local pode devolver correspondências incompletas ou ambíguas. |

## Transferências

Este [repositório de desenvolvimento](https://github.com/croquete1/obdium) deriva de [provrb/obdium](https://github.com/provrb/obdium). Consulta as [versões publicadas neste projeto](https://github.com/croquete1/obdium/releases). As [versões originais](https://github.com/provrb/obdium/releases) e o [manual original](https://provrb.github.io/obdium/) referem-se ao projeto de origem.

## Desenvolvimento

A [interface nativa em Rust e Slint](experiments/slint-preview/README.md) está em desenvolvimento. A bancada mantém a navegação compacta, o painel de ligação recolhível e os controlos nativos. A aplicação Tauri 2 continua disponível durante a transição. A validação abrange Windows e Linux. As novas compilações e a validação para macOS estão suspensas. A [compatibilidade](docs/compatibility.pt-PT.md) depende do adaptador, do protocolo e do veículo.

[Plano de desenvolvimento](docs/ROADMAP.md) · [Verificações](https://github.com/croquete1/obdium/actions) · [Propostas de alteração](https://github.com/croquete1/obdium/pulls)

## Contribuir

Consulta o [guia de desenvolvimento](docs/development.pt-PT.md), o [guia de contribuição](CONTRIBUTING.pt-PT.md) e as [regras do projeto](AGENTS.md). Usa exemplos sintéticos nos relatórios públicos. Protege os identificadores e as gravações de clientes.

## Licença

[GPL-3.0](LICENSE). Preservam-se os direitos de autor e a atribuição originais. [Apoiar o autor original](https://ko-fi.com/provrb).
