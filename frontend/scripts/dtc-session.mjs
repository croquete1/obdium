// Correlation only: these identifiers are not authorization for vehicle I/O.
const MAX_SESSION_ID = (1n << 64n) - 1n;

function parseSessionId(value) {
  if (typeof value !== "string" || !/^[1-9][0-9]{0,19}$/.test(value)) return null;
  const id = BigInt(value);
  return id <= MAX_SESSION_ID ? id : null;
}

function newRequestId() {
  return Array.from(globalThis.crypto.getRandomValues(new Uint8Array(16)),
    byte => byte.toString(16).padStart(2, "0")).join("");
}

export function createDtcSessionGuard(makeRequestId = newRequestId) {
  let highest = 0n;
  let active = null;
  let pending = null;
  const matches = payload => pending !== null && active !== null &&
    parseSessionId(payload?.sessionId) === active && payload?.requestId === pending;

  return {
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
        pending = null;
        return "connected";
      }
      if (id === highest && active === null) return "ignore";
      highest = id;
      active = null;
      pending = null;
      return "disconnected";
    },
    begin() {
      if (active === null) return null;
      const requestId = makeRequestId();
      if (typeof requestId !== "string" || !/^[a-f0-9]{32}$/.test(requestId)) return null;
      pending = requestId;
      return { sessionId: active.toString(), requestId };
    },
    accept(payload) {
      if (!matches(payload)) return false;
      pending = null;
      return true;
    },
    cancel(request) {
      if (!matches(request)) return false;
      pending = null;
      return true;
    },
    isActive(request) {
      return active !== null && parseSessionId(request?.sessionId) === active;
    },
  };
}

export const dtcSession = createDtcSessionGuard();

export async function requestDtcScan(emit, guard = dtcSession) {
  const request = guard.begin();
  if (request === null) return false;
  try {
    await emit("get-dtcs", request);
    return guard.isActive(request);
  } catch (error) {
    // Do not let an old dispatch failure cancel or report a newer request.
    if (guard.cancel(request)) throw error;
    return false;
  }
}
