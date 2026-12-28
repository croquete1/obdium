# Monitor de dados em tempo real no Slint

[Problema #509](https://github.com/croquete1/obdium/issues/509) · F03.03–04/08 · BUG-010 e BUG-014 · F08.01–03 · F22.05–06 · IN_PROGRESS

[English](2026-12-28-slint-live-monitor.en.md)

## Utilização sem adaptador

1. Em **Dados em tempo real** (Ctrl+1), abra **Monitor em tempo real**.
2. Inicie a demonstração sintética. Selecione os parâmetros e os intervalos pretendidos. **Selecionar tudo** inclui seis parâmetros e duas origens para a velocidade.
3. Inicie a monitorização simulada. Em **Painéis**, recue com o cursor e mude de página para percorrer as séries. A janela retém 15, 30 ou 60 amostras válidas por série. As interrupções também ocupam posições no gráfico.
4. Em **Comparar**, consulte até seis séries alinhadas pelos instantes de observação. O eixo vertical usa o mínimo e o máximo de cada série. Uma mesma altura pode representar grandezas diferentes. Escolha uma série pelo nome e pela ECU para a isolar.
5. Em **Histogramas**, consulte a contagem por intervalo. Os limites são inclusivos à esquerda, com o máximo incluído no último intervalo. Uma série constante gera uma barra. Mínimo, média e máximo usam apenas valores válidos.
6. Pause, retome ou pare. Sair da vista pausa a aquisição. Voltar à vista mantém a pausa. Para recomeçar, escolha **Nova seleção**. Terminar a demonstração descarta as séries sintéticas.

A sequência sintética local foi criada para este painel. Inclui imobilização, rotações fracionárias e respostas em falta na segunda ECU. Não representa um veículo real. Uma lacuna interrompe o traço. Lacunas consecutivas sem observação intermédia podem ocupar uma só posição.

## Sessão nativa

O operador liga o adaptador e consulta os parâmetros suportados. A seleção inicial está vazia. Só o início explícito autoriza a repetição de consultas e leituras em série. As operações de leitura usam o worker e as verificações de uma leitura individual. Uma leitura consome a autorização da consulta de capacidades. MAP e MAF exigem também prova da escala por ECU em cada operação suportada. O suporte anunciado isoladamente é insuficiente.

Cada transação pode envolver várias mensagens. O intervalo mínimo entre submissões do monitor é um segundo. Os intervalos de 2, 5, 10 e 30 segundos são objetivos individuais. Uma consulta de capacidades pode ocupar o segundo anterior à leitura. Sob carga, tem prioridade o parâmetro com o prazo mais antigo. Se uma operação demorar, os ciclos perdidos não formam uma fila. A duração da leitura mede o tempo desde a submissão até à conclusão no worker. Exclui a consulta anterior e a espera pela atualização visual.

A idade usa o relógio monotónico do computador. Um valor que atingiu o intervalo previsto é marcado como desatualizado. Uma ECU em falta conserva os dados históricos sem publicar um zero ou o valor anterior como atual. O filtro de ECU afeta a apresentação. Não muda o destino das consultas.

A pausa ou a paragem impede o envio do pedido seguinte. Um pedido já enviado pode terminar e atualizar a leitura individual. O monitor descarta esse resultado, mesmo que o operador retome imediatamente. Uma intervenção manual tem prioridade. Um erro de leitura termina a sequência. A substituição da sessão ou a mudança de protocolo, de origens ou do suporte necessário invalida as séries afetadas. As verificações não identificam um veículo diferente com endereços e capacidades idênticos.

Os resultados individuais anteriores podem ser substituídos pelas transações do monitor. A gravação de sessão, quando previamente autorizada, continua a ter os seus próprios limites e pode conter dados privados. O monitor mantém no máximo 128 séries de 60 observações na memória. Não inicia gravações, não escreve na ECU e não altera as definições do operador.

## Evidência e limites

A origem da lacuna nos gráficos MAP/MAF era a perda da indicação de escala verificada ao converter a série para apresentação. O histórico nativo e a reprodução preservam essa indicação. As medições sem prova continuam indisponíveis. O teste de duas horas simuladas verifica 8 000 transações, 4 000 leituras, a cadência de dois parâmetros e o limite de amostras por série. Não mede a memória residente durante duas horas reais nem substitui um ensaio com adaptador.

O objetivo de paridade continua aberto. Faltam medições por adaptador, validação física por operador autorizado, integração das dependências, revisão final e aceitação em Windows e Linux. Não há alteração à aplicação distribuída.
