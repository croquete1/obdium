import assert from "node:assert/strict";
import { test } from "node:test";
import { readFileSync } from "node:fs";
import { validateDtcScan, describeDtcScan, createDtcReports } from "../scripts/dtc-scan.mjs";
import { reportCode, reportServices } from "./diagnostic-fixture.mjs";
import { createDtcSessionGuard } from "../scripts/dtc-session.mjs";

const service = (name, outcome = "read", ecus = 1, detail = "") =>
  ({ service: name, outcome, ecus, detail, completedAtUnixMs: 1700000000000 });
const code = (name, status, ecu = "7E8") => reportCode({
  name, status, ecu, codeBytes: [3, 0],
  ...(name === "P143C" ? { description: "", reference: { kind: "contextRequired" }, codeBytes: [20, 60] } : {}),
});
const allRead = [service("confirmed"), service("pending"), service("permanent")];

test("same code in three states keeps each status label and ECU", () => {
  const scan = validateDtcScan({
    codes: [code("P143C", "confirmed"), code("P143C", "pending", "7E9"), code("P143C", "permanent")],
    services: allRead,
  });
  const { rows, header, complete } = describeDtcScan(scan);
  assert.equal(complete, true);
  assert.equal(header, "DIAGNOSTIC TROUBLE CODES (3)");
  assert.deepEqual(rows.map((row) => row.description), [
    "Vehicle and manufacturer context required [CONFIRMED]",
    "Vehicle and manufacturer context required [PENDING]",
    "Vehicle and manufacturer context required [PERMANENT]",
  ]);
  assert.equal(rows[1].location, "Powertrain · ECU 7E9");
});

test("verified absence reports per-service counts without inventing a unique ECU total", () => {
  const scan = validateDtcScan({
    codes: [],
    services: [service("confirmed", "read", 2), service("pending", "read", 2), service("permanent", "read", 1)],
  });
  const result = describeDtcScan(scan);
  assert.equal(result.header, "DIAGNOSTIC TROUBLE CODES (0 — NONE REPORTED)");
  assert.equal(result.summary, "03 CONFIRMED — 2 ECUs · 07 PENDING — 2 ECUs · 0A PERMANENT — 1 ECU");
});

test("a failed or unanswered service is partial, never none reported", () => {
  const scan = validateDtcScan({
    codes: [],
    services: [service("confirmed"), service("pending", "no-data", 0), service("permanent", "failed", 0, "x")],
  });
  const result = describeDtcScan(scan);
  assert.equal(result.complete, false);
  assert.equal(result.failed, true);
  assert.equal(result.header, "DIAGNOSTIC TROUBLE CODES (PARTIAL — NO CODES REPORTED)");
  assert.equal(result.summary, "03 CONFIRMED — 1 ECU · 07 PENDING — NO DATA · 0A PERMANENT — FAILED");
});

test("no service read at all is unavailable", () => {
  const scan = validateDtcScan({
    codes: [],
    services: [service("confirmed", "unavailable", 0), service("pending", "unavailable", 0), service("permanent", "failed", 0)],
  });
  assert.equal(describeDtcScan(scan).header, "DIAGNOSTIC TROUBLE CODES (UNAVAILABLE — NO SERVICE READ)");
});

test("malformed or inconsistent payloads are rejected as a whole", () => {
  for (const payload of [
    null,
    [],
    [code("P0300", "confirmed")],
    { codes: [], services: allRead.slice(0, 2) },
    { codes: [], services: [allRead[1], allRead[0], allRead[2]] },
    { codes: [], services: [service("confirmed", "ok"), allRead[1], allRead[2]] },
    { codes: [code("P0300", "stored")], services: allRead },
    { codes: [code(" ", "confirmed")], services: allRead },
    { codes: [{ ...code("P0300", "confirmed"), ecu: 7 }], services: allRead },
    // A code cannot come from a service that did not read successfully.
    { codes: [code("P0300", "pending")], services: [allRead[0], service("pending", "failed", 0), allRead[2]] },
  ]) {
    assert.equal(validateDtcScan(payload), null, JSON.stringify(payload));
  }
});

