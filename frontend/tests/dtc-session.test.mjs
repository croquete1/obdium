import assert from "node:assert/strict";
import { test } from "node:test";
import { createDtcSessionGuard, nextDtcRequestId, requestDtcScan, requestReadiness } from "../scripts/dtc-session.mjs";

function fixture() {
  let next = 0;
  return createDtcSessionGuard(() => (++next).toString(16).padStart(32, "0"));
}

const status = (sessionId, connected = true) => ({ sessionId, connected });

test("only an accepted connection status can change graph simulation mode", () => {
  const session = fixture();
  const demo = id => ({ ...status(id), serialPort: "DEMO MODE" });
  assert.equal(session.isDemoSession(), false);
  assert.equal(session.observe(demo("01")), "ignore");
  assert.equal(session.isDemoSession(), false);
  session.observe(demo("1"));
  assert.equal(session.isDemoSession(), true);
  assert.equal(session.observe(status("1")), "duplicate");
  assert.equal(session.isDemoSession(), true);
  session.observe(status("2"));
  assert.equal(session.isDemoSession(), false);
  assert.equal(session.observe(demo("1")), "ignore");
  assert.equal(session.isDemoSession(), false);
  session.observe(demo("3"));
  assert.equal(session.isDemoSession(), true);
  session.observe(status("3", false));
  assert.equal(session.isDemoSession(), false);
});

test("overlapping readiness and trouble code requests keep independent replies across a reconnect", async () => {
  let sequence = 0;
  const next = () => (++sequence).toString(16).padStart(32, "0");
  const session = createDtcSessionGuard(next, next);
  const sent = new Map();
  const emit = (event, request) => sent.set(event, request);
  assert.equal(await requestReadiness(emit, session.readiness), false);
  assert.equal(sent.size, 0);
  session.observe(status("3"));
  await requestReadiness(emit, session.readiness);
  await requestDtcScan(emit, session);
  const readiness = sent.get("get-readiness-tests");
  const dtc = sent.get("get-dtcs");
  assert.equal(session.accept(readiness), false);
  assert.equal(session.readiness.accept(dtc), false);
  assert.equal(session.accept(dtc), true);
  assert.equal(session.readiness.accept(readiness), true);
  const stale = session.readiness.begin();
  session.observe(status("3", false));
  session.observe(status("4"));
  assert.equal(session.readiness.accept({ ...stale, sessionId: "4" }), false);
  await assert.rejects(requestReadiness(() => { throw new Error("unavailable"); },
    session.readiness), /unavailable/);
  assert.equal(session.readiness.accept(session.readiness.begin()), true);
});

test("same port reconnect rejects queued old results and late connection events", () => {
  const guard = fixture();
  assert.equal(guard.observe(status("1")), "connected");
  const old = guard.begin();
  assert.equal(guard.observe(status("2")), "connected");
  const current = guard.begin();
  assert.equal(guard.observe(status("1", false)), "ignore");
  assert.equal(guard.observe(status("1")), "ignore");
  assert.equal(guard.observe(status(null, false)), "ignore");
  assert.equal(guard.accept(old), false);
  assert.equal(guard.accept(current), true);
  assert.equal(guard.accept(current), false);
});

test("a retired session cannot be revived by delayed status or scan", () => {
  const guard = fixture();
  guard.observe(status("5"));
  const old = guard.begin();
  assert.equal(guard.observe(status("5", false)), "disconnected");
  assert.equal(guard.observe(status("5")), "ignore");
  assert.equal(guard.accept(old), false);
  assert.equal(guard.begin(), null);
  assert.equal(guard.observe(status("6")), "connected");
  assert.equal(guard.accept(guard.begin()), true);
});

