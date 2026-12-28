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
  const entropy = Array.from(crypto.getRandomValues(new Uint8Array(8)),
    byte => byte.toString(16).padStart(2, "0")).join("");
  storage.setItem(key, next.toString());
  return next.toString(16).padStart(16, "0") + entropy;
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
