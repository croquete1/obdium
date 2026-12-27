// Preserve diagnostic meaning independently of translated or styled display labels.
// Legacy backend "Unknown" rows represent no data, not unsupported monitors.
let snapshot = [];

export function normalizeReadinessTest(test) {
  const name = typeof test?.name === "string" && test.name.trim()
    ? test.name.trim() : "Unknown";
  if (name.toLowerCase() === "unknown" || name.toLowerCase() === "reserved"
      || typeof test?.available !== "boolean") {
    return { name, available: null, complete: null, status: "unknown" };
  }
  if (!test.available) {
    return { name, available: false, complete: null, status: "unsupported" };
  }
  if (typeof test.complete !== "boolean") {
    return { name, available: true, complete: null, status: "unknown" };
  }
  return {
    name, available: true, complete: test.complete,
    status: test.complete ? "complete" : "incomplete",
  };
}

export function readinessLabels(test) {
  return {
    availability: test.available === true ? "SUPPORTED"
      : test.available === false ? "UNSUPPORTED" : "UNKNOWN",
    completeness: test.status === "complete" ? "READY"
      : test.status === "incomplete" ? "NOT READY"
      : test.status === "unsupported" ? "NOT APPLICABLE" : "UNKNOWN",
  };
}

const readinessOutcomeMessages = Object.freeze({
  complete: "Updated I/M readiness test information.",
  no_data: "No readiness response was returned. Monitor status is unknown.",
  timeout: "The readiness request timed out. Check the connection and try again.",
  disconnected: "The adapter disconnected before readiness data was received.",
  vehicle_protocol_unavailable: "The adapter is connected, but it could not establish a vehicle protocol.",
  invalid_response: "The adapter returned an invalid readiness response. Monitor status is unknown.",
  negative_response: "An ECU rejected the readiness request. Monitor status is unknown.",
  partial: "ECU readiness replies were incomplete or inconsistent.",
  ambiguous: "Multiple ECUs replied; this view cannot combine their readiness safely.",
  failed: "Readiness could not be read. Check the connection and try again.",
});

export function readinessOutcomeMessage(outcome) {
  return typeof outcome === "string" && Object.hasOwn(readinessOutcomeMessages, outcome)
    ? readinessOutcomeMessages[outcome] : readinessOutcomeMessages.failed;
}

export function replaceReadinessSnapshot(payload) {
  snapshot = Array.isArray(payload) ? payload.map(normalizeReadinessTest) : [];
  return getReadinessSnapshot();
}

export function getReadinessSnapshot() {
  return snapshot.map((test) => ({ ...test }));
}

// Every replacement (including an identical refresh or reset) revokes old exports.
// Capture only identity, not the mutable internal array.
export function getReadinessSnapshotGuard() {
  const captured = snapshot;
  return () => snapshot === captured;
}
