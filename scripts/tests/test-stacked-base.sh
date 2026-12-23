#!/usr/bin/env bash
set -euo pipefail
root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
check_script="$root/scripts/check-stacked-base.sh"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
git init -q -b main "$tmp/repo"
cd "$tmp/repo"
git config user.name Fixture
git config user.email fixture@example.invalid
git commit -q --allow-empty -m root
root_sha=$(git rev-parse HEAD)
git commit -q --allow-empty -m base
base=$(git rev-parse HEAD)
git commit -q --allow-empty -m head
head=$(git rev-parse HEAD)
git checkout -q --detach "$root_sha"
git commit -q --allow-empty -m divergent
divergent=$(git rev-parse HEAD)
blob=$(printf fixture | git hash-object -w --stdin)
expect() {
    local expected=$1 label=$2 actual=0
    shift 2
    bash "$check_script" "$@" > "$tmp/result" 2>&1 || actual=$?
    if [[ $actual != "$expected" ]]; then
        cat "$tmp/result" >&2
        echo "$label: expected $expected, got $actual" >&2
        exit 1
    fi
    echo "$label: exit $actual (expected)"
}
expect 0 ancestor "$base" "$head"
expect 0 equal "$base" "$base"
expect 1 stale "$head" "$base"
expect 1 divergent "$base" "$divergent"
expect 2 ref-name HEAD "$head"
expect 2 missing 1111111111111111111111111111111111111111 "$head"
expect 2 non-commit "$blob" "$head"
expect 2 missing-argument "$base"
# A synthetic merge can be valid even when the real PR head is stale.
synthetic=$(git commit-tree "$(git rev-parse "$base^{tree}")" -p "$base" -p "$divergent" -m synthetic)
expect 0 synthetic-merge "$base" "$synthetic"
expect 1 actual-head-still-stale "$base" "$divergent"
# An explicitly synchronized branch is valid, including with a dirty checkout.
git switch -q -c synchronized "$divergent"
git merge -q --no-ff "$base" -m synchronize
synchronized=$(git rev-parse HEAD)
printf fixture > untracked
before=$(git status --porcelain)
expect 0 synchronized "$base" "$synchronized"
test "$(git rev-parse HEAD)" = "$synchronized"
test "$(git status --porcelain)" = "$before"
# Git replacement refs must not manufacture ancestry for raw objects.
git replace --graft "$divergent" "$base"
expect 1 replacement-ref "$base" "$divergent"
git replace -d "$divergent" >/dev/null
printf '%s %s\n' "$divergent" "$base" > .git/info/grafts
expect 2 legacy-graft "$base" "$divergent"
rm .git/info/grafts
# A pipe or symlink to a pipe has no useful file size, but Git reads grafts.
printf '%s %s\n' "$divergent" "$base" | GIT_GRAFT_FILE=/dev/stdin expect 2 streamed-graft "$base" "$divergent"
ln -s /dev/stdin .git/info/grafts
printf '%s %s\n' "$divergent" "$base" | expect 2 symlink-graft "$base" "$divergent"
rm .git/info/grafts
: > .git/info/grafts
expect 0 empty-graft-file "$base" "$head"
rm .git/info/grafts
: > "$tmp/alternate-grafts"
GIT_GRAFT_FILE="$tmp/alternate-grafts" expect 2 alternate-graft-file "$base" "$head"
cd "$tmp"
expect 2 outside-repository "$base" "$head"
cd "$tmp/repo"
git -c advice.detachedHead=false clone -q --depth 1 "file://$tmp/repo" "$tmp/shallow"
cd "$tmp/shallow"
expect 2 shallow "$synchronized" "$synchronized"
# A shallow boundary can exist even if all parents remain available locally.
# Git must not certify that checkout after an environment override hides it.
cd "$tmp/repo"
printf '%s\n' "$synchronized" > .git/shallow
expect 2 shallow-with-parents "$synchronized" "$synchronized"
GIT_SHALLOW_FILE= expect 2 shallow-empty-override "$synchronized" "$synchronized"
GIT_SHALLOW_FILE="$tmp/missing-shallow" expect 2 shallow-missing-override "$synchronized" "$synchronized"
rm .git/shallow
expect 0 full-after-shallow-removed "$base" "$head"
# A promisor remote must not turn a read-only check into a lazy fetch.
git init -q -b main "$tmp/promisor"
cd "$tmp/promisor"
git config remote.origin.url "file://$tmp/repo"
git config remote.origin.promisor true
git config remote.origin.partialclonefilter blob:none
objects_before=$(git count-objects -v)
expect 2 promisor-missing "$base" "$head"
test "$(git count-objects -v)" = "$objects_before"
# Once explicitly fetched by the operator, locally available commits are valid.
git fetch -q origin "$head"
expect 0 promisor-local "$base" "$head"
