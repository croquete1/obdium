import { asDtcReply, readClock, scanDriver, testPageId, reportCode, reportServices } from "./diagnostic-fixture.mjs";
import { attemptFixture } from "./attempt-fixture.mjs";
import { createSessionModes } from "../scripts/session-modes.mjs";
import { createDtcSessionGuard, requestDtcScan } from "../scripts/dtc-session.mjs";
import assert from "node:assert/strict";
import { test } from "node:test";
import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";
import { saveJsonExport } from "../scripts/json-export.mjs";
import { nextVinRequestId, nextDtcRequestId } from "../scripts/request-sequence.mjs";
import { validateDtcScan, describeDtcScan, createDtcReports } from "../scripts/dtc-scan.mjs";

test("manual export writes UTF-8 JSON to the selected path with Tauri 2 arguments", async () => {
  const writes = [];
  const data = [{ description: "Pressão — válida" }];
  const result = await saveJsonExport({
    data, defaultPath: "vin_details.json",
    save: async (options) => {
      assert.equal(options.defaultPath, "vin_details.json");
      return "/chosen/vin.json";
    },
    writeTextFile: async (...args) => { writes.push(args); },
  });
  assert.equal(result, true);
  assert.deepEqual(writes, [["/chosen/vin.json", JSON.stringify(data, null, 2)]]);
});

test("cancelled picker does not write", async () => {
  assert.equal(await saveJsonExport({
    data: [], defaultPath: "readiness_tests.json",
    save: async () => null,
    writeTextFile: async () => assert.fail("unexpected write"),
  }), false);
});

test("automatic DTC export uses fixed application data destination", async () => {
  const writes = [];
  await saveJsonExport({
    data: [], defaultPath: "dtc_log.json", automatic: true, appDataBaseDir: 14,
    save: async () => assert.fail("unexpected picker"),
    writeTextFile: async (...args) => { writes.push(args); },
  });
  assert.deepEqual(writes, [["dtc_log.json", "[]", { baseDir: 14 }]]);
});

test("automatic export cannot choose another destination or omit its base directory", async () => {
  for (const [defaultPath, appDataBaseDir] of [["other.json", 14], ["dtc_log.json", undefined]]) {
    await assert.rejects(saveJsonExport({
      data: [], defaultPath, appDataBaseDir, automatic: true,
      writeTextFile: async () => assert.fail("unexpected write"),
    }), /Unsupported automatic export destination/);
  }
});

test("write failure is propagated instead of reporting success", async () => {
  await assert.rejects(saveJsonExport({
    data: [], defaultPath: "dtc_log.json",
    save: async () => "/chosen/dtc.json",
    writeTextFile: async () => { throw new Error("permission denied"); },
  }), /permission denied/);
});

test("filesystem capability is limited to text writes and fixed automatic log scope", () => {
  const config = JSON.parse(readFileSync(new URL("../../backend/capabilities/migrated.json", import.meta.url), "utf8"));
  const generated = JSON.parse(readFileSync(new URL("../../backend/gen/schemas/capabilities.json", import.meta.url), "utf8"));
  assert.deepEqual(generated.migrated, config, "generated Tauri capability must match the export policy");
  const fsPermissions = config.permissions.filter((p) => typeof p === "string" ? p.startsWith("fs:") : p.identifier.startsWith("fs:"));
  assert.deepEqual(fsPermissions, [
    { identifier: "fs:allow-write-text-file", allow: [{ path: "$APPDATA/dtc_log.json" }] },
  ]);
  assert.deepEqual(config.windows, ["main"]);
  assert.equal(config.local, true);
});