test("same-session results must match the latest explicit request exactly once", () => {
  const guard = fixture();
  guard.observe(status("8"));
  const earlier = guard.begin();
  const later = guard.begin();
  assert.equal(guard.observe(status("8")), "duplicate");
  assert.equal(guard.accept(earlier), false);
  assert.equal(guard.accept({ sessionId: "8" }), false);
  assert.equal(guard.accept({ ...later, sessionId: "08" }), false);
  assert.equal(guard.accept(later), true);
  assert.equal(guard.accept(later), false);
});

test("invalid and out-of-range session identifiers never activate a request", () => {
  const guard = fixture();
  for (const id of [null, 1, "0", "01", "-1", "1.0", "18446744073709551616", "a"]) {
    assert.equal(guard.observe(status(id)), "ignore");
    assert.equal(guard.begin(), null);
  }
  assert.equal(guard.observe(status("18446744073709551615")), "connected");
  assert.equal(guard.accept(guard.begin()), true);
});

test("a failed old dispatch cannot cancel the latest request", async () => {
  const guard = fixture();
  guard.observe(status("1"));
  let rejectOld;
  const older = requestDtcScan(() => new Promise((_, reject) => { rejectOld = reject; }), guard);
  let latest;
  assert.equal(await requestDtcScan(async (event, request) => {
    assert.equal(event, "get-dtcs");
    latest = request;
  }, guard), true);
  rejectOld(new Error("old dispatch"));
  assert.equal(await older, false);
  assert.equal(guard.accept(latest), true);
  await assert.rejects(requestDtcScan(async () => { throw new Error("current dispatch"); }, guard), /current dispatch/);
});

test("no request is dispatched before session identity is known", async () => {
  const guard = fixture();
  assert.equal(await requestDtcScan(() => assert.fail("unexpected read"), guard), false);
});

test("request IDs preserve issue order across reloads despite decreasing entropy", () => {
  let saved = null;
  const storage = {
    getItem: () => saved,
    setItem: (_, value) => { saved = value; },
  };
  const high = { getRandomValues: bytes => bytes.fill(255) };
  const low = { getRandomValues: bytes => bytes.fill(0) };
  const first = nextDtcRequestId(storage, high);
  const second = nextDtcRequestId(storage, low);
  assert.equal(first, "0000000000000001ffffffffffffffff");
  assert.equal(second, "00000000000000020000000000000000");
  assert.ok(BigInt("0x" + second) > BigInt("0x" + first));
  assert.equal(saved, "2");
});

test("corrupt, exhausted or unavailable sequence storage cannot issue a request", async () => {
  const entropy = { getRandomValues: bytes => bytes.fill(1) };
  for (const saved of ["0", "01", "-1", "18446744073709551615", "18446744073709551616"]) {
    assert.throws(() => nextDtcRequestId({
      getItem: () => saved,
      setItem: () => assert.fail("invalid counter must not be overwritten"),
    }, entropy), /invalid or exhausted/);
  }
  const guard = createDtcSessionGuard(() => nextDtcRequestId({
    getItem: () => null,
    setItem: () => { throw new Error("storage unavailable"); },
  }, entropy));
  guard.observe(status("1"));
  await assert.rejects(requestDtcScan(() => assert.fail("unexpected read"), guard), /storage unavailable/);
});

test("failure to allocate a replacement ID retires the previous pending reply", () => {
  let next = "1".repeat(32);
  const guard = createDtcSessionGuard(() => next);
  guard.observe(status("3"));
  const pending = guard.begin();
  next = null;
  assert.equal(guard.begin(), null);
  assert.equal(guard.accept(pending), false);
  assert.equal(guard.isActive(pending), false);
});

test("old successful dispatch does not report a newer request as its own", async () => {
  const guard = fixture();
  guard.observe(status("1"));
  let finishOld;
  const earlier = requestDtcScan(() => new Promise(resolve => { finishOld = resolve; }), guard);
  let latest;
  assert.equal(await requestDtcScan(async (_, request) => { latest = request; }, guard), true);
  finishOld();
  assert.equal(await earlier, false);
  assert.equal(guard.accept(latest), true);
});
