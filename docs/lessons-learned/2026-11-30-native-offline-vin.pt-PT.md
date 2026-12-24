# Verificação local do VIN em Slint

[English](2026-11-30-native-offline-vin.md) · F22.06 · [#86](https://github.com/croquete1/obdium/pull/86) · [#26](https://github.com/croquete1/obdium/issues/26)

A primeira versão devolvia uma frase em inglês. A interface atual recebe um resultado tipado e pode mudar de idioma sem voltar a descodificar os dados. Ao editar o VIN, desaparecem os segmentos anteriores. Ao limpar o campo, desaparece também o resultado.

Em **Veículo e ECUs**, introduza o VIN manualmente e prima **Enter** ou **Verificar VIN**. A aplicação apresenta o WMI, o VDS e o VIS após verificar o comprimento e os caracteres. Se o dígito de controlo divergir, apresenta o valor esperado e o introduzido. A coincidência não comprova a identidade do veículo nem a aplicabilidade da regra.

`VIN::new_offline` reutiliza a validação do núcleo sem procurar caminhos nem abrir a base SQLite. Esta operação não consulta o adaptador, gravações ou serviços de rede, nem guarda o VIN em disco. Os resultados ficam separados das respostas do veículo. Os testes cobrem caracteres inválidos, WMI alargado e divergências. O teste de janela verifica a mudança de idioma e a remoção de resultados anteriores.
