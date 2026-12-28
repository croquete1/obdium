import { asDtcReply, readClock, testPageId, reportCode, reportServices } from "./diagnostic-fixture.mjs";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { runInNewContext } from "node:vm";
import { createDtcSessionGuard, requestDtcScan } from "../scripts/dtc-session.mjs";
import { describeDtcScan, validateDtcScan, createDtcReports } from "../scripts/dtc-scan.mjs";
import { createCustomPids } from "../scripts/custom-pid.mjs";
import { saveJsonExport } from "../scripts/json-export.mjs";

const read = (path) => readFileSync(new URL(path, import.meta.url), "utf8");
const html = read("../index.html");
const main = read("../scripts/main.js");
const features = read("../scripts/features.js");
const bridge = read("../../backend/src/bridge/events.rs");
const events = read("../scripts/events.js");

test("legacy HTML templates keep diagnostic values out of the markup", () => {
  for (const source of [events, features, read("../scripts/notifications.mjs")]) {
    const templates = [...source.matchAll(/(?:\.innerHTML|const DTC_ROW_TEMPLATE)\s*=\s*`([\s\S]*?)`/g)];
    assert.ok(templates.length > 0);
    for (const [, template] of templates) assert.ok(!template.includes("${"));
  }
});

test("custom PID controls dispatch only canonical reads and remove the selected item", async () => {
  const start = features.indexOf("export function addCustomPIDRow()");
  assert.ok(start >= 0);
  const fields = new Map();
  function field(key) {
    if (!fields.has(key)) fields.set(key, {
      value: "", handlers: {}, querySelector: field,
      setAttribute(key, value) { this[key] = value; },
      focus() { this.focused = true; },
      addEventListener(event, callback) { this.handlers[event] = callback; },
    });
    return fields.get(key);
  }
  const calls = [];
  const notifications = [];
  const session = createDtcSessionGuard();
  let next = 0, removed = false;
  const customPids = createCustomPids({
    session, clearCard() {}, emit: async (...args) => { calls.push(args); },
    nextId: () => (++next).toString(16).padStart(32, "0"),
    schedule() {}, cancel() {},
  });
  const reply = (index, ok) => {
    const { request, sourceGeneration, rowId } = calls[index][1];
    return customPids.accept({ ...request, sourceGeneration, rowId, ok });
  };
  const context = {
    customPids,
    document: {
      createElement: () => ({ querySelector: field, contains: () => false, remove() { removed = true; } }),
      getElementById: () => ({ appendChild() {} }),
    },
    btnHoldToActivate: (button, fill, callback) => { button.activate = callback; },
    listenExpandPID() {},
    addNotification(...args) { notifications.push(args); },
  };
  runInNewContext(features.slice(start + "export ".length) + "\naddCustomPIDRow();", context);
  const input = n => field(`.pid-column:nth-child(${n}) .pid-value`);
  assert.equal(field(".info-row .name").focused, true);
  field(".info-row .name").value = "Engine";
  input(4).value = "A * 1.0";
  input(5).value = "RPM";
  for (const [mode, pid] of [["04", "00"], ["01", "ZZ"], ["22", "F1"], ["01", "0C00"]]) {
    input(1).value = mode;
    input(2).value = pid;
    input(1).handlers.blur();
    await field(".track-pid").activate();
    assert.equal(calls.length, 0);
  }
  assert.equal(notifications.length, 4);
  input(1).value = "$01";
  input(2).value = "0c";
  input(1).handlers.blur();
  assert.equal(input(3).textContent, "010C");
  input(3).textContent = "stale";
  await field(".track-pid").activate();
  assert.equal(calls.length, 0, "offline definitions must never queue a read");
  assert.equal(field(".info-row .name").readOnly, false);
  session.observe({ sessionId: "4", sourceGeneration: 7, connected: true });
  await field(".track-pid").activate();
  await field(".track-pid").activate();
  assert.equal(calls.length, 1);
  assert.equal(calls[0][0], "track-custom-pid");
  const envelope = calls[0][1];
  assert.equal(envelope.definition.command, "010C");
  assert.equal(envelope.request.sessionId, "4");
  assert.equal(envelope.sourceGeneration, 7);
  assert.equal(envelope.rowId, envelope.request.requestId);
  assert.match(field(".custom-pid-status").textContent, /Waiting/);
  assert.equal(reply(0, false), true);
  assert.equal(field(".info-row .name").readOnly, false);
  await field(".track-pid").activate();
  assert.equal(reply(1, true), true);
  assert.equal(field(".info-row .name").readOnly, true);
  assert.match(field(".custom-pid-status").textContent, /Tracking 010C/);
  field(".info-row .name").value = "different";
  await field(".remove-pid").activate();
  assert.equal(calls[2][0], "remove-custom-pid");
  assert.equal(calls[2][1].rowId, calls[1][1].rowId);
  assert.equal(calls[2][1].definition, undefined);
  assert.equal(removed, false);
  assert.equal(reply(1, true), false);
  assert.equal(reply(2, true), true);
  assert.equal(removed, true);
});

