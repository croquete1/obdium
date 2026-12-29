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
  assert.equal(describeDtcScan(scan).header, "DIAGNOSTIC TROUBLE CODES (0 — NONE REPORTED; ECUS: 03=2, 07=2, 0A=1)");
});

test("a failed or unanswered service is partial, never none reported", () => {
  const scan = validateDtcScan({
    codes: [],
    services: [service("confirmed"), service("pending", "no-data", 0), service("permanent", "failed", 0, "x")],
  });
  const result = describeDtcScan(scan);
  assert.equal(result.complete, false);
  assert.equal(result.failed, true);
  assert.equal(result.header, "DIAGNOSTIC TROUBLE CODES (0 — PARTIAL: PENDING NO DATA, PERMANENT FAILED)");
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
import {readFileSync} from "node:fs";
import {runInNewContext} from "node:vm";

test("DTC scans read length once per check and detect replacement after save dialog", async () => {
  const source = readFileSync(new URL("../scripts/features.js", import.meta.url), "utf8");
  const row = () => ({nodeType:1, querySelector:() => ({textContent:"P0001"})});
  const nodes = [{nodeType:3}, row(), row()];
  let reads = 0;
  let current;
  const dtcList = {childNodes:new Proxy(nodes, {get(target,key) {
    if (key === "length") reads++;
    return target[key];
  }})};
  const exportRows = runInNewContext(source.slice(source.indexOf("async function exportDtcs"),
    source.indexOf("let connectionAttempt")) + "\nexportDtcs", {
    dtcList, window:{connected:true, __TAURI__:{path:{BaseDirectory:{}}}},
    save:null, writeTextFile:null, saveJsonExport: options => { current = options.isCurrent; }
  });
  await exportRows(true);
  assert.equal(current(), true);
  nodes[2] = row();
  assert.equal(current(), false);
  nodes.push(row());
  assert.equal(current(), false);
  assert.equal(reads, 4);
});

