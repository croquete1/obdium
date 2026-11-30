# Security policy

OBDium processes potentially sensitive diagnostic data and interacts with vehicle adapters. Treat ECU/adapter data and imported recordings as untrusted. Read-only diagnosis is the default; sensitive vehicle operations require the safeguards in [AGENTS.md](AGENTS.md).

## Reporting

Report suspected vulnerabilities privately using the repository's [GitHub security advisories](https://github.com/croquete1/obdium/security/advisories) if private reporting is available. Otherwise contact the maintainer privately through an established channel to arrange a secure report. Do not open a public issue containing exploitation details, credentials, identifiable vehicle traces or unsafe reproduction steps.

Include the affected commit/version, platform, affected component, impact, and a minimal sanitized reproduction (prefer a simulator). Do not test against vehicles or systems without permission. Keep original sensitive evidence private.

## Supported versions and disclosure

This development fork does not yet promise a supported production release or a response-time SLA. Identify the exact affected revision; the upstream release is not automatically supported by the fork. Coordinate disclosure with the maintainer after triage and mitigation. Do not claim a vulnerability fixed until the affected path and regression tests are reviewed and validated.

See the [roadmap](docs/ROADMAP.md) for outstanding security and release acceptance work.
