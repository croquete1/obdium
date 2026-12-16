#!/usr/bin/env bash
# A build must not modify committed files, either in the worktree or index.
set -euo pipefail

if (( $# != 1 )); then
  echo 'Usage: check-tracked-output.sh REPOSITORY_ROOT' >&2
  exit 2
fi

# CI checks out the event SHA. A different HEAD can conceal changes in both
# comparisons, even when the new commit has a clean worktree and index.
if [[ ! "${GITHUB_SHA:-}" =~ ^[0-9a-f]{40}$ ]]; then
  echo 'Missing or invalid GITHUB_SHA for tracked-output verification' >&2
  exit 2
fi
if [[ "$(git -C "$1" rev-parse --verify HEAD)" != "$GITHUB_SHA" ]]; then
  echo 'Tracked-output verification: HEAD differs from GITHUB_SHA' >&2
  exit 1
fi

# Inspect both independently, including staged changes hidden by worktree
# reversion. Report paths, not potentially huge generated schema contents.
result=0
# git diff respects skip-worktree and assume-unchanged. A full CI checkout
# must not use either flag: reject them even if the file appears unchanged.
index_entries="$(git -C "$1" ls-files -v --)"
if grep -E '^[a-zS] ' <<< "$index_entries"; then
  echo 'Tracked-output verification: index flags hide tracked files' >&2
  result=1
fi
git -C "$1" diff --no-ext-diff --exit-code --name-status -- || result=1
git -C "$1" diff --no-ext-diff --cached --exit-code --name-status -- || result=1
exit "$result"
