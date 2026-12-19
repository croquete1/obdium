#!/usr/bin/env bash
set -euo pipefail
repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
check="$repo/scripts/check-core-manifest.sh"
root="$(mktemp -d)"
trap 'rm -rf "$root"' EXIT
desktop="$root/desktop.json"
core="$root/core.json"
cat > "$desktop" <<'JSON'
{"version":1,"packages":[{"name":"obdium","dependencies":[
 {"name":"serde","req":"^1.0","kind":null,"features":["derive","alloc"],"optional":false,"uses_default_features":true,"source":"registry+https://github.com/rust-lang/crates.io-index","registry":null,"rename":null,"target":null},
 {"name":"regex","req":"^1.13","kind":null,"features":[],"optional":false,"uses_default_features":true,"source":"registry+https://github.com/rust-lang/crates.io-index","registry":null,"rename":null,"target":null},
 {"name":"tauri","req":"^2.0","kind":null,"features":[],"optional":false,"uses_default_features":true,"source":"registry+https://github.com/rust-lang/crates.io-index","rename":null,"target":null},
 {"name":"tauri-build","req":"^2.0","kind":"build","features":[],"optional":false,"uses_default_features":true,"source":"registry+https://github.com/rust-lang/crates.io-index","rename":null,"target":null}
]}]}
JSON
jq '.packages[0].name="obdium-core-probe" |
    .packages[0].dependencies |= map(select(.name == "serde")) |
    .packages[0].dependencies[0].features |= reverse' "$desktop" > "$core"
bash "$check" "$desktop" "$core"
expect_failure() {
    if bash "$check" "$desktop" "$1" > "$root/output" 2>&1; then
        echo "Unexpected acceptance: $1" >&2
        exit 1
    fi
}
for mutation in     '.packages[0].dependencies[0].req = "^2.0"'     '.packages[0].dependencies[0].features = ["derive"]'     '.packages[0].dependencies[0].uses_default_features = false'     '.packages[0].dependencies[0].optional = true'     '.packages[0].dependencies[0].target = "cfg(windows)"'     '.packages[0].dependencies[0].rename = "alternate"'     '.packages[0].dependencies[0].source = "git+https://example.invalid/serde"'     '.packages[0].dependencies[0].registry = "https://example.invalid"'     '.packages[0].dependencies[0].path = "/temporary/serde"'     '.packages[0].dependencies += [.packages[0].dependencies[0]]'     '.packages[0].dependencies = []'     '.packages[0].dependencies[0].optional = null'     '.packages[0].name = "wrong-package"'; do
    jq "$mutation" "$core" > "$root/bad.json"
    expect_failure "$root/bad.json"
done
jq --slurpfile desktop "$desktop" '.packages[0].dependencies += [$desktop[0].packages[0].dependencies[] | select(.name == "tauri")]' "$core" > "$root/bad.json"
expect_failure "$root/bad.json"
printf 'not JSON' > "$root/bad.json"
expect_failure "$root/bad.json"
# Missing identity fields must not be normalized to an explicit null.
for field in kind source rename target; do
    jq --arg field "$field" 'del(.packages[0].dependencies[0][$field])' "$core" > "$root/bad.json"
    expect_failure "$root/bad.json"
    jq --arg field "$field" 'del(.packages[0].dependencies[0][$field])' "$desktop" > "$root/bad-desktop.json"
    if bash "$check" "$root/bad-desktop.json" "$core" >/dev/null 2>&1; then
        echo "Unexpected missing desktop field: $field" >&2
        exit 1
    fi
done
# Equal but invalid field types are not evidence of parity.
for field in source rename target registry path; do
    jq --arg field "$field" '.packages[0].dependencies[0][$field] = 42' "$core" > "$root/bad.json"
    jq --arg field "$field" '.packages[0].dependencies[0][$field] = 42' "$desktop" > "$root/bad-desktop.json"
    if bash "$check" "$root/bad-desktop.json" "$root/bad.json" >/dev/null 2>&1; then
        echo "Unexpected invalid field type: $field" >&2
        exit 1
    fi
done
# Optional registry/path may be absent; explicit null remains equivalent.
jq 'del(.packages[0].dependencies[0].registry, .packages[0].dependencies[0].path)' "$core" > "$root/valid.json"
bash "$check" "$desktop" "$root/valid.json"
echo 'Manifest parity positive and negative controls passed'
