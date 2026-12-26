import assert from "node:assert/strict";
import { test } from "node:test";
import { readPidCatalog } from "../scripts/pid-catalog.mjs";

const metadata = {
  mode: "01", pid: "24", pidName: "Oxygen sensor", unit: "V", formula: "",
};
const packet = (reportedProtocol = 6, kind = "can11", identifier = 0x7E8) => ({
  pids: [{ ...metadata }],
  report: {
    reportedProtocol, continuationPending: false,
    ecus: [{ source: { kind, identifier }, pids: [{ pid: 0x24, support: "reported_supported" }] }],
  },
});

test("PID display retains all protocol families, source widths and shared PID positions", () => {
  for (const [protocol, kind, id, label] of [
    [1, "legacy", 3, "LEGACY 03"], [2, "legacy", 0x10, "LEGACY 10"],
    [3, "legacy", 0x11, "LEGACY 11"], [4, "legacy", 0x12, "LEGACY 12"],
    [5, "legacy", 0x13, "LEGACY 13"], [6, "can11", 0x7E8, "CAN11 7E8"],
    [7, "can29", 0x18DAF110, "CAN29 18DAF110"], [8, "can11", 0x7EF, "CAN11 7EF"],
    [9, "can29", 0x18DAF120, "CAN29 18DAF120"],
  ]) {
    const input = packet(protocol, kind, id);
    input.pids.push({ ...metadata, pidName: "Air-fuel ratio", unit: "" });
    const rows = readPidCatalog(input);
    assert.deepEqual(rows.map(row => row.pidName), ["Oxygen sensor", "Air-fuel ratio"]);
    assert.deepEqual(rows.map(row => row.evidence), [label + " SUPPORTED", label + " SUPPORTED"]);
    assert.ok(rows.every(row => row.status === "SUPPORTED"));
  }
});

test("an unobserved position is distinct from explicit negative and unavailable evidence", () => {
  const input = packet();
  input.pids.push({ ...metadata, pid: "01" }, { ...metadata, pid: "02" });
  input.report.ecus[0].pids = [
    { pid: 1, support: "reported_unsupported" },
    { pid: 2, support: "reported_supported" },
    { pid: 0x24, support: "unknown" },
  ];
  assert.deepEqual(readPidCatalog(input).map(row => [row.pid, row.status, row.evidence]), [
    ["02", "SUPPORTED", "CAN11 7E8 SUPPORTED"],
    ["24", "UNKNOWN", "CAN11 7E8 UNKNOWN"],
    ["01", "UNSUPPORTED", "CAN11 7E8 UNSUPPORTED"],
  ]);
  for (const [failure, text] of [
    ["no_data", "NO DATA"], ["timeout", "TIMEOUT"], ["protocol_unavailable", "PROTOCOL UNAVAILABLE"],
    ["protocol_changed", "PROTOCOL CHANGED"], ["invalid_range", "INVALID PID RANGE"],
    ["unavailable", "ECU SUPPORT UNAVAILABLE"],
  ]) {
    const rows = readPidCatalog({ pids: input.pids, failure });
    assert.ok(rows.every(row => row.status === "UNKNOWN" && row.evidence === text));
  }
});

test("PID display rejects stale contract shapes, ambiguous origins and incomplete reports", () => {
  const { pids, report } = packet();
  const ecu = report.ecus[0];
  const sample = ecu.pids[0];
  for (const invalid of [
    { pids, report, failure: "timeout" }, { pids, failure: "x" }, { pids, report: null },
    packet(9), packet(0), packet(10), packet(6, "can11", 0x7E7), packet(6, "can11", 0x7F0),
    packet(7, "can29", 0x18DAF200), packet(4, "legacy", 256), packet(4, "legacy", -1),
    packet(4, "legacy", 1.5), packet(4, "other", 0), { pids }, { report }, { pids: [], report },
    { pids: Array(257).fill(metadata), report }, { pids, report: { ...report, ecus: [] } },
    { pids, report: { ...report, ecus: [ecu, ecu] } },
    { pids, report: { ...report, ecus: Array(257).fill(ecu) } },
    { pids, report: { ...report, continuationPending: true } },
    ...[[], [null], [sample, sample], [{ ...sample, pid: 1 }], [{ ...sample, support: "false" }]]
      .map(items => ({ pids, report: { ...report, ecus: [{ ...ecu, pids: items }] } })),
    ...[{ pidName: " " }, { pidName: "a".repeat(257) }, { pid: "20" }, { mode: "22" },
      { pid: "2X" }, { formula: "\0" }, { supported: false }, { unit: 5 }]
      .map(change => ({ pids: [{ ...metadata, ...change }], report })),
  ]) {
    assert.equal(readPidCatalog(invalid), null);
  }
});
