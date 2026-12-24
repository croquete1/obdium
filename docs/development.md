# Build and explore OBDium

**English** · [Português (Portugal)](development.pt-PT.md)

[Documentation](README.md) · [Contribution guide](../CONTRIBUTING.md) · [Engineering and safety rules](../AGENTS.md)

## Build from source

For the Tauri desktop, install [Rust](https://www.rust-lang.org/tools/install) and the platform packages listed in the [CI workflow](../.github/workflows/ci.yml). Match its Rust toolchain for validation. Use a dedicated checkout.

```sh
git clone https://github.com/croquete1/obdium.git
cd obdium/backend
cargo install tauri-cli --version "^2.0.0" --locked
cargo tauri dev --no-watch
```

For a local package, run `cargo tauri build` from `backend/`. With the default target directory, look under `backend/target/release/` for the binary and `bundle/` there for configured packages. Formats depend on the host and installed tools. Local builds carry no release or signing guarantee.

## Repository map

| Path | Responsibility |
| --- | --- |
| [backend/core](../backend/core/) | Diagnostic sessions, parsing, measurements, recordings and VIN lookup |
| [backend/src](../backend/src/) | Tauri application and desktop bridge |
| [frontend](../frontend/) | Existing HTML, CSS and JavaScript interface |
| [experiments/slint-preview](../experiments/slint-preview/) | Native interface under the [migration decision](decisions/ADR-001-slint-migration.md) |
| [scripts](../scripts/) and [tests](../tests/) | Validation tools and regression coverage |
| [dev-maintenance](../dev-maintenance/) | Local development environment maintenance |

## Implementation and logic

For a coolant temperature reading, follow request `0105` from [OBD communication](../backend/core/src/obd.rs) through [response handling](../backend/core/src/response.rs) to [PID decoding](../backend/core/src/pid/). The first validated data byte minus 40 gives degrees Celsius. Check service, PID, source and payload before applying a formula.

[VIN lookup](../backend/core/src/vin/) uses local SQLite data derived from [NHTSA vPIC](https://vpic.nhtsa.dot.gov/api/). Preserve ambiguous matches and unresolved model years.

## Check a change

From the repository root, start with the following checks. See [format preflight](ci-format-preflight.md) and the repository rules for the full checks required by each change.

```sh
cargo fmt --manifest-path backend/Cargo.toml --all -- --check
cargo test --manifest-path backend/Cargo.toml --locked
git diff --check
```

Use [demo mode](desktop.md#demo-mode) for a manual walkthrough without a vehicle. Keep simulated and physical evidence separate.
