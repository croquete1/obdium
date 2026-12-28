# Guia da aplicação

[English](desktop.md) · **Português (Portugal)**

[Documentação](README.pt-PT.md) · [Compilar a aplicação](development.pt-PT.md) · [Manual original em inglês](https://provrb.github.io/obdium/)

## Capturas da interface

A [compilação Linux do PR #131](https://github.com/croquete1/obdium/actions/runs/51421243553) gerou estas imagens diretamente a partir do [executável Slint da revisão 78f2fac3](https://github.com/croquete1/obdium/blob/78f2fac31b6ddcbed64593e4bdc13b5456133e96/scripts/capture_slint_visual_evidence.py). Mostram uma versão em desenvolvimento com a sessão desligada. Não foram efetuadas medições num veículo.

### Dados em tempo real

O painel de ligação apresenta a porta série, a velocidade da porta e o protocolo do veículo. A área de leituras está vazia porque a sessão ainda não tem resultados.

![Dados em tempo real no tema escuro do Slint, sem adaptador ligado](slint/live-dark-pt_PT-1440x880-open-1-default.png)

### Veículo e ECUs

No tema claro, as capacidades das unidades de controlo (ECUs) e a identificação do veículo aparecem em secções separadas. A leitura do VIN está indisponível enquanto a sessão estiver desligada.

![Vista do veículo no tema claro do Slint, antes de qualquer leitura](slint/vehicle-light-pt_PT-1440x880-open-1-default.png)

## Usar a aplicação Tauri

As instruções seguintes aplicam-se à aplicação Tauri atual. A [pré-visualização nativa em Slint](../experiments/slint-preview/README.md) tem controlos diferentes. Mantivemos os nomes em inglês para os encontrares no ecrã.

## Modo de demonstração

1. Usa um ficheiro `requests.json` de confiança e sem identificadores na pasta de dados da aplicação. Existe uma [gravação de exemplo](../backend/data/requests.json). Guarda uma cópia dos originais antes de alterar ficheiros.
2. Abre **Connection** e seleciona **DEMO MODE** na lista de portas série.
3. Escolhe **Connect** e confirma que aparece o aviso de demonstração. Todas as leituras deste modo são simuladas.
4. Abre **OBD Dashboard** e seleciona um sensor. Compara a unidade com a do eixo vertical em **Graphs**.

Se faltar uma leitura, confirma se a gravação inclui essa medição. Um valor ausente não equivale a zero.

## Ligação a um veículo

Mantém o veículo imobilizado e segue as instruções do fabricante sobre diagnóstico e ignição. Nunca ligues o motor num espaço fechado nem uses os controlos de diagnóstico durante a condução. Começa por operações de leitura. Não apagues avarias nem alteres o estado do veículo para testar a ligação.

1. Liga o adaptador ELM327 compatível ao veículo e ao computador.
2. Em **Connection**, usa **Refresh serial ports**. A lista inclui as portas indicadas pelo sistema. Atualizá-la não abre as portas nem identifica quais pertencem a adaptadores.
3. Escolhe a porta exata em **Serial port** e a velocidade configurada no adaptador em **Baud rate**. Confirma a velocidade e o **Protocol** na documentação do equipamento.
4. Escolhe **Connect**. A aplicação volta a verificar a disponibilidade da porta. Aguarda a confirmação e verifica se as ECUs responderam antes de interpretares os resultados.

Enquanto a ligação estiver pendente, escolhe **Cancel** para pedir a interrupção e aguarda a confirmação. Se a ligação já tiver sido estabelecida, usa **Disconnect**. Se ao fim de 40 segundos o resultado continuar incerto, a aplicação consulta o estado uma vez. Confirma o estado apresentado e verifica o adaptador antes de tentares de novo. O controlador do sistema pode continuar ocupado. O cancelamento não desfaz comandos de configuração já enviados.

Se ativares **Auto. connect on startup**, confirma que a porta continua associada ao mesmo equipamento. A aplicação verifica o nome, a velocidade e o protocolo guardados. Uma porta pode mudar de dispositivo sem mudar de nome. As configurações antigas sem protocolo mantêm a seleção automática. Se a porta desaparecer, atualiza a lista e escolhe de novo.

## Consultar os painéis

- **OBD Dashboard** — seleciona o cartão de um sensor para suspender o acompanhamento. Para retomar, seleciona-o no fundo do painel.
- **PID List** — consulta os identificadores e as definições personalizadas. Confirma a origem e a aplicabilidade das fórmulas ao veículo.
- **DTC** — regista o código exato e o contexto. Uma falha de leitura não permite concluir que a lista está vazia. O resumo de **Scan** distingue confirmados (03), pendentes (07) e permanentes (0A) e assinala serviços sem resposta. **Cancel** interrompe a espera. Uma leitura já transmitida pode terminar. Aos 22 segundos sem confirmação, a interface recusa resultados tardios. Confirma a ligação antes de tentar novamente.
- **Referências de DTC** — a referência em inglês indica a revisão do catálogo local. Um código pode exigir contexto do veículo e do fabricante ou não constar do catálogo. A aplicação conserva o código mesmo se não conseguir carregar ou verificar o catálogo. Reinicia a aplicação após reparar o recurso. A descrição por si só não identifica uma peça avariada.
- **Exportação de DTC** — a lista JSON mantém `category`, `name`, `location` e `description`. Os leitores com esquema estrito têm de aceitar ainda `ecu`, `status`, `service`, `completedAtUnixMs`, `codeBytes`, `reference`, `scanComplete` e `outcomes`. Cada marca temporal indica a conclusão da leitura do serviço no computador em milissegundos Unix, ou `null` se indisponível. `codeBytes` contém os dois bytes observados do código. Verifica `scanComplete` e o resultado de cada serviço antes de comparar listas. A exportação manual admite resultados parciais. Só uma leitura completa com códigos pode substituir o registo automático.
- **VIN Decoding** — verifica os resultados do catálogo local. Dados em falta não permitem determinar o equipamento de segurança instalado.
- **Settings** — revê as unidades, a privacidade e o arranque. Numa ligação real, **Record OBD Responses** permite guardar respostas. Confirma primeiro o destino em **Choose a File**.

As gravações podem conter o VIN e outros identificadores. Mantém os originais privados, obtém consentimento para qualquer partilha autorizada e usa exemplos sintéticos em relatórios públicos.
