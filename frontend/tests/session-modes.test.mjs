import assert from "node:assert/strict";
import { test } from "node:test";
import { createDtcSessionGuard } from "../scripts/dtc-session.mjs";
import { createSessionModes } from "../scripts/session-modes.mjs";

function fixture(deliver = () => {}, makeId) {
  let sequence = 0;
  const next = () => (++sequence).toString(16).padStart(32, "0");
  const session = createDtcSessionGuard(next, next, makeId ?? next);
  const timers = new Map();
  const events = [];
  const transitions = [];
  const elements = new Map();
  const get = id => {
    if (!elements.has(id)) elements.set(id, { style: {} });
    return elements.get(id);
  };
  const document = { getElementById: get, body: {}, activeElement: null };
  const controller = createSessionModes({
    session, document,
    emit(name, payload) {
      events.push({ name, payload });
      return deliver(payload);
    },
    schedule(callback, ms) {
      assert.equal(ms, 10000);
      timers.set(callback, callback);
      return callback;
    },
    unschedule(id) { timers.delete(id); },
    onSuspend() { transitions.push("suspend"); },
    onResume() { transitions.push("resume"); },
  });
  const observe = (id, connected = true, overrides = {}) => {
    const status = { connected, sessionId: String(id), serialPort: "FAKE", requestMode: "live", ...overrides };
    const transition = session.observe(status);
    if (transition === "connected" || transition === "disconnected") controller.observe(status);
  };
  const latest = () => events.at(-1).payload;
  const reply = (mode, sourceGeneration = 0, ok = true, request = latest().request) =>
    controller.accept({ ...request, mode, sourceGeneration, ok });
  const expire = () => {
    assert.equal(timers.size, 1);
    timers.values().next().value();
    assert.ok(timers.size <= 1);
  };
  observe(1);
  return {
    ...controller, session, document, get, timers, reply, latest, events, observe, transitions, expire,
    record: get("record-responses"), replay: get("replay-responses"),
    banner: get("demo-status"), status: get("recording-status"),
  };
}

test("only the current confirmed mode is checked, including after reload and refused changes", async () => {
  const app = fixture();
  app.observe(2, true, { requestMode: "record" });
  assert.equal(app.record.checked, true);
  await app.change("replay");
  assert.equal(app.events.length, 1);
  assert.equal(app.record.checked, true);
  assert.equal(app.replay.checked, false);
  assert.equal(app.record.disabled, true);
  await app.change("live");
  assert.equal(app.events.length, 1);
  for (const invalid of [
    { mode: "bogus" }, { ok: "true" }, { requestId: "stale" }, { sessionId: "1" },
    { sourceGeneration: "0" }, { sourceGeneration: -1 }, { sourceGeneration: 2 ** 32 },
  ]) {
    assert.equal(app.accept({ ...app.latest().request, mode: "replay", ok: true, sourceGeneration: 1, ...invalid }), false);
  }
  assert.equal(app.reply("record", 0, false), true);
  assert.match(app.status.textContent, /failed/i);
  assert.equal(app.reply("replay", 1), false);
  assert.equal(app.record.checked, true);
  assert.equal(app.replay.checked, false);
  assert.equal(app.record.disabled, false);
  assert.deepEqual(app.transitions, ["suspend", "resume"]);
  assert.equal(app.timers.size, 0);
});

test("replay transitions revoke pending scans, old samples and arbitrary delayed source changes", async () => {
  const app = fixture();
  const scan = app.session.begin();
  const readiness = app.session.readiness.begin();
  const current = sourceGeneration => app.session.acceptsMeasurement({ sessionId: "1", sourceGeneration });
  assert.ok(current(0));
  await app.change("replay");
  assert.equal(app.session.begin(), null);
  assert.equal(app.session.readiness.begin(), null);
  assert.equal(current(0), false);
  assert.ok(app.reply("replay", 1));
  assert.match(app.banner.textContent, /REPLAY ACTIVE/);
  assert.equal(app.session.accept(scan), false);
  assert.equal(app.session.readiness.accept(readiness), false);
  assert.equal(current(0), false);
  assert.ok(current(1));
  await app.change("live");
  assert.equal(app.reply("live", 0), false);
  assert.equal(current(1), false);
  assert.ok(app.reply("live", 2));
  assert.equal(current(0), false);
  assert.equal(current(1), false);
  assert.ok(current(2));
  assert.equal(app.banner.style.display, "none");
  assert.deepEqual(app.transitions, ["suspend", "resume", "suspend", "resume"]);
  assert.ok(app.session.accept(app.session.begin()));
  assert.ok(app.session.readiness.accept(app.session.readiness.begin()));
});

