# F16 CROSS-04 · Passive DBC subset / Subconjunto DBC passivo

## Status · IN_PROGRESS · [#24](https://github.com/croquete1/obdium/issues/24)

The code-only revision of [#13](https://github.com/croquete1/obdium/pull/13) keeps the OBDium bit extraction, multiplexing and synthetic regressions by André Gomes from `3ecb18ed8f2d5683111f5f3d58ecd8693c657fea`. A bounded Rust parser replaces the previous regular expressions. The parser takes text and a recorded frame supplied by the caller. It opens no device, file or network connection. A definition establishes no vehicle capability.

The historical inventory passed 23 integrity tests on 24 December 2026 in an offline Ubuntu container. They checked file contents, manifests and provenance records. Redistribution is still unverified. The 58 DBC files, 28 other catalog files and 25 vendor files remain excluded, along with translation previews, catalog lookup and the former roadmap proposal. Preserve the historical snapshot in the PR and integrate the reviewed code by squash only. No material from that inventory is required at build time or runtime.

## Contract

- Select a typed 11-bit or 29-bit `CanId`. A file message ID is decimal with bit 31 set for extended identifiers. Each observation must match the selected ID, width and exact data length. A 64-byte buffer limit does not establish CAN FD transport support.
- Accept one-line `BO_` and integer `SG_` records. Names start with an ASCII letter or underscore, followed by ASCII letters, digits or underscores. Use Intel LSB or Motorola MSB start bits. A single unsigned selector uses the unscaled integer. Separate branches can reuse the same bits. All selected message signals are checked, including inactive branches.
- Preserve the exact signed or unsigned integer and the floating-point scaled value separately. Reject non-finite projections. Validate range syntax without clamping data. The unit is untrusted display text. A caller must distinguish an inactive signal, missing definition, length error and legitimate zero.
- Allow the documented header subset, namespace declarations, quoted comments, simple integer labels and string attributes. Only comments may span lines. Reject nested or extended multiplexing, floating-point signal types for the selected message, ambiguous records and unsupported syntax. Do not infer checksum validity, counters, labels, equipment identity or operating limits.
- Bound source text to 2 MiB, 65,536 lines, 4,096 bytes per line, 4,096 messages and 4,096 signals for the selected message. Names have at most 128 bytes and units 64 bytes. Payloads span 1–64 bytes and signals 1–64 bits. Reuse the parsed definition across frames. No observations are cached.

See the [DBC format and bit order explanation](https://www.csselectronics.com/pages/can-dbc-file-database-intro) for conventions. Run `cargo test --locked --manifest-path backend/core/Cargo.toml --lib dbc::` with synthetic fixtures only.

## PT-PT

O núcleo recebe a definição em texto e um quadro já registado. Não abre ficheiros nem estabelece ligações. A presença de uma definição não comprova que o veículo suporta a leitura. A proveniência do código e o identificador da versão anterior constam acima. Os 23 testes confirmaram a integridade do inventário. A redistribuição continua por validar. Os 111 ficheiros de dados e referências externas ficam de fora, tal como os catálogos de tradução.

- A identificação da mensagem distingue 11 e 29 bits. O identificador, a largura e o tamanho dos dados têm de coincidir em cada observação. O formato aceita sinais inteiros Intel e Motorola e um único seletor sem sinal. O valor bruto seleciona o ramo. Os sinais ativos em simultâneo não podem sobrepor-se.
- O inteiro original e a medição convertida são devolvidos em separado. O cálculo em vírgula flutuante pode arredondar inteiros grandes. Uma falha, um ramo inativo e um zero válido têm significados distintos. Os limites declarados não alteram a medição e a unidade é texto fornecido pelo utilizador.
- Apenas os comentários podem ocupar várias linhas. São recusados registos ambíguos, multiplexagem complexa, sinais de vírgula flutuante da mensagem selecionada e formatos não suportados. Não se deduz a validade de somas de controlo, contadores ou limites de funcionamento.
- Limites de 2 MiB, 65 536 linhas, 4096 bytes por linha, 4096 mensagens e 4096 sinais na mensagem selecionada. Os nomes têm até 128 bytes e as unidades até 64. Os dados têm de 1 a 64 bytes e cada sinal de 1 a 64 bits. A definição pode ser reutilizada sem guardar observações anteriores.
