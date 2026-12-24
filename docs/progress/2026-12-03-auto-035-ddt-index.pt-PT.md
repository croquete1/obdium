# AUTO-035 — Índice local de identificação do catálogo DDT

[English](2026-12-03-auto-035-ddt-index.md)

2026-12-03. IN_PROGRESS. F10.01–03/F10.05, #24/#26/#33. Base b661da9930f1db7d139c3de1d0a53bee8aa0ff92.

Fonte de investigação fixada em cedricp/ddt4all@09a39795725b7e510041436cdde3b1d65609142c
- Em src/ddt4all/core/ecu/ecu_database.py, db.json é um mapa cuja chave é a referência do membro. autoidents é um vetor com os campos diagnostic_version, supplier_code, soft_version, version. O percurso ZIP acrescenta duas vezes a identidade final, mesmo quando vazia.

- Em ecu_ident.py, comparações aproximadas e por prefixo podem associar versões diferentes. A concatenação de cadeias de identidade não garante chaves sem colisões.

- Em tests/unit/core/ecu/test_ecu_database.py, preservam-se códigos de projeto completos, os endereços lógicos usam texto hexadecimal e a ausência do arquivo não é fatal.

- Em ecu_file.py, as definições JSON individuais usam outros nomes nos campos autoident (diagversion/supplier/soft/version). Não trocar os esquemas.

- Em data_item.py / ecu_data.py, firstbyte começa em um. bitoffset, substituição da ordem dos bytes por item e escalas com sinal exigem testes independentes. A versão de origem v3.1.5 regista uma correção little-endian de 16 bits (#1919). Não presumir numeração DBC Motorola dos bits nem usar fórmulas arbitrárias.

As versões oficiais https://github.com/cedricp/ddt4all/releases identificam ecu.zip como distribuição separada. A licença GPL-3.0-or-later do código não concede direitos de redistribuição da base do fabricante. O catálogo preparado em #13 permanece suspenso. Esta alteração não copiou dados de fabricantes, código externo ou traduções.

Implementou-se em Rust um importador original dos bytes já extraídos de db.json com as dependências serde existentes. Limitar tamanho de entrada, número de destinos, comprimento dos campos e listas por destino. Rejeitar todo o índice perante chaves duplicadas de mapas JSON, campos conhecidos repetidos, colisões de nomes de membros ao ignorar maiúsculas e minúsculas ou referências inseguras. Usar um subconjunto estrito de membros JSON sem subdiretórios, endereço lógico hexadecimal explícito e tuplos exatos de projeto, protocolo e identidade. Eliminar identidades repetidas no mesmo membro e preservar ambiguidades entre membros. Identidades vazias servem apenas para inventário. Excluir seleção só pelo VIN e correspondência alternativa por prefixo. Sem leitura do sistema de ficheiros, arquivos ou XML, pedidos executáveis, ativação de perfis, E/S de rede ou adaptador, persistência ou suporte de hardware. Um candidato único não comprova a definição nem autoriza consultas.

Seis regressões sintéticas. Regra 22 — formatador fixado, Rust e Docker indisponíveis localmente. Exigir formatação e CI remotas e manter rascunho até revisão. Sem execução local, novas dependências ou integração. Adaptar à versão nativa após verificações. Próximas etapas independentes — inventário de arquivos fornecidos pelo utilizador com direitos verificados e limites de caminhos e tamanho, descodificador estrito de leitura de campos JSON individuais e testes sintéticos de sinal, ordem e escala, revisão do analisador XML, verificações exatas de identidade da sessão e ECU e depois medições diesel específicas verificadas. Excluir expressões Python arbitrárias e rotinas de manutenção. Para reverter, desfazer o commit funcional.

## Auditoria posterior — completude da identidade AUTO-035

O percurso XML de ecu_database.py fixado constrói valores provisórios de identidade 00 / ?????? / 0000 / 0000 quando não existe AutoIdent. O inventário do catálogo deve distinguir estes valores da identidade exata observada na ECU. Conservar as entradas para inspeção e rejeitar como evidência incompleta campos com pontos de interrogação e versões de diagnóstico hexadecimais inválidas. Limitar também valores de projeto e protocolo da pesquisa. Não rejeitar indiscriminadamente componentes legítimos de versão zero. Duas novas regressões sintéticas abrangem pesquisa incompleta ou provisória e colisão por concatenação de tuplos de identidade distintos.

## Próxima etapa do descodificador — comportamento de origem e aceitação independente

Na versão fixada de ecu_data.py, getDisplayValue aplica `(raw * step + offset) / divideby` em vez de `raw * step / divideby + offset`. A referência só trata valores com sinal de um e dois bytes. Não alargar silenciosamente a campos de bits arbitrários com sinal sem evidência. Validar comprimento hexadecimal par antes de converter pares. Entradas malformadas não podem produzir medições parciais. A ordem de bytes do item prevalece sobre a predefinição da ECU. firstbyte começa em um relativamente aos dados da aplicação, independentemente da trama CAN. ecu_request.py guarda separadamente minbytes, shiftbytescount, replybytes, manualsend, itens de envio e receção e deny_sds. Não interpretar minbytes como comprimento exato ou autorização de envio. Um descodificador apenas de receção tem de verificar a identidade e o perfil do pedido e resposta positiva e rejeitar deslocamentos sem suporte, escritas, campos dinâmicos de envio e expressões arbitrárias. O exemplo de origem só comprova a estrutura, sem constituir uma definição de ECU licenciada para produção.

Controlos sintéticos independentes para o futuro descodificador Rust — valor bruto 100, passo 2, desvio 10, divisor 5 → 42 (e não 50). Bytes 34 12 → 4660 em little-endian e 13330 em big-endian. Dois bytes com sinal FF FF → -1, 00 80 em little-endian → -32768. Ausência do segundo byte, divisor zero, escalas não finitas e cabeçalho positivo errado → falha tipada. Para DPF/SCR, distinguir fuligem medida e estimada, massa e volume de cinzas e concentração comunicada do fluido como grandezas físicas distintas. Sem endereços de fabricante adivinhados, dados copiados ou operações em veículos reais. Campos com sinal desalinhados dos bytes, deslocamento por pedido, texto de largura arbitrária e leitura XML/ZIP exigem validações separadas.

Oito funções de teste sintéticas nesta proposta. Sem ferramentas Rust locais. Exigir formatador e CI remotos no HEAD exato antes de marcar como pronto.

## 2026-12-04 — Robustez perante índices hostis

Nomes de membros inválidos produzem agora um erro tipado constante, evitando copiar e mostrar chaves não fidedignas. As duas listas por destino usam um visitante Serde que conserva até 256 itens tipados e rejeita outro antes de o alocar como elemento tipado. Mantém-se o limite de entrada de 16 MiB. Regressões invalid_member_errors_do_not_echo_untrusted_names (tamanho excessivo e ESC/LF) e target_lists_enforce_limit_during_deserialization (ambas as listas, limite exato e limite + 1). Preservaram-se os testes existentes. Sem nova E/S, envio, dependências ou dados do fabricante. Preservou-se a exportação mode09 da main 08c80ed2 juntamente com ddt_catalog. Regra 22 — Rust/rustfmt locais indisponíveis, formatação oficial remota e CI na revisão exata pendentes. Sem RED/GREEN local ou aprovação independente. Manter rascunho até completar a evidência.
