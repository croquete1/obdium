// Consume the core CapabilityReport without guessing a negative result for
// a missing observation. Each PID can have several display rows (e.g. O2).
const labels = new Map([
  ["reported_supported", "SUPPORTED"],
  ["reported_unsupported", "UNSUPPORTED"],
  ["unknown", "UNKNOWN"],
]);

const failures = new Map([
  ["no_data", "NO DATA"], ["timeout", "TIMEOUT"], ["protocol_changed", "PROTOCOL CHANGED"],
  ["protocol_unavailable", "PROTOCOL UNAVAILABLE"], ["invalid_range", "INVALID PID RANGE"],
  ["unavailable", "ECU SUPPORT UNAVAILABLE"],
]);

function sourceLabel(source, protocol) {
  const id = source?.identifier;
  if (!Number.isInteger(id)) return null;
  const hex = id.toString(16).toUpperCase();
  if (protocol <= 5 && source.kind === "legacy" && id >= 0 && id <= 255) {
    return "LEGACY " + hex.padStart(2, "0");
  }
  if ([6, 8].includes(protocol) && source.kind === "can11" && id >= 0x7E8 && id <= 0x7EF) {
    return "CAN11 " + hex;
  }
  if ([7, 9].includes(protocol) && source.kind === "can29" && id >= 0x18DAF100 && id <= 0x18DAF1FF) {
    return "CAN29 " + hex;
  }
  return null;
}

function readEvidence(report, positions) {
  const sources = new Map();
  const protocol = report?.reportedProtocol;
  if (!Number.isInteger(protocol) || protocol < 1 || protocol > 9 ||
      report.continuationPending !== false || !Array.isArray(report.ecus) ||
      !report.ecus.length || report.ecus.length > 256) return null;

  for (const ecu of report.ecus) {
    const source = sourceLabel(ecu?.source, protocol);
    if (!source || sources.has(source) || !Array.isArray(ecu.pids) ||
        ecu.pids.length !== positions.size) return null;
    const readings = new Map();
    for (const item of ecu.pids) {
      if (!positions.has(item?.pid) || readings.has(item.pid) || !labels.has(item.support)) return null;
      readings.set(item.pid, labels.get(item.support));
    }
    sources.set(source, readings);
  }
  return sources;
}

function isText(value) {
  return typeof value === "string" && value.length <= 256 && !/[\u0000-\u001f\u007f]/.test(value);
}

export function readPidCatalog({ pids, report, failure }) {
  if (!Array.isArray(pids) || !pids.length || pids.length > 256) return null;
  const positions = new Set();
  for (const row of pids) {
    if (row?.mode !== "01" || typeof row.pid !== "string" || !/^[0-9A-Fa-f]{2}$/.test(row.pid) ||
        !isText(row.pidName) || !row.pidName.trim() || !isText(row.unit) || !isText(row.formula) ||
        Object.hasOwn(row, "supported")) return null;
    const position = Number.parseInt(row.pid, 16);
    if (position % 32 === 0) return null;
    positions.add(position);
  }

  if (report === undefined ? !failures.has(failure) : failure !== undefined) return null;
  const sources = report === undefined ? new Map() : readEvidence(report, positions);
  if (!sources) return null;
  const rows = pids.map(({ mode, pid, pidName, unit, formula }) => {
    const position = Number.parseInt(pid, 16);
    const states = new Set();
    const evidence = [];
    for (const [source, readings] of sources) {
      const state = readings.get(position);
      states.add(state);
      evidence.push(source + " " + state);
    }
    const status = states.size > 1 ? "MIXED" : states.values().next().value ?? "UNKNOWN";
    return { mode, pid, pidName, unit, formula, status, hasSupport: states.has("SUPPORTED"), evidence: failures.get(failure) ?? evidence.join(" · ") };
  });
  const rank = { SUPPORTED: 0, MIXED: 1, UNKNOWN: 2, UNSUPPORTED: 3 };
  return rows.sort((a, b) => rank[a.status] - rank[b.status]);
}
