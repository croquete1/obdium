# OBDium changelog · Histórico de alterações

[Project home](../README.md) · [Documentação](../docs/README.md) · [Releases](https://github.com/croquete1/obdium/releases)

## [Por publicar · Unreleased](unreleased.md)

Alterações integradas desde a última versão. · Changes since the last release.

## Preparação · Preparation

Cada versão publicada terá uma página própria em português e inglês, com data e ligação para a publicação. O [histórico do projeto original](https://github.com/provrb/obdium/releases) mantém a numeração de origem.

Published versions get a dated page in Portuguese and English linked to the corresponding release. Upstream versions have a [separate history](https://github.com/provrb/obdium/releases).

Na raiz do repositório, preparar uma alteração local para revisão com as notas bilingues já revistas. Confirmar a data e a convenção da tag `vX.Y.Z` antes de integrar. O exemplo apenas valida a aplicação do patch.

From the repository root, preview with the first command and check applicability with the second. Replace the illustrative version and date before use. Review the release link, translations and previous entries before applying the patch on a dedicated branch. The tool creates no tags or releases.

```sh
python scripts/changelog.py 1.2.3 2026-12-01
python scripts/changelog.py 1.2.3 2026-12-01 | git apply --check -
```

## Versões · Versions

<!-- Version pages are listed here once published. -->
