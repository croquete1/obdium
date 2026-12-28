import assert from "node:assert/strict";
import { test } from "node:test";
import { manualPageId } from "../scripts/request-sequence.mjs";
import { createStartup } from "../scripts/startup.mjs";

const pageId = "1".repeat(32);
const ok = { pageId, pageGeneration: 1, occupied: false };

function fixture(options = {}) {
  const handlers = new Map();
  const timers = new Map();
  const sent = [];
  const ready = [];
  let failed = 0;
  let clock = 0;
  let sequence = 0;
  const startup = createStartup({
    pageId: Object.hasOwn(options, "pageId") ? options.pageId : pageId,
    subscribe(name, callback) {
      if (handlers.has(name)) throw new Error("duplicate listener");
      handlers.set(name, callback);
      const release = () => handlers.delete(name);
      return options.subscribe ? options.subscribe(name, release) : release;
    },
    async requestPorts() {
      sent.push(["get-serial-ports", undefined]);
      await options.emit?.("get-serial-ports");
      return ["SIMULATED"];
    },
    emit(name, value) {
      sent.push([name, value]);
      return options.emit?.(name, value);
    },
    onReady: state => ready.push(state),
    onFailure: () => { failed++; },
    now: () => clock,
    schedule(fn, delay) {
      const id = ++sequence;
      timers.set(id, { fn, at: clock + delay });
      return id;
    },
    cancel: id => timers.delete(id),
  });

  function advance(until) {
    for (;;) {
      const [id, timer] = Array.from(timers).sort((a, b) => a[1].at - b[1].at)[0] ?? [];
      if (!timer || timer.at > until) break;
      clock = timer.at;
      timers.delete(id);
      timer.fn();
    }
    clock = until;
  }

  return {
    ...startup, sent, ready, timers, handlers, advance,
    failed: () => failed,
    delayTimers: until => { clock = until; },
    ack: value => handlers.get("frontend-ready")?.({ payload: value }),
  };
}

test("all subscriptions precede the page announcement, then two initial requests run once", async () => {
  let complete;
  const f = fixture({
    subscribe: (name, off) => name === "connection-status"
      ? new Promise(resolve => { complete = () => resolve(off); }) : off,
  });
  f.listen("connection-status", () => {});
  f.listen("update-serial-ports", () => {});
  const started = f.start();
  f.advance(600);
  await f.ack(ok);
  assert.deepEqual(f.sent, []);
  complete();
  await started;
  await f.start();
  assert.deepEqual(f.sent, [["frontend-loaded", pageId]]);
  for (const bad of [null, {}, { ...ok, pageId: "2".repeat(32) }, { ...ok, occupied: 0 },
    { pageId, occupied: false }, ...[0, 0x100000000, 1.5, "1"].map(pageGeneration => ({ ...ok, pageGeneration }))]) {
    await f.ack(bad);
    assert.deepEqual(f.ready, []);
    assert.equal(f.sent.length, 1);
  }
  await Promise.all([f.ack({ ...ok, occupied: true }), f.ack(ok)]);
  assert.deepEqual(f.ready, [{ ...ok, occupied: true, ports: ["SIMULATED"] }]);
  assert.deepEqual(f.sent, [
    ["frontend-loaded", pageId], ["get-serial-ports", undefined], ["get-connection-status", undefined],
  ]);
  assert.equal(f.timers.size, 0);
  f.advance(50000);
  assert.equal(f.failed(), 0);
  f.dispose();
  assert.equal(f.handlers.size, 0);
});

test("only page announcements may repeat and the whole handshake expires in five seconds", async () => {
  for (const emit of [() => {}, () => { throw new Error(); }, () => new Promise(() => {})]) {
    const f = fixture({ emit });
    await f.start();
    f.advance(4999);
    assert.deepEqual(f.sent, Array(4).fill(["frontend-loaded", pageId]));
    assert.equal(f.failed(), 0);
    f.advance(5000);
    await f.ack(ok);
    f.advance(20000);
    assert.equal(f.failed(), 1);
    assert.equal(f.sent.length, 4);
    assert.deepEqual(f.ready, []);
    assert.equal(f.timers.size, 0);
  }
});

test("a late timer never turns an overdue acknowledgement into a new connection", async () => {
  const f = fixture();
  await f.start();
  f.delayTimers(5000);
  await f.ack(ok);
  assert.equal(f.failed(), 1);
  assert.deepEqual(f.sent, [["frontend-loaded", pageId]]);
  assert.equal(f.timers.size, 0);
});

test("missing subscriptions or failed startup IPC cannot enable automatic connection", async () => {
  for (const subscribe of [() => { throw new Error(); }, () => Promise.reject(new Error()), () => null]) {
    const f = fixture({ subscribe });
    await f.start();
    assert.deepEqual(f.sent, []);
    assert.equal(f.failed(), 1);
    assert.equal(f.timers.size, 0);
  }
  for (const name of ["get-serial-ports", "get-connection-status"]) {
    const f = fixture({ emit(event) { if (event === name) return Promise.reject(new Error()); } });
    await f.start();
    await f.ack(ok);
    await f.ack(ok);
    assert.equal(f.failed(), 1);
    assert.equal(f.timers.size, 0);
    assert.deepEqual(f.ready, []);
    assert.equal(f.sent.length, 3);
  }
});

