# Registo de perfis de fabricantes (F23.04, #161)

[English](2026-12-04-oem-profile-registry.md)

Estado IN_PROGRESS. Apenas funcionamento local sem ligação. Não se distribuem perfis ou dados OEM.

- `backend/src/oem_registry.rs` associa o padrão de VIN, endereço da ECU, versão do software e, quando restrito, ano-modelo a exatamente um ficheiro de definição.
- Cada perfil regista origem, revisão, licença e SHA-256. Rejeita-se conteúdo alterado.
- Rejeitar evidência em falta, várias correspondências e padrões de VIN que abranjam uma marca inteira. A ordem e a semelhança nunca decidem.
- `sha2` 0.10.9 (MIT OR Apache-2.0) já estava fixado transitivamente no ficheiro de bloqueio da aplicação de computador. Passa a dependência direta de ambos os manifestos.

A leitura do VIN e versão do software de um veículo e a interface pertencem a F23.01, F23.02 e F23.06. Os testes são sintéticos. Para reverter, desfazer as alterações deste ramo.

## Seguimento — robustez dos dados de entrada do registo

Rejeitar identificadores de perfil inválidos com erro constante antes de os copiar ou mostrar. Os identificadores válidos continuam disponíveis para os restantes erros de validação de perfil. Verificar o limite de bytes partilhado dos conjuntos de sinais OBDb antes de calcular SHA-256 sem alterar o significado do hash ou do importador. A seleção direta de perfil volta a validar todo o VIN. Um prefixo truncado não pode corresponder através de zip. Três regressões sintéticas adicionais. Os consumidores continuam a ter de obter uma única correspondência no registo para a mesma evidência. A igualdade dos hashes e os metadados de licença não comprovam autenticidade, direitos de redistribuição ou suporte do veículo. Um carácter universal na versão do software representa apenas uma afirmação da fonte. Sem alterações ao transporte, persistência, dependências ou ficheiro de bloqueio. Regra 22 — exigir formatação e CI remotas na revisão exata. Sem evidência local de Rust ou RED/GREEN.
