#!/usr/bin/env bash
# Check the native Cargo dependency tree or complete generated Cargo.lock.
set -euo pipefail

if [[ ( $# -ne 2 && $# -ne 3 ) || ( "$1" != core && "$1" != native ) ]]; then
    echo 'Usage: check-native-deps.sh core|native CARGO_TREE_FILE [CARGO_LOCK_FILE]' >&2
    exit 2
fi
mode=$1
tree=$2
if [[ ! -f "$tree" || ! -s "$tree" ]]; then
    echo 'Missing or empty dependency tree' >&2
    exit 2
fi

# Each record must start with the package and version emitted by Cargo's
# --prefix none --format '{p}'. Refuse unexpected prefixes instead of
# silently missing indented, decorated or otherwise malformed records.
if LC_ALL=C grep -aEqv '^[A-Za-z0-9_-]+ v[0-9]+\.[0-9]+\.[0-9]+(-[A-Za-z0-9.-]+)?(\+[A-Za-z0-9.-]+)?([[:space:]]|$)' "$tree"; then
    echo 'Unexpected Cargo dependency tree record' >&2
    exit 1
else
    status=$?
    if [[ "$status" -ne 1 ]]; then
        exit "$status"
    fi
fi

# Cargo permits uppercase and underscore names; treat both as family boundaries.
# Match whole package families, including bindings and runtime subcrates.
forbidden='^(tauri|wry|webkit2gtk|webview2-com|javascriptcore-rs)([-_[:space:]]|$)'
if [[ "$mode" == core ]]; then
    forbidden='^(tauri|wry|webkit2gtk|webview2-com|javascriptcore-rs|slint|i-slint)([-_[:space:]]|$)'
fi

if LC_ALL=C grep -aiE "$forbidden" "$tree"; then
    echo 'Forbidden GUI or legacy WebView dependency' >&2
    exit 1
else
    status=$?
    if [[ "$status" -ne 1 ]]; then
        exit "$status"
    fi
fi

require_package() {
    local package=$1 source=$2 status=0
    shift 2
    grep -q "$@" || status=$?
    if [[ "$status" -eq 1 ]]; then
        echo "Required package $package missing from $source" >&2
    fi
    return "$status"
}

require_package obdium-core-probe tree -E '^obdium-core-probe v' "$tree"
if [[ "$mode" == native ]]; then
    require_package slint tree -E '^slint v' "$tree"
fi

# Cargo's generated lockfile records packages from every resolved platform,
# feature and dependency kind. Check package names, not arbitrary text.
# Cargo's own --locked metadata/build validation remains mandatory.
if [[ $# -eq 3 ]]; then
    lock=$3
    if [[ ! -f "$lock" || ! -s "$lock" ]]; then
        echo 'Missing or empty Cargo.lock' >&2
        exit 2
    fi
    # TOML allows comments, quoted keys and whitespace around package tables.
    # Parse the complete document instead of silently missing noncanonical syntax.
    names=$(python - "$lock" <<'PYLOCK'
import re
import sys
import tomllib

try:
    with open(sys.argv[1], "rb") as stream:
        data = tomllib.load(stream)
    packages = data.get("package")
    if not isinstance(packages, list) or not packages:
        raise ValueError("Missing or empty package array")
    for package in packages:
        name = package.get("name") if isinstance(package, dict) else None
        if not isinstance(name, str) or not re.fullmatch(r"[A-Za-z0-9_-]+", name):
            raise ValueError("Invalid package name")
        print(name)
except (OSError, ValueError) as error:
    print(f"Invalid Cargo.lock: {error}", file=sys.stderr)
    sys.exit(1)
PYLOCK
    )
    if [[ -z "$names" ]]; then
        echo 'No package names in Cargo.lock' >&2
        exit 1
    fi
    if LC_ALL=C grep -aiE "$forbidden" <<< "$names"; then
        echo 'Forbidden GUI or legacy WebView package in Cargo.lock' >&2
        exit 1
    else
        status=$?
        if [[ "$status" -ne 1 ]]; then
            exit "$status"
        fi
    fi
    require_package obdium-core-probe Cargo.lock -x obdium-core-probe <<< "$names"
    if [[ "$mode" == native ]]; then
        require_package slint Cargo.lock -x slint <<< "$names"
    fi
fi
