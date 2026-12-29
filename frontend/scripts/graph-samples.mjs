// Graph samples must represent observed measurements, not fabricated zeros.
// Bound time spent in the frontend queue; this is not ECU observation age.
const MAX_PENDING_AGE_MS = 2000;

export function createGraphSampler(now = () => performance.now()) {
  // Keep only the latest reading. Allocate a snapshot only when it is consumed.
  let receivedAt = null;
  let pendingValue;
  let pendingUnit;
  let previousUnit = null;
  let normalizedUnit = null;
  function discard() {
    receivedAt = null;
    pendingUnit = undefined;
  }
  return {
    push(payload) {
      const rawUnit = payload?.unit;
      const value = payload?.value;
      if (typeof rawUnit !== "string" || !Number.isFinite(value)) {
        return discard();
      }
      if (rawUnit !== previousUnit) {
        previousUnit = rawUnit;
        normalizedUnit = rawUnit.trim().toUpperCase();
      }
      if (normalizedUnit === "NO DATA") {
        return discard();
      }
      const timestamp = now();
      if (!Number.isFinite(timestamp)) return discard();
      pendingValue = value;
      pendingUnit = normalizedUnit;
      receivedAt = timestamp;
    },
    take() {
      if (receivedAt === null) return null;
      const timestamp = receivedAt;
      const value = pendingValue;
      const unit = pendingUnit;
      discard();
      const age = now() - timestamp;
      return Number.isFinite(age) && age >= 0 && age < MAX_PENDING_AGE_MS
        ? { value, unit }
        : null;
    },
  };
}