function scanFixture() {
  const fragment = (source, begin, end) => {
    const start = source.indexOf(begin);
    const stop = source.indexOf(end, start);
    assert.ok(start >= 0 && stop > start, begin);
    return source.slice(start, stop);
  };
  let sequence = 0;
  const dtcSession = createDtcSessionGuard(() => (++sequence).toString(16).padStart(32, "0"));
  const list = { childNodes: [], replaceChildren(...rows) { this.childNodes = rows; } };
  const header = { textContent: "" };
  const calls = [];
  const notices = [];
  const writes = [];
  let click, result, choose;
  const button = { addEventListener(event, fn) { assert.equal(event, "click"); click = fn; } };
  const clock = readClock();
  const cancels = [];
  const cancel = { hidden: true, addEventListener(event, fn) { assert.equal(event, "click"); this.click = fn; } };
  const saveButton = {};
  const summary = {};
  const elements = { "dtc-list": list, "dtc-header": header, "dtc-scan-button": button,
    "dtc-cancel-scan": cancel, "dtc-log-file": saveButton, "dtc-service-summary": summary };
  const window = { connected: false, __TAURI__: { path: { BaseDirectory: { AppData: 14 } } } };
  const context = {
    window, dtcSession, validateDtcScan, describeDtcScan, saveJsonExport, dtcReports: createDtcReports(), dismissNotification() {},
    document: {
      getElementById: key => elements[key],
      createElement() {
        const fields = new Map();
        return { nodeType: 1, querySelector(key) {
          if (!fields.has(key)) fields.set(key, { textContent: "" });
          return fields.get(key);
        } };
      },
    },
    addNotification: (...args) => notices.push(args),
    requestDtcScan, createDiagnosticRead: clock.create, customPids: { pageId: testPageId },
    emit: (name, request) => new Promise((resolve, reject) => {
      if (name === "cancel-dtc-scan") {
        cancels.push(request);
        resolve();
        return;
      }
      assert.equal(name, "get-dtcs");
      calls.push({ request, resolve, reject });
    }),
    listen(name, fn) { assert.equal(name, "update-dtcs"); result = fn; },
    save: () => new Promise(resolve => { choose = resolve; }),
    writeTextFile: async (...args) => writes.push(args),
    console: { error() { assert.fail("raw dispatch exception reached console"); } },
  };
  const controls = fragment(events, "const dtcScanButton", "let connectionGeneration");
  runInNewContext(controls +
    fragment(events, "function clearDtcDisplay()", 'listen("connection-status"') +
    fragment(events, "const dtcList =", 'listen("update-serial-ports"') +
    fragment(features, "export async function exportDtcs(", "let connectionAttempt").replace("export async", "async") +
    "\nthis.exportDtcs = exportDtcs;", context);
  assert.equal(typeof click, "function");
  function connect(id) {
    dtcSession.observe({ connected: true, sessionId: String(id) });
    window.connected = true;
  }
  function deliver(index, overrides = {}) {
    result({ payload: {
      ...asDtcReply(calls[index].request),
      ...overrides,
      codes: [reportCode()],
      services: reportServices(),
    } });
  }
  return { calls, notices, click, connect, deliver, list, header, writes, dtcSession, window,
    clock, button, saveButton, cancel, cancels, summary,
    save: () => context.exportDtcs(false), finish: () => choose("/chosen/stale.json") };
}

