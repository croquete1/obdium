#!/usr/bin/env bash
# Audit all committed targets using one prepared RustSec database; never regenerate locks.
set -euo pipefail
report="$RUNNER_TEMP/rustsec-evidence"
db="$RUNNER_TEMP/rustsec-advisory-db"
locks=(backend/Cargo.lock backend/core/Cargo.lock experiments/slint-preview/Cargo.lock)
names=(tauri core slint)
result=0
: > "$report/status.tsv"
: > "$report/index-status.tsv"
: > "$report/terminal-status.tsv"
: > "$report/locks.sha256"
git -C "$GITHUB_WORKSPACE" rev-parse HEAD > "$report/checkout.txt"
cd "$RUNNER_TEMP"
for i in "${!locks[@]}"; do
  lock="$GITHUB_WORKSPACE/${locks[$i]}"
  name="${names[$i]}"
  if [[ ! -f "$lock" ]] || ! git -C "$GITHUB_WORKSPACE" ls-files --error-unmatch "${locks[$i]}" > /dev/null; then
    printf '%s\tmissing-lock\n' "$name" | tee -a "$report/status.tsv" "$report/index-status.tsv" "$report/terminal-status.tsv"
    result=1
    continue
  fi
  sha256sum "$lock" >> "$report/locks.sha256"
  # --no-fetch also disables cargo-audit's index refresh. Populate the cache
  # for every locked target (not just the audit tool's own dependencies).
  fetch_rc=0
  cargo +1.100.0 fetch --locked --manifest-path "${lock%/*}/Cargo.toml" \
    > "$report/$name.fetch.log" 2>&1 || fetch_rc=$?
  printf '%s\t%s\n' "$name" "$fetch_rc" | tee -a "$report/index-status.tsv"
  if (( fetch_rc != 0 )); then
    cat "$report/$name.fetch.log"
    echo "::error::Could not populate the locked registry index for $name"
    result=1
  fi
  # cargo-audit 0.23.0 suppresses index-open warnings in JSON mode.
  # Keep a terminal report too and fail if either mode cannot inspect yanks.
  terminal_rc=0
  cargo +1.100.0 audit --file "$lock" --db "$db" --no-fetch --deny warnings --format terminal \
    > "$report/$name.terminal.log" 2>&1 || terminal_rc=$?
  printf '%s\t%s\n' "$name" "$terminal_rc" | tee -a "$report/terminal-status.tsv"
  if (( terminal_rc != 0 )); then
    result=1
  fi
  rc=0
  cargo +1.100.0 audit --file "$lock" --db "$db" --no-fetch --deny warnings --json \
    > "$report/$name.json" 2> "$report/$name.stderr" || rc=$?
  printf '%s\t%s\n' "$name" "$rc" | tee -a "$report/status.tsv"
  cat "$report/$name.stderr"
  if grep -Fq -e "couldn't open crates.io index" \
    -e "couldn't update crates.io index" \
    -e "couldn't check if the package is yanked" \
    "$report/$name.terminal.log" "$report/$name.stderr"; then
    echo "::error::Incomplete registry/yank evidence for $name"
    result=1
  fi
  # A zero exit code alone is not sufficient evidence. Require one complete,
  # explicitly clean report; an empty stream or a later clean document must
  # not hide an earlier finding.
  if ! jq -e -s 'length == 1 and (.[0] | type == "object" and
      .vulnerabilities.found == false and .vulnerabilities.count == 0 and
      .vulnerabilities.list == [] and .warnings == {})' "$report/$name.json" > /dev/null; then
    echo "::error::Missing, malformed or non-clean RustSec report for $name"
    result=1
  fi
  if (( rc != terminal_rc )); then
    echo "::error::RustSec output modes disagree for $name"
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
# HEAD versus worktree alone can miss staged changes hidden by reversion.
git -C "$GITHUB_WORKSPACE" diff --no-ext-diff --exit-code --name-status -- || result=1
git -C "$GITHUB_WORKSPACE" diff --no-ext-diff --cached --exit-code --name-status -- || result=1
exit "$result"
