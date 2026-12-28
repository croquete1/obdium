# Legibilidade do monitor Slint

F07.03 · F08.01–02/05 · F22.06 · [#514](https://github.com/croquete1/obdium/issues/514) · IN_PROGRESS

## O que se via

A [comparação e os histogramas](https://github.com/croquete1/obdium/pull/510)
e os [painéis em pausa](https://github.com/croquete1/obdium/pull/512)
reproduzem os quatro casos com a demonstração integrada.

- A 960 × 540, com os dois painéis abertos, os controlos de ligação
  inativos e os avisos repetidos deixavam todas as medições fora da área
  visível. O menu cortava o atalho no topo.
- A 1440 × 880, a faixa de exportação afastava a ação do âmbito
  escolhido. Os últimos cartões perdiam a legenda do cursor. Uma pausa
  sem comunicação também anunciava um possível pedido em curso.
- As duas curvas de velocidade quase coincidiam. A cor era a única
  ligação entre uma curva e a legenda. Cada barra do histograma
  repetia os limites e a posição do cursor não identificava o intervalo.

## Alterações

Na [demonstração de #517](https://github.com/croquete1/obdium/pull/517),
a coluna de leituras substitui a configuração do adaptador enquanto este
está desligado e sem erro, gravação, cancelamento ou encerramento. Antes de iniciar a monitorização, a seleção usa a largura
disponível para mostrar os seis parâmetros e os respetivos intervalos.
A barra superior identifica a simulação. O regresso à sessão
normal repõe o estado e as ações do adaptador. A pausa e um pedido
pendente têm indicadores independentes. O formato, o âmbito e a ação
de guardar ficam juntos.

Os cartões adaptam-se à altura do texto e à janela. A comparação liga
cada número a uma observação e à respetiva ECU, com escala individual
e tempo decorrido comum. Uma coincidência pode ocultar um marcador.
Selecionar a série permite isolá-la. Cada limite do histograma aparece
uma vez. Os parênteses retos marcam a contagem do intervalo sob o cursor.
Uma lacuna não acende nenhuma barra. O último intervalo inclui o máximo.

## Monitor com uma sessão ativa

As primeiras capturas mostravam uma demonstração sem ligação. Ao simular
o estado de uma sessão a 960 × 540, a coluna da porta série deixava apenas
um dos seis parâmetros de exemplo inteiramente visível. Em pausa ou com
um pedido pendente, o rodapé cortava o primeiro gráfico. Durante a leitura
perdia-se a legenda do cursor. A mensagem de leitura pontual também pedia
uma verificação que o próprio monitor já efetua entre leituras.

Depois de observar os parâmetros suportados, a seleção usa a largura
disponível. A sessão começa sem parâmetros selecionados. A imagem de teste
mostra quatro já escolhidos para verificar também os intervalos inativos.
Ao iniciar, **Leituras** e **Ligação** permitem alternar entre a página de
medições e os detalhes da ligação. O cabeçalho distingue o estado do
adaptador da pausa do monitor. Uma resposta anterior não garante que uma
ECU continue acessível.

Uma pausa impede novos pedidos. Uma resposta de leitura que chega depois
da pausa não acrescenta uma medição. Se ainda estiver a decorrer uma
verificação de capacidades, confirma-se a origem antes de permitir a
exportação. A gravação de pedidos, o cancelamento e a opção de desligar
mantêm os controlos da sessão. Erros e encerramento repõem a mensagem
completa.

Para verificar sem adaptador, executar os testes com a sessão
simulada em `core_boundary_tests::live_workbench::active` e as capturas
`monitor-session-selection`, `monitor-session-running`,
`monitor-session-pending` e `monitor-session-export` com os painéis
abertos. Estas capturas usam apenas o histórico sintético. A verificação
inclui a posição do seletor da barra lateral para impedir que este cubra
valores, além do gráfico e da legenda do cursor. A versão com sessão pode
ser revertida para a apresentação de #520 sem converter ficheiros.

## Como verificar

1. Abrir **Dados em tempo real** com Ctrl+1. Abrir o monitor e iniciar
   a demonstração. Selecionar pelo menos quatro parâmetros, incluindo
   velocidade, para observar as duas ECU e mudar de página.
2. Comparar, isolar cada velocidade e voltar a todas as séries.
   A posição do número deve coincidir com uma leitura real. Verificar
   os intervalos, as lacunas e os valores zero nos histogramas.
3. Recuar o cursor, pausar e alternar o âmbito e o formato da exportação.
   Confirmar que os controlos são acessíveis por teclado e que o estado
   da simulação não sugere um pedido ao veículo.
4. Repetir com os painéis abertos a 960 × 540 e fechados a 1440 × 880.
   Confirmar o atalho, o primeiro gráfico completo na janela pequena
   e os quatro cursores na janela larga. Repetir nos dois idiomas e temas.

## Evidência e limites

As capturas de referência falharam a verificação de gráfico e de legenda
no cenário em pausa. A prova automática usa o tamanho real, o deslocamento
do menu e os píxeis do gráfico e da legenda. Os testes cobrem a contagem,
o limite máximo, os dados em falta, a coincidência de marcadores e a
reposição da coluna de ligação. Os resultados por plataforma e as capturas
ficam no PR. A simulação não estabelece aceitação em veículo, revisão
humana de acessibilidade nem aprovação de lançamento.

As alterações de apresentação preservam os pedidos ao adaptador, o
formato dos dados e as preferências. A correção da demonstração
do PR #517 pode ser revertida para #512, preservando as leituras exportadas.
