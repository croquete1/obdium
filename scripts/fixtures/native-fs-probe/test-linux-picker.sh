#!/usr/bin/env bash
# Run only in an isolated hosted Xvfb session, with synthetic paths.
set -euo pipefail
: "${OBDIUM_PROBE_ROOT:?Missing isolated root}"
[[ "${GITHUB_ACTIONS:-}" == true && "${RUNNER_OS:-}" == Linux ]]
app=backend/target/release/obdium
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
  OBDIUM_PROBE_PHASE="$phase" "$app" &
  pid=$!
  if [[ "$phase" != dialog-restart ]]; then
    # Search for the actual native save window, never the application window.
    window=
    for attempt in $(seq 1 60); do
      kill -0 "$pid" 2>/dev/null || { echo "Application exited before native picker"; exit 1; }
      window=$(xdotool search --onlyvisible --name '^Save as JSON$' 2>/dev/null || true)
      [[ "$window" != *$'\n'* ]] || { echo "Ambiguous native picker"; exit 1; }
      if [[ -n "$window" ]]; then break; fi
      sleep 0.5
    done
    test -n "$window" || { echo "Native picker did not appear"; exit 1; }
    xdotool windowfocus --sync "$window"
    if [[ "$phase" == cancel ]]; then
      xdotool key --clearmodifiers Escape
    else
      # The exact absolute synthetic path is provided by defaultPath; choose
      # explicitly via GTK's location entry rather than assuming default focus.
      xdotool key --clearmodifiers ctrl+l
      sleep 0.3
      xdotool key --clearmodifiers ctrl+a
      target="$OBDIUM_PROBE_ROOT/external/dialog-selected.json"
      if [[ "$phase" == stale ]]; then target="$OBDIUM_PROBE_ROOT/external/dialog-stale.json"; fi
      xdotool type --clearmodifiers -- "$target"
      xdotool key --clearmodifiers Return
    fi
  fi
  for attempt in $(seq 1 90); do
    if ! kill -0 "$pid" 2>/dev/null; then break; fi
    sleep 1
  done
  if kill -0 "$pid" 2>/dev/null; then echo "Native dialog phase timed out: $phase"; exit 1; fi
  wait "$pid"
  pid=
  test "$(cat "$marker")" = PASS
  echo "Actual native picker phase passed: $phase"
done
