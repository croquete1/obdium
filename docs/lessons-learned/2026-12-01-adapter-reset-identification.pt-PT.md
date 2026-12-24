# Identificação após reinicialização do adaptador — 2026-12-01

[English](2026-12-01-adapter-reset-identification.md)

AUTO-017 / F03.02 / #19 / #33. Base 4ba62051.
Fontes — [MeatPi ELM327 commands](https://docs.meatpi.com/wican-usb/reference/elm327-commands/), [ELM327-emulator documented OBDLink SX reset](https://ircama.github.io/ELM327-emulator/), [ELM-USB commands](https://www.obdtester.com/elm-usb-commands). Validação e dados sintéticos de autoria independente.

- Qualquer resposta ATZ formatada, incluindo texto vazio ou de erro, passava a elm_version e a inicialização podia prosseguir. Exigir uma mensagem de identificação completa e reconhecida. Permitir NUL/CR/LF iniciais e um único eco exato. Rejeitar linhas adicionais, versões malformadas e texto de erro. Inicialmente aceitam-se apenas os formatos de identificação ELM327, ELM-USB documentado e STN. A aceitação não comprova autenticidade. Outras mensagens específicas de adaptadores podem exigir dados de teste.
- A reinicialização limpa o protocolo anterior, o indicador de freeze frame, a identificação e a evidência de capacidades. Qualquer falha de inicialização desliga a sessão, incluindo chamadas diretas a init(). Sem repetição automática, pedidos adicionais ao veículo ou comandos de escrita.
- Quatro funções de regressão abrangem mensagens compatíveis, respostas inválidas, paragem antes de ATE0 e limpeza na inicialização direta. Sem dependências.
- Proposta limitada ao backend anterior. Coordenar a adaptação a backend/core/src/obd.rs durante a migração nativa. Formatação com a versão fixada e compilação indisponíveis localmente. Pendentes CI e revisão no HEAD exato e validação com adaptador físico. Sem alegações de recuperação geral ou compatibilidade de hardware.
