# Docker Linux validation environment

[Português (Portugal)](docker-linux.pt-PT.md)

The validator checks both the active Cargo tree and the complete Cargo.lock for each headless core and Slint manifest. The image maps `python` to the installed Python 3 interpreter and checks for `tomllib` as the application user. This does not change Python on the host. A checkout must include the lockfile-aware dependency checker for these checks to run.

The pinned Ubuntu 24.04 image runs the repository's existing Linux checks from Windows worktrees through a Linux Docker engine, without installing Tauri and Slint system libraries on the host. It is development tooling only; the desktop app does not depend on Docker.

The image pins the Ubuntu base digest, rustup package version and Rust 1.100.0 toolchain. Ubuntu development packages are resolved from Ubuntu's package repositories when the image is built. Update the digest, package pins or Rust version only with a reviewed change.

## Windows PowerShell

From any OBDium worktree:

~~~powershell
.\scripts\docker\validate-linux.ps1
~~~

To validate another worktree, including a Slint candidate:

~~~powershell
.\scripts\docker\validate-linux.ps1 -WorkspacePath C:\Users\andre\Documents\GitHub\obdium-slnt-capability-localization
~~~

The wrapper requires a Linux Docker engine and a Git worktree root. It first runs a PowerShell fixture test for the snapshot filters, then checks tracked Cargo lockfiles and staged and unstaged `git diff --check` on the host. It records the selected worktree's exact HEAD, clean/dirty Git status and included path/content fingerprint before checking the manifests and copying. The copy and original must match that baseline before Docker starts. It rechecks the build context after image construction and the source snapshot after construction, dependency fetch and offline validation. After Docker finishes, it verifies Git command exit codes, HEAD, status and original contents again against the baseline. Any observed mismatch fails validation. These boundary checks do not claim atomic filesystem snapshots. Git metadata, build targets, local Codex state, `.env`, SSH, common credential directories, common key/certificate formats and reparse points are excluded; only the snapshot is mounted read-only. Files with custom names outside those filters are copied, so do not keep secrets in those paths. The image build receives a separate context containing only its Dockerfile and validation entrypoint, from the tooling worktree. The wrapper records that context's SHA-256 fingerprint and reads the exact local image ID from a per-run build ID file. Both container phases use that same image ID with pulling disabled, not the shared mutable tag; if the image is unavailable, the run fails rather than substituting another image. Named caches remain shared, so this does not establish isolation of concurrent cache writes. Locked Cargo dependencies are fetched into named caches, then checks run with the container network disabled. The wrapper removes its generated temporary directory after the run.

## Checks

The validator detects manifests in the selected worktree and reports absent slices as SKIP; it never reports them as passed. Both the historical experiments/core-probe and the extracted backend/core are checked independently whenever present. The host checks their tracked lockfiles, fetch and offline validation cover both layouts, and the final manifest fingerprint includes the extracted core lockfile. Synthetic Linux flow tests exercise both layouts, missing lock rejection and lock mutation detection with mocked Cargo; they do not replace actual Docker execution. The Windows integrity fixture (`scripts/tests/test-docker-validation-integrity.ps1`) exercises the actual wrapper with fake Docker, checking source, build-context and snapshot mutations without a daemon. For each present locked package it runs Cargo metadata, Rustfmt, strict Clippy, tests and a release build. It also runs the existing core dependency boundary and manifest parity scripts when their inputs are present, the Slint dependency/source boundary and X11/Xvfb smoke test when the preview exists, and the House Rules tests and structural checker. On checkouts containing `dev-maintenance`, the offline validation also runs the same maintenance unittest discovery as the current House Rules workflow. A partial suite lacking `test_maintenance.py` fails closed; older checkouts without the directory explicitly report SKIP. This runs tests only, not cleanup, inventory or heavy builds against host resources.

Windows validation remains provided by the existing Windows CI job. The container validates Linux in X11/Xvfb; it does not establish Wayland, accessibility, installer, upgrade, rollback, physical vehicle, or macOS acceptance.

## Cache and access boundaries

Cargo registry, Git source and target caches are named, versioned Docker volumes. They are separate from the host Cargo cache. The dependency fetch container has network access only to download locked Cargo sources; the validation container runs with --network none. Neither container mounts host home directories, receives host environment variables, serial devices or a Docker socket, runs privileged, or has vehicle-adapter access.

To reclaim cache space, remove the named volumes when no validation is running:

~~~powershell
docker volume rm obdium-cargo-registry-ubuntu2404-rust1100-v1
docker volume rm obdium-cargo-git-ubuntu2404-rust1100-v1
docker volume rm obdium-cargo-target-ubuntu2404-rust1100-v1
~~~
