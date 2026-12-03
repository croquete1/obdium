#!/usr/bin/env bash
# Resolution experiment only: never replace the checked-out manifest or lockfile.
set -euo pipefail
if [[ $# -ne 1 || ! -d "$1" ]]; then
    echo 'Usage: probe_bincode_candidate.sh AUDIT_TEMP_DIRECTORY' >&2
    exit 2
fi
root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
temp=$(cd "$1" && pwd)
out="$temp/bincode-candidate-evidence"
mkdir -p "$out"
cd "$temp"
# Compare with the same lock, tool and advisory database as the strict audit.
test "$(cat "$temp/native-rustsec-status.txt")" = 1
sha256sum --check "$temp/native-lock.sha256"
test "$(git -C "$temp/rustsec-db" rev-parse HEAD)" = "$(cat "$temp/rustsec-db-revision.txt")"
original="$root/experiments/slint-preview/Cargo.lock"
git -C "$root" diff --exit-code -- experiments/slint-preview/Cargo.lock experiments/slint-preview/Cargo.toml
git -C "$root" rev-parse HEAD > "$out/source-commit.txt"
cp "$temp/rustsec-db-revision.txt" "$temp/cargo-audit-version.txt" "$out/"
cp "$original" "$out/baseline-Cargo.lock"
candidate=$(mktemp -d "$temp/bincode-candidate.XXXXXX")
trap 'rm -rf -- "$candidate"' EXIT
git -C "$root" archive HEAD | tar -xf - -C "$candidate"
manifest="$candidate/experiments/slint-preview/Cargo.toml"
lock="$candidate/experiments/slint-preview/Cargo.lock"
cmp "$original" "$lock"
cargo +1.100.0 update --manifest-path "$manifest" --package typed-index-collections@3.5.0 --precise 3.2.3 2>&1 | tee "$out/cargo-update.log"
cp "$lock" "$out/candidate-Cargo.lock"
diff -u --label baseline-Cargo.lock --label candidate-Cargo.lock "$original" "$lock" > "$out/lock.patch" || test "$?" -eq 1
python3 "$root/scripts/check_bincode_candidate.py" lock "$original" "$lock" | tee "$out/lock-check.json"
(cd "$out" && sha256sum candidate-Cargo.lock > candidate-lock.sha256)
cargo +1.100.0 metadata --manifest-path "$manifest" --locked --format-version 1 --no-deps > "$out/candidate-metadata.json"
cargo +1.100.0 fetch --manifest-path "$manifest" --locked
for target in x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu x86_64-pc-windows-msvc aarch64-pc-windows-msvc; do
    cargo +1.100.0 tree --manifest-path "$manifest" --locked --target "$target" --edges normal,build --prefix none --format '{p}' > "$out/$target-normal-build.txt"
    cargo +1.100.0 tree --manifest-path "$manifest" --locked --target "$target" --edges features --invert typed-index-collections@3.2.3 > "$out/$target-collections-features.txt"
done
status=0
"$temp/rustsec-tool/bin/cargo-audit" audit --db "$temp/rustsec-db" --no-fetch --file "$lock" --json --deny warnings > "$out/candidate-rustsec.json" 2> "$out/candidate-rustsec.stderr" || status=$?
printf '%s\n' "$status" > "$out/candidate-rustsec-status.txt"
cat "$out/candidate-rustsec.stderr"
if grep -Eq "couldn't (check if the package is yanked|open crates.io index|update crates.io index)" "$out/candidate-rustsec.stderr"; then
    echo 'Incomplete candidate yanked-package verification' >&2
    exit 2
fi
# Other warnings are expected to remain. This is not a successful security audit.
test "$status" = 1
python3 "$root/scripts/check_bincode_candidate.py" audit "$temp/native-rustsec.json" "$out/candidate-rustsec.json" | tee "$out/audit-delta.json"
cmp "$lock" "$out/candidate-Cargo.lock"
(cd "$out" && sha256sum --check candidate-lock.sha256)
sha256sum --check "$temp/native-lock.sha256"
git -C "$root" diff --exit-code -- experiments/slint-preview/Cargo.lock experiments/slint-preview/Cargo.toml
echo 'Resolution-only experiment completed; strict native audit remains blocked. Compile and review separately.'
