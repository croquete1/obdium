#!/usr/bin/env bash
set -euo pipefail
root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
check="$root/scripts/check-native-deps.sh"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
tree="$tmp/tree.txt"

reject() {
    local mode=$1
    shift
    if bash "$check" "$mode" "$@" >/dev/null 2>&1; then
        echo "Unexpectedly accepted: $mode $*" >&2
        exit 1
    fi
}

printf '%s\n' 'obdium-core-probe v0.1.0' 'serialport v4.10.1' 'slintlike v1.0.0' > "$tree"
bash "$check" core "$tree"
reject native "$tree"
printf '%s\n' 'slint v1.19.1' 'i-slint-core v1.19.1' >> "$tree"
bash "$check" native "$tree"
reject core "$tree"

for package in tauri tauri-runtime tauri-plugin-shell wry webkit2gtk-sys webview2-com-sys javascriptcore-rs-sys; do
    printf '%s\n' 'obdium-core-probe v0.1.0' 'slint v1.19.1' "$package v1.0.0" > "$tree"
    reject native "$tree"
    printf '%s\n' 'obdium-core-probe v0.1.0' "$package v1.0.0" > "$tree"
    reject core "$tree"
done
for package in slint-build i-slint-core; do
    printf '%s\n' 'obdium-core-probe v0.1.0' "$package v1.0.0" > "$tree"
    reject core "$tree"
done
printf '%s\n' 'serialport v4.10.1' > "$tree"
reject core "$tree"
reject native "$tree"
: > "$tree"
reject core "$tree"
reject native "$tree"
reject core "$tmp/missing"
reject native "$tmp/missing"
# The producer uses --prefix none --format '{p}'; unexpected record prefixes
# must not hide a package from the anchored family checks.
for record in ' tauri v1.0.0'  packages from inactive platform and feature graphs.
lock="$tmp/Cargo.lock"
printf '%s\n' 'obdium-core-probe v0.1.0' 'slint v1.19.1' > "$tree"
printf '%s\n' 'version = 4' '[[package]]' 'name = "obdium-core-probe"' \
    'version = "0.1.0"' '[[package]]' 'name = "slint"' 'version = "1.19.1"' > "$lock"
bash "$check" native "$tree" "$lock"
cp "$lock" "$tmp/clean.lock"
for package in tauri tauri-plugin-shell tauri-runtime-wry wry webkit2gtk-sys webview2-com-sys; do
    cp "$tmp/clean.lock" "$lock"
    printf '%s\n' '[[package]]' "name = \"$package\"" 'version = "1.0.0"' >> "$lock"
    reject native "$tree" "$lock"
done
printf '%s\n' 'version = 4' '[[package]]' 'version = "1.0.0"' > "$lock"
reject native "$tree" "$lock"
reject native "$tree" "$tmp/missing.lock"
printf '%s\n' 'obdium-core-probe v0.1.0' > "$tree"
printf '%s\n' 'version = 4' '[[package]]' 'name = "obdium-core-probe"' \
    'version = "0.1.0"' > "$lock"
bash "$check" core "$tree" "$lock"
printf '%s\n' '[[package]]' 'name = "slint-build"' 'version = "1.19.1"' >> "$lock"
reject core "$tree" "$lock"
# TOML syntax must not conceal packages absent from the current target tree.
printf '%s\n' 'obdium-core-probe v0.1.0' 'slint v1.19.1' > "$tree"
for header in '[[package]] # inactive platform' ' [[package]]' '[["package"]]'; do
    printf '%s\n' 'version = 4' "$header" 'name = "tauri-runtime-wry"' \
        'version = "1.0.0"' > "$lock"
    tail -n +2 "$tmp/clean.lock" >> "$lock"
    reject native "$tree" "$lock"
done
for name in '  name = "wry"' '"name" = "wry"' 'name = "wry" # hidden'; do
    cp "$tmp/clean.lock" "$lock"
    printf '%s\n' '[[package]]' "$name" 'version = "1.0.0"' >> "$lock"
    reject native "$tree" "$lock"
done
# Positive control: valid noncanonical TOML with an allowed dependency.
cp "$tmp/clean.lock" "$lock"
printf '%s\n' '[["package"]] # allowed' '  "name" = "serialport"' \
    'version = "4.10.1"' >> "$lock"
bash "$check" native "$tree" "$lock"
# Fail closed on invalid TOML, even if the package names otherwise look clean.
for extra in 'name = "slint"' 'invalid TOML' 'version = "2.0.0"'; do
    cp "$tmp/clean.lock" "$lock"
    printf '%s\n' "$extra" >> "$lock"
    reject native "$tree" "$lock"
