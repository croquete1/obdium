import assert from "node:assert/strict";
import { test } from "node:test";
import { createDtcSessionGuard, requestDtcScan } from "../scripts/dtc-session.mjs";

function fixture() {
  let next = 0;
  return createDtcSessionGuard(() => (++next).toString(16).padStart(32, "0"));
}

const status = (sessionId, connected = true) => ({ sessionId, connected });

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
