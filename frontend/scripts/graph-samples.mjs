// Graph samples must represent observed measurements, not fabricated zeros.
// Bound time spent in the frontend queue; this is not ECU observation age.
const MAX_PENDING_AGE_MS = 2000;

export function createGraphSampler(now = () => performance.now()) {
  // Keep only the latest reading. Allocate a snapshot only when it is consumed.
  let receivedAt = null;
  let pendingValue;
  let pendingUnit;
  return {
    push(payload) {
      const unit = typeof payload?.unit === "string"
        ? payload.unit.trim().toUpperCase()
        : null;
      const timestamp = now();
      const value = payload?.value;
      if (unit === null || unit === "NO DATA" ||
          !Number.isFinite(value) || !Number.isFinite(timestamp)) {
        receivedAt = null;
        pendingUnit = undefined;
        return;
      }
      pendingValue = value;
      pendingUnit = unit;
      receivedAt = timestamp;
    },
    take() {
      if (receivedAt === null) return null;
      const timestamp = receivedAt;
      const value = pendingValue;
      const unit = pendingUnit;
      pendingUnit = undefined;
      receivedAt = null;
      const age = now() - timestamp;
      return Number.isFinite(age) && age >= 0 && age < MAX_PENDING_AGE_MS
        ? { value, unit }
        : null;
    },
  };
}
