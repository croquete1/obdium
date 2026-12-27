import {
  nextDtcRequestId, nextModeRequestId, nextReadinessRequestId, nextUnitRequestId,
  parsePositiveU64 as parseSessionId,
} from "./request-sequence.mjs";
export { nextDtcRequestId };

function newRequestId() {
  return nextDtcRequestId(globalThis.sessionStorage, globalThis.crypto);
}

export function createDtcSessionGuard(
  makeRequestId = newRequestId, makeReadinessId = nextReadinessRequestId,
  makeModeId = nextModeRequestId, makeUnitId = nextUnitRequestId,
) {
  let highest = 0n;
  let active = null;
  let demo = false;
  let source = 0;
  let changingSource = false;
  const activeSessionId = () => active === null ? null : active.toString();

  const readingSession = () => changingSource ? null : activeSessionId();
  const dtc = requestChannel(readingSession, makeRequestId);
  const readiness = requestChannel(readingSession, makeReadinessId);
  return {
    activeSessionId,
    acceptsMeasurement: payload => readingSession() !== null &&
      payload?.sessionId === readingSession() && payload.sourceGeneration === source,
    sourceGeneration: () => source,
    suspendReadings() {
      dtc.reset();
      readiness.reset();
      changingSource = true;
    },
    resumeReadings(generation) {
      source = generation;
      changingSource = false;
    },
    isDemoSession: () => active !== null && demo,
    ...dtc,
    readiness,
    modes: requestChannel(activeSessionId, makeModeId),
    units: requestChannel(activeSessionId, makeUnitId),
    observe(status) {
      if (typeof status?.connected !== "boolean") return "ignore";
      const id = parseSessionId(status.sessionId);
      if (id === null) {
        // A failed connection attempt has no session. It cannot retire an active one.
        return !status.connected && status.sessionId == null && active === null
          ? "disconnected" : "ignore";
      }
      if (id < highest) return "ignore";
      if (status.connected) {
        if (id === highest) return active === id ? "duplicate" : "ignore";
        highest = id;
        active = id;
        source = status.sourceGeneration ?? 0;
        changingSource = false;
        demo = status.serialPort === "DEMO MODE";
        return "connected";
      }
      if (id === highest && active === null) return "ignore";
      highest = id;
      active = null;
      demo = false;
      return "disconnected";
    },
  };
}

// Each operation has its own pending reply. A retired session can never
// become active again, including reconnects to the same adapter.
function requestChannel(activeSessionId, makeRequestId) {
  let latest = null;
  let pending = false;
  const isActive = payload => latest !== null && latest.sessionId === activeSessionId() &&
    payload?.sessionId === latest.sessionId && payload?.requestId === latest.requestId;
  return {
    isActive,
    reset() {
      pending = false;
      latest = null;
    },
    begin() {
      // Revoke the last result even when entropy or storage is unavailable.
      pending = false;
      latest = null;
      const sessionId = activeSessionId();
      if (sessionId === null) return null;
      const requestId = makeRequestId();
      if (typeof requestId !== "string" || !/^[a-f0-9]{32}$/.test(requestId)) return null;
      if (requestId === "00000000000000000000000000000000") return null;
      pending = true;
      latest = Object.freeze({ sessionId, requestId });
      return latest;
    },
    accept(payload) {
      if (!pending || !isActive(payload)) return false;
      pending = false;
      return true;
    },
    cancel(request) {
      if (!pending || !isActive(request)) return false;
      pending = false;
      latest = null;
      return true;
    },
  };
}

export const dtcSession = createDtcSessionGuard();

export function requestDtcScan(emit, guard = dtcSession) {
  return requestScan(emit, "get-dtcs", guard);
}

export function requestReadiness(emit, guard = dtcSession.readiness) {
  return requestScan(emit, "get-readiness-tests", guard);
}

async function requestScan(emit, event, guard) {
  const request = guard.begin();
  if (request === null) return false;
  try {
    await emit(event, request);
  } catch (error) {
    // A reply can arrive before IPC settles. Only fail a still-pending request.
    if (guard.cancel(request)) throw error;
  }
  return guard.isActive(request);
}
