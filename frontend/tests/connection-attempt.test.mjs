import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { runInNewContext } from "node:vm";
import { attemptFixture } from "./attempt-fixture.mjs";

const target = { serialPort: "SIMULATED", baudRate: 38400, protocol: 6 };
const live = { ...target, connected: true, sessionId: "1", requestMode: "live", sourceGeneration: 0 };
const ticket = { pageGeneration: 1, requestId: 1 };
const start = f => f.controller.start(38400, "SIMULATED", 6);

function fixture(emit) {
  const f = attemptFixture({ emit });
  assert.equal(f.controller.activate(1), true);
  return f;
}

test("only an acknowledged page can send one bounded ticket at a time", async () => {
  const f = attemptFixture();
  for (const id of [null, 0, "1", true, 1.5, 0x100000000]) {
    assert.equal(f.controller.activate(id), false);
    await start(f);
  }
  assert.deepEqual(f.calls, []);
  assert.equal(f.controller.activate(1), true);
  assert.equal(f.controller.activate(2), false);
  for (const args of [[38400, "SIMULATED", "6junk"], ["38400junk", "SIMULATED", 6],
    [0, "DEMO MODE", 6], [38400, "SIMULATED", 0, ""], [38400, "SIMULATED", 0, "0".repeat(32)]]) {
    await f.controller.start(...args);
  }
  assert.deepEqual(f.calls, []);
  f.connectButton.focus();
  await start(f);
  for (let i = 0; i < 100; ++i) await start(f);
  assert.deepEqual(f.calls, [["connect-elm", { ...target, ticket }]]);
  assert.ok(f.controls.disabled && f.connectButton.disabled && !f.button.hidden);
  assert.equal(f.document.activeElement, f.button);
  assert.equal(f.timers.size, 1);
});

test("correlated refusal unlocks the real connection controls without accepting stale failures", async () => {
  const source = readFileSync(new URL("../scripts/events.js", import.meta.url), "utf8");
  const block = source.slice(source.indexOf('listen("connection-unavailable"'), source.indexOf("const terminal ="));
  const f = fixture();
  let decline;
  runInNewContext(block, {
    connectionAttempts: f.controller,
    listen(name, fn) { assert.equal(name, "connection-unavailable"); decline = fn; },
  });
  await start(f);
  for (const payload of [null, {}, { pageId: null, reason: "missing" }, { ticket, reason: "private" },
    { ticket: { ...ticket, requestId: "1" }, reason: "missing" },
    { ticket: { ...ticket, pageGeneration: 2 }, reason: "missing" }]) {
    decline({ payload });
    assert.ok(f.connectButton.disabled);
  }
  assert.deepEqual(f.notices, []);
  decline({ payload: { ticket, reason: "openFailed" } });
  assert.equal(f.connectButton.disabled, false);
  assert.equal(f.controls.disabled, false);
  assert.equal(f.button.hidden, true);
  assert.match(f.details.textContent, /permissions/);
  assert.equal(f.timers.size, 0);
  await start(f);
  decline({ payload: { ticket, reason: "missing" } });
  assert.ok(f.connectButton.disabled);
  assert.equal(f.timers.size, 1);
});

test("a success must match the pending target and complete session identity", async () => {
  const f = fixture();
  await start(f);
  const successful = { ...live, ticket };
  for (const overrides of [
    { ticket: { ...ticket, requestId: 2 } }, { ticket: { ...ticket, pageGeneration: 2 } },
    { ticket: undefined }, { sessionId: 1 }, { sessionId: "01" }, { sessionId: "18446744073709551616" },
    { sourceGeneration: 1 }, { sourceGeneration: -1 }, { sourceGeneration: "0" },
    { serialPort: "simulated" }, { serialPort: "SIMULATED\n" }, { baudRate: 115200 }, { baudRate: "38400" },
    { protocol: 0 }, { protocol: "6" }, { connected: false }, { requestMode: "replay" },
  ]) assert.equal(f.controller.accepts({ ...successful, ...overrides }), false, JSON.stringify(overrides));
  assert.equal(f.controller.accepts(successful), true);
  f.controller.finish();
  f.advance(45_000);
  f.controller.decline({ ticket, reason: "timeout" });
  assert.deepEqual(f.notices, []);
  assert.equal(f.calls.length, 1);
  assert.equal(f.timers.size, 0);
  assert.equal(f.controller.accepts(successful), false);
  assert.equal(f.controller.accepts(live), true, "valid snapshot without a pending attempt");
});

