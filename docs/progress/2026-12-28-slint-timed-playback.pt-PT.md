# Cronologia de gravações no Slint

F08.06 · F22.05–06 · [#513](https://github.com/croquete1/obdium/issues/513) · IN_PROGRESS

## Rever uma gravação

1. Prima **Ctrl+5** e escolha **Cronologia do monitor…**. Para testar sem
   adaptador, use **Explorar exemplo**. Há seis séries, duas ECU e 29
   instantes ao longo de 56 segundos.
2. Para rever um ficheiro, use **Abrir JSON do monitor…**. Pode escolher
   um [JSON do monitor](2026-12-28-slint-monitor-export.pt-PT.md) ou uma
   cópia preparada para partilha. A aplicação identifica a origem declarada
   no ficheiro. Não confirma a identidade da ECU nem a exatidão dos dados.
3. A gravação abre em pausa no primeiro instante disponível. Use **Anterior**
   e **Seguinte** para percorrer os instantes. As respostas simultâneas
   avançam em conjunto. **Início**, **Fim** e a barra de posição também
   interrompem a reprodução. Uma gravação com um só instante permite
   consultar os valores sem iniciar um relógio.
4. Use **Reproduzir** e escolha uma velocidade entre 0,25× e 8×. O relógio
   monotónico desconta as pausas. Sair da cronologia coloca a reprodução
   em pausa. **Voltar à cronologia** mantém a posição e os filtros.
   **Fechar ficheiro** retira os dados da memória e preserva o original.

**Importar gravação de pedidos…** continua disponível em **Gravações offline**.
Os registos antigos sem tempos comuns mantêm a consulta independente por PID.
O leitor da cronologia não abre portas, não envia comandos e não preenche o
histórico de uma sessão de diagnóstico. Uma ligação ativa mantém o respetivo
estado e os controlos de interrupção.

## O que o gráfico mostra

A 960 × 540, a lista ao lado do gráfico mostra as quatro leituras da
página ou até seis séries numeradas em **Comparar**. A lista permanece
visível ao fechar o menu. Escolha **Intervalos** para consultar mínimos,
máximos e lacunas. **Leituras** volta a mostrar os valores. Se a janela
tiver altura e largura suficientes, os painéis ocupam duas colunas e a
legenda da comparação aparece por baixo do gráfico.

A barra acompanha o tempo de reprodução. O instante de cada leitura
corresponde à sua posição no ficheiro. Aos 42 s do exemplo, a rotação do
motor é de 2600,25 RPM. Em **Painéis**, recue três posições no cursor.
**Cursor aos 36 s · 1340,25 RPM** identifica a observação anterior. A
barra mantém-se nos 42 s. Se uma ECU comunicar com menos frequência,
o painel pode indicar uma leitura anterior à posição da barra. Uma
resposta em falta fica sem valor.

- Em **Painéis** e **Histogramas**, o cursor percorre as posições de
  cada série na janela de 15, 30 ou 60 amostras válidas. Um passo pode
  coincidir com uma lacuna. Cada origem conserva o seu próprio instante.
  Os histogramas contam as leituras válidas até à posição da barra.
- **Comparar** usa [um cursor comum às origens visíveis](2026-12-28-slint-comparison.pt-PT.md).
  O eixo começa na primeira leitura visível e indica os segundos desde
  o início do ficheiro, mesmo após filtrar ou reduzir a janela. Cada
  série tem a sua escala vertical. Mover o cursor pausa a reprodução.

### Com o adaptador ligado

O cabeçalho identifica a origem da gravação. A barra de ferramentas
mantém o estado do adaptador, a gravação de pedidos e as opções de
interrupção disponíveis. Numa ligação em repouso, após carregar um
ficheiro, escolha **Mostrar painel de ligação** para consultar a porta e
**Ocultar painel de ligação** para voltar às leituras. As outras páginas
mantêm a escolha anterior. Um pedido pendente, uma gravação de pedidos,
um erro ou o encerramento repõem a disposição habitual da sessão.

Cancelar a substituição preserva o ficheiro e a escolha do painel. Um
novo ficheiro abre com a sua própria vista. Se terminar de abrir enquanto
consulta outra página, verá a origem e as primeiras leituras em conjunto
ao regressar.

### Lacunas

Na demonstração, aos 12 segundos, a ECU CAN 7E8 comunicou 54 km/h e a ECU
CAN 7E9 ficou sem resposta. A segunda série tem uma interrupção. Aos 10
segundos mostrava 39 km/h. Mudar de instante recalcula também as estatísticas,
os limites e o cursor. Um zero continua a ser uma medição.

O monitor pode agrupar várias interrupções num único marcador. Sem hora
própria, só se apresenta uma ausência datada se o último pedido a indicar ou
se outra ECU situar o mesmo pedido entre observações retidas. Um marcador
isolado não permite deduzir a duração da pausa. Uma série sem amostras
anteriores pode ter perdido dados antigos por atingir o limite de retenção.

## Guardar uma cópia

**Preparar cópia…** inclui todas as séries do ficheiro, mesmo as ocultas.
Para limitar os dados, guarde primeiro apenas o gráfico pretendido no monitor.
A cópia substitui cada endereço por um identificador estável no ficheiro,
como `ECU 1`. Retira a hora civil, a contagem de pedidos da sessão e os
valores de latência. As medições, as unidades, a origem declarada, a cadência
e os tempos relativos mantêm-se. Estes padrões podem identificar pessoas.

Reveja o aviso e escolha **Guardar cópia…** ou **Cancelar**. A aplicação
volta a ler a representação da cópia antes de publicar os dados. Verifica
o conteúdo gravado e exige um novo nome numa pasta local com suporte para
ligações físicas. A escolha expira ao fim de cinco minutos. Nunca envia o
ficheiro. Reveja a cópia e obtenha autorização antes de a partilhar.

## Limites e verificação

- Aceita ficheiros JSON locais até 8 MiB dos formatos `obdium.monitor.v1`
  e `obdium.monitor.share.v1`, com até 128 séries e 60 medições por série.
  Um ficheiro inválido ou um cancelamento preserva a gravação já carregada.
- A cópia não contém as provas de configuração da escala da ECU. O leitor
  apresenta os números declarados de MAP e MAF apenas como dados do ficheiro.
- Os testes em `live_workbench::playback` cobrem as duas versões, o relógio,
  os modelos Slint, a troca de unidades e idioma, a publicação sem substituição
  e a reabertura das 7680 medições no limite de capacidade.
- A validação local de teclado, acessibilidade e imagens usa dados sintéticos.
  A revisão independente, a validação humana com tecnologias de apoio, a
  sessão longa e as medições com adaptadores físicos continuam pendentes.
  A alteração não migra bases de dados. Reverter o lote mantém os ficheiros,
  mas as versões anteriores não têm o leitor de cronologia.
