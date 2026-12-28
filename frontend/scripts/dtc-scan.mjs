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

// Classic CAN limits enforced by the core. Do not materialize an
// unbounded event or decode the presentation labels as vehicle data.
const MAX_ECUS = 32;
const MAX_CODES_PER_ECU = 255;
const LOCATIONS = { P: "Powertrain", C: "Chassis", B: "Body", U: "Network" };
const REFERENCE_LABELS = {
  contextRequired: "Vehicle and manufacturer context required",
  unavailable: "Local catalogue unavailable",
  unverified: "Local catalogue could not be verified",
  missing: "No entry in the local catalogue",
};
const isByte = value => Number.isInteger(value) && value >= 0 && value <= 255;
const isTimestamp = value => value === null ||
  (Number.isSafeInteger(value) && value >= 0 && value <= 8_640_000_000_000_000);

function validReference({ reference, description }) {
  if (!reference || !isText(reference.kind) || !isText(description)) return false;
  const { kind, revisionSha256 } = reference;
  if (kind === "english" || kind === "missing") {
    if (!isText(revisionSha256) || !/^[0-9a-f]{64}$/.test(revisionSha256)) return false;
  } else if (revisionSha256 !== undefined) return false;
  return kind === "english"
    ? description.length > 0 && description.length <= 128 && !/[^ -~]/.test(description)
    : Object.hasOwn(REFERENCE_LABELS, kind) && description === "";
}

function validCode(code) {
  return code && isText(code.name) && /^[PCBU][0-3][0-9A-F]{3}$/.test(code.name) &&
    code.name !== "P0000" && code.category === code.name[0] &&
    code.location === LOCATIONS[code.category] &&
    isText(code.ecu) && /^(?:[0-7][0-9A-F]{2}|[01][0-9A-F]{7})$/.test(code.ecu) &&
    Array.isArray(code.codeBytes) && code.codeBytes.length === 2 &&
    isByte(code.codeBytes[0]) && isByte(code.codeBytes[1]) &&
    (code.codeBytes[0] !== 0 || code.codeBytes[1] !== 0) &&
    isText(code.status) && Object.hasOwn(STATUS_LABELS, code.status) && validReference(code);
}

/** Return the scan only if the whole payload matches the backend contract. */
export function validateDtcScan(payload) {
  if (!payload || !Array.isArray(payload.codes) || !Array.isArray(payload.services) ||
      payload.services.length !== SERVICES.length ||
      payload.codes.length > SERVICES.length * MAX_ECUS * MAX_CODES_PER_ECU) return null;
  const origins = new Map();
  for (const [index, entry] of payload.services.entries()) {
    if (!entry || entry.service !== SERVICES[index] || !validOutcome(entry.outcome) ||
        !Number.isSafeInteger(entry.ecus) || entry.ecus < 0 || entry.ecus > MAX_ECUS ||
        (entry.outcome === "read" ? entry.ecus === 0 : entry.ecus !== 0) ||
        !isText(entry.detail) || !isTimestamp(entry.completedAtUnixMs)) return null;
    if (entry.outcome === "read") origins.set(entry.service, new Map());
  }
  for (const code of payload.codes) {
    if (!validCode(code)) return null;
    const counts = origins.get(code.status);
    if (!counts) return null;
    const count = (counts.get(code.ecu) ?? 0) + 1;
    if (count > MAX_CODES_PER_ECU) return null;
    counts.set(code.ecu, count);
  }
  for (const entry of payload.services) {
    if (origins.get(entry.service)?.size > entry.ecus) return null;
  }
  return payload;
}

function referenceLabel(reference) {
  if (!reference.revisionSha256) return "";
  const revision = reference.revisionSha256.slice(0, 8);
  const label = reference.kind === "english" ? "Local EN reference" : "Local catalogue";
  return label + " · " + revision + " · Not a diagnosis";
}

function completionLabel(value) {
  if (value === null) return "Host time unavailable";
  return "Read " + new Date(value).toLocaleString(undefined,
    { timeZone: "UTC", dateStyle: "medium", timeStyle: "medium" }) + " UTC";
}

/** Plain-text rows and header for a validated scan. */
export function describeDtcScan(scan) {
  const completed = new Map(scan.services.map(entry =>
    [entry.service, completionLabel(entry.completedAtUnixMs)]));
  const rows = scan.codes.map((code) => ({
    category: code.category,
    name: code.name,
    location: code.location + " · ECU " + code.ecu,
    description: (code.description || REFERENCE_LABELS[code.reference.kind]) +
      " [" + STATUS_LABELS[code.status] + "]",
    caption: [referenceLabel(code.reference), completed.get(code.status)].filter(Boolean).join(" · "),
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

// Keep the legacy four strings but take them from the accepted result.
// Neither the DOM nor any unchecked fields in the IPC event are export data.
function exportedCode(code, row, service, outcomes, scanComplete) {
  const { kind, revisionSha256 } = code.reference;
  const reference = { kind };
  if (revisionSha256) {
    reference.source = "code-descriptions.sqlite";
    reference.revisionSha256 = revisionSha256;
  }
  if (kind === "english") reference.language = "en";
  return Object.freeze({
    category: row.category, name: row.name, location: row.location, description: row.description,
    ecu: code.ecu, status: code.status, service: service.id,
    completedAtUnixMs: service.completedAtUnixMs,
    codeBytes: Object.freeze([...code.codeBytes]),
    reference: Object.freeze(reference), scanComplete, outcomes,
  });
}

export function createDtcReports() {
  let latest = null;

  function publish(session, scan, rows, elements) {
    latest = null;
    if (!scan.codes.length) return;
    if (!session.isActive(scan) || !session.acceptsMeasurement(scan) ||
        rows.length !== elements.length || rows.length !== scan.codes.length) {
      throw new Error("Cannot publish an inconsistent DTC report");
    }
    const identity = {
      sessionId: scan.sessionId, requestId: scan.requestId, sourceGeneration: scan.sourceGeneration,
    };
    const services = new Map(scan.services.map((entry, index) => [entry.service, {
      id: SERVICE_IDS[index], completedAtUnixMs: entry.completedAtUnixMs,
    }]));
    const outcomes = Object.freeze(Object.fromEntries(scan.services.map((entry, index) =>
      [SERVICE_IDS[index], entry.outcome])));
    const complete = scan.services.every(entry => entry.outcome === "read");
    const data = Object.freeze(scan.codes.map((code, index) =>
      exportedCode(code, rows[index], services.get(code.status), outcomes, complete)));
    latest = { identity, complete, data, nodes: [...elements] };
  }

  function snapshot(session, list, automatic) {
    const report = latest;
    if (!report || (automatic && !report.complete)) return null;
    const isCurrent = () => {
      if (latest !== report || !session.isActive(report.identity) ||
          !session.acceptsMeasurement(report.identity)) return false;
      const nodes = Array.from(list.childNodes).filter(node => node.nodeType === 1);
      return nodes.length === report.nodes.length &&
        nodes.every((node, index) => node === report.nodes[index]);
    };
    if (!isCurrent()) return null;
    return { data: report.data, isCurrent };
  }

  return { publish, snapshot, reset() { latest = null; } };
}

export const dtcReports = createDtcReports();
