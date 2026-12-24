# Verificação prévia da formatação Rust — F01.03

[English](ci-format-preflight.md) · [Documentação](README.pt-PT.md)

Antes de enviares alterações Rust, executa a versão definida do formatador.

```sh
cd backend
rustup toolchain install 1.100.0 --profile minimal --component rustfmt
cargo +1.100.0 fmt --all -- --check
```

Se a verificação falhar, executa `cargo +1.100.0 fmt --all`, inspeciona o diff e repete a verificação. Para quem não tem Rust instalado, o fluxo separado verifica o backend sem dependências gráficas ou apt. Se a formatação falhar, disponibiliza um patch gerado pelo formatador oficial. Tem apenas permissões de leitura no repositório e não publica versões.

No PR #13, revisão `1006331`, apenas Rustfmt falhou na [CI 46046536544](https://github.com/croquete1/obdium/actions/runs/46046536544). Passaram 25 testes de pesquisa. A correção exata do formatador `fc674ca` passou na [CI 46051272324](https://github.com/croquete1/obdium/actions/runs/46051272324). No PR #15, revisão `3ff47ca`, passou o fluxo separado de formatação e testes Slint. As duas verificações macOS canceladas noutros fluxos passaram ao repetir apenas as execuções afetadas.

Esta verificação complementa a CI existente. Mantêm-se os nomes das verificações, o requisito de formatação, Clippy, os testes e as compilações. Os fluxos decorrem em paralelo, pelo que a matriz ainda pode arrancar e não há poupanças demonstradas. A duplicação temporária evita alterar o ficheiro de CI partilhado pelos PRs #8/#10/#9. Após consolidar essas alterações, avaliar o arranque da matriz depois da formatação, preservando os resultados obrigatórios e as provas de falha. Esta proposta por si só não conclui F01.03 nem demonstra ganhos de desempenho.

## Evidência verificada e aceitação em falta

- Na revisão `7b47f3ac9cc844febe1a2712ecb93ffeff2e0842` passou a [verificação 46084285826, tarefa 140790104248](https://github.com/croquete1/obdium/actions/runs/46084285826/job/140790104248). A instalação da versão fixa do formatador, o caso isolado com formatação deliberadamente incorreta e a verificação Rustfmt do repositório tiveram os resultados esperados. O caso isolado confirmou a falha inicial, a criação de um patch não vazio, o restauro, a aplicação e a verificação final limpa.
- Na mesma revisão passaram a [CI 46084285835](https://github.com/croquete1/obdium/actions/runs/46084285835) e as [House Rules 46058134193](https://github.com/croquete1/obdium/actions/runs/46058134193).
- A formatação correta do repositório dispensou a captura da falha e o envio do artefacto. O teste comprova a recuperação por patch, sem demonstrar uma falha real no repositório alojado nem o envio efetivo do artefacto. Não se reivindica execução local de Rust ou melhoria de desempenho.

## Controlo negativo na infraestrutura alojada — 29/11/2026

O fluxo inalterado do candidato `3c38cebfdd36bf3b40562b99357d66a104786311` passou a verificação [46285183015](https://github.com/croquete1/obdium/actions/runs/46285183015), CI 46285183052, House Rules 46285183137 e Main push evidence 46285183087 (tentativa 2). No rascunho separado [#46](https://github.com/croquete1/obdium/pull/46), revisão `7593bb8aef628acdddc1e65b07602d9961f755af`, apenas um módulo sintético de teste recebeu formatação deliberadamente incorreta. A [verificação 46285988530](https://github.com/croquete1/obdium/actions/runs/46285988530), tarefa 141418622458, falhou no controlo real de Rustfmt, como previsto. Passaram a captura do patch, o restauro, a verificação de aplicabilidade e o envio do artefacto.

O artefacto 15319234061 foi descarregado e aberto. O SHA-256 `663dde38dee468673f13b394961feac35ee681bdeea3a1aa8d9f964700900587` do ZIP de 449 bytes coincidiu com os metadados do GitHub. O único ficheiro, rustfmt-preflight.patch, continha apenas as diferenças de formatação previstas em backend/src/lib.rs. O rascunho #46 foi encerrado sem integração. Ficou demonstrada a recuperação de uma falha na infraestrutura alojada. Não houve alteração automática do código nem aprovação de CI deliberadamente incorreta.

Faltam a revisão do diff final, as verificações da revisão exata e a validação da base atual desta atualização de evidência. Manter a matriz e o requisito de formatação. F01.03 continua parcial até cumprir a sequência e os critérios de aceitação. Não há melhoria de desempenho demonstrada.

**Lição** — distinguir o controlo negativo dentro de uma tarefa bem-sucedida de um fluxo que falhou e de um artefacto efetivamente enviado. Preservar a revisão exata e os resultados de cada passo. O resultado global não estabelece a cobertura.
