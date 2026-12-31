import assert from "node:assert/strict";
import { test } from "node:test";
import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";
import { saveJsonExport } from "../scripts/json-export.mjs";
import { createDtcSessionGuard } from "../scripts/dtc-session.mjs";
import {
  normalizeReadinessTest, readinessLabels, readinessEventOutcome, readinessOutcomeMessage,
  replaceReadinessSnapshot, getReadinessSnapshot, getReadinessSnapshotGuard,
} from "../scripts/readiness-state.mjs";

test("supported completed and incomplete monitors have distinct states", () => {
  for (const complete of [true, false]) {
    const data = normalizeReadinessTest({ name: "Catalyst", available: true, complete });
    assert.deepEqual(data, { name: "Catalyst", available: true, complete, status: complete ? "complete" : "incomplete" });
    assert.deepEqual(readinessLabels(data), { availability: "SUPPORTED", completeness: complete ? "READY" : "NOT READY" });
  }
});

test("unsupported monitor never claims completion even if backend bit says complete", () => {
  const data = normalizeReadinessTest({ name: "Catalyst", available: false, complete: true });
  assert.deepEqual(data, { name: "Catalyst", available: false, complete: null, status: "unsupported" });
  assert.deepEqual(readinessLabels(data), { availability: "UNSUPPORTED", completeness: "NOT APPLICABLE" });
});

test("legacy Unknown and reserved monitors do not claim availability or completion", () => {
  for (const name of ["Unknown", "Reserved"]) {
    const data = normalizeReadinessTest({ name, available: true, complete: true });
    assert.deepEqual(data, { name, available: null, complete: null, status: "unknown" });
    assert.deepEqual(readinessLabels(data), { availability: "UNKNOWN", completeness: "UNKNOWN" });
  }
});

test("malformed or missing flags cannot become ready", () => {
  for (const input of [null, {}, { name: "Catalyst", available: "true", complete: true }]) {
    assert.equal(normalizeReadinessTest(input).status, "unknown");
  }
  const data = normalizeReadinessTest({ name: "Catalyst", available: true, complete: "false" });
  assert.equal(data.complete, null);
  assert.equal(readinessLabels(data).completeness, "UNKNOWN");
});

test("readiness outcome messages preserve transport and ECU response distinctions", () => {
  assert.equal(readinessOutcomeMessage("complete"), "Updated I/M readiness test information.");
  assert.match(readinessOutcomeMessage("no_data"), /No readiness response/);
  assert.match(readinessOutcomeMessage("timeout"), /timed out/);
  assert.match(readinessOutcomeMessage("disconnected"), /disconnected/);
  assert.match(readinessOutcomeMessage("vehicle_protocol_unavailable"), /adapter is connected/);
  assert.match(readinessOutcomeMessage("invalid_response"), /invalid readiness response/);
  assert.match(readinessOutcomeMessage("negative_response"), /ECU rejected/);
  assert.match(readinessOutcomeMessage("partial"), /incomplete or inconsistent/);
  assert.match(readinessOutcomeMessage("ambiguous"), /Multiple ECUs replied/);
  assert.equal(readinessOutcomeMessage("untrusted-value"), readinessOutcomeMessage("failed"));
});

test("JSON snapshot contains data rather than localized presentation text", () => {
  replaceReadinessSnapshot([{ name: "Catalyst", available: true, complete: false }]);
  const result = getReadinessSnapshot();
  assert.deepEqual(JSON.parse(JSON.stringify(result)), [
    { name: "Catalyst", available: true, complete: false, status: "incomplete" },
  ]);
  result[0].complete = true;
  assert.equal(getReadinessSnapshot()[0].complete, false);
});

test("clearing or replacing snapshot discards previous observations", () => {
  replaceReadinessSnapshot([{ name: "Catalyst", available: true, complete: true }]);
  assert.deepEqual(replaceReadinessSnapshot(null), []);
  assert.deepEqual(getReadinessSnapshot(), []);
  replaceReadinessSnapshot([{ name: "Misfire", available: false, complete: false }]);
  assert.deepEqual(replaceReadinessSnapshot([]), []);
});