test("hostile text stays literal data", () => {
  const hostile = "<img src=x onerror=alert(1)>";
  const invalid = { ...code(hostile, "confirmed"), description: hostile };
  assert.equal(validateDtcScan({ codes: [invalid], services: allRead }), null);
  const scan = validateDtcScan({ codes: [reportCode({ description: hostile })], services: allRead });
  const [row] = describeDtcScan(scan).rows;
  assert.equal(row.name, "P0123");
  assert.equal(row.description, hostile + " [CONFIRMED]");
  assert.equal(describeDtcScan({ codes: [invalid], services: allRead }).rows[0].name, hostile);
});


test("service outcomes require coherent safe ECU counts", () => {
  const invalid = [
    service("confirmed", "read", 0),
    service("confirmed", "read", Number.MAX_SAFE_INTEGER + 1),
    ...["failed", "no-data", "unavailable"].map(outcome => service("confirmed", outcome, 1)),
  ];
  for (const entry of invalid) {
    assert.equal(validateDtcScan({ codes: [], services: [entry, ...allRead.slice(1)] }), null);
  }
  const verified = { codes: [], services: allRead };
  assert.equal(validateDtcScan(verified), verified);
});

test("every reported code needs ECU provenance consistent with the service count", () => {
  for (const codes of [
    [code("P0300", "confirmed", "")],
    [code("P0300", "confirmed", " ")],
    [code("P0300", "confirmed", "7E8"), code("P0301", "confirmed", "7E9")],
  ]) {
    assert.equal(validateDtcScan({ codes, services: allRead }), null);
  }
  const valid = { codes: [code("P0300", "confirmed"), code("P0301", "confirmed"),
    code("P0302", "pending", "7E9")], services: allRead };
  assert.equal(validateDtcScan(valid), valid);
});

test("a timeout, a negative response and a failed service remain distinct from an absent DTC", () => {
  for (const [outcome, label] of [["timeout", "TIMEOUT"], ["rejected", "REJECTED BY ECU"], ["mixed", "MIXED REPLIES"],
    ["write-unconfirmed", "DELIVERY UNCONFIRMED"], ["invalid", "INVALID REPLY"],
    ["disconnected", "DISCONNECTED"]]) {
    const scan = validateDtcScan({ codes: [],
      services: [allRead[0], service("pending", outcome, 0), allRead[2]] });
    assert.ok(scan);
    const result = describeDtcScan(scan);
    assert.equal(result.complete, false);
    assert.equal(result.failed, true);
    assert.equal(result.header, "DIAGNOSTIC TROUBLE CODES (PARTIAL — NO CODES REPORTED)");
    assert.ok(result.summary.includes("07 PENDING — " + label));
    assert.equal(validateDtcScan({ codes: [], services: [allRead[0], service("pending", outcome, 1), allRead[2]] }), null);
  }
  const unavailable = describeDtcScan(validateDtcScan({ codes: [],
    services: allRead.map(row => service(row.service, "unavailable", 0)) }));
  assert.equal(unavailable.complete, false);
  assert.match(unavailable.summary, /03 CONFIRMED — UNAVAILABLE.*07 PENDING — UNAVAILABLE.*0A PERMANENT — UNAVAILABLE/);
});

test("a local reference keeps its revision and an absent or unusable catalogue cannot supply a diagnosis", () => {
  const cases = [
    ["english", "fixture", "fixture", "Local EN reference"],
    ["contextRequired", "", "Vehicle and manufacturer context required", null],
    ["unavailable", "", "Local catalogue unavailable", null],
    ["unverified", "", "Local catalogue could not be verified", null],
    ["missing", "", "No entry in the local catalogue", "Local catalogue"],
  ];
  for (const [kind, description, label, provenance] of cases) {
    const reference = provenance ? { kind, revisionSha256: "b".repeat(64) } : { kind };
    const codes = [reportCode({ reference, description })];
    const services = reportServices();
    services[0].completedAtUnixMs = null;
    const valid = validateDtcScan({ codes, services });
    assert.ok(valid);
    const [row] = describeDtcScan(valid).rows;
    assert.equal(row.description, label + " [CONFIRMED]");
    assert.match(row.caption, /Host time unavailable/);
    if (provenance) {
      assert.ok(row.caption.includes(provenance + " · bbbbbbbb · Not a diagnosis"));
    } else {
      assert.doesNotMatch(row.caption, /bbbbbbbb/);
      assert.equal(validateDtcScan({ codes: [{ ...codes[0], description: "unsupported text" }], services }), null);
    }
  }
});