done
# Reject invalid structures and non-string names.
for declaration in 'package = []' 'package = "slint"' 'package = [{name = 1}]'; do
    printf '%s\n' 'version = 4' "$declaration" > "$lock"
    reject native "$tree" "$lock"
done
# Core must reject Slint from an inactive platform as well.
printf '%s\n' 'obdium-core-probe v0.1.0' > "$tree"
printf '%s\n' 'version = 4' '[[package]] # inactive platform' \
    'name = "i-slint-core"' 'version = "1.19.1"' '[[package]]' \
    'name = "obdium-core-probe"' 'version = "0.1.0"' > "$lock"
reject core "$tree" "$lock"
echo 'Native dependency boundary fixtures passed'
\twry v1.0.0' '├── tauri v1.0.0' \
     packages from inactive platform and feature graphs.
lock="$tmp/Cargo.lock"
printf '%s\n' 'obdium-core-probe v0.1.0' 'slint v1.19.1' > "$tree"
printf '%s\n' 'version = 4' '[[package]]' 'name = "obdium-core-probe"' \
    'version = "0.1.0"' '[[package]]' 'name = "slint"' 'version = "1.19.1"' > "$lock"
bash "$check" native "$tree" "$lock"
cp "$lock" "$tmp/clean.lock"
for package in tauri tauri-plugin-shell tauri-runtime-wry wry webkit2gtk-sys webview2-com-sys; do
    cp "$tmp/clean.lock" "$lock"
    printf '%s\n' '[[package]]' "name = \"$package\"" 'version = "1.0.0"' >> "$lock"
    reject native "$tree" "$lock"
done
printf '%s\n' 'version = 4' '[[package]]' 'version = "1.0.0"' > "$lock"
reject native "$tree" "$lock"
reject native "$tree" "$tmp/missing.lock"
printf '%s\n' 'obdium-core-probe v0.1.0' > "$tree"
printf '%s\n' 'version = 4' '[[package]]' 'name = "obdium-core-probe"' \
    'version = "0.1.0"' > "$lock"
bash "$check" core "$tree" "$lock"
printf '%s\n' '[[package]]' 'name = "slint-build"' 'version = "1.19.1"' >> "$lock"
reject core "$tree" "$lock"
# TOML syntax must not conceal packages absent from the current target tree.
printf '%s\n' 'obdium-core-probe v0.1.0' 'slint v1.19.1' > "$tree"
for header in '[[package]] # inactive platform' ' [[package]]' '[["package"]]'; do
    printf '%s\n' 'version = 4' "$header" 'name = "tauri-runtime-wry"' \
        'version = "1.0.0"' > "$lock"
    tail -n +2 "$tmp/clean.lock" >> "$lock"
    reject native "$tree" "$lock"
done
for name in '  name = "wry"' '"name" = "wry"' 'name = "wry" # hidden'; do
    cp "$tmp/clean.lock" "$lock"
    printf '%s\n' '[[package]]' "$name" 'version = "1.0.0"' >> "$lock"
    reject native "$tree" "$lock"
done
# Positive control: valid noncanonical TOML with an allowed dependency.
cp "$tmp/clean.lock" "$lock"
printf '%s\n' '[["package"]] # allowed' '  "name" = "serialport"' \
    'version = "4.10.1"' >> "$lock"
bash "$check" native "$tree" "$lock"
# Fail closed on invalid TOML, even if the package names otherwise look clean.
for extra in 'name = "slint"' 'invalid TOML' 'version = "2.0.0"'; do
    cp "$tmp/clean.lock" "$lock"
    printf '%s\n' "$extra" >> "$lock"
    reject native "$tree" "$lock"
done
# Reject invalid structures and non-string names.
for declaration in 'package = []' 'package = "slint"' 'package = [{name = 1}]'; do
    printf '%s\n' 'version = 4' "$declaration" > "$lock"
    reject native "$tree" "$lock"
done
# Core must reject Slint from an inactive platform as well.
printf '%s\n' 'obdium-core-probe v0.1.0' > "$tree"
printf '%s\n' 'version = 4' '[[package]] # inactive platform' \
    'name = "i-slint-core"' 'version = "1.19.1"' '[[package]]' \
    'name = "obdium-core-probe"' 'version = "0.1.0"' > "$lock"
