// Presentation of one explicit DTC scan (services 03, 07 and 0A).
// A failed or unanswered service is never presented as "no codes".

const SERVICES = ["confirmed", "pending", "permanent"];
const SERVICE_IDS = ["03", "07", "0A"];
const STATUS_LABELS = {
  confirmed: "CONFIRMED",
  pending: "PENDING",
  permanent: "PERMANENT",
};
const OUTCOME_LABELS = {
  "no-data": "NO DATA",
  unavailable: "UNAVAILABLE",
  timeout: "TIMEOUT",
  "write-unconfirmed": "DELIVERY UNCONFIRMED",
  invalid: "INVALID REPLY",
  disconnected: "DISCONNECTED",
  rejected: "REJECTED BY ECU",
  mixed: "MIXED REPLIES",
  failed: "FAILED",
};

const isText = (value) => typeof value === "string";
const validOutcome = value => value === "read" || (isText(value) && Object.hasOwn(OUTCOME_LABELS, value));

/** Return the scan only if the whole payload matches the backend contract. */
export function validateDtcScan(payload) {
  if (!payload || !Array.isArray(payload.codes) || !Array.isArray(payload.services)) {
    return null;
  }
  const services = payload.services;
  if (
    services.length !== SERVICES.length ||
    services.some((entry, index) =>
      !entry ||
      entry.service !== SERVICES[index] ||
      !validOutcome(entry.outcome) ||
      !Number.isSafeInteger(entry.ecus) || entry.ecus < 0 ||
      (entry.outcome === "read" ? entry.ecus === 0 : entry.ecus !== 0) ||
      !isText(entry.detail))
  ) {
    return null;
  }
  const codesValid = payload.codes.every((code) =>
    code &&
    ["category", "name", "location", "description", "ecu"].every((key) => isText(code[key])) &&
    code.name.trim().length > 0 && code.ecu.trim().length > 0 &&
    Object.hasOwn(STATUS_LABELS, code.status) &&
    services.some((entry) => entry.service === code.status && entry.outcome === "read"));
  if (!codesValid) return null;
  // The number of distinct origins with codes cannot exceed the number of
  // responding ECUs for that service. Several codes may belong to one ECU.
  for (const entry of services) {
    const origins = new Set(payload.codes.filter(code => code.status === entry.service)
      .map(code => code.ecu));
    if (origins.size > entry.ecus) return null;
  }
  return payload;
}

/** Plain-text rows and header for a validated scan. */
export function describeDtcScan(scan) {
  const rows = scan.codes.map((code) => ({
    category: code.category,
    name: code.name,
    location: code.ecu ? code.location + " · ECU " + code.ecu : code.location,
    description: code.description + " [" + STATUS_LABELS[code.status] + "]",
  }));
  const incomplete = scan.services.filter((entry) => entry.outcome !== "read");
  const complete = incomplete.length === 0;
  // Keep the counts per service. The same ECU can answer multiple services.
  const summary = scan.services.map((entry, index) =>
    SERVICE_IDS[index] + " " + STATUS_LABELS[entry.service] + " — " + (entry.outcome === "read"
      ? entry.ecus + " " + (entry.ecus === 1 ? "ECU" : "ECUs")
      : OUTCOME_LABELS[entry.outcome])).join(" · ");

  let result;
  if (complete) result = rows.length ? String(rows.length) : "0 — NONE REPORTED";
  else if (incomplete.length === scan.services.length) result = "UNAVAILABLE — NO SERVICE READ";
  else result = rows.length ? rows.length + " — PARTIAL" : "PARTIAL — NO CODES REPORTED";
  const header = "DIAGNOSTIC TROUBLE CODES (" + result + ")";

  const failed = incomplete.some(entry => entry.outcome !== "no-data" && entry.outcome !== "unavailable");
  const unavailable = incomplete.some(entry => entry.outcome === "unavailable");
  return { rows, header, summary, complete, failed, unavailable };
}
