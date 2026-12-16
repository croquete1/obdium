#!/usr/bin/env bash
# Audit all committed targets using one prepared RustSec database; never regenerate locks.
set -euo pipefail
report="$RUNNER_TEMP/rustsec-evidence"
db="$RUNNER_TEMP/rustsec-advisory-db"
locks=(backend/Cargo.lock backend/core/Cargo.lock experiments/slint-preview/Cargo.lock)
names=(tauri core slint)
result=0
: > "$report/status.tsv"
git -C "$GITHUB_WORKSPACE" rev-parse HEAD > "$report/checkout.txt"
cd "$RUNNER_TEMP"
for i in "${!locks[@]}"; do
  lock="$GITHUB_WORKSPACE/${locks[$i]}"
  name="${names[$i]}"
  if [[ ! -f "$lock" ]] || ! git -C "$GITHUB_WORKSPACE" ls-files --error-unmatch "${locks[$i]}" > /dev/null; then
    printf '%s\tmissing-lock\n' "$name" | tee -a "$report/status.tsv"
    result=1
    continue
  fi
  sha256sum "$lock" >> "$report/locks.sha256"
  rc=0
  cargo +1.100.0 audit --file "$lock" --db "$db" --no-fetch --deny warnings --json \
    > "$report/$name.json" 2> "$report/$name.stderr" || rc=$?
  printf '%s\t%s\n' "$name" "$rc" | tee -a "$report/status.tsv"
  cat "$report/$name.stderr"
  if ! jq -e 'type == "object" and (.vulnerabilities | type) == "object" and (.warnings | type) == "object"' "$report/$name.json" > /dev/null; then
    echo "::error::Missing or invalid RustSec report for $name"
    result=1
  fi
  if (( rc != 0 )); then
    echo "::error::RustSec audit did not pass for $name (exit $rc); inspect the report."
    result=1
  fi
done
if [[ -s "$report/locks.sha256" ]]; then
  sha256sum --check "$report/locks.sha256"
fi
git -C "$GITHUB_WORKSPACE" diff --exit-code HEAD -- .
exit "$result"
