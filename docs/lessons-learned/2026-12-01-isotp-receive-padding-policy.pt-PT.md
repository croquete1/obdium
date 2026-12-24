# Política de preenchimento na receção ISO-TP — 2026-12-01

[English](2026-12-01-isotp-receive-padding-policy.md)

AUTO-015, F02.04/F03, parte de #19/#33. Base 4ba62051. Fonte [Linux kernel ISO-TP documentation](https://docs.kernel.org/networking/iso15765-2.html) sobre a verificação do comprimento e conteúdo do preenchimento na receção. Política de autoria independente para CAN clássico com endereçamento normal, sem adaptação da implementação Linux ou alegação geral de conformidade ISO.

- Os consumidores existentes mantêm o comportamento permissivo, sem presumir byte de preenchimento, perfil ou capacidade ELM. As regras explícitas FullLength e FullLengthWithByte distinguem comprimento incorreto de conteúdo incorreto. Verificar apenas os bytes não utilizados. Aplicar o mesmo contrato a tramas já divididas em elementos e a texto ELM.
- Uma regra estrita abrange toda a transação e só deve ser selecionada com evidência sobre o perfil e o adaptador. Esta alteração não liga a seleção de perfil à utilização em tempo real. Sem alterações a CAN FD, endereçamento alargado ou misto e controlo de fluxo.
- Seis novas funções de regressão sintéticas cobrem formato compacto ou preenchido, zero real nos dados, byte ou comprimento incorreto, última trama consecutiva, tramas completas, duas ECU e precedência de dados malformados. Uma resposta inválida faz falhar todo o lote.
- Sem alterações de dependências, E/S do veículo ou comandos sensíveis. Pendentes formatação com versão fixada, validação com e sem interface em Windows/Linux, Clippy, RED/GREEN compilados e revisão independente. Sem aceitação de hardware.
