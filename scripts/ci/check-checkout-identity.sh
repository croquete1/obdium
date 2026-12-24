#!/usr/bin/env bash
# Verify a full CI checkout without rejecting explicitly permitted worktree drift.
set -euo pipefail

if (( $# != 1 )); then
  echo 'Usage: check-checkout-identity.sh REPOSITORY_ROOT' >&2
  exit 2
fi
if [[ ! "${GITHUB_SHA:-}" =~ ^[0-9a-f]{40}$ ]]; then
  echo 'Missing or invalid GITHUB_SHA for checkout verification' >&2
  exit 2
fi
if [[ "$(git -C "$1" rev-parse --verify HEAD)" != "$GITHUB_SHA" ]]; then
  echo 'Checkout verification: HEAD differs from GITHUB_SHA' >&2
  exit 1
fi

# Both flags can hide modifications from git diff. The CI checkout is full.
index_entries="$(git -C "$1" -c core.quotePath=true ls-files -v --)"
result=0
while IFS= read -r entry; do
  case "$entry" in
    [a-zS]\ *)
      printf '%s\n' "$entry"
      result=1
      ;;
  esac
done <<< "$index_entries"
if (( result != 0 )); then
  echo 'Checkout verification: index flags hide tracked files' >&2
fi
exit "$result"
