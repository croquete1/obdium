import assert from "node:assert/strict";
import { test } from "node:test";
import { validateDtcScan, describeDtcScan } from "../scripts/dtc-scan.mjs";

const service = (name, outcome = "read", ecus = 1, detail = "") =>
  ({ service: name, outcome, ecus, detail });
const code = (name, status, ecu = "7E8") => ({
  category: "P", name, location: "Powertrain", description: "desc", status, ecu,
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
    "desc [CONFIRMED]", "desc [PENDING]", "desc [PERMANENT]",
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
  const scan = validateDtcScan({
    codes: [{ ...code(hostile, "confirmed"), description: hostile }],
    services: allRead,
  });
  const [row] = describeDtcScan(scan).rows;
  assert.equal(row.name, hostile);
  assert.equal(row.description, hostile + " [CONFIRMED]");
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
