# Migração do AccessKit em Linux — alteração consolidada ao código (05/12)

[English](README.md)

Substitui o candidato AccessKit 36d85ce8 anterior, mantendo os candidatos AT-SPI e XDG. Alteração por compilar sobre a etiqueta exata accesskit_unix-v0.24.1 de AccessKit/accesskit. Inclui accesskit_atspi_common 0.21.1. Preservar os avisos originais Apache-2.0 OR MIT, o arquivo verificado do registo e a proveniência. Executar git apply --check sobre o código de origem exato. Blobs originais
- adapters/unix/Cargo.toml a599a9f5bd37aa9d87ee7710a2378dfe198c2675
- adapters/atspi-common/Cargo.toml 30ca5550ac69642735b95df2c6a68157cdcbca3b
- adapters/unix/src/atspi/bus.rs 2181ee6e6c7949fd515b3b5f472297ac54dbc235
- adapters/unix/src/context.rs 470d3ec97785b4c0e40b73c196c84596b6f5200f
- adapters/unix/src/atspi/object_address.rs 8acd0ec5db1ba4f27584bb69bd3e3ff587c9b933
- adapters/atspi-common/src/rect.rs 7705dec924dbe9f7a5121c5224febb128cef4daa
- adapters/unix/src/lib.rs d7c558c57c600346d78cc5d09171ef84d8268a8c
- adapters/unix/src/atspi/object_id.rs e65ceda74536ce5e653e9dc30a29dff1e2590c07
- adapters/atspi-common/src/action.rs bbdfdf70c9119be40685f22f172748ad66f38a71
Consolida o ambiente anterior do barramento e ligação, retorno Option de ObjectServer::at, Variant/OwnedVariant e teste de bytes de Rect. Acrescenta alterações ao manifesto para service+proxy+object-manager de zbus 6.6.0. Preserva os nomes públicos async-io/tokio. Retiraram-se dependências antigas do executor privado após remover o módulo (executor.rs deixou de ser compilado. Eliminar o ficheiro inutilizado apenas na alteração final ao código incorporado, registando a proveniência). Acrescenta testes de identificador de objeto e assinatura de Action. Garante a desativação de todos os adaptadores quando o ciclo de eventos devolve erro ou o fluxo termina normalmente. Não implementa o restabelecimento da ligação após fechar o emissor global OnceLock. Falta comprovar a compilação de todas as combinações de execução. A API de execução de zbus 6 suporta default-rt e tokio. Verificar ambos ativados por unificação de dependências na aplicação Linux real. A configuração Linux ativa do OBDium usa async-io. Preservar as dependências de plataformas sem AT-SPI.
Inspecionaram-se accessible, action, application, cache, component, document, editable_text, hyperlink, image, selection, text e value à procura de caminhos antigos de tipos e API de construção e execução. Não se encontraram outras importações diretas de zvariant nesses módulos. Corrigiram-se as importações de ObjectId e Action de atspi-common. A análise do código não comprova a compilação. Verificar a ABI dos serviços e assinaturas das propriedades geradas por macros, tratamento de erros, registo correto da raiz em caso de duplicação, ligação fechada e reinício, leitor de ecrã e foco.
Adaptar separadamente os manifestos normalizados do registo (campos do espaço de trabalho e dependências por caminho diferentes). Confirmar a migração simultânea de atspi-common/proxies e as versões de origem Lockstep 0.8.0 e XML 6.1.0 de c07fa552. Evitar duas versões principais de zbus ou zvariant obsoleto. Verificou-se a fonte exata da API zbus 6.6.0. Sem compilador local, resolução de versões, auditoria ou verificação dos bytes dos arquivos. Nenhum ramo ativo avançou. Três regressões na alteração consolidada, mais duas do que em 36d85ce8.
