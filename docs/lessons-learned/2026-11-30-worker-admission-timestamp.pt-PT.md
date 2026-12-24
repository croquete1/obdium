# Utilização de uma única marca temporal na admissão de tarefas pelo processo nativo — 2026-11-30

[English](2026-11-30-worker-admission-timestamp.md)

F22.04 / problema #26. A proposta anterior comparava Instant::now() com o prazo e voltava a consultar o relógio para registar o início da operação. Um intervalo de agendamento entre as consultas podia admitir uma operação com início registado no prazo exclusivo ou depois dele. Trata-se de um defeito de limite identificado no código, sem falha observada numa transação física.

Usar uma única marca temporal para comparar a admissibilidade e registar o início. Manter a verificação do indicador de encerramento, o prazo do resultado, as verificações de receção e os testes existentes de mensagens expiradas e fila revogada. Acrescentar uma regressão determinística para admissão antes do prazo, no limite, depois dele e em estado revogado. O agendamento posterior à admissão ainda pode atrasar a E/S efetiva. Não há garantia de tempo real estrito ou cancelamento pelo sistema operativo.

Sem dependências de execução ou novos comandos ao veículo. Rustfmt oficial e testes compilados indisponíveis localmente. Exigir validação remota e manter o rascunho. Coordenar os ramos descendentes sem alterar as respetivas diferenças funcionais.