test("all four production exports use the shared helper and no v1 write call", () => {
  const main = readFileSync(new URL("../scripts/main.js", import.meta.url), "utf8");
  const features = readFileSync(new URL("../scripts/features.js", import.meta.url), "utf8");
  assert.equal((main.match(/await saveJsonExport\(/g) || []).length, 3);
  assert.equal((features.match(/await saveJsonExport\(/g) || []).length, 1);
  assert.doesNotMatch(main + features, /\b(?:writeFile|removeFile)\s*\(/);
});

function exportSession() {
  let sequence = 0;
  const session = createDtcSessionGuard(() => (++sequence).toString(16).padStart(32, "0"));
  session.observe({ connected: true, sessionId: "1" });
  return { dtcSession: session, dtcReports: createDtcReports() };
}

function publishScan({ dtcSession, dtcReports, dtcList }) {
  const request = dtcSession.begin();
  const scan = validateDtcScan({ ...request, sourceGeneration: dtcSession.sourceGeneration(),
    services: reportServices(), codes: [reportCode()] });
  assert.ok(dtcSession.accept(scan));
  dtcReports.publish(dtcSession, scan, describeDtcScan(scan).rows, dtcList.childNodes);
}

test("production DTC export refuses disconnected and empty snapshots", async () => {
  const source = readFileSync(new URL("../scripts/features.js", import.meta.url), "utf8");
  const start = source.indexOf("export async function exportDtcs(");
  const end = source.indexOf("let connectionAttempt", start);
  assert.ok(start >= 0 && end > start);
  const notices = [];
  const writes = [];
  const list = { childNodes: [], get childElementCount() { return this.childNodes.length; } };
  const context = {
    dtcList: list, ...exportSession(),
    window: { connected: true, __TAURI__: { path: { BaseDirectory: { AppData: 14 } } } },
    addNotification: (...args) => notices.push(args),
    save: async () => "/chosen/dtc.json",
    writeTextFile: async (...args) => writes.push(args),
    saveJsonExport,
    console: { error: () => assert.fail("unexpected export failure") },
  };
  runInNewContext(source.slice(start, end).replace("export async", "async") +
    "\nthis.exportDtcs = exportDtcs;", context);
  await context.exportDtcs(false);
  await context.exportDtcs(true);
  assert.equal(writes.length, 0);
  assert.equal(notices.length, 1);
  list.childNodes.push({
    nodeType: 1,
    querySelector: (selector) => ({ textContent: selector === ".dtc-name" ? "P0123" : "fixture" }),
  });
  publishScan(context);
  context.window.connected = false;
  await context.exportDtcs(false);
  await context.exportDtcs(true);
  assert.equal(writes.length, 0);
  assert.equal(notices.length, 2);
  context.window.connected = true;
  await context.exportDtcs(false);
  assert.equal(writes.length, 1);
  assert.equal(writes[0][0], "/chosen/dtc.json");
  assert.equal(JSON.parse(writes[0][1])[0].name, "P0123");
  list.childNodes.push({ nodeType: 1, querySelector: () => null });
  await context.exportDtcs(true);
  assert.equal(writes.length, 1);
  assert.equal(notices.at(-1)[0], "EXPORT FAILED");
});

test("connection boundaries invalidate the DTC display", () => {
  const source = readFileSync(new URL("../scripts/events.js", import.meta.url), "utf8");
  const helperStart = source.indexOf("function clearDtcDisplay() {");
  const helperEnd = source.indexOf('listen("connection-status"', helperStart);
  assert.ok(helperStart >= 0 && helperEnd > helperStart);
  const helper = source.slice(helperStart, helperEnd);
  for (const connected of [true, false]) {
    const anchor = "window.connected = " + connected + ";";
    const start = source.indexOf(anchor);
    assert.ok(start >= 0);
    const end = source.indexOf("clearDtcDisplay();", start);
    assert.ok(end > start);
    const block = source.slice(start, end + "clearDtcDisplay();".length);
    const list = { children: ["old code"], replaceChildren() { this.children = []; } };
    const header = { textContent: "old count" };
    runInNewContext(helper + "\n" + block, {
      window: {}, dtcReports: createDtcReports(), dismissNotification() {},
      replaceReadinessSnapshot() {},
      document: { getElementById: (id) => id === "dtc-list" ? list :
        id === "readiness-tests-list" ? { replaceChildren() {} } : header },
    });
    assert.equal(list.children.length, 0);
    assert.equal(header.textContent, "DIAGNOSTIC TROUBLE CODES (UNAVAILABLE)");
  }
});

test("pending DTC picker cannot export replaced or disconnected rows", async () => {
  const source = readFileSync(new URL("../scripts/features.js", import.meta.url), "utf8");
  const start = source.indexOf("export async function exportDtcs(");
  const end = source.indexOf("let connectionAttempt", start);
  assert.ok(start >= 0 && end > start);
  const row = () => ({
    nodeType: 1,
    querySelector: () => ({ textContent: "fixture" }),
  });
  const list = { childNodes: [row()] };
  const writes = [];
  let choosePath;
  const context = {
    dtcList: list, ...exportSession(),
    window: { connected: true, __TAURI__: { path: { BaseDirectory: { AppData: 14 } } } },
    addNotification() {},
    save: () => new Promise((resolve) => { choosePath = resolve; }),
    writeTextFile: async (...args) => writes.push(args),
    saveJsonExport,
    console: { error: () => assert.fail("unexpected export failure") },
  };
  runInNewContext(source.slice(start, end).replace("export async", "async") +
    "\nthis.exportDtcs = exportDtcs;", context);
  publishScan(context);
  let pending = context.exportDtcs(false);
  list.childNodes = [row()];
  choosePath("/chosen/stale.json");
  await pending;
  assert.equal(writes.length, 0);
  publishScan(context);
  pending = context.exportDtcs(false);
  context.window.connected = false;
  choosePath("/chosen/disconnected.json");
  await pending;
  assert.equal(writes.length, 0);
  context.window.connected = true;
  pending = context.exportDtcs(false);
  choosePath("/chosen/current.json");
  await pending;
  assert.equal(writes.length, 1);
  assert.equal(writes[0][0], "/chosen/current.json");
});

test("VIN export stays offline and refuses invalidated rows after the picker", async () => {
  const source = readFileSync(new URL("../scripts/main.js", import.meta.url), "utf8");
  const start = source.indexOf('vinExportButton.addEventListener("click"');
  const end = source.indexOf("const legacyPreferencesExportButton", start);
  assert.ok(start >= 0 && end > start);
  const row = () => ({ nodeType: 1, querySelector: (selector) => ({
    textContent: selector === "h3" ? "VIN" : "SYNTHETIC-FIXTURE",
  }) });
  const list = { childNodes: [] };
  const writes = [];
  let handler;
  let choosePath;
  const button = { disabled: true, addEventListener(name, callback) { handler = callback; } };
  runInNewContext(source.slice(start, end), {
    vinExportButton: button, vinDetails: list, saveJsonExport,
    save: () => new Promise((resolve) => { choosePath = resolve; }),
    writeTextFile: async (...args) => writes.push(args),
    addNotification() {},
    console: { error: () => assert.fail("unexpected export failure") },
  });
  await handler();
  assert.equal(writes.length, 0);
  list.childNodes = [row()];
  button.disabled = false;
  let pending = handler();
  list.childNodes = [row()];
  choosePath("/chosen/replaced.json");
  await pending;
  assert.equal(writes.length, 0);
  pending = handler();
  button.disabled = true;
  choosePath("/chosen/invalidated.json");
  await pending;
  assert.equal(writes.length, 0);
  button.disabled = false;
  pending = handler();
  choosePath("/chosen/current.json");
  await pending;
  assert.equal(writes.length, 1);
  assert.equal(JSON.parse(writes[0][1]).vin, "SYNTHETIC-FIXTURE");
});

test("shared helper cancels stale manual and automatic exports", async () => {
  for (const automatic of [false, true]) {
    const result = await saveJsonExport({
      data: [], defaultPath: "dtc_log.json", automatic, appDataBaseDir: 14,
      save: async () => "/chosen/dtc.json",
      isCurrent: () => false,
      writeTextFile: async () => assert.fail("unexpected write"),
    });
    assert.equal(result, false);
  }
});

test("typed DTC listener rejects malformed batches and never autosaves partial scans", () => {
  const source = readFileSync(new URL("../scripts/events.js", import.meta.url), "utf8");
  const helperStart = source.indexOf("function clearDtcDisplay() {");
  const helperEnd = source.indexOf('listen("connection-status"', helperStart);
  const start = source.indexOf('const dtcList = document.getElementById("dtc-list")');
  const end = source.indexOf('listen("update-serial-ports"', start);
  assert.ok(helperStart >= 0 && helperEnd > helperStart && start >= 0 && end > start);
  const list = {
    children: ["old"],
    replaceChildren(...rows) { this.children = rows; },
  };
  const header = { textContent: "old" };
  const summary = {};
  const connection = { connected: true, autoSaveCodes: true };
  let sequence = 0;
  const dtcSession = createDtcSessionGuard(() => (++sequence).toString(16).padStart(32, "0"));
  dtcSession.observe({ connected: true, sessionId: "1" });
  let handler, exports = 0;
  const { dtcReader, reply } = scanDriver(dtcSession);
  function deliver(payload) {
    handler({ payload: reply(payload) });
  }
  runInNewContext(source.slice(helperStart, helperEnd) + "\n" + source.slice(start, end), {
    window: connection,
    dtcSession, dtcReader, validateDtcScan, describeDtcScan, dtcReports: createDtcReports(), dismissNotification() {},
    listen(name, callback) {
      assert.equal(name, "update-dtcs");
      handler = callback;
    },
    exportDtcs(auto) { assert.equal(auto, true); exports++; },
    addNotification() {},
    document: {
      getElementById: (id) => id === "dtc-list" ? list : id === "dtc-service-summary" ? summary : header,
      createElement: () => {
        const fields = new Map();
        return { style: {}, innerHTML: "", querySelector(selector) {
          if (!fields.has(selector)) fields.set(selector, { textContent: "" });
          return fields.get(selector);
        } };
      },
    },
  });
  const valid = reportCode({ description: "<img src=x onerror=alert(1)>" });
  const services = reportServices();
  const partial = [services[0], { ...services[1], outcome: "no-data", ecus: 0 }, services[2]];
  const completeScan = { codes: [valid], services };
  for (const malformed of [null, {}, { ...valid, name: "" }, { ...valid, status: "unknown" },
    { ...valid, ecu: 7 }, { ...valid, description: 123 }]) {
    deliver({ codes: [valid, malformed], services });
    assert.equal(list.children.length, 0);
    assert.equal(header.textContent, "DIAGNOSTIC TROUBLE CODES (UNAVAILABLE)");
    assert.equal(exports, 0);
  }
  for (const payload of [[valid], { codes: [valid], services: services.slice(0, 2) },
    { codes: [{ ...valid, status: "pending" }], services: partial }]) {
    deliver(payload);
    assert.equal(list.children.length, 0);
    assert.equal(header.textContent, "DIAGNOSTIC TROUBLE CODES (UNAVAILABLE)");
    assert.equal(exports, 0);
  }
  deliver({ ...completeScan });
  assert.equal(list.children.length, 1);
  assert.equal(exports, 1);
  assert.doesNotMatch(list.children[0].innerHTML, /onerror/);
  assert.match(list.children[0].querySelector(".dtc-description").textContent, /onerror/);
  assert.match(list.children[0].querySelector(".dtc-location").textContent, /7E8/);
  deliver({ codes: [valid], services: partial });
  assert.equal(list.children.length, 1);
  assert.equal(header.textContent, "DIAGNOSTIC TROUBLE CODES (1 — PARTIAL)");
  assert.match(summary.textContent, /07 PENDING — NO DATA/);
  assert.equal(exports, 1);
  handler({ payload: null });
  assert.equal(list.children.length, 1);
  deliver({});
  assert.equal(list.children.length, 0);
  assert.equal(exports, 1);
  connection.connected = false;
  deliver({ ...completeScan });
  assert.equal(list.children.length, 0);
  assert.equal(exports, 1);
});

test("offline VIN request IDs survive a reload without advancing the DTC sequence", () => {
  const entries = new Map();
  const storage = {
    getItem: key => entries.get(key) ?? null,
    setItem: (key, value) => entries.set(key, value),
  };
  const entropy = { getRandomValues: bytes => bytes.fill(1) };
  const first = nextVinRequestId(storage, entropy);
  const next = nextVinRequestId({ ...storage }, entropy);
  assert.ok(first < next);
  assert.match(first, /^[0-9a-f]{32}$/);
  assert.equal(nextDtcRequestId(storage, entropy), first);
  entries.set("obdium.vin-request-sequence", "invalid");
  assert.throws(() => nextVinRequestId(storage, entropy), /invalid or exhausted/);
  assert.equal(nextDtcRequestId(storage, entropy), next);
});

test("actual VIN listener requires the latest lookup even for identical input and renders current values literally", async () => {
  const source = readFileSync(new URL("../scripts/events.js", import.meta.url), "utf8");
  const start = source.indexOf('const exportButton = document.getElementById("vin-export")');
  const end = source.indexOf('listen("display-notification"', start);
  assert.ok(start >= 0 && end > start);
  const first = "A".repeat(17);
  const second = "B".repeat(17);
  let edit;
  let submit;
  const input = { value: first, addEventListener(name, fn) { assert.equal(name, "input"); edit = fn; } };
  const decode = { addEventListener(name, fn) { assert.equal(name, "click"); submit = fn; } };
  const button = { disabled: false };
  const container = { children: ["old"], replaceChildren() { this.children = []; },
    appendChild(child) { this.children.push(child); } };
  let handler;
  const requests = [];
  const notifications = [];
  const status = { textContent: "" };
  let now = 100;
  const timers = new Map();
  let lastTimer = 0;
  let sequence = 0;
  let rejectOld;
  runInNewContext(source.slice(start, end), {
    performance: { now: () => now },
    setTimeout(callback, ms) {
      assert.equal(ms, 10000);
      timers.set(++lastTimer, callback);
      return lastTimer;
    },
    clearTimeout(id) { timers.delete(id); },
    listen(name, callback) { assert.equal(name, "decode-vin-result"); handler = callback; },
    nextVinRequestId: () => (++sequence).toString(16).padStart(32, "0"),
    emit(name, request) {
      assert.equal(name, "decode-vin");
      requests.push(request);
      if (requests.length === 1) return new Promise((_, reject) => { rejectOld = reject; });
    },
    addNotification(...args) { notifications.push(args); },
    document: {
      getElementById: (id) => id === "vin-export" ? button : id === "vin-decode-start" ? decode :
        id === "vin-request-status" ? status : container,
      querySelector: () => input,
      createElement: () => ({ children: [], style: {}, textContent: "",
        appendChild(child) { this.children.push(child); } }),
    },
  });
  handler({ payload: { vin: first, make: "Unsolicited" } });
  assert.equal(button.disabled, true);
  assert.equal(container.children.length, 0);
  assert.equal(notifications.length, 0);
  const dispatch = submit();
  await submit();
  const reply = (index, data) => handler({ payload: { requestId: requests[index].requestId, data } });
  assert.equal(requests[0].vin, first);
  assert.notEqual(requests[0].requestId, requests[1].requestId);
  rejectOld(new Error("superseded"));
  await dispatch;
  reply(0, { vin: first, make: "Stale", error_msg: "old success" });
  assert.equal(button.disabled, true);
  assert.equal(container.children.length, 0);
  assert.equal(notifications.length, 0);
  reply(1, { vin: second, make: "Other", error_msg: "wrong vehicle" });
  assert.equal(button.disabled, true);
  assert.equal(container.children.length, 0);
  assert.equal(notifications.flat().includes("wrong vehicle"), false);
  await submit();
  handler({ payload: null });
  reply(2, null);
  assert.equal(button.disabled, true);
  await submit();
  reply(3, { vin: first, make: "<img src=x onerror=alert(1)>", model: "N/A", ignored: 42 });
  assert.equal(button.disabled, false);
  assert.equal(container.children.length, 2);
  assert.equal(container.children[1].children[1].textContent, "<IMG SRC=X ONERROR=ALERT(1)>");
  reply(3, { vin: first, make: "Duplicate" });
  reply(0, { vin: first, make: "Reordered" });
  assert.equal(container.children[1].children[1].textContent, "<IMG SRC=X ONERROR=ALERT(1)>");
  await submit();
  input.value = second;
  edit();
  input.value = first;
  edit();
  reply(4, { vin: first, make: "Old" });
  assert.equal(button.disabled, true);
  assert.equal(container.children.length, 0);
  await submit();
  input.value = second;
  reply(5, { vin: first, make: "Changed input" });
  assert.equal(button.disabled, true);
  assert.equal(container.children.length, 0);
  input.value = first;
  for (const invalid of [99, 10100, 10101, NaN]) {
    now = 100;
    await submit();
    now = invalid;
    reply(requests.length - 1, { vin: first, make: "Late" });
    assert.equal(button.disabled, true);
    assert.equal(container.children.length, 0);
    assert.equal(timers.size, 0);
    assert.match(status.textContent, /timed out/);
  }
  now = 100;
  await submit();
  const oldTimeout = timers.get(lastTimer);
  await submit();
  oldTimeout();
  assert.equal(timers.size, 1);
  now = 10099;
  reply(requests.length - 1, { vin: first, make: "Just in time" });
  assert.equal(button.disabled, false);
  assert.equal(timers.size, 0);
  await submit();
  timers.get(lastTimer)();
  reply(requests.length - 1, { vin: first, make: "After timeout" });
  assert.equal(button.disabled, true);
  assert.equal(container.children.length, 0);
  assert.match(status.textContent, /timed out/);
  now = NaN;
  const count = requests.length;
  await submit();
  assert.equal(requests.length, count);
  assert.equal(timers.size, 0);
  assert.match(status.textContent, /could not/i);
});

test("connection listeners revoke pending exports and share one manual and automatic DTC dispatch", async () => {
  const events = readFileSync(new URL("../scripts/events.js", import.meta.url), "utf8");
  const features = readFileSync(new URL("../scripts/features.js", import.meta.url), "utf8");
  const eventStart = events.indexOf("const dtcScanButton =");
  const eventEnd = events.indexOf('listen("update-pids"', eventStart);
  const exportStart = features.indexOf("export async function exportDtcs(");
  const exportEnd = features.indexOf("let connectionAttempt", exportStart);
  assert.ok(eventStart >= 0 && eventEnd > eventStart);
  assert.ok(exportStart >= 0 && exportEnd > exportStart);

  const row = () => ({
    nodeType: 1,
    querySelector: (selector) => ({ textContent: selector === ".dtc-name" ? "P0123" : "fixture" }),
  });
  const dtcList = { childNodes: [], replaceChildren() { this.childNodes = []; } };
  const catalogRows = [];
  const addCatalogRow = () => {
    const row = { remove() { catalogRows.splice(catalogRows.indexOf(row), 1); } };
    catalogRows.push(row);
  };
  const pidList = {
    querySelectorAll(selector) {
      assert.equal(selector, "[data-obd-catalog]");
      return [...catalogRows];
    },
  };
  const pidHeader = { textContent: "VIEW PIDS (1)" };
  const nodes = new Map([["dtc-list", dtcList], ["pid-list", pidList], ["pid-list-header", pidHeader]]);
  let click;
  nodes.set("dtc-scan-button", { addEventListener(event, callback) {
    assert.equal(event, "click");
    click = callback;
  } });
  const handlers = new Map();
  const writes = [];
  const clock = readClock();
  nodes.set("dtc-cancel-scan", { addEventListener(event, callback) {
    assert.equal(event, "click");
    this.click = callback;
  } });
  let choosePath;
  let session = 0;
  let sequence = 0;
  const dtcSession = createDtcSessionGuard(() => (++sequence).toString(16).padStart(32, "0"));
  const context = {
    dtcSession, connectionAttempts: attemptFixture().controller, customPids: { pageId: testPageId, sync() {} }, terminal: { reset() {} }, serialControls: { observe() {} }, cancelDisconnectConfirmation() {},
    requestDtcScan, createDiagnosticRead: clock.create, dtcReports: createDtcReports(), dismissNotification() {},
    dtcList,
    window: { connected: false, __TAURI__: { path: { BaseDirectory: { AppData: 14 } } } },
    document: { querySelectorAll: () => [], querySelector: () => ({ textContent: "" }), getElementById(id) {
      if (!nodes.has(id)) nodes.set(id, {
        textContent: "", dataset: {}, replaceChildren() {},
        querySelector: () => ({ textContent: "Synthetic protocol" }),
      });
      return nodes.get(id);
    } },
    listen: (name, handler) => handlers.set(name, handler),
    connectionLabel: {}, connectionIcon: {}, connectButton: {}, disconnectButton: {},
    syncUnitPreferences() {},
    sessionModes: createSessionModes({ session: dtcSession, document: { getElementById: () => ({ style: {} }) } }),
    replaceReadinessSnapshot() {}, resumeGraphTracking() {}, stopGraphTracking() {},
    addNotification() {}, saveConnectionConfig() {}, emit: async () => {},
    runConnectionQueries: async () => {},
    saveJsonExport,
    save: () => new Promise((resolve) => { choosePath = resolve; }),
    writeTextFile: async (...args) => writes.push(args),
    console: { error: () => assert.fail("unexpected lifecycle error") },
  };
  runInNewContext(events.slice(eventStart, eventEnd) + "\n" +
    features.slice(exportStart, exportEnd).replace("export async", "async") +
    "\nthis.exportDtcs = exportDtcs; this.dtcReader = dtcReader;", context);
  const status = handlers.get("connection-status");
  assert.equal(typeof status, "function");
  const connect = () => status({ payload: {
    connected: true, sessionId: String(++session), serialPort: "DEMO MODE", baudRate: 0, protocol: 0,
    sourceGeneration: 0, requestMode: "replay", message: "fixture",
  } });
  addCatalogRow();
  await connect();
  assert.equal(catalogRows.length, 0);
  assert.equal(pidHeader.textContent, "VIEW PIDS (UNAVAILABLE)");
  dtcList.childNodes = [row()];
  publishScan(context);
  addCatalogRow();
  pidHeader.textContent = "VIEW PIDS (1)";
  const pending = context.exportDtcs(false);
  await status({ payload: { connected: false, sessionId: String(session), message: "fixture disconnect" } });
  assert.equal(dtcList.childNodes.length, 0);
  assert.equal(catalogRows.length, 0);
  assert.equal(pidHeader.textContent, "VIEW PIDS (UNAVAILABLE)");
  await connect();
  // Identical diagnostic text in a different set of DOM rows is still a new snapshot.
  dtcList.childNodes = [row()];
  publishScan(context);
  choosePath("/chosen/old-session.json");
  await pending;
  assert.equal(writes.length, 0);
  const current = context.exportDtcs(false);
  choosePath("/chosen/current-session.json");
  await current;
  assert.equal(writes.length, 1);
  assert.equal(writes[0][0], "/chosen/current-session.json");

  const flights = [];
  const notices = [];
  context.window.autoCheckCodes = true;
  context.addNotification = (...args) => notices.push(args);
  context.emit = (name, request) => new Promise((resolve, reject) => {
    if (name === "cancel-dtc-scan") {
      resolve();
      return;
    }
    assert.equal(name, "get-dtcs");
    flights.push({ request: request.request, ticket: request, resolve, reject });
  });
  await connect();
  assert.equal(flights.length, 1);
  assert.equal(flights[0].request.sessionId, String(session));
  const duplicate = click();
  assert.equal(flights.length, 1);
  await duplicate;
  await connect();
  assert.equal(flights.length, 2);
  assert.equal(flights[1].request.sessionId, String(session));
  const count = notices.length;
  flights[0].reject(new Error("superseded"));
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(notices.length, count);
  assert.equal(dtcSession.accept(flights[0].request), false);
  const stillPending = click();
  assert.equal(flights.length, 2);
  await stillPending;
  flights[1].resolve();
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(dtcSession.isActive(flights[1].request), true);
  await click();
  assert.equal(flights.length, 2, "settled dispatch alone cannot free the active scan");
  assert.equal(context.dtcReader.accept(asDtcReply(flights[1].ticket)), true);
  assert.equal(dtcSession.accept(flights[1].request), false);
  const fresh = click();
  assert.equal(flights.length, 3);
  flights[2].resolve();
  await fresh;
  nodes.get("dtc-cancel-scan").click();
  assert.equal(context.dtcReader.accept(asDtcReply(flights[2].ticket)), false);
  assert.equal(clock.timers.size, 0);
});

function deferredWrite() {
  let resolve, reject;
  const promise = new Promise((ok, fail) => { resolve = ok; reject = fail; });
  return { promise, resolve, reject };
}

test("automatic exports serialize writes and keep only the latest pending snapshot", async () => {
  const firstWrite = deferredWrite();
  const latestStarted = deferredWrite();
  const latestWrite = deferredWrite();
  const started = [];
  let persisted;
  const writeTextFile = async (path, contents, options) => {
    assert.equal(path, "dtc_log.json");
    assert.deepEqual(options, { baseDir: 14 });
    const snapshot = JSON.parse(contents)[0];
    started.push(snapshot);
    if (snapshot === "first") await firstWrite.promise;
    if (snapshot === "latest") {
      latestStarted.resolve();
      await latestWrite.promise;
    }
    persisted = snapshot;
  };
  const submit = (snapshot) => saveJsonExport({
    data: [snapshot], defaultPath: "dtc_log.json", automatic: true,
    appDataBaseDir: 14, writeTextFile,
  });
  const first = submit("first");
  const superseded = submit("superseded");
  const latest = submit("latest");
  assert.deepEqual(started, ["first"]);
  assert.equal(await superseded, false);
  firstWrite.resolve();
  await latestStarted.promise;
  assert.equal(await first, true);
  assert.equal(persisted, "first");
  assert.deepEqual(started, ["first", "latest"]);
  latestWrite.resolve();
  assert.equal(await latest, true);
  assert.equal(persisted, "latest");
});

test("queued automatic export is revalidated and write failure does not block future exports", async () => {
  const firstWrite = deferredWrite();
  const started = [];
  let current = true;
  const writeTextFile = async (_path, contents) => {
    const snapshot = JSON.parse(contents)[0];
    started.push(snapshot);
    if (snapshot === "first") await firstWrite.promise;
  };
  const submit = (snapshot, isCurrent = () => true) => saveJsonExport({
    data: [snapshot], defaultPath: "dtc_log.json", automatic: true,
    appDataBaseDir: 14, writeTextFile, isCurrent,
  });
  const first = submit("first");
  const rejected = assert.rejects(first, /disk failure/);
  const stale = submit("stale", () => current);
  assert.deepEqual(started, ["first"]);
  current = false;
  firstWrite.reject(new Error("disk failure"));
  await rejected;
  assert.equal(await stale, false);
  assert.equal(await submit("recovered"), true);
  assert.deepEqual(started, ["first", "recovered"]);
});

test("manual and automatic exports serialize even when their paths alias", async () => {
  const firstWrite = deferredWrite();
  const started = [];
  let persisted;
  const writeTextFile = async (path, contents) => {
    const snapshot = JSON.parse(contents)[0];
    started.push([path, snapshot]);
    if (snapshot === "first") await firstWrite.promise;
    persisted = snapshot;
  };
  const automatic = (snapshot) => saveJsonExport({
    data: [snapshot], defaultPath: "dtc_log.json", automatic: true,
    appDataBaseDir: 14, writeTextFile,
  });
  const first = automatic("first");
  const manual = saveJsonExport({
    data: ["manual"], defaultPath: "dtc_log.json",
    save: async () => "/app-data/dtc_log.json", writeTextFile,
  });
  await Promise.resolve();
  try {
    assert.deepEqual(started, [["dtc_log.json", "first"]]);
  } finally {
    firstWrite.resolve();
    await Promise.all([first, manual]);
  }
  assert.deepEqual(started, [["dtc_log.json", "first"], ["/app-data/dtc_log.json", "manual"]]);
  assert.equal(persisted, "manual");
});

test("manual write bounds the shared queue and stale manual snapshots never dispatch", async () => {
  const firstWrite = deferredWrite();
  const firstStarted = deferredWrite();
  const started = [];
  let current = true;
  const writeTextFile = async (_path, contents) => {
    const snapshot = JSON.parse(contents)[0];
    started.push(snapshot);
    if (snapshot === "first") {
      firstStarted.resolve();
      await firstWrite.promise;
    }
  };
  const manual = (snapshot, isCurrent = () => true) => saveJsonExport({
    data: [snapshot], defaultPath: "dtc_log.json",
    save: async () => "/app-data/dtc_log.json", writeTextFile, isCurrent,
  });
  const automatic = (snapshot) => saveJsonExport({
    data: [snapshot], defaultPath: "dtc_log.json", automatic: true,
    appDataBaseDir: 14, writeTextFile,
  });
  const first = manual("first");
  await firstStarted.promise;
  const superseded = automatic("superseded");
  const stale = manual("stale", () => current);
  await Promise.resolve();
  const latest = automatic("latest");
  const overflow = manual("overflow");
  try {
    await assert.rejects(overflow, /Another manual export is pending/);
    assert.equal(await superseded, false);
    assert.deepEqual(started, ["first"]);
    current = false;
  } finally {
    firstWrite.resolve();
    await Promise.allSettled([first, superseded, stale, latest, overflow]);
  }
  assert.equal(await stale, false);
  assert.equal(await latest, true);
  assert.deepEqual(started, ["first", "latest"]);
});
