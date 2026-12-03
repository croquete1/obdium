#!/usr/bin/env bash
# Independent resolution-only experiment. Never edit the checked-out lockfiles.
set -euo pipefail
if [[ $# -ne 2 || ! -d "$1" ]]; then
    echo 'Usage: probe_pin_project_candidate.sh AUDIT_TEMP_DIRECTORY backend|core|native' >&2
    exit 2
fi
case "$2" in
    backend) dir=backend ;;
    core) dir=experiments/core-probe ;;
    native) dir=experiments/slint-preview ;;
    *) echo 'Unknown manifest scope' >&2; exit 2 ;;
esac
root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
temp=$(cd "$1" && pwd)
out="$temp/pin-project-candidate-evidence/$2"
mkdir -p "$out"
cd "$temp"
test "$(git -C "$temp/rustsec-db" rev-parse HEAD)" = "$(cat "$temp/rustsec-db-revision.txt")"
original="$root/$dir/Cargo.lock"
git -C "$root" diff --exit-code -- "$dir/Cargo.lock" "$dir/Cargo.toml"
git -C "$root" rev-parse HEAD > "$out/source-commit.txt"
cp "$temp/rustsec-db-revision.txt" "$temp/cargo-audit-version.txt" "$out/"
cp "$original" "$out/baseline-Cargo.lock"
(cd "$out" && sha256sum baseline-Cargo.lock > baseline-lock.sha256)
candidate=$(mktemp -d "$temp/pin-project-candidate.XXXXXX")
trap 'rm -rf -- "$candidate"' EXIT
git -C "$root" archive HEAD | tar -xf - -C "$candidate"
manifest="$candidate/$dir/Cargo.toml"
lock="$candidate/$dir/Cargo.lock"
cmp "$original" "$lock"
audit_lock() {
    local phase=$1 file=$2 status=0
    "$temp/rustsec-tool/bin/cargo-audit" audit --db "$temp/rustsec-db" --no-fetch --file "$file" --json --deny warnings > "$out/$phase-rustsec.json" 2> "$out/$phase-rustsec.stderr" || status=$?
    printf '%s\n' "$status" > "$out/$phase-rustsec-status.txt"
    cat "$out/$phase-rustsec.stderr"
    if grep -Eq "couldn't (check if the package is yanked|open crates.io index|update crates.io index)" "$out/$phase-rustsec.stderr"; then
        echo "Incomplete $phase yanked-package verification" >&2
        return 2
    fi
    test "$status" -le 1
    python3 "$root/scripts/summarize_rustsec.py" "$out/$phase-rustsec.json"
}
if [[ "$2" == backend ]]; then
    cargo +1.100.0 fetch --manifest-path "$manifest" --locked
    audit_lock baseline "$lock"
else
    sha256sum --check "$temp/$2-lock.sha256"
    for suffix in json stderr; do
        cp "$temp/$2-rustsec.$suffix" "$out/baseline-rustsec.$suffix"
    done
    cp "$temp/$2-rustsec-status.txt" "$out/baseline-rustsec-status.txt"
    if grep -Eq "couldn't (check if the package is yanked|open crates.io index|update crates.io index)" "$out/baseline-rustsec.stderr"; then
        echo 'Incomplete baseline yanked-package verification' >&2
        exit 2
    fi
fi
test "$(cat "$out/baseline-rustsec-status.txt")" = 1
# A precise Cargo update can select a yanked version; verify the live registry first.
curl --fail --silent --show-error --max-time 30 --proto '=https' \
    https://index.crates.io/pi/n-/pin-project-lite -o "$out/registry-index.jsonl"
python3 "$root/scripts/check_pin_project_candidate.py" registry "$out/registry-index.jsonl" | tee "$out/registry-check.json"
cargo +1.100.0 update --manifest-path "$manifest" --package pin-project-lite@0.2.18 --precise 0.2.19 2>&1 | tee "$out/cargo-update.log"
cp "$lock" "$out/candidate-Cargo.lock"
diff -u --label baseline-Cargo.lock --label candidate-Cargo.lock "$original" "$lock" > "$out/lock.patch" || test "$?" -eq 1
python3 "$root/scripts/check_pin_project_candidate.py" lock "$original" "$lock" | tee "$out/lock-check.json"
(cd "$out" && sha256sum candidate-Cargo.lock > candidate-lock.sha256)
cargo +1.100.0 metadata --manifest-path "$manifest" --locked --format-version 1 --no-deps > "$out/candidate-metadata.json"
cargo +1.100.0 fetch --manifest-path "$manifest" --locked
for target in x86_64-unknown-linux-gnu x86_64-pc-windows-msvc; do
    cargo +1.100.0 tree --manifest-path "$manifest" --locked --target "$target" --edges normal,build --invert pin-project-lite@0.2.19 > "$out/$target-pin-project-inverse.txt"
done
audit_lock candidate "$lock"
python3 "$root/scripts/check_pin_project_candidate.py" audit "$out/baseline-rustsec.json" "$out/candidate-rustsec.json" | tee "$out/audit-delta.json"
# Validate the actual strict result, rather than relabelling a failing audit.
if python3 -c 'import json,sys; sys.exit(0 if json.load(open(sys.argv[1]))["strict_audit_clean"] else 1)' "$out/audit-delta.json"; then
    test "$(cat "$out/candidate-rustsec-status.txt")" = 0
else
    test "$(cat "$out/candidate-rustsec-status.txt")" = 1
fi
cmp "$lock" "$out/candidate-Cargo.lock"
cmp "$original" "$out/baseline-Cargo.lock"
(cd "$out" && sha256sum --check baseline-lock.sha256 candidate-lock.sha256)
git -C "$root" diff --exit-code -- "$dir/Cargo.lock" "$dir/Cargo.toml"
echo "Resolution-only $2 experiment completed; compile and review separately."
