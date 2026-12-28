# Guardar medições e gráficos no Slint

**IN_PROGRESS** · F08.05 e F22.05–06 · [#511](https://github.com/croquete1/obdium/issues/511) · Requer o [monitor nativo do PR #510](https://github.com/croquete1/obdium/pull/510).

## Experimentar sem veículo

1. Abra **Dados em tempo real** com Ctrl+1 e escolha **Monitor em tempo real**. Inicie a demonstração, selecione todos os parâmetros e inicie a monitorização simulada.
2. Aguarde pelas primeiras leituras. Escolha um filtro de ECU, a vista e o número de amostras. Pode isolar uma linha na comparação.
3. Escolha **Pausar monitorização** ou **Parar monitorização**. Aguarde até terminar um eventual pedido em curso. Antes de iniciar uma nova seleção, escolha o formato e guarde o ficheiro.
4. Selecione um nome novo numa pasta local que permita ligações físicas. O prazo é de cinco minutos. Os ficheiros existentes são preservados. O monitor continua em memória depois da gravação.

| Formato | O que fica no ficheiro |
| --- | --- |
| CSV | Uma linha por medição, mais o estado final de cada sinal que não teve resposta ou ainda aguarda uma leitura. UTF-8, vírgula como separador, ponto decimal e texto entre aspas. |
| JSON | Documento `obdium.monitor.v1` com metadados e uma lista de séries por PID e ECU. Inclui a cadência pretendida e a duração da última leitura, quando conhecida. |
| TXT | Registo legível por ordem cronológica com origem, unidade, estado e interrupções. |
| PNG | A página atual de painéis, comparação ou histogramas, com a unidade apresentada e identificação da simulação. A imagem é desenhada pelo Slint numa superfície própria. |

O CSV, o JSON e o TXT usam as unidades de origem. Por omissão incluem todo o histórico disponível, até 60 medições por série e 128 séries. **Apenas o gráfico atual** limita a seleção ao filtro, à página, à série isolada e à janela de 15, 30 ou 60 medições. O PNG usa sempre essa seleção. Uma linha isolada é desenhada com o seu próprio intervalo temporal. Nenhum formato recupera amostras que já saíram do histórico.

## Interpretar o tempo e as lacunas

`selected_utc` é o instante de seleção no computador. `age_ns` indica quantos nanossegundos antes da seleção ocorreu a observação, medidos pelo relógio monotónico. O valor zero é uma observação válida. `missing` indica falta de resposta da ECU e `waiting` indica que ainda não houve leitura. Os campos em falta ficam vazios ou nulos.

`gap_after` assinala uma pausa ou uma ou mais respostas em falta depois da amostra. Não existe um instante individual para cada intervalo sem dados. O contador de leituras abrange a execução inteira e pode exceder as amostras retidas. Uma leitura pode originar várias medições de ECU diferentes. A exportação não contém o VIN, a porta, mensagens em bruto, nomes de ficheiros nem descrições livres. Reveja os padrões de velocidade e a hora antes de partilhar.

## Correções e validação

Uma resposta de identificação recebida depois de parar podia conservar os gráficos de uma rede anterior. A paragem descartava a referência ao pedido pendente. O monitor conserva agora apenas a referência necessária para validar a origem. Se a rede ou o suporte mudarem, retira o histórico e impede a exportação sem enviar outros pedidos.

A seleção perde a validade no reinício da demonstração, na retoma da aquisição, numa nova operação de diagnóstico ou quando a sessão termina. A publicação usa a fila exclusiva dos relatórios. A gravação é feita num ficheiro temporário verificado e a ligação final não substitui um destino ocupado. Se a verificação posterior falhar, confirme o destino antes de repetir.

Os testes usam transporte simulado, janelas Slint e ficheiros locais de teste. Incluem 7 680 medições, dados negativos, várias ECU, respostas em falta, campos incompatíveis com folhas de cálculo, cancelamento e mudança de sessão enquanto o seletor está aberto. A aceitação da exportação de históricos persistentes depende da F08.04. A integração, a revisão e a aceitação de plataforma continuam pendentes.