test("one cancellation is requested and controls wait for the real outcome", async () => {
  for (const outcome of ["confirmed", "cancelled", "lost"]) {
    const f = fixture();
    f.connectButton.focus();
    await start(f);
    await f.button.click();
    await f.button.click();
    assert.ok(f.button.disabled && f.connectButton.disabled);
    assert.equal(f.details, f.document.activeElement);
    assert.deepEqual(f.calls[1], ["cancel-connection", ticket]);
    assert.match(f.details.textContent, /waiting for confirmation/i);
    assert.deepEqual(f.notices, []);
    if (outcome === "cancelled") {
      f.controller.decline({ ticket, reason: "cancelled" });
      assert.match(f.details.textContent, /cancelled/i);
      assert.equal(f.connectButton.disabled, false);
    } else if (outcome === "confirmed") {
      assert.equal(f.controller.accepts({ ...live, ticket }), true);
      f.controller.finish();
      assert.equal(f.connectButton.disabled, true);
    }
    f.advance(40_000);
    assert.equal(f.calls.length, outcome === "lost" ? 3 : 2);
    assert.equal(f.calls.filter(([name]) => name === "cancel-connection").length, 1);
    assert.equal(f.timers.size, 0);
  }
});

test("deadline or stalled timers trigger only cancellation and a read-only status check", async () => {
  for (const mode of ["timer", "lateSuccess", "lateFailure"]) {
    const f = fixture();
    await start(f);
    f.advance(39_999);
    assert.ok(f.connectButton.disabled);
    const delayedTimer = [...f.timers.values()][0].fn;
    f.delay(40_000);
    if (mode === "lateSuccess") assert.equal(f.controller.accepts({ ...live, ticket }), false);
    else if (mode === "lateFailure") f.controller.decline({ ticket, reason: "missing" });
    else f.advance(40_000);
    assert.deepEqual(f.calls, [
      ["connect-elm", { ...target, ticket }], ["cancel-connection", ticket], ["get-connection-status", undefined],
    ]);
    assert.equal(f.notices.length, 1);
    assert.match(f.notices[0][0], /UNCERTAIN/);
    assert.equal(f.connectButton.disabled, false);
    assert.equal(f.controller.accepts({ ...live, ticket }), false);
    assert.equal(f.controller.accepts(live), true);
    await start(f);
    delayedTimer();
    assert.equal(f.calls.length, 4);
    assert.ok(f.connectButton.disabled);
    assert.equal(f.timers.size, 1);
  }
});

test("a disposed page never resends work or leaks late IPC failures", async () => {
  for (const duringCancel of [false, true]) {
    const sent = Promise.withResolvers();
    const f = fixture(event => event === "connect-elm" ? sent.promise : Promise.reject(Error("private")));
    const opening = start(f);
    if (duringCancel) await f.button.click();
    f.controller.dispose();
    sent.reject(Error("private"));
    await opening;
    f.controller.dispose();
    f.advance(80_000);
    await start(f);
    assert.equal(f.controller.accepts(live), false);
    assert.equal(f.notices.length, 0);
    assert.equal(f.calls.length, 2);
    assert.equal(f.button.click, undefined);
    assert.equal(f.timers.size, 0);
    assert.doesNotMatch(f.details.textContent, /private/);
  }
});

test("one hundred failed handshakes leave no timers or replayed attempts", async () => {
  const f = fixture();
  for (let i = 1; i <= 100; ++i) {
    await start(f);
    assert.equal(f.timers.size, 1);
    const current = { ...ticket, requestId: i };
    assert.deepEqual(f.calls.at(-1), ["connect-elm", { ...target, ticket: current }]);
    f.controller.decline({ ticket: current, reason: i % 2 ? "timeout" : "writeUnconfirmed" });
    assert.equal(f.timers.size, 0);
    assert.equal(f.connectButton.disabled, false);
  }
  assert.equal(f.calls.length, 100);
  assert.equal(f.notices.length, 100);
});
