import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

// Structural regression for BUG-014: Tauri listeners for session requests are
// installed once per window and resolve the active session per request. A
// listener registered inside connect-elm captures that connection and
// accumulates on every reconnect.
const bridge = readFileSync(new URL("../../backend/src/bridge/events.rs", import.meta.url), "utf8");

const SESSION_EVENTS = [
  "get-dtcs",
  "get-readiness-tests",
  "disconnect-elm",
  "settings-changed",
  "set-unit-preferences",
  "get-connection-status",
  "terminal-command",
];

function connectHandlerBody() {
  const start = bridge.indexOf('.listen("connect-elm"');
  assert.ok(start >= 0, "connect-elm listener not found");
  const next = bridge.indexOf("\nfn ", start);
  const nextPub = bridge.indexOf("\npub fn ", start);
  const end = [next, nextPub].filter((i) => i > start).reduce((a, b) => Math.min(a, b));
  return bridge.slice(start + 1, end);
}

test("connect-elm registers no listeners", () => {
  const body = connectHandlerBody();
  assert.doesNotMatch(body, /\blisten_\w+\s*\(/);
  assert.doesNotMatch(body, /\.listen\s*\(/);
});

test("each session event has exactly one listener", () => {
  for (const name of SESSION_EVENTS) {
    const count = bridge.split(`.listen("${name}"`).length - 1;
    assert.equal(count, 1, name);
  }
});

test("no listener takes a captured connection", () => {
  assert.doesNotMatch(bridge, /fn listen_\w+\([^)]*Arc<Mutex<OBD>>/);
});
