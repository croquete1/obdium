# Lições sobre o catálogo e a identificação F23 — 2026-12-09

[English](2026-12-09-f23-catalogue-lessons.md)

Acompanhamento em [#161](https://github.com/croquete1/obdium/issues/161) e [#33](https://github.com/croquete1/obdium/issues/33). Este registo datado reúne lições dos PRs #163–#168 e #199 e mantém as regras em vigor. Salvo indicação em contrário, cada observação provém da CI ou da revisão neste repositório.

## Fontes utilizadas e alcance da evidência

| Fonte | Licença | O que comprova | Limitações |
| --- | --- | --- | --- |
| Conjuntos de sinais e respostas gravadas da [OBDb](https://github.com/OBDb) | CC BY-SA 4.0 | Definições do modo 22 por modelo e comprimentos exatos das respostas gravadas | Sem restrições por versão de software ou validação física no OBDium. A OBDb pede contacto antes do lançamento de um produto |
| [NHTSA vPIC](https://vpic.nhtsa.dot.gov/) | Domínio público nos EUA | Padrões de VIN norte-americanos por modelo e ano e códigos de modelo VW, Audi e Porsche nas posições 7-8 | A maioria dos modelos exclusivos da Europa (Skoda, Seat, Cupra, Renault, Peugeot, Citroën) |
| [odxtools](https://github.com/mercedes-benz/odxtools) `somersault.pdx` | MIT | Um ficheiro PDX/ODX real para testar o analisador | Sem definições de ECUs reais (a ECU é fictícia) |
| [python-doipclient](https://github.com/jacobschaer/python-doipclient) | MIT | Verificação independente dos formatos das mensagens DoIP | Sem acesso ao próprio texto da ISO 13400-2 |

## Lições

### F23-L01 — Uma regra simples de prefixos oculta uma segunda região WMI
- Observação — A inferência do ano do modelo só aceitava VIN norte-americanos com prefixos 1–5. Um teste do registo com um VIN Hyundai `7YA` falhou na CI. Os prefixos `7F`–`70` estão atribuídos aos Estados Unidos.
- Prevenção — Manter um VIN sintético por região WMI nos testes do registo e exigir um dígito de controlo válido antes de ler a posição 10.

### F23-L02 — A deslocação do núcleo partilhado pode deixar um módulo para trás
- Observação — Após a mudança do código na main para `backend/core/src`, a integração de branches antigas registou o módulo no novo `lib.rs` enquanto o Git manteve o ficheiro em `backend/src` (DoIP, ODX). O Git não assinalou conflitos, mas a compilação teria falhado.
- Prevenção — Após integrar uma branch anterior à mudança, listar `backend/src/*.rs` e comparar com as entradas `pub mod` em `backend/core/src/lib.rs`.

### F23-L03 — Três ficheiros de bloqueio resolvem o mesmo núcleo
- Observação — `backend/Cargo.lock`, `backend/core/Cargo.lock` e `experiments/slint-preview/Cargo.lock` fixam as dependências do núcleo. Ao adicionar uma dependência ou aplicar uma atualização de segurança a um único ficheiro, os restantes falhavam com `--locked` ou permaneciam vulneráveis (`serde_json` 1.0.154, #187/#199). O Cargo também regista os pacotes opcionais referidos em funcionalidades com referências fracas (`zlib-rs` através de `flate2`).
- Prevenção — Atualizar os três ficheiros de bloqueio em conjunto e confirmar que cada ligação entre dependências corresponde exatamente a uma entrada de pacote.

### F23-L04 — Sequências de escape geradas por scripts podem tornar-se bytes de controlo literais
- Observação — Uma cadeia de teste que deveria conter `\n\u{1b}` chegou ao código como caracteres de controlo em bruto. Só a comparação após a formatação revelou o problema.
- Prevenção — Procurar bytes de controlo (`grep -P '\x1b'`) nos ficheiros alterados antes de publicar alterações geradas.

### F23-L05 — É preciso comparar um padrão exclusivo no seu contexto real
- Observação — As regras de VIN europeus começaram por excluir todos os modelos porque as posições 7-8 eram desconhecidas nos padrões dos restantes modelos. A comparação do padrão completo com o preenchimento europeu `ZZZ` nas posições 4-6 permitiu determinar corretamente a exclusividade.
- Prevenção — Antes de guardar o registo no Git, testar se há conflitos nas regras de VIN geradas entre perfis com anos sobrepostos.
