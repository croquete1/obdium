#!/usr/bin/env bash
# Disposable hosted runner only; no TCC changes or global input.
set -euo pipefail
: "${OBDIUM_PROBE_ROOT:?Missing isolated root}"
[[ "${GITHUB_ACTIONS:-}" == true && "${RUNNER_OS:-}" == macOS ]]
helper="$OBDIUM_PROBE_ROOT/macos-picker"
swiftc scripts/fixtures/native-fs-probe/macos-picker.swift -o "$helper"
"$helper" --preflight
pid=
cleanup() {
  if [[ -n "$pid" ]] && kill -0 "$pid" 2>/dev/null; then
    kill "$pid" || true
    wait "$pid" || true
  fi
}
trap cleanup EXIT
for phase in dialog cancel stale dialog-restart; do
  marker="$OBDIUM_PROBE_ROOT/result-$phase"
  test ! -e "$marker"
  OBDIUM_PROBE_PHASE="$phase" backend/target/release/obdium &
  pid=$!
  if [[ "$phase" != dialog-restart ]]; then
    action=Save
    if [[ "$phase" == cancel ]]; then action=Cancel; fi
    "$helper" "$pid" "$action"
  fi
  for attempt in $(seq 1 90); do
    if ! kill -0 "$pid" 2>/dev/null; then break; fi
    sleep 1
  done
  if kill -0 "$pid" 2>/dev/null; then
    echo "Native picker phase timed out: $phase"
    exit 1
  fi
  wait "$pid"
  pid=
  test "$(cat "$marker")" = PASS
  echo "Actual native picker phase passed: $phase"
done
git diff --exit-code -- backend/capabilities backend/Cargo.toml backend/Cargo.lock
