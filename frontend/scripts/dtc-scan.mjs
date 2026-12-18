// Presentation of one explicit DTC scan (services 03, 07 and 0A).
// A failed or unanswered service is never presented as "no codes".

const SERVICES = ["confirmed", "pending", "permanent"];
const OUTCOMES = ["read", "no-data", "unavailable", "failed"];
const STATUS_LABELS = {
  confirmed: "CONFIRMED",
  pending: "PENDING",
  permanent: "PERMANENT",
};
const OUTCOME_LABELS = {
  "no-data": "NO DATA",
  unavailable: "UNAVAILABLE",
  failed: "FAILED",
};

const isText = (value) => typeof value === "string";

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
      !OUTCOMES.includes(entry.outcome) ||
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
  // Counts alone cannot identify the union of ECUs across services.
  const responding = scan.services.map((entry, index) =>
    ["03", "07", "0A"][index] + "=" + entry.ecus).join(", ");

  let header;
  if (incomplete.length === scan.services.length) {
    header = "DIAGNOSTIC TROUBLE CODES (UNAVAILABLE — NO SERVICE READ)";
  } else {
    const count = rows.length === 0 && complete
      ? "0 — NONE REPORTED; ECUS: " + responding
      : String(rows.length);
    const partial = complete
      ? ""
      : " — PARTIAL: " + incomplete
        .map((entry) => STATUS_LABELS[entry.service] + " " + OUTCOME_LABELS[entry.outcome])
        .join(", ");
    header = "DIAGNOSTIC TROUBLE CODES (" + count + partial + ")";
  }

  const failed = scan.services.some((entry) => entry.outcome === "failed");
  return { rows, header, complete, failed };
}
