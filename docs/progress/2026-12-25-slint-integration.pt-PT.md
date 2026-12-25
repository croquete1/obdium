# F22 — Integração de Slint e critérios em aberto

[English](2026-12-25-slint-integration.md) · [#29](https://github.com/croquete1/obdium/issues/29) · [ADR-001](../decisions/ADR-001-slint-migration.md)

**IN_PROGRESS** em [b9f23707](https://github.com/croquete1/obdium/commit/b9f2370795418e09a8bbf7e97ef43bab6fed21cd). Dos 51 PRs da fila de 24 de dezembro, 25 entraram diretamente na `main`, 24 pelo ramo de integração e o conteúdo de [#186](https://github.com/croquete1/obdium/pull/186) entrou por [#286](https://github.com/croquete1/obdium/pull/286). Os seis ficheiros coincidem. O original foi encerrado sem integração direta. Os PRs de reconciliação não aumentam o total.

**BLOCKED** · O [#127](https://github.com/croquete1/obdium/pull/127) foi encerrado sem integração. O substituto [#287](https://github.com/croquete1/obdium/pull/287) mantém as correções, mas duas conversas no original aguardam resolução pelo revisor. Revalidar a base e a CI antes da integração.

## Integrações diretas

[#106](https://github.com/croquete1/obdium/pull/106), [#109](https://github.com/croquete1/obdium/pull/109), [#111](https://github.com/croquete1/obdium/pull/111), [#112](https://github.com/croquete1/obdium/pull/112), [#113](https://github.com/croquete1/obdium/pull/113), [#114](https://github.com/croquete1/obdium/pull/114), [#115](https://github.com/croquete1/obdium/pull/115), [#116](https://github.com/croquete1/obdium/pull/116), [#117](https://github.com/croquete1/obdium/pull/117), [#120](https://github.com/croquete1/obdium/pull/120), [#128](https://github.com/croquete1/obdium/pull/128), [#131](https://github.com/croquete1/obdium/pull/131), [#122](https://github.com/croquete1/obdium/pull/122), [#156](https://github.com/croquete1/obdium/pull/156), [#160](https://github.com/croquete1/obdium/pull/160), [#167](https://github.com/croquete1/obdium/pull/167), [#168](https://github.com/croquete1/obdium/pull/168), [#257](https://github.com/croquete1/obdium/pull/257), [#258](https://github.com/croquete1/obdium/pull/258), [#259](https://github.com/croquete1/obdium/pull/259), [#262](https://github.com/croquete1/obdium/pull/262), [#263](https://github.com/croquete1/obdium/pull/263), [#264](https://github.com/croquete1/obdium/pull/264), [#269](https://github.com/croquete1/obdium/pull/269), [#277](https://github.com/croquete1/obdium/pull/277).

## Reconciliação na main

| PR | Commit | PRs da fila | Âmbito |
| --- | --- | --- | --- |
| [#285](https://github.com/croquete1/obdium/pull/285) | [2b0a89f2](https://github.com/croquete1/obdium/commit/2b0a89f2030525c4f3e3255ae2591166548d23ea) | — | Estados parciais e origem em PT-PT |
| [#286](https://github.com/croquete1/obdium/pull/286) | [604fb986](https://github.com/croquete1/obdium/commit/604fb9862cc0abd73c7c5b565f644f4126fb985c) | [#186](https://github.com/croquete1/obdium/pull/186) | Publicação manual, sem execução |
| [#288](https://github.com/croquete1/obdium/pull/288) | [5e6c806a](https://github.com/croquete1/obdium/commit/5e6c806a0358d8964f9ee50f25560d7e55cad368) | [#86](https://github.com/croquete1/obdium/pull/86), [#118](https://github.com/croquete1/obdium/pull/118), [#119](https://github.com/croquete1/obdium/pull/119), [#121](https://github.com/croquete1/obdium/pull/121) | VIN local e histórico dos erros do adaptador |
| [#289](https://github.com/croquete1/obdium/pull/289) | [b137e0ce](https://github.com/croquete1/obdium/commit/b137e0ce3560bb6d5eb193db55942bd01ff1083c) | [#104](https://github.com/croquete1/obdium/pull/104), [#124](https://github.com/croquete1/obdium/pull/124) | Escalas por ECU para dados históricos |
| [#290](https://github.com/croquete1/obdium/pull/290) | [c32ef0aa](https://github.com/croquete1/obdium/commit/c32ef0aa469d37b73f62417f0006b097842f12c8) | [#48](https://github.com/croquete1/obdium/pull/48) | Escrita de ficheiros limitada em Tauri |
| [#291](https://github.com/croquete1/obdium/pull/291) | [ed470765](https://github.com/croquete1/obdium/commit/ed47076541e339e5f15580d22dc8a47e005f5aa8) | [#70](https://github.com/croquete1/obdium/pull/70), [#8](https://github.com/croquete1/obdium/pull/8) | Validação final de comandos e ciclo dos DTC |
| [#292](https://github.com/croquete1/obdium/pull/292) | [d7296135](https://github.com/croquete1/obdium/commit/d7296135cc7d3a02c268ee72910daff90fa67768) | [#13](https://github.com/croquete1/obdium/pull/13) | Descodificação DBC passiva, sem catálogos externos |
| [#293](https://github.com/croquete1/obdium/pull/293) | [e0bb2d43](https://github.com/croquete1/obdium/commit/e0bb2d433415b301950b5f48fee93e893017be63) | [#133](https://github.com/croquete1/obdium/pull/133), [#154](https://github.com/croquete1/obdium/pull/154), [#141](https://github.com/croquete1/obdium/pull/141), [#143](https://github.com/croquete1/obdium/pull/143), [#146](https://github.com/croquete1/obdium/pull/146), [#147](https://github.com/croquete1/obdium/pull/147), [#150](https://github.com/croquete1/obdium/pull/150), [#151](https://github.com/croquete1/obdium/pull/151), [#255](https://github.com/croquete1/obdium/pull/255), [#123](https://github.com/croquete1/obdium/pull/123), [#125](https://github.com/croquete1/obdium/pull/125) | Histórico de reprodução, pacotes, CVN e prazos |
| [#294](https://github.com/croquete1/obdium/pull/294) | [adc48c6c](https://github.com/croquete1/obdium/commit/adc48c6cf683852781cc4b56abc923339528f61b) | [#213](https://github.com/croquete1/obdium/pull/213) | Dependências Tauri e permissões |
| [#295](https://github.com/croquete1/obdium/pull/295) | [fdd320b0](https://github.com/croquete1/obdium/commit/fdd320b096c2f50652f299b498f6d66ff167cfe5) | [#194](https://github.com/croquete1/obdium/pull/194) | Auditoria dos três ficheiros de versões |
| [#296](https://github.com/croquete1/obdium/pull/296) | [5ef63542](https://github.com/croquete1/obdium/commit/5ef63542bb5caecded0967c98aeafba0f9769169) | [#165](https://github.com/croquete1/obdium/pull/165) | DoIP só em testes |
| [#297](https://github.com/croquete1/obdium/pull/297) | [b9f23707](https://github.com/croquete1/obdium/commit/b9f2370795418e09a8bbf7e97ef43bab6fed21cd) | — | Bytes Mode 02 e seleção por código Mode 01 |

## Validação e limites

Os registos de cada PR ligam às execuções de CI. O [#297](https://github.com/croquete1/obdium/pull/297) reuniu [#283](https://github.com/croquete1/obdium/pull/283) e [#284](https://github.com/croquete1/obdium/pull/284). Em Windows passaram 814 testes do núcleo, 113 de Slint, 80 testes Python de Slint e o ensaio da janela em PT-PT e inglês. A seleção manual só aceita medições disponíveis na sessão. Escrever um código não envia pedidos.

A aplicação Tauri mantém-se operacional. Antes da substituição faltam a cobertura dos nove protocolos, a paridade do terminal de leitura, a verificação de escalas em direto, a preservação de dados na atualização e reversão, métricas comparáveis de desempenho, avaliação de acessibilidade e aceitação independente em Windows e Linux. A integração não autoriza operações sensíveis. A validação física fica para o fim, com uma pessoa autorizada.

## Alterações posteriores na main

- [#299](https://github.com/croquete1/obdium/pull/299) · [561e1d97](https://github.com/croquete1/obdium/commit/561e1d973bfb8bce2effd68e2ffcc2c723169e1d) · Bytes Mode 01 por ECU na leitura manual.
- [#300](https://github.com/croquete1/obdium/pull/300) · [970d5a26](https://github.com/croquete1/obdium/commit/970d5a264ab750af478f507facffab3c29da77fa) · Estados da demonstração nos dois idiomas.
- [#301](https://github.com/croquete1/obdium/pull/301) · [d0db64c9](https://github.com/croquete1/obdium/commit/d0db64c91f778608a230cb23d2dd917c85fa001b) · Quartos de RPM no resumo do gráfico.
- [#304](https://github.com/croquete1/obdium/pull/304) · [40120b2a](https://github.com/croquete1/obdium/commit/40120b2aa871e4ac107aeb3bb633b2c6099a1ae0) · Carga e posição do acelerador nas gravações Mode 02.
- [#305](https://github.com/croquete1/obdium/pull/305) · [5767a105](https://github.com/croquete1/obdium/commit/5767a1050a09409e89715850069f67761e251ae2) · Validação de sequências Mode 06 gravadas no núcleo, antes da integração no Slint.
- [#306](https://github.com/croquete1/obdium/pull/306) · [4f52c87b](https://github.com/croquete1/obdium/commit/4f52c87b9a179c49b87237612c88027d1ea86dfc) · Bytes Mode 01 no relatório de identificação.
- [#307](https://github.com/croquete1/obdium/pull/307) · [f077f5a7](https://github.com/croquete1/obdium/commit/f077f5a7a06610f2ec998840bb84beac79a0ab49) · Códigos no seletor de medições em direto.
- [#308](https://github.com/croquete1/obdium/pull/308) · [c7b7e05c](https://github.com/croquete1/obdium/commit/c7b7e05cb370b39200f5441378222455dda6eeee) · Códigos na reprodução e identificação da resposta independente da seleção seguinte.

Após o #307 passaram 819 testes do núcleo na validação local do candidato. No #308 passaram 116 testes Rust de Slint, 80 testes Python e o ensaio da janela. A resposta 010C manteve o código quando se selecionou 010D e se mudou o idioma.

## Mode 06 em gravações completas

Na página de gravações, importe uma gravação CAN completa. A consulta é local e não avança a reprodução do modo 01. O índice mostra até 32 pedidos com o número original de cada registo. Pode consultar registos posteriores pelo número.

Exemplo sintético do teste do núcleo em #305. Para a sequência contínua abaixo, introduza **2** como registo inicial e **21** como MID hexadecimal. Selecione **Consultar monitor gravado**.

Guarde estas quatro linhas num ficheiro `monitor.jsonl` e importe-o como gravação.

```jsonl
{"request":"ATI","request_type":"ATCommand","response":"ELM"}
{"request":"0600","request_type":"Arbitrary","response":"0600\r7E8 06 46 00 00 00 00 01\r7E9 06 46 00 00 00 00 01\r>"}
{"request":"0620","request_type":"Arbitrary","response":"0620\r\n7E8 06 46 20 80 00 00 00\r7E9 06 46 20 80 00 00 00\r>"}
{"request":"0621","request_type":"Arbitrary","response":"0621\r7E8 10 0A 46 21 80 24 00 64\r7E8 21 00 00 00 C8\r>"}
```

1. Registo 2 · `0600` — início da descoberta
2. Registo 3 · `0620` — página de suporte seguinte
3. Registo 4 · `0621` — pedido do teste

Na amostra, a ECU `7E8` devolve `TID 80`, `UASID 24` e `0064 / 0000 / 00C8` em hexadecimal. A contagem é 100, com mínimo 0 e máximo 200. A ECU `7E9` anunciou suporte e não devolveu um resultado. Esta ausência é distinta de uma contagem zero e de `NO DATA` do adaptador.

A vista conserva os valores originais. O núcleo converte os UASID `0A`, `0C`, `10`, `16`, `24` e `90`. As escalas desconhecidas e os limites invertidos são assinalados. O limite de 32 linhas de resultados mantém grupos completos por ECU. Os valores não permitem concluir se o monitor passou ou falhou.

Os quatro fluxos da main passaram após cada integração ([#310](https://github.com/croquete1/obdium/pull/310#issuecomment-8056437606), [#314](https://github.com/croquete1/obdium/pull/314#issuecomment-8057159446), [#315](https://github.com/croquete1/obdium/pull/315#issuecomment-8057522243)). No #315 passaram 123 testes Rust Slint, 80 testes Python e o ensaio bilingue. A leitura física e a avaliação humana da acessibilidade continuam pendentes.

## DTC e prontidão por ECU

Guarde estas cinco linhas em `diagnostico.jsonl` e importe o ficheiro na página de gravações. Os dados são sintéticos. Não é necessário ligar um adaptador.

```jsonl
{"request":"03","request_type":"ServiceQuery","response":"03\r7E8 04 43 01 01 33\r7E9 02 43 00\r>"}
{"request":"07","request_type":"ServiceQuery","response":"7E8 03 7F 07 22"}
{"request":"0A","request_type":"ServiceQuery","response":"7E8 04 4A 01 03 00"}
{"request":"0101","request_type":"PIDCommand","response":"0101\r7E8 06 41 01 82 01 01 00\r7E9 06 41 01 00 11 00 00\r>"}
{"request":"0101","request_type":"PIDCommand","response":"NO DATA"}
```

Escolha cada categoria de DTC e leia a resposta seguinte. Nos confirmados (`03`), a ECU `7E8` comunica `P0133` e a `7E9` comunica zero códigos. Nos pendentes (`07`), a resposta negativa `NRC 0x22` não permite concluir que há zero códigos. Nos permanentes (`0A`), a `7E8` comunica `P0300`.

Leia a prontidão duas vezes. O registo 4 mostra as duas ECU. A `7E8` comunica MIL ativa e dois DTC nos bytes `41 01 82 01 01 00`. O registo 5 mostra `NO DATA` e limpa as linhas anteriores. Cada pedido avança de forma independente. Os registos não constituem uma leitura simultânea nem permitem identificar as ECU em falta.

Verificações na `main` após cada integração de DTC gravados, prontidão em direto e prontidão gravada, respetivamente (Windows e Linux). A avaliação humana da acessibilidade e a validação física continuam pendentes.

[#317 · 12ab252d · 6/6](https://github.com/croquete1/obdium/pull/317#issuecomment-8058321425) · [#318 · f2a4bdf3 · 4/4](https://github.com/croquete1/obdium/pull/318#issuecomment-8058655634) · [#319 · ce590895 · 6/6](https://github.com/croquete1/obdium/pull/319#issuecomment-8059136202)

## Seleção por código sem adaptador

**IN_PROGRESS** · F22.05–06 e F11.04

1. Acrescente a linha abaixo ao fim de `diagnostico.jsonl` e volte a importar o ficheiro.
2. No campo do modo 01, introduza `010C`. A seleção muda para «Rotação do motor». Só ao premir «Ler a resposta gravada seguinte» deve aparecer o registo 6, com `1726 RPM` da ECU `7E8`.
3. No campo dos códigos de avaria, introduza `0a` e prima «Ler a próxima resposta gravada de códigos de avaria». O registo 3 mostra `P0300`. Use `03` para os confirmados e `07` para os pendentes.
4. Introduza `03 04` ou `04`. A seleção fica vazia e a leitura fica desativada. Feche a gravação e confirme que os campos ficam limpos.

```jsonl
{"request":"010C","request_type":"PIDCommand","response":"7E8 04 41 0C 1A F8"}
```

A reprodução apresenta medições para `0104`, `0105`, `010C`, `010D`, `010F` e `0111`. Para a pressão absoluta do coletor de admissão (`010B`) e o caudal mássico de ar (`0110`), a reprodução mostra os bytes originais e a origem, quando disponível. A indicação «Escala da ECU por confirmar» significa que não é possível apresentar uma medição. As respostas negativas mantêm o respetivo NRC.

Em direto, as leituras dependem das capacidades da sessão. Os seletores não executam comandos livres. A paridade do terminal continua parcial.

Na demonstração, as RPM inválidas aparecem como «Medição inválida» sem identificador de amostra. Zero continua a ser uma medição válida.

Verificações na `main` após a correção das RPM, a seleção de PID gravados e a seleção de serviços de avaria, respetivamente.

[#321 · fec052f6 · 6/6](https://github.com/croquete1/obdium/pull/321#issuecomment-8068458932) · [#322 · bb9e0dce · 4/4](https://github.com/croquete1/obdium/pull/322#issuecomment-8068643926) · [#323 · 86ce577b · 6/6](https://github.com/croquete1/obdium/pull/323#issuecomment-8069008965)

## Quadros congelados do modo 02

Importe estas cinco linhas sintéticas como um novo ficheiro JSONL.

```jsonl
{"request":"020200","request_type":"Arbitrary","response":"020200\r7E8 05 42 02 00 03 00\r>"}
{"request":"020C0A","request_type":"Arbitrary","response":"020C0A\rSEARCHING...\rNO DATA\r>"}
{"request":"020200","request_type":"Arbitrary","response":""}
{"request":"020200","request_type":"Arbitrary","response":"020201\rNO DATA>"}
{"request":"020200","request_type":"Arbitrary","response":"7E8 05 42 02 00 00 00"}
```

O primeiro registo mostra `P0300` da ECU `7E8`. O segundo indica `NO DATA` para o quadro `0A`. O terceiro tem uma resposta vazia. No quarto, o eco identifica outro quadro, pelo que a resposta fica por verificar. Só o quinto contém uma resposta válida sem código associado. Cada registo representa uma transação independente.

Se o adaptador indicar uma falha, o Slint identifica o registo e o quadro, apresenta a falha e descarta os dados parciais. Por exemplo, uma resposta terminada em `BUFFER FULL>` não confirma uma medição. Uma reinicialização indicada por `LV RESET` tem prioridade sobre o aviso de memória intermédia cheia.

Verificações na `main` após as alterações aos bytes MAP e MAF, ao eco do modo 01 e aos separadores ASCII, respetivamente.

[#325 · 2b2fceeb · 4/4](https://github.com/croquete1/obdium/pull/325#issuecomment-8071130233) · [#327 · cf045bca · 6/6](https://github.com/croquete1/obdium/pull/327#issuecomment-8071373127) · [#326 · dac1f22d · 6/6](https://github.com/croquete1/obdium/pull/326#issuecomment-8071565126)

## F03.05 e F22.05–06 · IN_PROGRESS

O seletor distingue os modos de inicialização KWP e explicita os débitos CAN. O resumo identifica o protocolo pedido. A linha do PID 00 mostra o protocolo associado à resposta de suporte. O teste da janela nos dois idiomas cobre a seleção automática e nove opções manuais, nove sondagens automáticas simuladas, larguras CAN incompatíveis e ausência de dados. A simulação não mede o débito do barramento nem comprova compatibilidade física. As leituras em tempo real dos protocolos antigos continuam limitadas.

Validação na main (seis fluxos por integração)

- [#329 · e1ee1d42](https://github.com/croquete1/obdium/pull/329#issuecomment-8072136742)
- [#330 · ce170e6f](https://github.com/croquete1/obdium/pull/330#issuecomment-8072423033)
- [#331 · 297a054e](https://github.com/croquete1/obdium/pull/331#issuecomment-8072641114)

## F03.03 e F22.05 · IN_PROGRESS

A [sessão](https://github.com/croquete1/obdium/pull/338) distingue ausência de dados, respostas inválidas e tempos limite. Após [perda de ligação](https://github.com/croquete1/obdium/pull/340), a indicação para voltar a ligar só aparece após o encerramento. Se o [envio exceder o tempo limite](https://github.com/croquete1/obdium/pull/341), o Slint indica que a entrega é incerta durante e após o encerramento. Os testes da janela bilingue e da sessão simulada verificam a mensagem e a ausência de novas tentativas. A validação física continua pendente.

## F22.05–06 · Unidades personalizadas e estado dos comandos · IN_PROGRESS

O [PR #349](https://github.com/croquete1/obdium/pull/349) acrescentou g/s, graus e contagem após as 26 opções originais. O construtor de PID personalizados preserva os 29 identificadores. Os símbolos apresentados não alteram os dados guardados. [Passaram os quatro fluxos na main](https://github.com/croquete1/obdium/pull/349#issuecomment-8075973931).

A sessão simulada distingue uma resposta pendente (#347), uma tentativa de leitura sem pedido (#350) e um tempo limite na configuração da porta série (#342). A janela mantém a causa durante e após o encerramento nos dois idiomas. Estes testes não comprovam a compatibilidade física.