test("manual DTC refresh revokes an open export before dispatch and preserves early results", async () => {
  const f = scanFixture();
  await f.click();
  assert.equal(f.calls.length, 0);
  f.connect(1);
  const first = f.click();
  f.deliver(0);
  assert.equal(f.list.childNodes.length, 1);
  const displayed = f.header.textContent;
  const count = f.notices.length;
  f.calls[0].resolve();
  await first;
  assert.equal(f.header.textContent, displayed);
  assert.equal(f.notices.length, count);
  const saving = f.save();
  const next = f.click();
  assert.equal(f.list.childNodes.length, 0);
  assert.match(f.header.textContent, /UNAVAILABLE/);
  f.finish();
  await saving;
  assert.deepEqual(f.writes, []);
  f.calls[1].reject(new Error("synthetic transport detail"));
  await next;
  f.deliver(1);
  assert.equal(f.list.childNodes.length, 0);
  assert.deepEqual(f.notices.at(-1), ["DIAGNOSTIC REQUEST FAILED", "Could not request trouble codes.", "dtc-scan"]);
  const retry = f.click();
  assert.equal(f.calls.length, 3);
  f.calls[2].resolve();
  await retry;
  f.deliver(2);
  assert.equal(f.list.childNodes.length, 1);
});

test("a dispatch rejection cannot erase an accepted DTC result from the same request", async () => {
  const f = scanFixture();
  f.connect(1);
  const request = f.click();
  f.deliver(0);
  const header = f.header.textContent;
  const notices = f.notices.length;
  f.calls[0].reject(new Error("late rejection"));
  await request;
  assert.equal(f.list.childNodes.length, 1);
  assert.equal(f.header.textContent, header);
  assert.equal(f.notices.length, notices);
});

test("a late dispatch cannot notify or unlock a replacement session", async () => {
  for (const fail of [true, false]) {
    const f = scanFixture();
    f.connect(1);
    const old = f.click();
    f.connect(2);
    const current = f.click();
    assert.equal(f.calls.length, 2);
    const count = f.notices.length;
    if (fail) f.calls[0].reject(new Error("late"));
    else f.calls[0].resolve();
    await old;
    assert.equal(f.notices.length, count);
    f.deliver(0);
    assert.equal(f.list.childNodes.length, 0);
    const duplicate = f.click();
    assert.equal(f.calls.length, 2);
    await duplicate;
    f.calls[1].resolve();
    await current;
    f.deliver(1);
    assert.equal(f.list.childNodes.length, 1);
  }
});

test("DTC clear is a native disabled control with a visible explanation", () => {
  const button = html.match(/<button\b[^>]*\bid="dtc-clear-button"[^>]*>/s);
  assert.ok(button, "expected native DTC clear button");
  assert.match(button[0], /\bdisabled\b/);
  assert.match(button[0], /aria-describedby="dtc-clear-status"/);
  assert.match(html, /id="dtc-clear-status"[\s\S]*?temporarily unavailable/);
  assert.match(html, /<button\b[^>]*type="button"[^>]*id="dtc-scan-button"/);
  assert.match(html, /<button\b[^>]*type="button"[^>]*id="dtc-log-file"/);
  assert.match(html, /id="dtc-header"[^>]*role="status"/);
});

