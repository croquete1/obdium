# Compilar e explorar o OBDium

[English](development.md) · **Português (Portugal)**

[Documentação](README.pt-PT.md) · [Contribuir](../CONTRIBUTING.pt-PT.md) · [Regras de engenharia e segurança](../AGENTS.md)

## Compilar a partir do código-fonte

Para a aplicação Tauri, instala [Rust](https://www.rust-lang.org/tools/install) e os pacotes da plataforma indicados na [CI](../.github/workflows/ci.yml). Usa a mesma versão do Rust para validar as alterações. Trabalha numa cópia dedicada.

```sh
git clone https://github.com/croquete1/obdium.git
cd obdium/backend
cargo install tauri-cli --version "^2.0.0" --locked
cargo tauri dev --no-watch
```

Para criar um pacote local, executa `cargo tauri build` em `backend/`. Por predefinição, o executável fica em `backend/target/release/` e os pacotes na subpasta `bundle/`. Os formatos dependem do sistema e das ferramentas instaladas. Uma compilação local não garante publicação nem assinatura.

## Estrutura do repositório

| Pasta | Responsabilidade |
| --- | --- |
| [backend/core](../backend/core/) | Sessões, interpretação de respostas, medições, gravações e consulta do VIN |
| [backend/src](../backend/src/) | Aplicação Tauri e comunicação com a interface |
| [frontend](../frontend/) | Interface atual em HTML, CSS e JavaScript |
| [experiments/slint-preview](../experiments/slint-preview/) | Interface nativa abrangida pela [decisão de migração](decisions/ADR-001-slint-migration.pt-PT.md) |
| [scripts](../scripts/) e [tests](../tests/) | Ferramentas de validação e testes de regressão |
| [dev-maintenance](../dev-maintenance/) | Manutenção do ambiente local |

## Lógica de diagnóstico

Para acompanhar uma leitura da temperatura do líquido de refrigeração, segue o pedido `0105` desde a [comunicação OBD](../backend/core/src/obd.rs) até ao [tratamento da resposta](../backend/core/src/response.rs) e à [descodificação do PID](../backend/core/src/pid/). Subtrai 40 ao primeiro byte de dados validado para obter graus Celsius. Confirma o serviço, o PID, a origem e os dados antes de aplicar a fórmula.

A [consulta do VIN](../backend/core/src/vin/) usa dados SQLite locais derivados do [NHTSA vPIC](https://vpic.nhtsa.dot.gov/api/). Preserva as correspondências ambíguas e os anos de modelo por determinar.

## Verificar alterações

Começa na raiz do repositório. Consulta o [guia de formatação](ci-format-preflight.pt-PT.md) e as regras do projeto para determinar as restantes verificações aplicáveis.

```sh
cargo fmt --manifest-path backend/Cargo.toml --all -- --check
cargo test --manifest-path backend/Cargo.toml --locked
git diff --check
```

Usa o [modo de demonstração](desktop.pt-PT.md#modo-de-demonstração) para explorar a aplicação sem veículo. Separa os resultados simulados dos testes físicos.
