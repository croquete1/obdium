import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

// Structural regression for BUG-014: Tauri listeners for session requests are
// installed once per window and resolve the active session per request. A
// listener registered inside connect-elm captures that connection and
// accumulates on every reconnect.
const bridge = readFileSync(new URL("../../backend/src/bridge/events.rs", import.meta.url), "utf8");

// Session handlers block on the adapter, so they are registered through
// listen_blocking, listen_coalesced or listen_coalesced_context (BUG-010).
const registrations = (name) =>
  bridge.split(`.listen("${name}"`).length - 1 +
  (bridge.match(new RegExp(`listen_(?:blocking|coalesced(?:_context)?)\\([^,]+,\\s*"${name}"`, "g")) ?? []).length;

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
  const start = bridge.search(/listen_blocking\([^,]+,\s*"connect-elm"|\.listen\("connect-elm"/);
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
    assert.equal(registrations(name), 1, name);
  }
});

test("session handlers run off the async executor", () => {
  for (const name of [...SESSION_EVENTS, "connect-elm"]) {
    assert.match(bridge, new RegExp(`listen_(?:blocking|coalesced(?:_context)?)\\([^,]+,\\s*"${name}"`), name);
    assert.doesNotMatch(bridge, new RegExp(`\\.listen\\("${name}"`), name);
  }
});

test("no listener takes a captured connection", () => {
  assert.doesNotMatch(bridge, /fn listen_\w+\([^)]*Arc<Mutex<OBD>>/);
});

test("live polling loops and the disconnect watcher do not run on async tasks", () => {
  const stats = readFileSync(new URL("../../backend/src/stats.rs", import.meta.url), "utf8");
  for (const [file, source] of [["stats.rs", stats], ["events.rs", bridge]]) {
    assert.doesNotMatch(source, /\bspawn\(async\b/, file);
    assert.doesNotMatch(source, /\.tick\(\)\.await/, file);
  }
});

test("each session starts one live polling scheduler, not one thread per group", () => {
  const stats = readFileSync(new URL("../../backend/src/stats.rs", import.meta.url), "utf8");
  const threads = stats.match(/\bspawn_polling_thread\(/g) ?? [];
  assert.equal(threads.length, 1, "live polling threads per session");
  assert.match(stats, /run_poll_schedule\(/);
});

test("idempotent read requests are coalesced, not queued per click", () => {
  for (const name of ["get-dtcs", "get-readiness-tests", "get-connection-status", "get-serial-ports"]) {
    assert.match(bridge, new RegExp(`listen_coalesced(?:_context)?\\([^,]+,\\s*"${name}"`), name);
  }
});