test("inconsistent evidence, sparse arrays, overlong fields and noncanonical sources cannot enter a report", () => {
  for (const changes of [
    { ecu: "800" }, { ecu: "20000000" }, { ecu: "7e8" }, { ecu: "07E8" },
    { name: "P0000" }, { name: "P0123 " }, { name: "P4123" }, { category: "B" }, { location: "Body" },
    { description: "x".repeat(129) }, { description: "bad\nline" }, { description: "" },
    { reference: null }, { reference: { kind: "constructor" }, description: "" },
    { reference: { kind: "english", revisionSha256: "f".repeat(63) } },
    { reference: { kind: "english", revisionSha256: "X".repeat(64) } },
    { reference: { kind: "unverified", revisionSha256: "f".repeat(64) }, description: "" },
    ...[undefined, [256, 1], [1, -1], [1, 1.5], [1], [0, 0], ["1", 35], [0, 1, 0], new Array(2)]
      .map(codeBytes => ({ codeBytes })),
  ]) {
    assert.equal(validateDtcScan({ codes: [reportCode(changes)], services: allRead }), null, JSON.stringify(changes));
  }
  for (const value of [-1, undefined, "1000", 1.5, NaN, 8640000000000001]) {
    const services = reportServices();
    services[0].completedAtUnixMs = value;
    assert.equal(validateDtcScan({ codes: [], services }), null);
  }
  assert.equal(validateDtcScan({ codes: new Array(1), services: allRead }), null);
  assert.equal(validateDtcScan({ codes: [], services: new Array(3) }), null);
  assert.equal(validateDtcScan({ codes: [], services: [service("confirmed", "read", 33), ...allRead.slice(1)] }), null);
  const codes = Array.from({ length: 255 }, () => reportCode({ ecu: "000007E8" }));
  assert.ok(validateDtcScan({ codes, services: allRead }));
  assert.equal(validateDtcScan({ codes: [...codes, codes[0]], services: allRead }), null);
  assert.ok(validateDtcScan({ codes: [...codes, reportCode()], services: [service("confirmed", "read", 2), ...allRead.slice(1)] }));
  assert.equal(validateDtcScan({ codes: new Array(32 * 255 * 3 + 1), services: allRead }), null);
});

test("only typed fields survive export and a partial scan cannot replace the automatic log", () => {
  const session = createDtcSessionGuard(() => "a".repeat(32));
  session.observe({ connected: true, sessionId: "5", sourceGeneration: 7 });
  const request = session.begin();
  const reports = createDtcReports();
  const services = reportServices();
  services[0].completedAtUnixMs = 0;
  services[1] = { ...services[1], outcome: "timeout", detail: "driver text", ecus: 0 };
  const entry = reportCode({ extra: "private" });
  entry.reference.ignored = "private";
  const scan = validateDtcScan({ ...request, sourceGeneration: 7, codes: [entry], services });
  assert.equal(session.accept(scan), true);
  const list = { childNodes: [{ nodeType: 1 }] };
  const rows = describeDtcScan(scan).rows;
  reports.publish(session, scan, rows, list.childNodes);
  entry.codeBytes[1] = 0;
  entry.reference.kind = "unverified";
  services[0].outcome = "invalid";
  rows[0].name = "P9999";
  assert.equal(reports.snapshot(session, list, true), null);
  const snapshot = reports.snapshot(session, list, false);
  assert.equal(snapshot.isCurrent(), true);
  assert.equal(snapshot.data[0].name, "P0123");
  assert.equal(snapshot.data[0].completedAtUnixMs, 0);
  assert.deepEqual(snapshot.data[0].codeBytes, [1, 35]);
  assert.equal(snapshot.data[0].scanComplete, false);
  assert.equal(snapshot.data[0].reference.kind, "english");
  assert.deepEqual(snapshot.data[0].outcomes, { "03": "read", "07": "timeout", "0A": "read" });
  assert.doesNotMatch(JSON.stringify(snapshot.data), /private|driver text|requestId|sessionId|sourceGeneration/);
  session.suspendReadings();
  assert.equal(snapshot.isCurrent(), false);
  session.resumeReadings(8);
  assert.equal(snapshot.isCurrent(), false);
  assert.equal(reports.snapshot(session, list, false), null);
});

