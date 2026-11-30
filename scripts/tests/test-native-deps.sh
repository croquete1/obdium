#!/usr/bin/env bash
set -euo pipefail
root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
check="$root/scripts/check-native-deps.sh"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
tree="$tmp/tree.txt"

reject() {
    if bash "$check" "$1" "$2" >/dev/null 2>&1; then
        echo "Unexpectedly accepted: $1 $2" >&2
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
# Lockfile check must catch forbidden packages even if the active tree is clean.
lock="$tmp/Cargo.lock"
printf '%s\n' 'obdium-core-probe v0.1.0' 'slint v1.19.1' > "$tree"
printf '%s\n' 'version = 4' '[[package]]' 'name = "obdium-core-probe"' \
    'version = "0.1.0"' '[[package]]' 'name = "slint"' 'version = "1.19.1"' > "$lock"
bash "$check" native "$tree" "$lock"
cp "$lock" "$tmp/clean.lock"
for package in tauri tauri-build tauri-runtime-wry wry webkit2gtk-sys webview2-com-sys; do
    cp "$tmp/clean.lock" "$lock"
    printf '%s\n' '[[package]]' "name = \"$package\"" 'version = "1.0.0"' >> "$lock"
    if bash "$check" native "$tree" "$lock" >/dev/null 2>&1; then
        echo "Unexpectedly accepted lockfile package: $package" >&2
        exit 1
    fi
done
printf '%s\n' 'version = 4' '[[package]]' 'version = "1.0.0"' > "$lock"
if bash "$check" native "$tree" "$lock" >/dev/null 2>&1; then
    echo 'Unexpectedly accepted malformed lockfile' >&2
    exit 1
fi
if bash "$check" native "$tree" "$tmp/missing.lock" >/dev/null 2>&1; then
    echo 'Unexpectedly accepted missing lockfile' >&2
    exit 1
fi
printf '%s\n' 'obdium-core-probe v0.1.0' > "$tree"
printf '%s\n' 'version = 4' '[[package]]' 'name = "obdium-core-probe"' \
    'version = "0.1.0"' > "$lock"
bash "$check" core "$tree" "$lock"
printf '%s\n' '[[package]]' 'name = "slint-build"' 'version = "1.19.1"' >> "$lock"
if bash "$check" core "$tree" "$lock" >/dev/null 2>&1; then
    echo 'Unexpectedly accepted GUI package in core lockfile' >&2
    exit 1
fi
echo 'Native dependency boundary fixtures passed'
