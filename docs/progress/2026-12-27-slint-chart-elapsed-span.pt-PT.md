# F22.05–08 — Intervalo temporal do gráfico nativo

**Estado:** IN_PROGRESS · issues [#26](https://github.com/croquete1/obdium/issues/26) e [#462](https://github.com/croquete1/obdium/issues/462) · sem validação física

## Comportamento

O modelo do gráfico Slint apresenta agora o intervalo monotónico entre a amostra observada mais antiga e a mais recente de cada série ECU/PID. O cálculo usa os valores `Instant` já guardados em `LiveHistory`. A interface formata o valor através da função de apresentação numérica dependente do idioma: segundos com três casas decimais para intervalos a partir de um segundo e milissegundos para intervalos inferiores. Uma única amostra observada mantém o texto existente “sem eixo temporal”. A ordem de leitura continua explícita; não são atribuídos instantes a respostas ausentes nem a lacunas.

O gráfico continua a espaçar as posições por ordem de leitura. O intervalo apresentado descreve a duração real entre as observações nos extremos; não estabelece um eixo x escalado pelo tempo nem etiquetas por amostra.

## Evidência de regressão

- A sequência comum de nove posições inclui duas lacunas sem dados e verifica 8,000 segundos entre a primeira e a última amostra observada.
- A regressão de várias ECU confirma, em separado, 2,000 segundos para CAN 7E8 e 0,000 segundos para a série CAN 7E9 com uma única amostra.
- Uma regressão dedicada confirma que um intervalo de 250 milissegundos é apresentado como 250,000 ms, sem arredondar para zero segundos.
- A prova de capacidade com 61 entradas verifica que a janela Slint retida de 60 amostras cobre 59,000 segundos no modelo e na interface.
- O ensaio de tradução nativa verifica intervalos PT-PT plural em segundos e milissegundos, além do caso de amostra única. A suite de traduções verifica as entradas Slint existentes.

## Limites

Esta alteração acrescenta contexto temporal verdadeiro ao gráfico nativo, mas não fecha a issue #462: a geometria continua por ordem de leitura e ainda não se mediu latência visível equivalente num anfitrião Tauri/WebView2 empacotado. `take_snapshot()` continua a medir uma captura do mecanismo de desenho por software, não a apresentação pelo compositor. Não foi ligado adaptador, não foi usado veículo e não foi enviado qualquer comando ECU.