test("changing the page, session or active request retires even an identical report before writing", () => {
  for (const event of ["page", "session", "request", "source", "rows"]) {
    let n = 0;
    const session = createDtcSessionGuard(() => (++n).toString().padStart(32, "0"));
    session.observe({ connected: true, sessionId: "1" });
    const request = session.begin();
    const reports = createDtcReports();
    const list = { childNodes: [{ nodeType: 1 }] };
    const scan = validateDtcScan({ ...request, sourceGeneration: 0, codes: [reportCode()], services: reportServices() });
    assert.ok(session.accept(scan));
    reports.publish(session, scan, describeDtcScan(scan).rows, list.childNodes);
    const job = reports.snapshot(session, list, true);
    assert.ok(job.isCurrent());
    if (event === "page") reports.reset();
    if (event === "session") session.observe({ connected: true, sessionId: "2" });
    if (event === "request") session.begin();
    if (event === "source") session.resumeReadings(1);
    if (event === "rows") list.childNodes = [{ nodeType: 1 }];
    assert.equal(job.isCurrent(), false, event);
    assert.equal(reports.snapshot(session, list, true), null, event);
  }
});

test("the shared Rust scan retains all ECU and service identities through automatic and manual export", () => {
  const payload = JSON.parse(readFileSync(new URL("../../tests/fixtures/tauri-dtc-scan.json", import.meta.url), "utf8"));
  const session = createDtcSessionGuard(() => "0000000000000001000000000000000a");
  session.observe({ connected: true, sessionId: "7", sourceGeneration: 3 });
  session.begin();
  const scan = validateDtcScan(payload);
  assert.ok(scan);
  assert.ok(session.accept(scan));
  const { rows, complete, summary } = describeDtcScan(scan);
  assert.ok(complete);
  assert.match(summary, /03 CONFIRMED — 2 ECUs/);
  const list = { childNodes: rows.map(() => ({ nodeType: 1 })) };
  const reports = createDtcReports();
  reports.publish(session, scan, rows, list.childNodes);
  for (const automatic of [true, false]) {
    const data = JSON.parse(JSON.stringify(reports.snapshot(session, list, automatic).data));
    assert.deepEqual(data.map(c => [c.name, c.ecu, c.status, c.service, c.completedAtUnixMs, c.codeBytes]), [
      ["P143C", "7E8", "confirmed", "03", 1700000000000, [20, 60]],
      ["P143C", "7E9", "pending", "07", 1700000000001, [20, 60]],
      ["P0FFF", "7E9", "pending", "07", 1700000000001, [15, 255]],
      ["P143C", "7E8", "permanent", "0A", 1700000000002, [20, 60]],
    ]);
    assert.equal(data[2].reference.kind, "missing");
    assert.equal(data[2].reference.source, "code-descriptions.sqlite");
    assert.equal(data[2].reference.revisionSha256, payload.codes[2].reference.revisionSha256);
    assert.ok(data.every(c => c.scanComplete && !c.reference.language));
    assert.ok(data.filter(c => c.name === "P143C").every(c => c.reference.kind === "contextRequired"));
  }
});
