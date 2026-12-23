# OBDium documentation

**English** · [Português (Portugal)](README.pt-PT.md)

[Project home](../README.md) · [Changelog · Novidades](../changelog/README.md)

## Using OBDium

- [Vehicle and adapter compatibility](compatibility.md) — distinguish simulated coverage from physical evidence.
- [Desktop guide](desktop.md) — run the demo, connect an adapter and interpret the panels.
- [Native Slint preview](desktop.md#screenshots) — inspect the disconnected workspace in both themes.
- [Roadmap](ROADMAP.en.md#6-operational-roadmap) — check planned work and acceptance criteria. An entry here does not guarantee vehicle support.
- [OBDium — native technical workbench](design/obdium-workbench.en.md)

## Working on OBDium

| Question | Start here |
| --- | --- |
| How do I build and test the desktop? | [Developer guide](development.md) and [format checks](ci-format-preflight.md) |
| Where does diagnostic logic live? | [Rust core](../backend/core/README.md) and [technical references](references/) |
| How is the desktop changing? | [Migration decision](decisions/ADR-001-slint-migration.md) and [Slint preview](../experiments/slint-preview/README.md) |
| Where can I find validation evidence? | [History](roadmap-history.en.md), [progress records](progress/) and [CI runs](https://github.com/croquete1/obdium/actions) |
| Why does a regression test exist? | [Engineering lessons](lessons-learned/) |
| How do I contribute? | [Protocol guidance](../CONTRIBUTING.md) and [repository rules](../AGENTS.md) |
