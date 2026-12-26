#!/usr/bin/env bash
set -euo pipefail

mode="${1:-validate}"
if [[ "$mode" != fetch && "$mode" != validate ]]; then
    echo 'Usage: obdium-validate-linux fetch|validate' >&2
    exit 2
fi

if [[ ! -d /source ]]; then
    echo 'Missing read-only source mount at /source' >&2
    exit 2
fi

mkdir -p /workspace
rsync -a \
    --exclude=.git \
    --exclude=target/ \
    --exclude='**/target/' \
    --exclude=node_modules/ \
    --exclude='**/node_modules/' \
    --exclude=.codex/ \
    --exclude='**/.codex/' \
    --exclude=.ssh/ \
    --exclude='**/.ssh/' \
    --exclude=.env \
    --exclude=.env.\* \
    --exclude='**/.env' \
    --exclude='**/.env.*' \
    --exclude='**/*.pem' \
    --exclude='**/*.key' \
    --exclude='**/*.p12' \
    --exclude='**/*.pfx' \
    --exclude='**/*.asc' \
    --exclude='**/*.gpg' \
    --exclude='**/*.jks' \
    --exclude='**/*.keystore' \
    --exclude='**/*.ppk' \
    --exclude='**/*.crt' \
    --exclude='**/*.cer' \
    --exclude='**/id_rsa' \
    --exclude='**/id_ed25519' \
    --exclude='**/credentials' \
    --exclude='**/secrets' \
    --exclude='**/credentials.toml' \
    --exclude='**/credentials.json' \
    --exclude=.aws/ \
    --exclude='**/.aws/' \
    --exclude=.azure/ \
    --exclude='**/.azure/' \
    --exclude=.kube/ \
    --exclude='**/.kube/' \
    --exclude=.netrc \
    --exclude='**/.netrc' \
    --exclude=.npmrc \
    --exclude='**/.npmrc' \
    --exclude=.pypirc \
    --exclude='**/.pypirc' \
    --exclude=.git-credentials \
    --exclude='**/.git-credentials' \
    --exclude=.config/gh/ \
    --exclude='**/.config/gh/' \
    --exclude=.config/gcloud/ \
    --exclude='**/.config/gcloud/' \
    /source/ /workspace/
find /workspace/scripts -type f -name '*.sh' -exec sed -i 's/\r$//' {} +
cd /workspace

manifests=(
    backend/Cargo.toml
    backend/core/Cargo.toml
    experiments/core-probe/Cargo.toml
    experiments/slint-preview/Cargo.toml
)
locks=(
    backend/Cargo.lock
    backend/core/Cargo.lock
    experiments/core-probe/Cargo.lock
    experiments/slint-preview/Cargo.lock
)

present=0
for index in "${!manifests[@]}"; do
    manifest="${manifests[$index]}"
    lock="${locks[$index]}"
    if [[ ! -f "$manifest" ]]; then
        printf 'SKIP: %s is absent from this checkout\n' "$manifest"
        continue
    fi
    if [[ ! -f "$lock" ]]; then
        printf 'ERROR: %s exists without its committed lockfile %s\n' "$manifest" "$lock" >&2
        exit 1
    fi
    present=$((present + 1))
done

if [[ "$present" -eq 0 ]]; then
    echo 'No supported OBDium Cargo manifests were found' >&2
    exit 1
fi

manifest_snapshot() {
    local file
    for file in \
        backend/Cargo.toml backend/Cargo.lock \
        backend/core/Cargo.toml backend/core/Cargo.lock \
        experiments/core-probe/Cargo.toml experiments/core-probe/Cargo.lock \
        experiments/slint-preview/Cargo.toml experiments/slint-preview/Cargo.lock; do
        if [[ -f "$file" ]]; then
            sha256sum "$file"
        fi
    done
}

run_metadata() {
    local manifest="$1"
    local output="$2"
    cargo metadata --manifest-path "$manifest" --locked --format-version 1 --no-deps > "$output"
}

run_dependency_boundary() {
    local mode_name="$1"
    local manifest="$2"
    local tree_file
    tree_file="$(mktemp)"
    cargo tree --manifest-path "$manifest" --locked --prefix none --edges normal,build --format '{p}' > "$tree_file"
    bash scripts/tests/test-native-deps.sh
    # The current target tree cannot reveal dependencies of inactive platforms.
    bash scripts/check-native-deps.sh "$mode_name" "$tree_file" "${manifest%.toml}.lock"
    rm -f "$tree_file"
}

if [[ "$mode" == fetch ]]; then
    for index in "${!manifests[@]}"; do
        manifest="${manifests[$index]}"
        if [[ -f "$manifest" ]]; then
            printf '\n==> Fetching locked dependencies: %s\n' "$manifest"
            cargo fetch --manifest-path "$manifest" --locked
        fi
    done
    exit 0