test("uncertain delivery allows one bounded status read and never repeats a mode change", async () => {
  const app = fixture();
  await app.change("record");
  const previous = app.latest();
  app.expire();
  assert.equal(app.events.length, 2);
  assert.deepEqual(Object.keys(app.latest()), ["request"]);
  assert.notEqual(app.latest().request.requestId, previous.request.requestId);
  assert.equal(app.reply("record", 0, true, previous.request), false);
  app.expire();
  assert.equal(app.events.length, 2);
  assert.equal(app.timers.size, 0);
  assert.equal(app.record.disabled, true);
  assert.equal(app.get("refresh-mode").hidden, false);
  assert.match(app.banner.textContent, /UNCONFIRMED/);
  await app.refresh();
  assert.ok(app.reply("record"));
  assert.equal(app.record.checked, true);
  assert.equal(app.get("refresh-mode").hidden, true);
  assert.equal(app.events.filter(event => event.payload.mode).length, 1);
  assert.equal(app.timers.size, 0);
});

test("a late IPC rejection cannot erase an acknowledgement or start an unsolicited refresh", async () => {
  const delivery = Promise.withResolvers();
  const app = fixture(() => delivery.promise);
  const pending = app.change("record");
  assert.ok(app.reply("record"));
  delivery.reject(new Error("delivery uncertain"));
  await pending;
  assert.equal(app.record.checked, true);
  assert.equal(app.events.length, 1);
  assert.equal(app.timers.size, 0);
});

test("recording interruption rechecks the current owner even before its acknowledgement", async () => {
  const app = fixture();
  await app.change("record");
  const initial = app.latest();
  app.interrupted("2");
  assert.equal(app.events.length, 1);
  app.interrupted("1");
  assert.equal(app.events.length, 2);
  assert.deepEqual(Object.keys(app.latest()), ["request"]);
  assert.equal(app.reply("record", 0, true, initial.request), false);
  assert.ok(app.reply("live"));
  assert.equal(app.record.checked, false);
  assert.match(app.status.textContent, /recording stopped/i);
  assert.equal(app.timers.size, 0);
});

test("the selected path survives cancellation but never follows a different session", async () => {
  const app = fixture();
  await app.selectFile(() => "/tmp/fixture.json");
  await app.selectFile(() => null);
  await app.selectFile(() => { throw new Error("private file error"); });
  assert.equal(app.get("log-file-path").textContent, "/tmp/fixture.json");
  assert.doesNotMatch(app.status.textContent, /private file/);
  await app.change("record");
  assert.equal(app.latest().path, "/tmp/fixture.json");
  assert.ok(app.reply("record"));
  let reopened = false;
  await app.selectFile(() => { reopened = true; });
  assert.equal(reopened, false);
  await app.change("live");
  assert.equal(Object.hasOwn(app.latest(), "path"), false);
  assert.ok(app.reply("live"));
  const file = Promise.withResolvers();
  const pending = app.selectFile(() => file.promise);
  app.observe(2);
  file.resolve("/tmp/stale.json");
  await pending;
  assert.equal(app.get("log-file-path").textContent, "");
  await app.change("replay");
  assert.equal(Object.hasOwn(app.latest(), "path"), false);
  assert.ok(app.reply("replay", 1));
});

test("demo, disconnected and unavailable storage produce no mode writes", async () => {
  const app = fixture(undefined, () => { throw new Error("private storage"); });
  await app.change("replay");
  assert.match(app.status.textContent, /could not start/i);
  assert.doesNotMatch(app.status.textContent, /private storage/);
  app.observe(2, true, { serialPort: "DEMO MODE", requestMode: "replay" });
  assert.match(app.banner.textContent, /DEMO/);
  assert.equal(app.record.disabled, true);
  assert.equal(app.replay.disabled, true);
  assert.equal(app.replay.checked, false);
  await app.change("live");
  app.observe(2, false);
  assert.equal(app.banner.style.display, "none");
  await app.change("record");
  assert.equal(app.events.length, 0);
  assert.equal(app.timers.size, 0);
});

test("100 connection cycles cancel timers, confirmations and path choices on each owner change", async () => {
  const app = fixture();
  for (let id = 1; id <= 100; id++) {
    await app.selectFile(() => "/tmp/fixture.json");
    await app.change("record");
    const previous = app.latest();
    const timeout = app.timers.values().next().value;
    assert.equal(previous.request.sessionId, String(id));
    app.observe(id, false);
    assert.equal(app.timers.size, 0);
    app.observe(id + 1);
    timeout();
    assert.equal(app.reply("record", 0, true, previous.request), false);
    assert.equal(app.record.checked, false);
    assert.equal(app.replay.checked, false);
    assert.equal(app.get("log-file-path").textContent, "");
  }
  assert.equal(app.events.length, 100);
  assert.ok(app.events.every(event => event.name === "settings-changed"));
});

test("mode confirmation restores keyboard focus only when pending work displaced it", async () => {
  const app = fixture();
  let restored = 0;
  app.record.focus = () => { restored++; };
  app.document.activeElement = app.record;
  await app.change("record");
  app.document.activeElement = app.document.body;
  assert.ok(app.reply("record"));
  assert.equal(restored, 1);
  app.document.activeElement = app.record;
  await app.change("live");
  app.document.activeElement = app.get("some-other-control");
  assert.ok(app.reply("live"));
  assert.equal(restored, 1);
});