test("production export uses the shared snapshot, not DOM labels, and disconnect clears it", () => {
  const main = readFileSync(new URL("../scripts/main.js", import.meta.url), "utf8");
  const events = readFileSync(new URL("../scripts/events.js", import.meta.url), "utf8");
  const start = main.indexOf('imTestExportButton.addEventListener');
  const end = main.indexOf('const vinExportButton', start);
  assert.ok(start >= 0 && end > start);
  const block = main.slice(start, end);
  assert.match(block, /getReadinessSnapshot\(\)/);
  assert.match(block, /!window\.connected \|\| totalJSON\.length === 0/);
  assert.doesNotMatch(block, /test-availability|test-completeness|\.textContent/);
  assert.match(events, /window\.connected = false;\s*replaceReadinessSnapshot\(\[\]\);/);
  assert.match(events, /listen\("update-readiness-tests", \(event\) => \{\s*if \(!window\.connected\) return;/);
});

test("readiness export guard is revoked by every replacement, even identical observations", () => {
  const observation = [{ name: "Catalyst", available: true, complete: true }];
  replaceReadinessSnapshot(observation);
  const current = getReadinessSnapshotGuard();
  assert.equal(current(), true);
  replaceReadinessSnapshot(observation);
  assert.equal(current(), false);
  const refreshed = getReadinessSnapshotGuard();
  replaceReadinessSnapshot([]);
  assert.equal(refreshed(), false);
});

test("production readiness export revalidates after the file picker", async () => {
  const main = readFileSync(new URL("../scripts/main.js", import.meta.url), "utf8");
  const start = main.indexOf("imTestExportButton.addEventListener");
  const end = main.indexOf("const vinExportButton", start);
  assert.ok(start >= 0 && end > start);
  const observation = [{ name: "Catalyst", available: true, complete: true }];
  const writes = [];
  let choosePath;
  let handler;
  const connection = { connected: true };
  runInNewContext(main.slice(start, end), {
    imTestExportButton: { addEventListener(name, callback) {
      assert.equal(name, "click");
      handler = callback;
    } },
    window: connection,
    getReadinessSnapshot, getReadinessSnapshotGuard, saveJsonExport,
    save: () => new Promise((resolve) => { choosePath = resolve; }),
    writeTextFile: async (...args) => writes.push(args),
    addNotification() {},
    console: { error: () => assert.fail("unexpected export failure") },
  });
  replaceReadinessSnapshot(observation);
  let pending = handler();
  replaceReadinessSnapshot(observation);
  choosePath("/chosen/replaced.json");
  await pending;
  assert.equal(writes.length, 0);
  pending = handler();
  connection.connected = false;
  replaceReadinessSnapshot([]);
  connection.connected = true;
  replaceReadinessSnapshot(observation);
  choosePath("/chosen/reconnected.json");
  await pending;
  assert.equal(writes.length, 0);
  pending = handler();
  choosePath("/chosen/current.json");
  await pending;
  assert.equal(writes.length, 1);
  assert.equal(writes[0][0], "/chosen/current.json");
  assert.equal(JSON.parse(writes[0][1])[0].status, "complete");
});

test("actual readiness listener rejects stale replies, clears failed observations and renders literal text", () => {
  const source = readFileSync(new URL("../scripts/events.js", import.meta.url), "utf8");
  const start = source.indexOf('const readinessTests =');
  const end = source.indexOf('listen("update-command-output"', start);
  assert.ok(start >= 0 && end > start);
  const list = { children: [], replaceChildren() { this.children = []; }, appendChild(row) { this.children.push(row); } };
  const connection = { connected: true };
  let sequence = 0;
  const notifications = [];
  const dtcSession = createDtcSessionGuard(undefined, () => (++sequence).toString(16).padStart(32, "0"));
  dtcSession.observe({ connected: true, sessionId: "1" });
  let handler;
  runInNewContext(source.slice(start, end), {
    window: connection, dtcSession,
    replaceReadinessSnapshot, readinessLabels, readinessEventOutcome, readinessOutcomeMessage,
    addNotification: (...args) => notifications.push(args),
    listen(name, callback) {
      assert.equal(name, "update-readiness-tests");
      handler = callback;
    },
    document: {
      getElementById: () => list,
      createElement: () => {
        const fields = new Map();
        return {
          style: {}, innerHTML: "",
          querySelector(selector) {
            if (!fields.has(selector)) fields.set(selector, { textContent: "" });
            return fields.get(selector);
          },
        };
      },
    },
  });
  const tests = [
    { name: "<img src=x onerror=alert(1)>", available: true, complete: true },
    { name: "Catalyst", available: true, complete: false },
    { name: "Misfire", available: false, complete: true },
    { name: "Unknown", available: false, complete: false },
  ];
  replaceReadinessSnapshot([]);
  handler({ payload: tests });
  assert.equal(list.children.length, 0);
  assert.deepEqual(getReadinessSnapshot(), []);
  const previous = dtcSession.readiness.begin();
  dtcSession.observe({ connected: true, sessionId: "2" });
  const earlier = dtcSession.readiness.begin();
  const current = dtcSession.readiness.begin();
  handler({ payload: { ...previous, tests } });
  handler({ payload: { ...earlier, tests } });
  assert.equal(list.children.length, 0);
  assert.deepEqual(getReadinessSnapshot(), []);
  handler({ payload: { ...current, tests } });
  assert.equal(list.children.length, 4);
  assert.doesNotMatch(list.children[0].innerHTML, /onerror/);
  assert.equal(list.children[0].querySelector("#test-name").textContent, "TEST: <img src=x onerror=alert(1)>");
  assert.deepEqual(list.children.map(row => row.querySelector("#test-completeness").textContent),
    ["READY", "NOT READY", "NOT APPLICABLE", "UNKNOWN"]);
  assert.equal(notifications.at(-1)[1], "Updated I/M readiness test information.");
  const isCurrent = getReadinessSnapshotGuard();
  handler({ payload: { ...current, tests: [] } });
  handler({ payload: { ...previous, tests: [] } });
  assert.equal(isCurrent(), true);
  assert.equal(list.children.length, 4);
  handler({ payload: { ...dtcSession.readiness.begin(), tests: null } });
  assert.equal(list.children.length, 0);
  assert.equal(isCurrent(), false);
  handler({
    payload: {
      ...dtcSession.readiness.begin(), outcome: "timeout",
      tests: [{ name: "Unknown", available: false, complete: false }],
    },
  });
  assert.equal(list.children.length, 0);
  assert.equal(getReadinessSnapshot().length, 0);
  assert.match(notifications.at(-1)[1], /timed out/);
  for (const [outcome, message] of [
    ["unexpected_ecu", /unexpected ECU/],
    ["unsupported_pid", /No ECU reported support/],
    ["unsupported_protocol", /does not support/],
    ["recorded_protocol_unavailable", /recording/],
    ["recording_unavailable", /recording/],
    ["negative_response", /ECU rejected/],
    ["vehicle_protocol_unavailable", /adapter is connected/],
    ["partial", /incomplete or inconsistent/],
    ["ambiguous", /Multiple ECUs replied/],
  ]) {
    handler({
      payload: {
        ...dtcSession.readiness.begin(), outcome,
        tests: [{ name: "Unknown", available: false, complete: false }],
      },
    });
    assert.equal(getReadinessSnapshot().length, 0);
    assert.match(notifications.at(-1)[1], message);
  }
  const common = ["Components", "Fuel System", "Misfire", "EGR and/or VVT System"];
  const complete = [...common, "Oxygen Sensor Heater", "Oxygen Sensor",
    "Gasoline Particulate Filter", "Secondary Air System", "Evaporative System",
    "Heated Catalyst", "Catalyst"].map((name, i) => ({ name, available: true, complete: i !== 0 }));
  const diesel = [...common, "PM filter monitoring", "Exhaust Gas Sensor", "Reserved",
    "Boost Pressure", "Reserved", "NOx/SCR Monitor", "NMHC Catalyst"].map(name => ({
    name, available: name !== "Reserved", complete: name !== "Reserved" && name !== "PM filter monitoring",
  }));
  handler({ payload: { ...dtcSession.readiness.begin(), outcome: "complete", tests: diesel } });
  const result = getReadinessSnapshot();
  assert.equal(result.length, 11);
  assert.equal(result[4].status, "incomplete");
  assert.equal(result[9].status, "complete");
  for (const index of [6, 8]) {
    assert.equal(result[index].status, "unknown");
    assert.equal(result[index].complete, null);
  }
  handler({ payload: { ...dtcSession.readiness.begin(), outcome: "complete", tests: complete } });
  assert.equal(getReadinessSnapshot().length, 11);
  assert.equal(list.children.length, 11);
  assert.match(notifications.at(-1)[1], /Updated/);
  const guard = getReadinessSnapshotGuard();
  for (const invalid of [
    Array(11).fill(complete[2]),
    complete.with(1, { ...complete[0], name: "  cOmPoNeNtS " }),
    complete.with(1, { name: "Unknown", available: false, complete: false }),
    complete.with(1, { ...complete[1], available: false }),
    complete.with(4, diesel[6]), diesel.with(6, complete[6]),
    diesel.with(8, { ...diesel[8], available: true }),
    null, [], {}, "unexpected", [null], complete.slice(1), [...complete, complete[0]],
    [...complete.slice(1), null], [...complete.slice(1), { ...complete[0], complete: "true" }],
    Array(11).fill({ name: "Unknown", available: false, complete: false }),
  ]) {
    handler({ payload: { ...dtcSession.readiness.begin(), outcome: "complete", tests: invalid } });
    assert.equal(getReadinessSnapshot().length, 0);
    assert.equal(list.children.length, 0);
    assert.equal(guard(), false);
    assert.match(notifications.at(-1)[1], /invalid readiness response/);
  }
  handler({ payload: { ...dtcSession.readiness.begin(), tests: [tests[3]] } });
  assert.equal(list.children.length, 0);
  assert.match(notifications.at(-1)[1], /No readiness response/);
  connection.connected = false;
  handler({ payload: { ...dtcSession.readiness.begin(), tests } });
  assert.equal(list.children.length, 0);
  assert.equal(getReadinessSnapshot().length, 0);
});
