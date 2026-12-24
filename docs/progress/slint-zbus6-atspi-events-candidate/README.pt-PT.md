# Proposta de migração do corpo dos eventos e referências a objetos AT-SPI (05/12)

[English](README.md)

Proposta parcial por compilar sobre a versão exata odilia-app/atspi v0.29.0 (common 0.13.0), Apache-2.0 OR MIT. Executar git apply --check sobre o código de origem exato. Blobs originais
- atspi-common/src/object_ref.rs 14c26914f0a9043f854b7755bf77282c7445ad16
- atspi-common/src/events/event_body.rs 4270ba227cc8f7d315fac8868a23d11b490e30e8
- atspi-common/src/object_match.rs 98d7cf4d6c1b5c80fd287131328425084214762f
- atspi-common/src/macros.rs c6aed8d281acd330a241297b99167edede118c83
Preserva as assinaturas transmitidas de AT-SPI e as representações normal e Qt dos eventos. Os tipos de nomes e de transmissão passam a usar root/names/wire de zbus. Adaptar os construtores para adiar a validação até build, mantendo a validação explícita de assinaturas. Novas regressões — conversão de ida e volta de Variant com referência nula e devolução de erro em vez de pânico para nome vazio numa referência não nula (substitui o pânico anteriormente esperado). Preservar o comportamento do caminho nulo. Não descartar silenciosamente eventos malformados. Rever as restantes alterações aos métodos de configuração dos construtores e caminhos antigos de tipos nos ficheiros de eventos dependentes. Manter ativos os testes QT originais e a validação de assinaturas. A atualização do iterador XML é parcial. Validar separadamente a versão de Lockstep e a expansão das macros. Sem bloqueio de versões do registo, compilação, execução de testes ou auditoria de segurança nesta fase. API de origem verificadas em zbus-6.6.0. Guia oficial https://z-galaxy.github.io/zbus/upgrading-to-6.html . Integrar em conjunto com db31faa3, 36d85ce8 e 20469f0c. Preservar avisos originais de licença e proveniência do código incorporado. Nenhum ramo ativo alterado.
