// Correlation only. The sequence survives reloads of the main WebView and
// fails closed on storage errors. No request ID authorizes vehicle access.
const MAX_ID = (1n << 64n) - 1n;

export function parsePositiveU64(value) {
  if (typeof value !== "string" || !/^[1-9][0-9]{0,19}$/.test(value)) return null;
  const id = BigInt(value);
  return id <= MAX_ID ? id : null;
}

function nextRequestId(key, storage, crypto) {
  const saved = storage.getItem(key);
  const previous = saved === null ? 0n : parsePositiveU64(saved);
  if (previous === null || previous === MAX_ID) {
    throw new Error("Request sequence is invalid or exhausted");
  }
  const next = previous + 1n;
  const id = requestId(next, crypto);
  storage.setItem(key, next.toString());
  return id;
}

function requestId(sequence, crypto) {
  const entropy = Array.from(crypto.getRandomValues(new Uint8Array(8)),
    byte => byte.toString(16).padStart(2, "0")).join("");
  return sequence.toString(16).padStart(16, "0") + entropy;
}

// This prefix only orders documents. A browser may reuse a time origin
// across reloads or expose it late. Never use wall time for deadlines.
function documentTime() {
  const origin = globalThis.performance?.timeOrigin;
  const elapsed = globalThis.performance?.now?.();
  return Number.isFinite(origin) && origin > 0 && Number.isFinite(elapsed) && elapsed >= 0
    ? origin + elapsed : Date.now();
}

// No session storage. Correlate retries within this document and order
// reloads without granting automatic connection.
export function manualPageId(origin = documentTime(), crypto = globalThis.crypto) {
  if (!Number.isFinite(origin)) return null;
  const micros = Math.trunc(origin * 1000);
  if (!Number.isSafeInteger(micros) || micros <= 0) return null;
  try {
    return "manual-" + requestId(micros, crypto);
  } catch {
    return null;
  }
}

export function nextDtcRequestId(storage, crypto) {
  return nextRequestId("obdium.dtc-request-sequence", storage, crypto);
}

export function nextVinRequestId(storage = globalThis.sessionStorage, crypto = globalThis.crypto) {
  return nextRequestId("obdium.vin-request-sequence", storage, crypto);
}

export function nextReadinessRequestId() {
  return nextRequestId("obdium.readiness-request-sequence", globalThis.sessionStorage, globalThis.crypto);
}

export function nextModeRequestId() {
  return nextRequestId("obdium.mode-request-sequence", globalThis.sessionStorage, globalThis.crypto);
}

export function nextUnitRequestId() {
  return nextRequestId("obdium.unit-request-sequence", globalThis.sessionStorage, globalThis.crypto);
}

export function nextCustomPidRequestId() {
  return nextRequestId("obdium.custom-pid-request-sequence", globalThis.sessionStorage, globalThis.crypto);
}

export function nextTerminalRequestId() {
  return nextRequestId("obdium.terminal-request-sequence", globalThis.sessionStorage, globalThis.crypto);
}
