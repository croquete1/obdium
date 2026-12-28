import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { runInNewContext } from "node:vm";
import { createCustomPids } from "../scripts/custom-pid.mjs";
import { createDtcSessionGuard } from "../scripts/dtc-session.mjs";

const pid = { mode: "$01", pid: "0C", command: "010C", unit: "RPM", equation: "A", name: "Engine" };

function fixture(options = {}) {
  const calls = [], timers = new Set(), states = [], cleared = [];
  const session = createDtcSessionGuard();
  session.observe({ connected: true, sessionId: "1", sourceGeneration: 0 });
  let id = 0;
  const custom = createCustomPids({
    session, nextId: () => (++id).toString(16).padStart(32, "0"),
    schedule(fn, ms) { assert.ok(ms > 0 && ms < 30000); timers.add(fn); return fn; },
    cancel: fn => timers.delete(fn),
    emit: async (name, envelope) => calls.push({ name, envelope }),
    clearCard: rowId => cleared.push(rowId), ...options,
  });
  const editor = custom.editor(state => states.push(state));
  function token(index = -1) {
    const { request, rowId, sourceGeneration, pageId } = calls.at(index).envelope;
    assert.equal(pageId, custom.pageId);
    return { ...request, rowId, sourceGeneration };
  }
  return { calls, timers, states, cleared, session, custom, editor, token };
}

test("unconfirmed edits never auto-retry or publish, and an explicit removal can reconcile a lost reply", async () => {
  const app = fixture();
  await app.editor.track(pid);
  const first = app.token();
  const timeout = [...app.timers][0];
  timeout();
  assert.equal(app.calls.length, 1);
  assert.match(app.states.at(-1).message, /No confirmation/);
  assert.equal(app.custom.accept({ ...first, ok: true }), false);
  assert.equal(app.custom.reading({ ...first, sequence: 1, status: "timeout" }), null);
  await app.editor.remove();
  const removal = app.token();
  assert.equal(removal.rowId, first.rowId);
  assert.notEqual(removal.requestId, first.requestId);
  assert.equal(app.calls.at(-1).name, "remove-custom-pid");
  timeout();
  assert.equal(app.custom.accept({ ...removal, ok: true }), true);
  assert.equal(app.states.at(-1).removed, true);
  assert.equal(app.timers.size, 0);
  await app.editor.track(pid);
  assert.equal(app.calls.length, 2);
});

test("a synchronous confirmation wins over late IPC errors, storage failures never dispatch", async () => {
  let app = fixture({ async emit(_, { request, rowId, sourceGeneration }) {
    assert.equal(app.custom.accept({ ...request, rowId, sourceGeneration, ok: true }), true);
    throw new Error("late rejection");
  } });
  await app.editor.track(pid);
  assert.equal(app.timers.size, 0);
  assert.match(app.states.at(-1).message, /Tracking 010C/);
  app = fixture({ nextId() { throw new Error("unavailable"); } });
  assert.equal(app.custom.pageId, null);
  await app.editor.track(pid);
  assert.equal(app.calls.length, 0);
  assert.match(app.states.at(-1).message, /session storage/);
});