test("registration and initial dispatch share a deadline, including an unresolved promise", async () => {
  for (const phase of ["registration", "dispatch"]) {
    let finish;
    const f = fixture({
      subscribe(name, off) {
        return phase === "registration" ? new Promise(resolve => { finish = () => resolve(off); }) : off;
      },
      emit(name) {
        if (phase === "dispatch" && name === "get-connection-status") {
          return new Promise(resolve => { finish = resolve; });
        }
      },
    });
    let pending = f.start();
    if (phase === "dispatch") {
      await pending;
      f.advance(400);
      pending = f.ack(ok);
    }
    f.advance(5000);
    assert.equal(f.failed(), 1);
    const count = f.sent.length;
    finish();
    await pending;
    assert.equal(f.sent.length, count);
    assert.deepEqual(f.ready, []);
    assert.equal(f.timers.size, 0);
    f.dispose();
    assert.equal(f.handlers.size, 0);
  }
});

test("reloading during registration retires late callbacks without announcing the old page", async () => {
  let complete;
  const f = fixture({
    subscribe: (name, release) => name === "connection-status"
      ? new Promise(resolve => { complete = () => resolve(release); }) : release,
  });
  let calls = 0;
  f.listen("connection-status", () => { calls++; });
  const queued = f.handlers.get("connection-status");
  const started = f.start();
  f.dispose();
  queued({});
  complete();
  await started;
  assert.equal(calls, 0);
  assert.equal(f.handlers.size, 0);
  assert.equal(f.timers.size, 0);
  assert.equal(f.failed(), 0);
  assert.deepEqual(f.sent, []);
});

test("one hundred pages handle delayed bridge registration without duplicating requests", async () => {
  for (let i = 0; i < 100; ++i) {
    const id = i === 0 ? "manual-" + pageId : i.toString(16).padStart(32, "0");
    const f = fixture({ pageId: id });
    f.listen("connection-status", () => {});
    await f.start();
    f.advance(400);
    await f.ack({ pageId: id, pageGeneration: i + 1, occupied: i % 2 === 0 });
    f.advance(10000);
    assert.equal(f.sent.filter(([name]) => name === "frontend-loaded").length, 3);
    for (const event of ["get-connection-status", "get-serial-ports"]) {
      assert.equal(f.sent.filter(([name]) => name === event).length, 1);
    }
    assert.deepEqual(f.ready, [{ pageId: id, pageGeneration: i + 1, occupied: i % 2 === 0, ports: ["SIMULATED"] }]);
    assert.equal(f.failed(), 0);
    assert.equal(f.timers.size, 0);
    f.dispose();
    assert.equal(f.handlers.size, 0);
  }
});

test("a manual page can retry an announcement without reactivating a retired page or automatic connection", async () => {
  const crypto = { getRandomValues: bytes => bytes.fill(1) };
  assert.match(manualPageId(undefined, crypto), /^manual-[0-9a-f]{32}$/);
  const id = manualPageId(1700000000000, crypto);
  const old = manualPageId(1699999999999, crypto);
  assert.match(id, /^manual-[0-9a-f]{32}$/);
  assert.ok(old < id);
  const f = fixture({ pageId: id });
  await f.start();
  f.advance(400);
  assert.deepEqual(f.sent, Array(3).fill(["frontend-loaded", id]));
  for (const other of [null, old, id.slice(7)]) {
    await f.ack({ ...ok, pageId: other });
    assert.equal(f.ready.length, 0);
  }
  await f.ack({ ...ok, pageId: id });
  assert.equal(f.ready.length, 1);
  assert.equal(f.ready[0].pageId, id);
  f.dispose();
});

test("an absent manual scope cannot accept an unscoped acknowledgement", async () => {
  for (const origin of [0, -1, NaN, Infinity, Number.MAX_SAFE_INTEGER]) {
    assert.equal(manualPageId(origin), null);
  }
  assert.equal(manualPageId(1700000000000, { getRandomValues() { throw new Error("unavailable"); } }), null);
  const f = fixture({ pageId: null });
  await f.start();
  await f.ack({ ...ok, pageId: null });
  assert.equal(f.failed(), 1);
  assert.deepEqual(f.sent, []);
  assert.equal(f.timers.size, 0);
  f.dispose();
});

test("less privileged manual pages stay ordered when a browser reuses its time origin", t => {
  const ticks = [1, 21];
  t.mock.method(globalThis.performance, "now", () => ticks.shift());
  const first = manualPageId(undefined, { getRandomValues: bytes => bytes.fill(255) });
  const second = manualPageId(undefined, { getRandomValues: bytes => bytes.fill(0) });
  assert.match(first, /^manual-[0-9a-f]{32}$/);
  assert.ok(first < second);
});