reject core "$tree" "$lock"
echo 'Native dependency boundary fixtures passed'
\033[31mtauri v1.0.0\033[0m' 'obdium-core-probe vnot-a-version' ''; do
    printf '%s\n' 'obdium-core-probe v0.1.0' 'slint v1.19.1' "$record" > "$tree"
    reject native "$tree"
    printf '%s\n' 'obdium-core-probe v0.1.0' "$record" > "$tree"
    reject core "$tree"
done
# Preserve Windows CRLF, path annotations, proc macros, repeated nodes,
# and Cargo versions with pre-release or build metadata.
printf '%s\r\n' 'obdium-core-probe v0.1.0 (D:\a\repo with spaces\core)' \
    'toml_edit v0.25.21+spec-1.1.0' 'serde_derive v1.0.230 (proc-macro)' \
    'proc-macro2 v1.0.107 (*)' 'fixture v1.0.0-rc.1+build.2' > "$tree"
bash "$check" core "$tree"
printf '%s\r\n' 'slint v1.19.1' >> "$tree"
bash "$check" native "$tree"
# Lockfile checks catch packages from inactive platform and feature graphs.
lock="$tmp/Cargo.lock"
printf '%s\n' 'obdium-core-probe v0.1.0' 'slint v1.19.1' > "$tree"
printf '%s\n' 'version = 4' '[[package]]' 'name = "obdium-core-probe"' \
    'version = "0.1.0"' '[[package]]' 'name = "slint"' 'version = "1.19.1"' > "$lock"
bash "$check" native "$tree" "$lock"
cp "$lock" "$tmp/clean.lock"
for package in tauri tauri-plugin-shell tauri-runtime-wry wry webkit2gtk-sys webview2-com-sys; do
    cp "$tmp/clean.lock" "$lock"
    printf '%s\n' '[[package]]' "name = \"$package\"" 'version = "1.0.0"' >> "$lock"
    reject native "$tree" "$lock"
done
printf '%s\n' 'version = 4' '[[package]]' 'version = "1.0.0"' > "$lock"
reject native "$tree" "$lock"
reject native "$tree" "$tmp/missing.lock"
printf '%s\n' 'obdium-core-probe v0.1.0' > "$tree"
printf '%s\n' 'version = 4' '[[package]]' 'name = "obdium-core-probe"' \
    'version = "0.1.0"' > "$lock"
bash "$check" core "$tree" "$lock"
printf '%s\n' '[[package]]' 'name = "slint-build"' 'version = "1.19.1"' >> "$lock"
reject core "$tree" "$lock"
# TOML syntax must not conceal packages absent from the current target tree.
printf '%s\n' 'obdium-core-probe v0.1.0' 'slint v1.19.1' > "$tree"
for header in '[[package]] # inactive platform' ' [[package]]' '[["package"]]'; do
    printf '%s\n' 'version = 4' "$header" 'name = "tauri-runtime-wry"' \
        'version = "1.0.0"' > "$lock"
    tail -n +2 "$tmp/clean.lock" >> "$lock"
    reject native "$tree" "$lock"
done
for name in '  name = "wry"' '"name" = "wry"' 'name = "wry" # hidden'; do
    cp "$tmp/clean.lock" "$lock"
    printf '%s\n' '[[package]]' "$name" 'version = "1.0.0"' >> "$lock"
    reject native "$tree" "$lock"
done
# Positive control: valid noncanonical TOML with an allowed dependency.
cp "$tmp/clean.lock" "$lock"
printf '%s\n' '[["package"]] # allowed' '  "name" = "serialport"' \
    'version = "4.10.1"' >> "$lock"
bash "$check" native "$tree" "$lock"
# Fail closed on invalid TOML, even if the package names otherwise look clean.
for extra in 'name = "slint"' 'invalid TOML' 'version = "2.0.0"'; do
    cp "$tmp/clean.lock" "$lock"
    printf '%s\n' "$extra" >> "$lock"
    reject native "$tree" "$lock"
done
# Reject invalid structures and non-string names.
for declaration in 'package = []' 'package = "slint"' 'package = [{name = 1}]'; do
    printf '%s\n' 'version = 4' "$declaration" > "$lock"
    reject native "$tree" "$lock"
done
# Core must reject Slint from an inactive platform as well.
printf '%s\n' 'obdium-core-probe v0.1.0' > "$tree"
printf '%s\n' 'version = 4' '[[package]] # inactive platform' \
    'name = "i-slint-core"' 'version = "1.19.1"' '[[package]]' \
    'name = "obdium-core-probe"' 'version = "0.1.0"' > "$lock"
reject core "$tree" "$lock"
echo 'Native dependency boundary fixtures passed'