test("legacy optimistic clear flow cannot dispatch or mutate the list", () => {
  assert.doesNotMatch(main, /\bclearDtcs\b|\bdtcClearButton\b/);
  assert.doesNotMatch(features, /\bclearDtcs\b|["']clear-dtcs["']/);
  assert.doesNotMatch(features, /Cleared all pending diagnostic trouble codes/);
});

test("legacy backend clear event is not registered or dispatched", () => {
  assert.doesNotMatch(bridge, /\blisten_clear_dtcs\b|["']clear-dtcs["']/);
  assert.doesNotMatch(bridge, /\.clear_trouble_codes\s*\(/);
  assert.match(bridge, /listen_coalesced_context\(\s*window,\s*"get-dtcs"/);
});

test("settled IPC cannot admit another DTC request before the result is observed", async () => {
  const f = scanFixture();
  f.connect(1);
  const started = f.click();
  f.calls[0].resolve();
  await started;
  void f.click();
  assert.equal(f.calls.length, 1);
  f.deliver(0);
  assert.equal(f.list.childNodes.length, 1);
  const second = f.click();
  assert.equal(f.calls.length, 2);
  f.calls[1].resolve();
  await second;
  f.deliver(1);
  assert.equal(f.list.childNodes.length, 1);
});

test("DTC deadlines reject a late result before or after a delayed timer without exporting it", async () => {
  for (const phase of ["timer", "pending", "reply", "backend"]) {
    const f = scanFixture();
    f.connect(1);
    f.window.autoSaveCodes = true;
    const job = f.click();
    assert.equal(f.button.disabled, true);
    assert.equal(f.saveButton.hidden, true);
    assert.equal(f.cancel.hidden, false);
    assert.equal(f.clock.timers.size, 1);
    if (phase !== "pending") {
      f.calls[0].resolve();
      await job;
    }
    if (phase === "backend") f.deliver(0, { status: "expired" });
    else if (phase === "reply") {
      f.clock.delay(22000);
      f.deliver(0);
    } else f.clock.advance(22000);
    await job;
    f.deliver(0);
    f.calls[0].reject(new Error("late rejection"));
    assert.deepEqual(f.cancels, phase === "backend" ? [] : [f.calls[0].request]);
    assert.match(f.header.textContent, /UNAVAILABLE.*TIMED OUT/);
    assert.equal(f.list.childNodes.length, 0);
    assert.deepEqual(f.writes, []);
    assert.equal(f.button.disabled, false);
    assert.equal(f.saveButton.hidden, false);
    assert.equal(f.cancel.hidden, true);
    assert.equal(f.clock.timers.size, 0);
    assert.equal(f.calls.length, 1, "no automatic retries");
    const retry = f.click();
    f.deliver(0);
    assert.equal(f.list.childNodes.length, 0);
    f.deliver(1);
    await retry;
    assert.equal(f.list.childNodes.length, 1);
    assert.equal(f.writes.length, 1);
    assert.equal(f.clock.timers.size, 0);
  }
});

test("cancel is idempotent and only the pending page, source and request may produce DTC rows", async () => {
  const f = scanFixture();
  f.connect(7);
  f.window.autoSaveCodes = true;
  const job = f.click();
  const ticket = f.calls[0].request;
  assert.equal(ticket.pageId, testPageId);
  assert.equal(ticket.sourceGeneration, 0);
  assert.equal(ticket.request.sessionId, "7");
  f.cancel.click();
  f.cancel.click();
  await job;
  assert.deepEqual(f.cancels, [ticket]);
  assert.match(f.header.textContent, /CANCELLED/);
  f.deliver(0);
  assert.equal(f.list.childNodes.length, 0);
  assert.equal(f.clock.timers.size, 0);
  const retry = f.click();
  for (const bad of [{ pageId: null }, { pageId: "2".repeat(32) }, { sessionId: "8" },
    { sourceGeneration: 1 }, { sourceGeneration: "0" }, { requestId: ticket.request.requestId }]) {
    f.deliver(1, bad);
    assert.equal(f.button.disabled, true);
    assert.equal(f.list.childNodes.length, 0);
    assert.equal(f.writes.length, 0);
  }
  f.clock.delay(21999);
  f.deliver(1);
  f.deliver(1);
  await retry;
  assert.equal(f.writes.length, 1);
  assert.equal(f.list.childNodes.length, 1);
  assert.equal(f.clock.timers.size, 0);
});

test("unidentified DTC responses cannot produce a complete result or be exported", async () => {
  const f = scanFixture();
  f.connect(7);
  f.window.autoSaveCodes = true;
  for (const status of [undefined, "unknown", "complete", null]) {
    const job = f.click();
    f.deliver(f.calls.length - 1, { status });
    await job;
    assert.equal(f.list.childNodes.length, 0);
    assert.deepEqual(f.writes, []);
    assert.match(f.header.textContent, /UNAVAILABLE/);
    assert.equal(f.clock.timers.size, 0);
  }
});

test("the exported code, bytes, source and completion belong to the scan even after a label edit", async () => {
  const f = scanFixture();
  f.connect(8);
  const started = f.click();
  f.deliver(0);
  f.calls[0].resolve();
  await started;
  const row = f.list.childNodes[0];
  row.querySelector(".dtc-name").textContent = "P0300";
  row.querySelector(".dtc-description").textContent = "edited label";
  const saving = f.save();
  f.finish();
  await saving;
  assert.equal(f.writes.length, 1);
  const [exported] = JSON.parse(f.writes[0][1]);
  assert.equal(exported.name, "P0123");
  assert.equal(exported.description, "fixture [CONFIRMED]");
  assert.equal(exported.category, "P");
  assert.equal(exported.location, "Powertrain · ECU 7E8");
  assert.equal(exported.ecu, "7E8");
  assert.equal(exported.status, "confirmed");
  assert.equal(exported.service, "03");
  assert.equal(exported.completedAtUnixMs, 1700000000000);
  assert.deepEqual(exported.codeBytes, [1, 35]);
  assert.equal(exported.scanComplete, true);
  assert.equal(exported.reference.language, "en");
  assert.equal(exported.reference.source, "code-descriptions.sqlite");
  assert.equal(exported.reference.revisionSha256, "a".repeat(64));
  assert.doesNotMatch(f.writes[0][1], /edited label|P0300|sessionId|requestId|pageId|sourceGeneration/);
});
