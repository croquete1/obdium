# AUTO-028 — Preservação da parte fracionária na publicação de medições

[English](2026-12-03-auto-028-measurement-publication.md)

2026-12-03. IN_PROGRESS. F03.08/F05.01/F07.04, #21/#26/#33. Base da main b661da9930f1db7d139c3de1d0a53bee8aa0ff92.

O produtor anterior de estatísticas arredondava todos os escalares antes de emitir update-card. A interface encaminha o mesmo valor para os gráficos. Perde-se assim a parte fracionária válida de tensão, lambda, corrente com sinal, caudal de combustível e rotação do motor. Preservar valores f32 finitos e normalizar valores não finitos ou indisponíveis para a representação NO DATA existente. O zero real conserva a unidade efetiva. Mantêm-se o esquema de eventos e os identificadores dos cartões. Sem novas funcionalidades Tauri, alterações da interface, dependências ou pedidos ao veículo. Não se recupera precisão já perdida na descodificação f32 ou em gravações anteriores. O percurso nativo Slint já usa outra interface de apresentação.

Duas regressões do construtor de produção e JSON cobrem frações, corrente negativa, zero, NaN e infinitos. Sem Rust/rustfmt fixados ou Docker locais. A regra 22 exige verificação prévia remota alternativa e CI completa. O núcleo sem interface não exercita o binário de estatísticas anterior. Exigir registos completos de testes Windows/Linux para estas funções. Sem RED/GREEN local, hardware ou integração.

No perfil J1979, 24–2B fornece lambda/tensão e 34–3B fornece lambda/corrente (ver https://www.dashlogic.com/docs/technical/obdii_pids). A Bosch explica lambda estequiométrico e a razão mássica específica do combustível em https://www.bosch-mobility.com/en/solutions/exhaust-gas-treatment/switching-type-lambda-sensor/ e https://www.bosch-mobility.com/en/solutions/sensors/wideband-lambda-sensor/ . Os identificadores anteriores dos cartões AFR contêm na realidade uma razão adimensional. Manter as chaves para preservar a seleção de gráficos e os dados históricos. Migrar as designações separadamente, preservar IDs estáveis e assinalar amostras antigas arredondadas como históricas, sem as reconstruir. Não inferir AFR a partir de lambda sem a estequiometria do combustível específico. O PR #104 já implementa a conversão isolada da razão, tensão e corrente por perfil. #124 acrescenta contratos de evidência de escala MAP/MAF. Sem descodificador duplicado nem novas sondagens automáticas. A topologia física dos sensores e a ativação nativa em tempo real continuam sujeitas a validação.

Para reverter, desfazer o commit funcional e conservar a evidência em #33.
