# Comparar leituras no mesmo instante

F08.01 · F08.05–06 · F22.06 · [#514](https://github.com/croquete1/obdium/issues/514) · IN_PROGRESS

## O que se via

Na [comparação original](https://github.com/croquete1/obdium/pull/510)
duas curvas de velocidade quase coincidiam. A [legenda numerada](https://github.com/croquete1/obdium/pull/517)
permite identificar a origem, mas ainda era preciso adivinhar o valor
na interseção. Os painéis usam a ordem das leituras. Aplicar esse mesmo
recuo a séries com ritmos diferentes iria comparar instantes diferentes.

## Como confirmar

1. Em **Gravações offline**, abra a cronologia do monitor e escolha o
   exemplo local. Avance até aos 14 segundos e escolha **Comparar**.
2. Use **Inspecionar leituras**. Se a reprodução estiver a decorrer,
   **Pausar e inspecionar** suspende-a. O sinal de menos recua um
   instante e o de mais avança. Também pode clicar no gráfico.
3. Aos 12 segundos, a ECU CAN 7E8 indica 54 km/h. A CAN 7E9 indica
   **Sem amostra**. A reprodução continua nos 14 segundos. Aos zero
   segundos as duas indicam 0 km/h.
4. Isole a terceira série. Volte a abrir o cursor e recue dos 14
   segundos. A leitura anterior ocorreu aos 10 segundos e indica
   39 km/h. O número e a cor continuam a identificar a terceira série.
5. Com o menu aberto a 960 × 540, alterne **Intervalos** e **Leituras**
   na coluna lateral. Fechar o cursor mantém a pausa. Retome a
   reprodução ou a monitorização explicitamente.

## Comparar com os painéis fechados

No monitor em tempo real, escolha **Comparar** e feche o menu e a
coluna de leituras. A 960 × 540, o gráfico ocupa a largura disponível
e a legenda apresenta até seis séries em duas filas. Cada número
identifica a mesma curva, o parâmetro e a ECU. A última leitura vem
acompanhada do estado e da idade em segundos. Os limites e as lacunas
continuam visíveis. Com a coluna aberta, use **Intervalos** quando
os detalhes não couberem junto das leituras.

Com o cursor aberto, confirme o valor no instante indicado ou
**Sem amostra**. Sem o cursor, **A aguardar** indica que o monitor
ainda espera por uma observação. **Sem resposta** assinala a falta
de uma resposta dessa origem. Um valor de 0 km/h continua a ser
uma medição. Na simulação, isolar a sexta série mantém o número 6.
Avançar de página retira a série anterior da legenda.

## O que o cursor mede

O cursor escolhe um instante de observação entre os pontos válidos
visíveis, até seis séries de 60 valores. O clique seleciona a marca
temporal mais próxima uma única vez. Os botões distinguem instantes
mesmo quando estes ocupam o mesmo píxel. O tempo da gravação conta
desde o início do ficheiro. No monitor, conta desde a primeira leitura
visível. Cada série conserva a sua escala vertical e unidade.

A coluna só mostra um valor quando existe uma leitura nesse instante.
**Sem amostra** pode significar que o parâmetro foi lido noutro instante.
Uma lacuna assinala uma interrupção registada na série. Nenhum destes
estados equivale a zero ou confirma, por si só, uma falha da ECU.
Alterar a série, página, modo, filtro ou janela fecha a inspeção anterior.

Com uma sessão ativa, a pausa mantém a identificação do pedido em curso.
A gravação de um ficheiro aguarda a conclusão desse pedido. Cancelar
a sessão limpa os dados e o cursor. Um PNG mantém a seleção, a marca
temporal, as unidades e as lacunas visíveis. O cursor não reduz o CSV,
JSON ou TXT a uma só leitura. O âmbito continua a depender da opção
**Apenas o gráfico atual**.

## Verificação e limites

- O ensaio com ritmos diferentes devolvia 21 em vez de 42 ao recuar
  por posição. A comparação por instante corrige o valor e deixa vazia
  a série sem observação. Uma única leitura produz uma marca no eixo.
- Um filtro inválido podia desfazer a seleção. A navegação valida a
  página antes de mudar de série e a exportação rejeita uma seleção
  que já não existe.
- Os testes exercitam a janela Slint, os cliques, as lacunas, o PNG
  gerado pelo exportador, a pausa, o cancelamento e as respostas tardias.
  Na janela compacta verificam a última leitura e os dois lados do eixo.
- Usaram-se dados sintéticos e um adaptador simulado. Faltam a revisão
  independente, a validação de acessibilidade nas plataformas de destino,
  os controlos de integração e a confirmação com equipamento autorizado.
  Para recuar, reverta a alteração da comparação sobre a
  [sessão anterior](https://github.com/croquete1/obdium/pull/522).
  Os ficheiros existentes conservam o formato.
