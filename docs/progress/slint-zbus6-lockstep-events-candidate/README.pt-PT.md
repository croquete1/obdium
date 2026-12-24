# F22.08 — Restantes percursos de eventos AT-SPI e Lockstep 0.8.0 (05/12)

[English](README.md)

Proposta de código por compilar sobre odilia-app/atspi v0.29.0. Preservaram-se os avisos originais Apache-2.0 OR MIT. Executar git apply --check no código exato de origem. Blobs originais
- Cargo.toml bcb96a68f88a3067b5ac1e6cafd8f1efa3547696
- atspi-common/Cargo.toml bce427aee936a40936a542f08e06ded3b31da030
- atspi-proxies/Cargo.toml 6d17979cd4a41970fadbf243a3ea9f831a886fd4
- atspi-common/src/lib.rs 4d5c4be3c94ace8673b621344f3b7a795a01e3e5
- atspi-common/src/events/cache.rs 08ce24f728e824ba51d0db9ffbfa2e28a4aab647
- atspi-common/src/events/event_wrappers.rs bbb7f06695ea2e535ec09ca09596741802cd93e2
- atspi-common/src/events/keyboard.rs ee10afde6eb36bd33a4f7371298ffd180ab25b43
- atspi-common/src/events/mouse.rs 78b25c80b2e4b11a74d8601f64006d1510d8da70
- atspi-common/src/events/object.rs de8bef1801ed6548486f8d8e03ea6873159e36b6
- atspi-common/src/events/registry.rs 85109d2f658c1c0cd6e651ce1e586cc014818827
- atspi-common/src/events/window.rs a1cb805fef428fcad9c4268ea288361b709dd6b5
- atspi-common/tests/tests.rs c86272326b8774a376ae646e066e620b89aeaf0b
## Percurso de dependências corrigido
Não incorporar a adaptação Debian 0.7.0. A versão de origem 0.8.0 publicada em 2026-11-16 está disponível. Ambos os pacotes continuam ativos no índice oficial rust-lang/crates.io-index (zb/us/zbus-lockstep e zb/us/zbus-lockstep-macros). A etiqueta v0.8.0 corresponde a 88ea1086808a94894ec8e5fc36f2815261450b3d. A alteração #10 de origem efetuou a migração para zbus 6. Pacote principal e macro usam zbus ^6.0 (sem predefinições) e zbus_xml ^6.0. A macro mantém os testes de assinatura gerados com zbus::Type. zbus_xml 6.1.0, publicado em 2026-11-30, tem apenas winnow e zbus ^6.0.0 como dependências normais. Valores SHA256 do registo (não editar manualmente o ficheiro de bloqueio)
- zbus-lockstep 0.8.0: 74b7114716dbdd1f40493049c4efb0079ef17ba659d294051a7c9af3e66fc2f6
- zbus-lockstep-macros 0.8.0: aa9062bd5eb46895500875a571d7859905ea777fddf5aab7da71964228b881fa
- zbus_xml 6.1.0: c8599bfc7bac4950ed381837e6116769590609fdc6941f2a80ff6a1111e04170
- zbus 6.6.0: 1e0ea2f1a9da0558d47969ca08a4bb5397aa0a2d1e700e599c72f2064b2c0abe
- Jiff 1.1.0: 379ed44bd4e16d3926160e2b3a78b79ca0952ef5c037f124f554842ba272ef92
A macro requer agora syn ^3.0. A versão 3.0.10 do registo continua disponível com MSRV 1.71. Manter syn 2 se outros pacotes precisarem dela. Voltar a auditar ambas. Estes valores são somas de verificação do índice do registo. Falta verificar os bytes dos arquivos transferidos.
## Detalhes da migração
Alterar os manifestos do espaço de trabalho para usarem zbus 6.6.0, lockstep/macros 0.8.0 e XML 6.1.0, sem zvariant ou zbus_names autónomos. Os manifestos normalizados do registo são distintos. Adaptar as declarações autónomas correspondentes ao incorporar os pacotes. Preservar a funcionalidade histórica zbus em atspi-common para as API de mensagens via zbus/core. Para transmissão isolada, sem funcionalidades predefinidas. Os proxies usam default-rt+proxy na configuração Linux ativa do Slint. As combinações completas de tokio/connection ainda não foram adaptadas. atspi-connection 0.13 está ausente no ficheiro de bloqueio exato da pré-visualização. O OBDium ativo dispensa este pacote, mas os testes de integração de common têm-no como dependência de desenvolvimento. Adaptá-lo separadamente antes de alegar suporte integral da bateria de origem ou das funcionalidades predefinidas. Manter os contratos de funcionalidades da aplicação real sem desativar testes para resolver avisos.
Adaptaram-se os restantes nomes e interfaces de eventos e o código dos eventos de cache, rato, teclado, janela, registo e objeto aos tipos unificados e à API renomeada de descodificação do corpo. Manter a responsabilidade anterior de verificação de assinaturas sem contornar a conversão validada. O construtor de mensagens de integração espera validação diferida. Novos testes de assinatura XML válida, divergente, ausente e inválida e rejeição de caminho ou nome malformado na construção. Mantiveram-se os testes existentes. Preservar os ficheiros XML originais e validar a expansão da macro e os testes gerados (0.8 verifica igualdade das assinaturas em teste, não na compilação). Testar o manifesto exato com Cargo, ambas as ordens de bytes, serviço D-Bus real e compatibilidade Qt, propriedades, cache, teclado e leitor de ecrã. Sem compilador, transferência de arquivos do registo ou execução de testes disponíveis aqui. Sem alegação de resolução de avisos. Propostas relacionadas db31faa3, 3a02f9e8, 13484302, 36d85ce8 e 20469f0c.
