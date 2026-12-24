#!/usr/bin/env bash
# A build must not modify committed files, either in the worktree or index.
set -euo pipefail

if (( $# != 1 )); then
  echo 'Usage: check-tracked-output.sh REPOSITORY_ROOT' >&2
  exit 2
fi

# Reuse the checkout contract shared with the dependency preview.
# A missing or failing identity helper must stop the gate before diff.
bash "$(dirname -- "${BASH_SOURCE[0]}")/check-checkout-identity.sh" "$1"

# Inspect both independently, including staged changes hidden by worktree
# reversion. Report paths, not potentially huge generated schema contents.
result=0
git -C "$1" diff --no-ext-diff --exit-code --name-status -- || result=1
git -C "$1" diff --no-ext-diff --cached --exit-code --name-status -- || result=1
exit "$result"
