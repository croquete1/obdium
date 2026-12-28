import assert from "node:assert/strict";
import { createDiagnosticRead } from "../scripts/diagnostic-read.mjs";
import { requestDtcScan } from "../scripts/dtc-session.mjs";

export const testPageId = "1".repeat(32);

export function readClock() {
  let clock = 0;
  let index = 0;
  const timers = new Map();
  return {
    timers,
    create(options) {
      return createDiagnosticRead({
        ...options,
        now: () => clock,
        schedule(fn, delay) {
          const id = ++index;
          timers.set(id, { fn, at: clock + delay });
          return id;
        },
        unschedule: id => timers.delete(id),
      });
    },
    delay(until) { clock = until; },
    advance(until) {
      clock = until;
      for (const [id, timer] of [...timers]) {
        if (timer.at > until) continue;
        timers.delete(id);
        timer.fn();
      }
    },
  };
}

export function asDtcReply({ request, pageId, sourceGeneration }, result = {}) {
  return { ...request, pageId, sourceGeneration, status: "scan", ...result };
}

// Drive the real request and response guards even in rendering-only fixtures.
export function scanDriver(session) {
  let sent;
  const dtcReader = readClock().create({
    session, channel: session, pageId: testPageId, dispatch: requestDtcScan,
    cancelEvent: "cancel-dtc-scan", timeoutMs: 22_000,
    emit(name, ticket) {
      assert.equal(name, "get-dtcs");
      sent = ticket;
    },
    onState() {},
  });
  return {
    dtcReader,
    reply(scan) {
      sent = null;
      void dtcReader.start();
      assert.ok(sent);
      return asDtcReply(sent, scan);
    },
  };
}

// Synthetic observations with explicit Rust contract values. No VIN or
// actual catalogue text is needed to exercise the presentation boundary.
export function reportCode(overrides = {}) {
  return {
    category: "P", name: "P0123", location: "Powertrain", description: "fixture",
    reference: { kind: "english", revisionSha256: "a".repeat(64) },
    status: "confirmed", ecu: "7E8", codeBytes: [1, 35], ...overrides,
  };
}

export function reportServices() {
  return ["confirmed", "pending", "permanent"].map((service, index) => ({
    service, outcome: "read", ecus: 1, detail: "", completedAtUnixMs: 1700000000000 + index,
  }));
}