fi

export CARGO_NET_OFFLINE=true
before_manifests="$(manifest_snapshot)"

for index in "${!manifests[@]}"; do
    manifest="${manifests[$index]}"
    if [[ ! -f "$manifest" ]]; then
        continue
    fi

    printf '\n==> Validating %s\n' "$manifest"
    if [[ "$manifest" == experiments/slint-preview/Cargo.toml && -f backend/core/Cargo.toml ]]; then
        printf '\n==> Refreshing the Slint native-core package cache\n'
        cargo clean --manifest-path backend/core/Cargo.toml --package obdium-core-probe
        cargo clean --manifest-path backend/core/Cargo.toml --package obdium-core-probe --release
    fi

    cargo metadata --manifest-path "$manifest" --locked --format-version 1 --no-deps > /dev/null
    cargo fmt --manifest-path "$manifest" --all -- --check
    cargo clippy --manifest-path "$manifest" --all-targets --locked -- -D warnings
    # Current Slint tests use the same test-only helpers as hosted CI.
    test_args=()
    if [[ "$manifest" == experiments/slint-preview/Cargo.toml ]] &&
        grep -Eq '^[[:space:]]*test-support[[:space:]]*=' "$manifest"; then
        test_args=(--features test-support)
    fi
    cargo test --manifest-path "$manifest" --locked "${test_args[@]}"
    cargo build --manifest-path "$manifest" --release --locked
done

for core_manifest in backend/core/Cargo.toml experiments/core-probe/Cargo.toml; do
    if [[ ! -f "$core_manifest" ]]; then
        continue
    fi
    printf '\n==> Verifying headless core boundary: %s\n' "$core_manifest"
    desktop_metadata="$(mktemp)"
    core_metadata="$(mktemp)"
    run_metadata backend/Cargo.toml "$desktop_metadata"
    run_metadata "$core_manifest" "$core_metadata"
    bash scripts/tests/test-core-manifest.sh
    bash scripts/check-core-manifest.sh "$desktop_metadata" "$core_metadata"
    rm -f "$desktop_metadata" "$core_metadata"
    run_dependency_boundary core "$core_manifest"
done

if [[ -f experiments/slint-preview/Cargo.toml ]]; then
    printf '\n==> Verifying Slint native dependency boundary\n'
    run_dependency_boundary native experiments/slint-preview/Cargo.toml

    if [[ -f backend/core/Cargo.toml && -f scripts/check-core-source.sh ]]; then
        desktop_metadata="$(mktemp)"
        core_metadata="$(mktemp)"
        native_metadata="$(mktemp)"
        run_metadata backend/Cargo.toml "$desktop_metadata"
        run_metadata backend/core/Cargo.toml "$core_metadata"
        run_metadata experiments/slint-preview/Cargo.toml "$native_metadata"
        bash scripts/tests/test-core-source.sh
        bash scripts/check-core-source.sh "$desktop_metadata" "$core_metadata" "$native_metadata"
        rm -f "$desktop_metadata" "$core_metadata" "$native_metadata"
    fi

    printf '\n==> Smoke-testing the Slint X11 window under Xvfb\n'
    (
        cd experiments/slint-preview
        xvfb-run -a timeout --kill-after=5s 25s \
            env -u WAYLAND_DISPLAY -u WAYLAND_SOCKET \
            cargo run --release --locked -- --smoke-test
    )
fi

if [[ -f scripts/check_house_rules.py ]]; then
    printf '\n==> Running House Rules tests and structural checker\n'
    python3 -B -m unittest discover -s scripts/tests -p 'test_*.py' -v
    python3 -B scripts/check_house_rules.py
else
    echo 'SKIP: House Rules checker is absent from this checkout'
fi

if [[ -d dev-maintenance ]]; then
    if [[ ! -f dev-maintenance/test_maintenance.py ]]; then
        echo 'ERROR: development maintenance suite is incomplete (missing test_maintenance.py)' >&2
        exit 1
    fi
    printf '\n==> Running local development maintenance tests\n'
    python3 -B -m unittest discover -s dev-maintenance -p 'test_*.py' -v
else
    echo 'SKIP: local development maintenance is absent from this checkout'
fi

after_manifests="$(manifest_snapshot)"
if [[ "$before_manifests" != "$after_manifests" ]]; then
    echo 'Cargo manifest or lockfile changed during validation' >&2
    diff -u <(printf '%s\n' "$before_manifests") <(printf '%s\n' "$after_manifests") || true
    exit 1
fi

echo 'Linux validation completed; source mount was read-only and validation ran without network access.'
