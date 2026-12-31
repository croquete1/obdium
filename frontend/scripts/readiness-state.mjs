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
  unexpected_ecu: "An unexpected ECU replied. Monitor status is unknown.",
  unsupported_pid: "No ECU reported support for readiness PID 01.",
  unsupported_protocol: "This readiness view does not support the selected protocol.",
  recorded_protocol_unavailable: "The recording reports that no vehicle protocol was established.",
  recording_unavailable: "The recording has no readable readiness entry for this request.",
  invalid_response: "The application received an invalid readiness response. Monitor status is unknown.",
  negative_response: "An ECU rejected the readiness request. Monitor status is unknown.",
  partial: "ECU readiness replies were incomplete or inconsistent.",
  ambiguous: "Multiple ECUs replied; this view cannot combine their readiness safely.",
  failed: "Readiness could not be read. Check the connection and try again.",
});

// Typed PID 01 results contain all three common and eight ignition-specific
// monitors. Older events may contain only a subset and omit the outcome.
const monitorCount = 11;

// The CAN PID 01 bridge emits two inactive placeholders for compression
// ignition. They are the only repeated labels in a successful typed batch.
function validMonitorSet(tests) {
  const names = new Set();
  let reserved = 0;
  for (const [index, test] of tests.entries()) {
    const name = test.name.trim().toLowerCase();
    if (name === "unknown" || (!test.available && test.complete)) return false;
    if (name === "reserved") {
      if (test.available || (index !== 6 && index !== 8)) return false;
      reserved++;
    } else {
      if (names.has(name)) return false;
      names.add(name);
    }
  }
  return reserved === 0 || reserved === 2;
}

export function readinessEventOutcome({ outcome, tests }) {
  const legacy = outcome === undefined;
  if (!legacy && outcome !== "complete") {
    return typeof outcome === "string" && Object.hasOwn(readinessOutcomeMessages, outcome)
      ? outcome : "failed";
  }
  if (legacy && Array.isArray(tests) && tests.length === 0) return "no_data";
  if (!Array.isArray(tests) || tests.length > monitorCount
      || (!legacy && tests.length !== monitorCount)) return "invalid_response";

  let observed = false;
  for (const test of tests) {
    if (typeof test?.name !== "string" || !test.name.trim()
        || typeof test.available !== "boolean" || typeof test.complete !== "boolean") {
      return "invalid_response";
    }
    if (normalizeReadinessTest(test).status !== "unknown") observed = true;
  }
  if (!observed) return legacy ? "no_data" : "invalid_response";
  if (!legacy && !validMonitorSet(tests)) return "invalid_response";
  return "complete";
}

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
