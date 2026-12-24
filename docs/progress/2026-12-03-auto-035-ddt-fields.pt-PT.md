# AUTO-035 — Descodificador de campos normalizados sem ligação à rede (F10.01/F10.03)

[English](2026-12-03-auto-035-ddt-fields.md)

2026-12-03. Proposta em REVIEW, dependente de #152, base a090dae914b04f2eca0b2cff75cde9fcce525af2.

Implementação original em Rust com as dependências serde/thiserror existentes. Perfil JSON estrito e limitado, um DID de leitura UDS, comprimento exato dos dados normalizados da aplicação, correlação positiva 62/DID, distinção entre NRC negativo e resposta pendente, posição do byte a partir de um, campos sem sinal de 1–4 bytes e com sinal de 1–2 bytes, ordem de bytes por campo, preservação do valor bruto e unidade explícita, resultado finito de (raw * step + offset) / divisor e resultado atómico para vários campos. Sete regressões sintéticas. Sem construção de comandos, transporte, seleção automática de ECU ou ativação. Sem código copiado ou definições proprietárias.

Fonte — cedricp/ddt4all@09a39795725b7e510041436cdde3b1d65609142c fixado, ecu_data.py e evidência anterior de AUTO-035. O esquema normalizado difere deliberadamente do formato individual JSON/XML do DDT. O comprimento exato difere de minbytes do DDT. Continuam sem suporte deslocamentos de bits, shiftbytescount, enumerações, fórmulas arbitrárias, campos desalinhados dos bytes, outros protocolos e leitura de arquivos. Antes de integrar em tempo real, exigir correlação entre sessão e origem, direitos sobre a fonte e verificação da definição efetiva. Preservar o texto de unidades desconhecidas sem adivinhar grandezas físicas. O DID sintético não representa um perfil de veículo.

Regra 22 — sem Rust 1.100.0 ou Docker locais. Exigir formatador e CI remotos. Sem alegações de RED/GREEN ou hardware. Sem novas dependências. #13 continua suspenso. Para reverter, desfazer este commit funcional. A adaptação Slint segue a integração revista do núcleo partilhado sem duplicar implementações.

## Janelas explícitas de bits normalizadas

Seguimento de #153 após a proposta exata 9737a284 passar formatação remota, House Rules, núcleo sem interface e CI (execuções 47120383212, 47120383136, 47120383161, 47120383263). O campo opcional bit_window contém lsb_offset e bit_count, aplicados ao valor numérico após ordenar explicitamente os bytes. Verificam-se largura não nula e posição final. Admitem-se 1–32 bits sem sinal e campos com sinal dentro do limite existente de 1–2 bytes. O sinal em complemento para dois é relativo à janela selecionada. Omitir a janela preserva o significado anterior de bytes completos. Quatro regressões sintéticas adicionais cobrem campos que atravessam bytes, ordens de bytes distintas, limites com sinal, bit único, 32 bits sem sinal completos e definições hostis.

Na versão fixada de ecu_data.py do DDT4All, getHexValue seleciona bits big-endian a partir do extremo mais significativo da sequência transmitida. O ramo little-endian desloca e mascara a porção big-endian e só depois inverte os bytes selecionados. Não se pode presumir que campos parciais de vários bytes equivalham à montagem numérica little-endian convencional. Evitar converter automaticamente bitoffset do DDT em lsb_offset. O significado dos campos DDT parciais com sinal continua por verificar. Sem suporte do esquema original, mapeamento de fontes, ativação de sessão ou nova dependência. Exigir nova CI na revisão exata e revisão técnica. Sem RED/GREEN local.