test("only a current and well-formed acknowledgement can bind a measurement stream", async () => {
  const app = fixture();
  await app.editor.track(pid);
  const token = app.token();
  for (const bad of [{ ok: 1 }, { rowId: "other" }, { sessionId: "01" }, { requestId: "old" }, { sourceGeneration: 1 }]) {
    assert.equal(app.custom.accept({ ...token, ok: true, ...bad }), false);
  }
  assert.equal(app.custom.accept({ ...token, ok: true }), true);
  const sample = { ...token, sequence: 1, status: "measurement", value: 0, unit: "RPM" };
  for (const bad of [
    { sequence: 0 }, { sequence: "2" }, { sequence: 0x100000000 }, { unit: "rpm\n" },
    { sequence: 5.2 }, { value: null }, { value: Infinity }, { value: "2" }, { unit: "NO DATA" },
    { status: "timeout" }, { status: "other" }, { rowId: "other" }, { requestId: "old" },
    { sessionId: "01" }, { sourceGeneration: 1 },
  ]) assert.equal(app.custom.reading({ ...sample, ...bad }), null);
  assert.equal(app.custom.reading(sample).text, "0");
  assert.equal(app.custom.reading(sample), null);
  const labels = new Map([
    ["noData", "N/A"], ["timeout", "TIMEOUT"], ["invalidResponse", "INVALID REPLY"],
    ["formulaError", "FORMULA ERROR"], ["rejected", "REJECTED BY ECU"],
    ["replayMissing", "NOT RECORDED"], ["replayEnded", "REPLAY ENDED"], ["readFailed", "READ FAILED"],
  ]);
  let sequence = 1;
  for (const [status, unit] of labels) {
    const result = app.custom.reading({ ...token, sequence: ++sequence, status });
    assert.equal(result.text, "—");
    assert.equal(result.unit, unit);
  }
});

test("100 reconnects cancel pending timers and keep a new session free of automatic custom reads", async () => {
  const app = fixture();
  for (let i = 1; i <= 100; i++) {
    await app.editor.track(pid);
    const previous = app.token();
    assert.equal(app.timers.size, 1);
    app.session.observe({ connected: true, sessionId: String(i + 1) });
    app.custom.sync();
    assert.equal(app.timers.size, 0);
    assert.equal(app.custom.accept({ ...previous, ok: true }), false);
    assert.equal(app.calls.length, i);
  }
  assert.ok(app.states.every(state => !state.removed));
});

test("the 32 row limit preserves edits and removal at capacity", async () => {
  const app = fixture();
  const editors = Array.from({ length: 32 }, () => app.custom.editor(() => {}));
  for (const [i, editor] of editors.entries()) {
    await editor.track({ ...pid, name: "row " + i });
    assert.equal(app.custom.accept({ ...app.token(), ok: true }), true);
  }
  await app.editor.track(pid);
  assert.equal(app.calls.length, 32);
  await editors[1].track({ ...pid, name: "row 1", equation: "B" });
  assert.equal(app.custom.accept({ ...app.token(), ok: false }), true);
  assert.equal(app.custom.reading({ ...app.token(1), sequence: 4, status: "timeout" }).unit, "TIMEOUT");
  await editors[0].remove();
  assert.equal(app.custom.accept({ ...app.token(), ok: true }), true);
  await app.editor.track(pid);
  assert.equal(app.calls.length, 35);
  assert.equal(app.custom.accept({ ...app.token(), ok: true }), true);
  assert.equal(app.timers.size, 0);
});

test("mouse holds expire across sessions and native keyboard activation fires once", () => {
  const source = readFileSync(new URL("../scripts/features.js", import.meta.url), "utf8");
  const start = source.indexOf("export function btnHoldToActivate(");
  const end = source.indexOf("export function addCustomPIDRow(", start);
  assert.ok(start >= 0 && end > start);
  const { session } = fixture();
  const intervals = new Set(), handlers = new Map();
  let active = 0;
  const button = {
    isConnected: true, getAttribute: () => "false",
    addEventListener(name, fn) { handlers.set(name, fn); },
  };
  runInNewContext(source.slice(start + 7, end) + "\nbtnHoldToActivate(button, { style: {} }, fire, { holdTime: 20 })", {
    dtcSession: session, button, fire() { active++; },
    setInterval(fn) { intervals.add(fn); return fn; }, clearInterval: id => intervals.delete(id),
  });
  const tick = () => { for (const fn of intervals) fn(); };
  handlers.get("mousedown")({ button: 0 });
  tick();
  session.observe({ connected: true, sessionId: "2" });
  tick();
  assert.equal(intervals.size, 0);
  assert.equal(active, 0);
  handlers.get("click")({ detail: 0 });
  assert.equal(active, 1);
  handlers.get("mousedown")({ button: 0 });
  tick();
  tick();
  handlers.get("click")({ detail: 1 });
  assert.equal(intervals.size, 0);
  assert.equal(active, 2);
});
