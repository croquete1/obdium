# Contribuir para o OBDium

[English](CONTRIBUTING.md) · **Português (Portugal)**

[Compilar e testar](docs/development.pt-PT.md) · [Plano de desenvolvimento](docs/ROADMAP.md) · [Regras de engenharia e segurança](AGENTS.md)

## Escolher uma alteração

1. Pesquisa [issues](https://github.com/croquete1/obdium/issues) e [pull requests](https://github.com/croquete1/obdium/pulls), incluindo os encerrados. Identifica o código do plano ou do erro.
2. Descreve o problema observável, os critérios de aceitação e as dependências. Coordena a branch e o âmbito na issue antes de editar ficheiros partilhados.
3. Cria uma branch dedicada a partir da base atual. Os colaboradores externos podem usar um fork. Separa as refatorações sem relação com a alteração.
4. Abre um rascunho enquanto a validação estiver incompleta. Inclui resultados reproduzíveis, limitações e um plano de reversão.

Comunica problemas de segurança em privado aos responsáveis. Exclui segredos, identificadores, dados de clientes e capturas em bruto dos relatórios públicos.

## Testar uma alteração de protocolo

Consulta a edição aplicável de SAE J1979 ou ISO 15031 e a especificação do transporte. Documenta a fonte e verifica o serviço, o PID, a ordem das tramas, a interpretação dos bytes e as unidades. Por exemplo, uma resposta sintética do modo 01 com os dados `41 05 50` representa uma temperatura de 40 °C. Testa também uma resposta truncada e outra para um PID diferente. Nenhuma deve produzir uma temperatura.

Começa por dados sintéticos, reprodução de gravações ou um [emulador ELM327](https://github.com/Ircama/ELM327-emulator/). Verifica o resultado apresentado a quem fez o pedido, incluindo cancelamentos e respostas desatualizadas. Identifica os testes simulados. A validação física exige uma pessoa autorizada nas condições de [AGENTS.md](AGENTS.md). Nunca incluas escritas no veículo em testes automáticos.

## Preparar a revisão

Usa o [modelo de PR](.github/pull_request_template.md) e o [guia de formatação](docs/ci-format-preflight.pt-PT.md). Indica as verificações executadas, as plataformas e o que ficou por validar. Para a interface, inclui resultados de navegação por teclado, acessibilidade e capturas sem dados pessoais. Para dados ou dependências, regista origem, revisão, licença e direitos de redistribuição.

## Leituras complementares

- [Introdução aos PIDs OBD-II](https://en.wikipedia.org/wiki/OBD-II_PIDs)
- [Edição histórica de SAE J1979](https://law.resource.org/pub/us/cfr/ibr/005/sae.j1979.2002.pdf)
- [Referência de comandos ELM](https://www.obdtester.com/elm-usb-commands)
- [Introdução ao OBD2](https://www.csselectronics.com/pages/obd2-explained-simple-intro)

Usa estas referências como enquadramento e confirma a aplicabilidade à versão concreta do protocolo.
