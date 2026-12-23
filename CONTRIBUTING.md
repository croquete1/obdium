# Contributing to OBDium

**English** · [Português (Portugal)](CONTRIBUTING.pt-PT.md)

[Build and test](docs/development.md) · [Roadmap](docs/ROADMAP.md) · [Engineering and safety rules](AGENTS.md)

## Choose a change

1. Search [issues](https://github.com/croquete1/obdium/issues) and [pull requests](https://github.com/croquete1/obdium/pulls), including closed work. Identify the roadmap or bug ID.
2. Describe the observable problem, acceptance criteria and relevant dependencies. Coordinate the branch and scope on the issue before editing shared files.
3. Start a dedicated branch from the current base. External contributors can use a fork. Keep unrelated refactoring separate.
4. Open a draft if validation is incomplete. Include reproducible evidence, limitations and a rollback plan.

Please report security concerns privately to the maintainers. Keep secrets, identifiers, customer data and raw vehicle captures out of public reports.

## Test a protocol change

Use the applicable edition of SAE J1979 or ISO 15031 and the relevant transport specification. Document the source and verify the service, PID, frame order, byte interpretation and units. For example, a synthetic Mode 01 coolant response with payload `41 05 50` represents 40 °C. Test a truncated reply and a reply for a different PID as well. Neither should produce a temperature.

Start with synthetic fixtures, replay or an [ELM327 emulator](https://github.com/Ircama/ELM327-emulator/). Check the result visible to the caller, including cancellation and stale responses. Label simulated evidence clearly. Only an authorised human can perform physical validation under the conditions in [AGENTS.md](AGENTS.md). Never include vehicle writes in automated tests.

## Prepare a review

Use the [PR template](.github/pull_request_template.md) and the [format guide](docs/ci-format-preflight.md). State which checks ran on which platform and what remains unverified. For interface changes include keyboard and accessibility results and sanitised screenshots. For data or dependencies record the original source, revision, licence and redistribution rights.

## Further reading

- [OBD-II PID overview](https://en.wikipedia.org/wiki/OBD-II_PIDs)
- [SAE J1979 historical edition](https://law.resource.org/pub/us/cfr/ibr/005/sae.j1979.2002.pdf)
- [ELM command reference](https://www.obdtester.com/elm-usb-commands)
- [Introduction to OBD2](https://www.csselectronics.com/pages/obd2-explained-simple-intro)

Use these as background and verify applicability to the specific protocol version.
