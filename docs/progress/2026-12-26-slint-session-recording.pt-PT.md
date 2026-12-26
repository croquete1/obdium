# Gravar os pedidos de uma sessão Slint

[English](2026-12-26-slint-session-recording.md) · [F22.05–06 e F08.04](https://github.com/croquete1/obdium/issues/449) · [Pré-visualização](../../experiments/slint-preview/README.md)

A gravação é opcional e começa desligada em cada sessão. As respostas podem incluir um VIN ou outros dados pessoais. Grave apenas com autorização. Use uma pasta privada e não publique os ficheiros. O conteúdo é texto simples.

## Recolha e conservação

1. Com o adaptador ligado e sem uma operação em curso, abra **Definições** (Ctrl+6) ou **Gravar pedidos…**. Leia o aviso, selecione **Tenho autorização para gravar** e escolha **Iniciar gravação**. Estas ações não enviam pedidos.
2. O cabeçalho indica que a gravação está ativa. A contagem representa pares completos de pedido e resposta. Uma consulta pode originar vários pares. Pode consultar os totais nas Definições.
3. Escolha **Parar gravação**. Se uma consulta ainda estiver em curso, o resultado pode aparecer no diagnóstico, mas fica de fora da gravação. Desligar o adaptador conserva a parte já concluída. A ligação seguinte não pode acrescentar-lhe dados.
4. Escolha **Guardar gravação…** e indique um ficheiro local novo com a extensão `.jsonl` no prazo de cinco minutos. Use uma pasta com suporte para ligações físicas entre ficheiros. Os ficheiros existentes são preservados. Se cancelar ou a escrita falhar, a cópia em memória continua disponível. Se o resultado for incerto, verifique a pasta antes de repetir.
5. Depois de confirmar o conteúdo guardado, a aplicação elimina a cópia em memória. Em **Gravações offline** (Ctrl+5), escolha **Importar gravação de pedidos…** para voltar a abrir o ficheiro. Para desistir sem guardar, selecione **Eliminar a cópia em memória** e **Confirmar eliminação**.

Ao tentar fechar a janela, a aplicação para a gravação e pede uma decisão se houver dados por guardar. Feche primeiro o seletor de ficheiros, se estiver aberto. Uma falha do processo pode fazer perder os dados que ainda só existem em memória.

## O que fica no ficheiro

A gravação inclui as transações completas e aceites da sondagem, do inventário de PID, das leituras em tempo real, da prontidão, dos códigos de avaria e do quadro 00. Conserva a ordem dos pedidos e as respostas das várias ECU. Exclui a inicialização, o pedido de VIN, a identificação do adaptador, os comandos personalizados, a demonstração e a reprodução.

O limite é de 100 000 entradas e 16 MiB, com espaço reservado para a conversão para a matriz JSON anterior. Ao atingir o limite ou se a recolha for interrompida, a aplicação conserva os grupos completos anteriores e identifica a paragem na janela. Guarde essa parte como uma gravação parcial. O formato JSON Lines não inclui um indicador de interrupção nem os tempos de cada leitura. O registo contínuo com rotação continua fora deste âmbito.

## Verificação sem equipamento

Os testes do [núcleo](../../backend/core/src/diagnostic_session/tests/recording.rs) verificam as duas formas de reabrir uma gravação, os limites, a origem e o isolamento entre sessões. Os [testes da janela](../../experiments/slint-preview/src/core_boundary_tests/session_recording.rs) usam respostas sintéticas, um seletor controlado e ficheiros temporários reais. A validação física fica para o fim.
