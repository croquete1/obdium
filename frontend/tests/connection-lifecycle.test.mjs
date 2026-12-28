import { scanDriver } from "./diagnostic-fixture.mjs";
import { attemptFixture } from "./attempt-fixture.mjs";
import { createNotificationCenter } from "../scripts/notifications.mjs";
import { createCustomPids } from "../scripts/custom-pid.mjs";
import { createSessionModes } from "../scripts/session-modes.mjs";
import assert from "node:assert/strict";
import { test } from "node:test";
import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";
import { createTrackerRegistry, runConnectionQueries } from "../scripts/connection-lifecycle.mjs";
import { readPidCatalog } from "../scripts/pid-catalog.mjs";
import { validateDtcScan, describeDtcScan } from "../scripts/dtc-scan.mjs";
import { createDtcSessionGuard } from "../scripts/dtc-session.mjs";

test("a late listener registration is disposed and cannot replace its successor", () => {
  const registry = createTrackerRegistry();
  const first = registry.begin("rpm");
  const second = registry.begin("rpm");
  let released = 0;
  assert.equal(first.attach(() => released++), false);
  assert.equal(released, 1);
  assert.equal(first.isCurrent(), false);
  assert.equal(second.isCurrent(), true);
});

test("replacing a tracker disposes its timer and listener exactly once", () => {
  const registry = createTrackerRegistry();
  const calls = [];
  const first = registry.begin("rpm");
  first.attach(() => calls.push("listener"));
  first.attach(() => calls.push("timer"));
  const second = registry.begin("rpm");
  first.stop();
  assert.deepEqual(calls, ["timer", "listener"]);
  assert.equal(second.isCurrent(), true);
});

test("disconnect invalidates all pending registrations", () => {
  const registry = createTrackerRegistry();
  const first = registry.begin("rpm");
  const second = registry.begin("speed");
  let released = 0;
  second.attach(() => released++);
  registry.stopAll();
  registry.stopAll();
  assert.equal(first.attach(() => released++), false);
  assert.equal(second.isCurrent(), false);
  assert.equal(released, 2);
});

test("cleanup errors do not prevent other resources from being released", () => {
  const errors = [];
  const registry = createTrackerRegistry((error) => errors.push(error.message));
  const ticket = registry.begin("rpm");
  let released = false;
  ticket.attach(() => { released = true; });
  ticket.attach(() => { throw new Error("cleanup failed"); });
  registry.stopAll();
  assert.equal(released, true);
  assert.deepEqual(errors, ["cleanup failed"]);
});

test("async unlisten failures are observed even after a new selection takes over", async () => {
  const errors = [];
  const registry = createTrackerRegistry(error => errors.push(error.message));
  const retired = registry.begin("rpm");
  retired.attach(async () => { throw new Error("unlisten failed"); });
  const current = registry.begin("rpm");
  retired.attach(async () => { throw new Error("late cleanup failed"); });
  await Promise.resolve();
  assert.deepEqual(errors, ["unlisten failed", "late cleanup failed"]);
  assert.equal(current.isCurrent(), true);
  registry.stopAll();
});

test("one hundred reconnect cycles release every registered resource", () => {
  const registry = createTrackerRegistry();
  let released = 0;
  for (let i = 0; i < 100; i++) {
    const ticket = registry.begin("rpm");
    ticket.attach(() => released++);
    ticket.attach(() => released++);
    registry.stopAll();
    assert.equal(ticket.isCurrent(), false);
  }
  assert.equal(released, 200);
});

test("a missing or invalid session cannot dispatch initialization queries", async () => {
  for (const sessionId of [undefined, 7, "0", "07", "18446744073709551616"]) {
    await runConnectionQueries({
      sessionId, isCurrent: () => true, readiness: activeReadiness(),
      delay: async () => {}, emit: () => assert.fail("unscoped initialization"),
    });
  }
});

test("connection invalidation before first delay blocks both queries", async () => {
  const events = [];
  let current = true;
  await runConnectionQueries({
    sessionId: "7",
    readiness: activeReadiness(),
    isCurrent: () => current,
    delay: async () => { current = false; },
    emit: (event) => events.push(event),
    firstDelay: 7000,
  });
  assert.deepEqual(events, []);
});

test("connection invalidation between queries blocks the second query", async () => {
  const events = [];
  let current = true;
  await runConnectionQueries({
    sessionId: "7",
    readiness: activeReadiness(),
    isCurrent: () => current,
    delay: async (ms) => { if (ms === 2000) current = false; },
    emit: (event) => events.push(event),
    firstDelay: 15000,
  });
  assert.deepEqual(events, ["get-pids"]);
});

function activeReadiness() {
  const session = createDtcSessionGuard(undefined, () => "1".repeat(32));
  session.observe({ connected: true, sessionId: "7" });
  return session.readiness;
}

test("current connection dispatches both queries after original delays", async () => {
  const events = [];
  const delays = [];
  await runConnectionQueries({
    sessionId: "7",
    readiness: activeReadiness(),
    isCurrent: () => true,
    delay: async (ms) => { delays.push(ms); },
    emit: (event, request) => {
      if (event === "get-pids") assert.equal(request, "7");
      if (event === "get-readiness-tests") {
        assert.deepEqual(request, { sessionId: "7", requestId: "1".repeat(32) });
      }
      events.push(event);
    },
    firstDelay: 7000,
  });
  assert.deepEqual(delays, [7000, 2000]);
  assert.deepEqual(events, ["get-pids", "get-readiness-tests"]);
});

test("failed first dispatch propagates and does not send readiness request", async () => {
  const events = [];
  await assert.rejects(runConnectionQueries({
    sessionId: "7",
    readiness: activeReadiness(),
    isCurrent: () => true,
    delay: async () => {},
    emit: async (event) => {
      events.push(event);
      throw new Error("IPC failed");
    },
    firstDelay: 7000,
  }), /IPC failed/);
  assert.deepEqual(events, ["get-pids"]);
});

test("invalidation during in-flight dispatch prevents follow-up delay and request", async () => {
  const events = [];
  const delays = [];
  let current = true;
  await runConnectionQueries({
    sessionId: "7",
    readiness: activeReadiness(),
    isCurrent: () => current,
    delay: async (ms) => { delays.push(ms); },
    emit: async (event) => {
      events.push(event);
      await Promise.resolve();
      current = false;
    },
    firstDelay: 7000,
  });
  assert.deepEqual(events, ["get-pids"]);
  assert.deepEqual(delays, [7000]);
});

test("failure of readiness dispatch is observed by caller", async () => {
  const events = [];
  await assert.rejects(runConnectionQueries({
    sessionId: "7",
    readiness: activeReadiness(),
    isCurrent: () => true,
    delay: async () => {},
    emit: async (event) => {
      events.push(event);
      if (event === "get-readiness-tests") throw new Error("readiness IPC failed");
    },
    firstDelay: 7000,
  }), /readiness IPC failed/);
  assert.deepEqual(events, ["get-pids", "get-readiness-tests"]);
});

function vehicleFixture(overrides = {}) {
  const source = readFileSync(new URL("../scripts/events.js", import.meta.url), "utf8");
  const start = source.indexOf('window.addEventListener("measurement-source-changing"');
  const end = source.indexOf("const dtcScanButton =", start);
  const helpers = source.indexOf("let connectionGeneration = 0;");
  const statusEnd = source.indexOf('listen("update-pids",', helpers);
  assert.ok(start >= 0 && end > start && helpers > end && statusEnd > helpers);

  const dtcSession = createDtcSessionGuard();
  const handlers = new Map();
  const vin = { textContent: "VIN: ?????????????????" };
  const make = { textContent: "UNAVAILABLE" };
  const graphs = [];
  function node(tag) {
    return {
      tag, dataset: {}, childNodes: [], classList: { contains: () => false },
      appendChild(child) { this.childNodes.push(child); },
      replaceChildren(...children) { this.childNodes = children; },
      querySelector(selector) {
        return this.childNodes.find(child => child.tag === selector || "." + child.className === selector);
      },
      querySelectorAll: function () { return this.childNodes; },
    };
  }
  const dashboard = node("div");
  let next = 0;
  const requests = [];
  const customPids = createCustomPids({
    session: dtcSession, nextId: () => (++next).toString(16).padStart(32, "0"),
    schedule() {}, cancel() {},
    emit: async (name, payload) => { requests.push({ name, payload }); },
    clearCard(id) {
      dashboard.childNodes = dashboard.childNodes.filter(node => node.dataset.customPid !== id);
    },
  });
  const window = { connected: false, hideVin: false, addEventListener(name, fn) { handlers.set(name, fn); } };
  const element = {
    dataset: {}, style: {}, replaceChildren() {}, querySelectorAll: () => [],
    querySelector: () => ({ textContent: "CAN" }),
  };
  runInNewContext(source.slice(start, end) + "\n" + source.slice(helpers, statusEnd), {
    window, dtcSession, connectionAttempts: attemptFixture({ window }).controller, customPids, dtcReader: scanDriver(dtcSession).dtcReader, dismissNotification() {}, terminal: { reset() {} }, serialControls: { observe() {} }, listen: (name, fn) => handlers.set(name, fn),
    document: {
      querySelector: selector => selector === ".grid" ? dashboard : selector === ".vin" ? vin : make,
      querySelectorAll: () => dashboard.childNodes,
      getElementById: id => id === "dashboard-cards" ? dashboard : element,
      createElement: node,
      createTextNode: textContent => ({ textContent, nodeType: 3 }),
    },
    connectButton: {}, disconnectButton: {}, connectionLabel: {}, connectionIcon: {},
    syncUnitPreferences() {},
    sessionModes: createSessionModes({ session: dtcSession, document: { getElementById: () => ({ style: {} }) } }),
    cancelDisconnectConfirmation() {}, replaceReadinessSnapshot() {},
    resumeGraphTracking() {}, stopGraphTracking() {}, addNotification() {},
    saveConnectionConfig() {}, runConnectionQueries() {}, Node: { TEXT_NODE: 3 },
    emit(name, payload) { if (name === "update-graphs") graphs.push(payload); },
    ...overrides,
  });
  const status = (sessionId, connected) => handlers.get("connection-status")({
    payload: { sessionId, connected, requestMode: "live", sourceGeneration: 0, serialPort: "FAKE", baudRate: 38400, protocol: 6 },
  });
  const details = (sessionId, overrides = {}) => handlers.get("vehicle-details")({
    payload: { sessionId, vin: "A".repeat(17), make: "Make", model: "Model", ...overrides },
  });
  const card = (sessionId, overrides = {}) => handlers.get("update-card")({
    payload: { sessionId, sourceGeneration: 0, name: "Engine Speed", unit: "RPM", value: 0, ...overrides },
  });
  return { status, details, vin, make, window, handlers, dashboard, graphs, card, dtcSession, customPids, requests };
}

test("a retirement overtaking confirmation cannot resurrect its session or block a new one", async () => {
  const starts = [];
  const saved = [];
  const attempts = attemptFixture();
  const app = vehicleFixture({
    connectionAttempts: attempts.controller,
    runConnectionQueries({ sessionId }) { starts.push(sessionId); },
    saveConnectionConfig() { saved.push(structuredClone(app.window.connectionConfig)); },
  });
  const reply = (sessionId, requestId, port = "SIMULATED") => app.handlers.get("connection-status")({
    payload: {
      ticket: { pageGeneration: 3, requestId }, sessionId, connected: true,
      sourceGeneration: 0, requestMode: "live", serialPort: port, baudRate: 38400, protocol: 6,
    },
  });
  assert.equal(attempts.controller.activate(3), true);
  await attempts.controller.start(38400, "SIMULATED", 6);
  await app.status("10", false);
  assert.equal(attempts.controller.isPending(), true);
  await reply("10", 1);
  assert.equal(attempts.controller.isPending(), false);
  assert.equal(app.window.connected, false);
  assert.match(attempts.details.textContent, /ended before confirmation/);
  assert.deepEqual(starts, []);
  assert.deepEqual(saved, []);
  await attempts.controller.start(38400, "SIMULATED", 6);
  await reply("11", 1);
  await reply("11", 2, "OTHER");
  assert.equal(attempts.controller.isPending(), true);
  assert.deepEqual(saved, []);
  await reply("11", 2);
  assert.equal(app.dtcSession.activeSessionId(), "11");
  assert.deepEqual(starts, ["11"]);
  assert.deepEqual(saved, [{ serialPort: "SIMULATED", baudRate: 38400, protocol: 6 }]);
  assert.equal(attempts.timers.size, 0);
});

test("custom measurements cannot replace factory cards, leak into charts or survive a failed poll", async () => {
  const app = vehicleFixture();
  await app.status("10", true);
  const state = [];
  const editor = app.customPids.editor(value => state.push(value));
  const pid = { mode: "$01", pid: "0C", command: "010C", unit: "RPM", equation: "A", name: "Engine Speed" };
  await editor.track(pid);
  const ack = index => {
    const { request, rowId, sourceGeneration } = app.requests[index].payload;
    const token = { ...request, rowId, sourceGeneration };
    assert.equal(app.handlers.get("custom-pid-status")({ payload: { ...token, ok: true } }), true);
    return token;
  };
  const emit = payload => app.handlers.get("custom-pid-reading")({ payload });
  const first = ack(0);
  app.card("10", { value: 123 });
  const sample = { ...first, sequence: 1, status: "measurement", value: 321, unit: "RPM" };
  emit(sample);
  const cards = () => app.dashboard.childNodes;
  const text = i => cards()[i].querySelector(".value").childNodes[0].textContent;
  const unit = i => cards()[i].querySelector(".value").querySelector(".unit").textContent;
  assert.equal(cards().length, 2);
  assert.equal(text(0), "123 ");
  assert.equal(text(1), "321 ");
  assert.equal(cards()[1].querySelector("h3").textContent, "Engine Speed (custom)");
  assert.equal(app.graphs.length, 1);
  emit({ ...first, sequence: 2, status: "formulaError" });
  assert.equal(text(1), "— ");
  assert.equal(unit(1), "FORMULA ERROR");
  emit(sample);
  assert.equal(text(1), "— ");
  emit({ ...sample, sequence: 3, value: 0 });
  assert.equal(text(1), "0 ");
  assert.equal(unit(1), "RPM");
  app.window.obdViewPaused = true;
  emit({ ...first, sequence: 5, status: "timeout" });
  app.window.obdViewPaused = false;
  emit({ ...sample, sequence: 4 });
  assert.equal(text(1), "0 ");
  emit({ ...first, sequence: 6, status: "noData" });
  assert.equal(unit(1), "N/A");
  assert.equal(text(1), "— ");
  await editor.track(pid);
  assert.equal(cards().length, 1);
  const second = ack(1);
  emit({ ...sample, sequence: 7 });
  assert.equal(cards().length, 1);
  emit({ ...sample, ...second, sequence: 8 });
  assert.equal(cards().length, 2);
  await editor.remove();
  assert.equal(cards().length, 1);
  ack(2);
  emit({ ...sample, ...second, sequence: 9 });
  assert.equal(cards().length, 1);
  assert.equal(app.graphs.length, 1);
  assert.equal(state.at(-1).removed, true);
});

test("reconnect and replay reset custom registrations without discarding editor input", async () => {
  const app = vehicleFixture();
  let state;
  const editor = app.customPids.editor(value => { state = value; });
  const definition = { command: "010C", name: "Test" };
  await app.status("4", true);
  for (const transition of ["reconnect", "replay"]) {
    await editor.track(definition);
    assert.equal(state.waiting, true);
    const { request, rowId, sourceGeneration } = app.requests.at(-1).payload;
    const token = { ...request, rowId, sourceGeneration };
    if (transition === "reconnect") await app.status("5", true);
    else {
      app.dtcSession.suspendReadings();
      app.handlers.get("measurement-source-changing")();
      app.dtcSession.resumeReadings(1);
      app.handlers.get("measurement-source-ready")();
    }
    assert.equal(state.removed, false);
    assert.match(state.message, /source changed/);
    assert.equal(app.handlers.get("custom-pid-status")({ payload: { ...token, ok: true } }), false);
    app.handlers.get("custom-pid-reading")({ payload: {
      ...token, sequence: 1, status: "measurement", unit: "RPM", value: 99,
    } });
    assert.equal(app.dashboard.childNodes.length, 0);
  }
  assert.equal(app.requests.length, 2);
});

test("dimming and filtering never leave a retired measurement on a reactivated card", async () => {
  const app = vehicleFixture();
  await app.status("10", true);
  app.card("10", { value: 1101 });
  const card = app.dashboard.childNodes[0];
  const reading = () => card.querySelector(".value").childNodes[0].textContent;
  let dimmed = true;
  card.classList.contains = name => dimmed && name === "dimmed";
  app.card("10", { value: 1901 });
  dimmed = false;
  assert.equal(reading(), "1901 ");
  dimmed = true;
  app.card("10", { value: 0, unit: "NO DATA" });
  dimmed = false;
  assert.equal(reading(), "N/A ");
  app.card("10", { value: 0 });
  assert.equal(reading(), "0 ");
  assert.equal(app.dashboard.childNodes.length, 1);
  assert.deepEqual(app.graphs.map(sample => sample.value), [1101, 1901, 0, 0]);
});

test("resuming the dashboard waits for a new sample without reviving the held value", async () => {
  const app = vehicleFixture();
  const main = readFileSync(new URL("../scripts/main.js", import.meta.url), "utf8");
  const start = main.indexOf('pauseObdButton.addEventListener("click",');
  const end = main.indexOf("graphDropdowns.forEach(", start);
  assert.ok(start >= 0 && end > start);
  const status = {};
  const button = { addEventListener(type, fn) { this[type] = fn; } };
  runInNewContext(main.slice(start, end), {
    window: app.window, pauseObdButton: button, dashboardStatus: status,
    document: { querySelectorAll: () => app.dashboard.childNodes },
  });
  await app.status("10", true);
  app.card("10", { value: 1101 });
  const reading = app.dashboard.childNodes[0].querySelector(".value");
  const value = () => reading.childNodes[0].textContent;
  const unit = () => reading.querySelector(".unit").textContent;
  button.click();
  app.card("10", { value: 4401 });
  assert.equal(value(), "1101 ");
  assert.equal(button.textContent, "RESUME");
  const paused = status.textContent;
  button.click();
  assert.equal(button.textContent, "PAUSE");
  assert.equal(value(), "— ");
  assert.equal(unit(), "WAITING");
  assert.match(paused, /PAUSED/);
  app.card("9", { value: 77 });
  assert.equal(unit(), "WAITING");
  app.card("10", { value: 0 });
  assert.equal(value(), "0 ");
  assert.equal(unit(), "RPM");
  assert.deepEqual(app.graphs.map(sample => sample.value), [1101, 0]);
  assert.deepEqual(app.graphs.map(sample => sample.viewGeneration), [0, 2]);
});

test("explicit no-data readings never become zero or retain an old value", async () => {
  const app = vehicleFixture();
  await app.status("10", true);
  const reading = () => app.dashboard.childNodes[0].querySelector(".value");
  const value = () => reading().childNodes[0].textContent;
  app.card("10", { value: 1000 });
  assert.equal(value(), "1000 ");
  app.card("10", { unit: " no data ", value: 0 });
  assert.equal(value(), "N/A ");
  assert.equal(reading().querySelector(".unit").textContent, "");
  app.card("10", { value: 702 });
  app.card("10", { unit: "NO DATA", value: null });
  assert.equal(value(), "N/A ");
  app.card("10", { unit: "RPM", value: 0 });
  assert.equal(value(), "0 ");
  assert.equal(reading().querySelector(".unit").textContent, "RPM");
});

test("a delayed card never repopulates the dashboard or a chart after a source change", async () => {
  let cleared = 0;
  let stopped = 0;
  let resumed = 0;
  const app = vehicleFixture({
    replaceReadinessSnapshot(rows) { assert.equal(rows.length, 0); cleared++; },
    stopGraphTracking() { stopped++; },
    resumeGraphTracking() { resumed++; },
  });
  await app.status("3", true);
  app.card("3", { value: 123 });
  assert.equal(app.dashboard.childNodes.length, 1);
  assert.equal(app.graphs[0].sourceGeneration, 0);
  app.dtcSession.suspendReadings();
  app.handlers.get("measurement-source-changing")();
  app.card("3", { value: 555 });
  assert.equal(app.dashboard.childNodes.length, 0);
  assert.equal(stopped, 1);
  assert.equal(cleared, 2);
  app.dtcSession.resumeReadings(1);
  app.handlers.get("measurement-source-ready")();
  assert.equal(resumed, 1);
  for (const sourceGeneration of [0, undefined, "1", null, 2]) {
    app.card("3", { sourceGeneration, value: 222 });
  }
  assert.equal(app.dashboard.childNodes.length, 0);
  assert.equal(app.graphs.length, 1);
  app.card("3", { sourceGeneration: 1, value: 0 });
  assert.equal(app.dashboard.childNodes.length, 1);
  assert.equal(app.graphs[1].sourceGeneration, 1);
  assert.equal(app.graphs[1].value, 0);
});

test("replaced connections release both initialization timers without waiting for a tick", async () => {
  const timers = new Map();
  const dispatched = [];
  let nextTimer = 0;
  let request = 0;
  const dtcSession = createDtcSessionGuard(undefined, () => (++request).toString(16).padStart(32, "0"));
  const app = vehicleFixture({
    dtcSession,
    runConnectionQueries: options => runConnectionQueries({ ...options, readiness: dtcSession.readiness }),
    setTimeout(callback, ms) {
      timers.set(++nextTimer, { callback, ms });
      return nextTimer;
    },
    clearTimeout(id) { timers.delete(id); },
    emit(name, payload) { dispatched.push([name, payload.sessionId ?? payload]); },
  });
  const pending = [];
  for (let id = 1; id <= 100; id++) {
    pending.push(app.status(String(id), true));
    assert.equal(timers.size, 1);
    const first = timers.get(nextTimer);
    assert.equal(first.ms, 7000);
    if (id % 2 === 0) {
      timers.delete(nextTimer);
      first.callback();
      await new Promise(setImmediate);
      assert.equal(timers.get(nextTimer).ms, 2000);
    }
    await app.status(String(id), true);
    assert.equal(timers.size, 1);
  }
  await app.status("100", false);
  assert.equal(timers.size, 0);
  await Promise.all(pending);
  assert.deepEqual(dispatched, Array.from({ length: 50 }, (_, index) => ["get-pids", String((index + 1) * 2)]));
});

test("100 connection cycles only dispatch initialization for the current generation", async () => {
  const sent = [];
  const delayed = [];
  let sequence = 0;
  const dtcSession = createDtcSessionGuard(undefined, () => (++sequence).toString(16).padStart(32, "0"));
  const app = vehicleFixture({
    dtcSession,
    runConnectionQueries: options => runConnectionQueries({
      ...options,
      readiness: dtcSession.readiness,
      delay: () => new Promise(resolve => delayed.push(resolve)),
    }),
    emit(event, request) {
      sent.push([event, typeof request === "string" ? request : request.sessionId]);
    },
  });
  const expected = [];
  let retired;
  for (let cycle = 1; cycle <= 100; cycle++) {
    const id = String(cycle);
    const connection = app.status(id, true);
    await app.status(id, true);
    if (retired) {
      delayed.shift()();
      await retired;
      await app.status(String(cycle - 1), false);
      app.card(String(cycle - 1));
      assert.equal(app.dashboard.childNodes.length, 0);
      assert.equal(dtcSession.activeSessionId(), id);
    }
    assert.equal(delayed.length, 1);
    if (cycle % 3 !== 1) {
      delayed.shift()();
      // Drain the first dispatch before retiring the second delay.
      await new Promise(setImmediate);
      expected.push(["get-pids", id]);
      assert.equal(delayed.length, 1);
    }
    if (cycle % 3 === 0) {
      delayed.shift()();
      await connection;
      expected.push(["get-readiness-tests", id]);
      retired = null;
    } else {
      retired = connection;
    }
    await app.status(id, false);
    assert.equal(dtcSession.activeSessionId(), null);
  }
  delayed.shift()();
  await retired;
  assert.equal(delayed.length, 0);
  assert.deepEqual(sent, expected);
});

test("actual card listener rejects delayed events on both sides of reconnect, even while paused", async () => {
  const { status, dashboard, graphs, card, window } = vehicleFixture();
  const first = "9007199254740992";
  const second = "9007199254740993";
  card(first);
  assert.equal(graphs.length, 0);
  await status(first, true);
  card(first);
  assert.equal(dashboard.childNodes.length, 1);
  const reading = () => dashboard.childNodes[0].querySelector(".value").childNodes[0].textContent;
  assert.equal(reading(), "0 ");
  assert.equal(graphs[0].sessionId, first);
  card(first, { value: 712.25 });
  assert.equal(reading(), "712.25 ");
  window.obdViewPaused = true;
  await status(first, true);
  assert.equal(reading(), "712.25 ");
  await status(second, true);
  assert.equal(dashboard.childNodes.length, 0);
  card(second);
  assert.equal(dashboard.childNodes.length, 0);
  window.obdViewPaused = false;
  card(second, { unit: "NO DATA" });
  for (const id of [first, undefined, null, 2, "0" + second]) card(id, { value: 42 });
  for (const fields of [{ name: "" }, { name: 7 }, { value: "0" }, { value: Infinity },
    { name: "x".repeat(129) }, { unit: null }, { unit: "X\n" }]) card(second, fields);
  await status(first, false);
  assert.equal(reading(), "N/A ");
  assert.equal(graphs.length, 3);
  assert.equal(graphs[2].sessionId, second);
  card(second, { name: "Speed", value: 0.125, unit: "" });
  assert.equal(dashboard.childNodes.length, 2);
  assert.equal(graphs[3].value, 0.125);
  await status(second, false);
  card(second);
  assert.equal(dashboard.childNodes.length, 0);
  assert.equal(graphs.length, 4);
});

test("vehicle details cannot outlive their connection or replace a new vehicle", async () => {
  const app = vehicleFixture();
  app.details("1");
  assert.equal(app.make.textContent, "UNAVAILABLE");
  await app.status("1", true);
  app.details("1");
  assert.equal(app.make.textContent, "MAKE MODEL");
  assert.equal(app.vin.textContent, "VIN: " + "A".repeat(17));
  await app.status("1", true);
  assert.equal(app.make.textContent, "MAKE MODEL");
  await app.status("2", true);
  assert.equal(app.make.textContent, "UNAVAILABLE");
  assert.equal(app.vin.textContent, "VIN: ?????????????????");
  app.details("2", { vin: "B".repeat(17), model: "Second" });
  app.details("1");
  app.details("2", { model: "Unexpected duplicate" });
  await app.status("1", false);
  assert.equal(app.make.textContent, "MAKE SECOND");
  assert.equal(app.vin.textContent, "VIN: " + "B".repeat(17));
  await app.status("2", false);
  app.details("2");
  assert.equal(app.make.textContent, "UNAVAILABLE");
  assert.equal(app.vin.textContent, "VIN: ?????????????????");
});

test("vehicle details ignore old replies before the first result of each new connection", async () => {
  const app = vehicleFixture();
  for (let cycle = 1; cycle <= 100; cycle++) {
    const sessionId = String(cycle);
    await app.status(sessionId, true);
    app.details(String(cycle - 1), { model: "Retired" });
    assert.equal(app.make.textContent, "UNAVAILABLE");
    const vin = (cycle % 2 === 0 ? "A" : "B").repeat(17);
    app.details(sessionId, { vin, model: "Current" });
    assert.equal(app.vin.textContent, "VIN: " + vin);
    assert.equal(app.make.textContent, "MAKE CURRENT");
    await app.status(sessionId, false);
    app.details(sessionId, { vin });
    assert.equal(app.vin.textContent, "VIN: ?????????????????");
    assert.equal(app.make.textContent, "UNAVAILABLE");
  }
});

test("vehicle details require the active canonical session and valid fields", async () => {
  const app = vehicleFixture();
  await app.status("3", true);
  for (const id of [null, undefined, "03", 3, "4"]) app.details(id);
  for (const invalid of [
    { vin: "A".repeat(16) }, { vin: "I".repeat(17) }, { vin: null },
    { make: null }, { model: 3 }, { make: " " }, { model: "A".repeat(257) },
    { make: "Bad\nlabel" },
  ]) app.details("3", invalid);
  assert.equal(app.make.textContent, "UNAVAILABLE");
  assert.equal(app.vin.textContent, "VIN: ?????????????????");
});

test("vehicle details respect privacy changes and never restore a retired VIN", async () => {
  const app = vehicleFixture();
  const refresh = app.handlers.get("vin-privacy-changed");
  await app.status("9", true);
  delete app.window.hideVin;
  app.details("9");
  assert.equal(app.vin.textContent, "VIN: AAAAAA***********");
  app.window.hideVin = false;
  refresh();
  assert.equal(app.vin.textContent, "VIN: " + "A".repeat(17));
  app.window.hideVin = true;
  refresh();
  assert.equal(app.vin.textContent, "VIN: AAAAAA***********");
  await app.status("9", false);
  app.window.hideVin = false;
  refresh();
  assert.equal(app.vin.textContent, "VIN: ?????????????????");
});

test("actual status handler rejects unscoped failure and re-enables controls on confirmed retirement", async () => {
  const source = readFileSync(new URL("../scripts/events.js", import.meta.url), "utf8");
  const start = source.indexOf("let connectionGeneration = 0;");
  const end = source.indexOf('listen("update-pids",', start);
  assert.ok(start >= 0 && end > start);
  for (const connected of [false, true]) {
    const fixture = connected ? disconnectFixture(async () => {}) : null;
    const notices = fixture?.notices ?? [];
    const connectButton = fixture?.connectButton ?? { disabled: true };
    const disconnectButton = fixture?.disconnectButton ?? { disabled: true };
    const recordResponses = { disabled: false };
    const replayResponses = { disabled: false };
    const demoStatus = { style: { display: "flex" } };
    const connectionLabel = { textContent: "" };
    const connectionIcon = { src: "" };
    const status = { textContent: "" };
    const window = fixture?.window ?? { connected };
    const dtcSession = fixture?.dtcSession ?? createDtcSessionGuard();
    if (fixture) {
      dtcSession.observe({ connected: true, sessionId: "2" });
      await fixture.disconnect();
      assert.equal(fixture.timers.size, 1);
    }
    let cancelled = 0;
    let stopped = 0;
    let handler;
    const dtcList = { children: ["stale row"], replaceChildren() { this.children = []; } };
    const dtcHeader = { textContent: "DIAGNOSTIC TROUBLE CODES (1)" };
    const elements = {
      "dtc-list": dtcList, "dtc-header": dtcHeader, "demo-status": demoStatus,
      "record-responses": recordResponses, "replay-responses": replayResponses,
    };
    const sessionModes = createSessionModes({
      session: dtcSession, document: { getElementById: id => elements[id] ?? {} },
    });
    runInNewContext(source.slice(start, end), {
      window, dtcSession, sessionModes, connectButton, disconnectButton, connectionLabel, connectionIcon,
      connectionAttempts: attemptFixture({ window }).controller,
      syncUnitPreferences() {},
      document: {
        querySelector: () => ({ textContent: "" }),
        querySelectorAll: () => [],
        getElementById: (id) => elements[id] ?? ({ ...status, replaceChildren() {}, querySelectorAll: () => [] }),
      },
      replaceReadinessSnapshot() {},
      customPids: { sync() {} }, dtcReader: scanDriver(dtcSession).dtcReader, dismissNotification() {}, terminal: { reset() {} }, serialControls: { observe() {} },
      cancelDisconnectConfirmation() {
        cancelled++;
        fixture?.cancelConfirmation();
      },
      stopGraphTracking() { stopped++; },
      addNotification: (...args) => notices.push(args),
      listen(name, callback) {
        assert.equal(name, "connection-status");
        handler = callback;
      },
    });
    assert.equal(typeof handler, "function");
    if (fixture) {
      await handler({ payload: { connected: false, sessionId: "1", message: "Old session" } });
      await handler({ payload: { connected: true, sessionId: "2", message: "Duplicate", requestMode: "live", sourceGeneration: 0, serialPort: "COM1", baudRate: 38400, protocol: 6 } });
      assert.equal(cancelled, 0);
      assert.equal(fixture.timers.size, 1);
      assert.equal(window.connected, true);
    }
    await handler({ payload: { connected: false, sessionId: null, message: "Unscoped failure" } });
    assert.equal(cancelled, 0);
    assert.equal(stopped, 0);
    assert.equal(connectButton.disabled, true);
    assert.deepEqual(notices, []);
    await handler({ payload: { connected: false, sessionId: "2", message: "Connection ended" } });
    assert.equal(cancelled, 1);
    if (fixture) assert.equal(fixture.timers.size, 0);
    assert.equal(window.connected, false);
    assert.equal(connectButton.disabled, false);
    assert.equal(disconnectButton.disabled, true);
    assert.equal(recordResponses.disabled, true);
    assert.equal(replayResponses.disabled, true);
    assert.equal(demoStatus.style.display, "none");
    assert.equal(stopped, 1);
    assert.deepEqual(dtcList.children, []);
    assert.equal(dtcHeader.textContent, "DIAGNOSTIC TROUBLE CODES (UNAVAILABLE)");
    assert.deepEqual(notices, [[connected ? "DISCONNECTED FROM ELM" : "CONNECTION NOT ESTABLISHED", "Connection ended", "connection"]]);
  }
});


function connectFixture(emit) {
  const source = readFileSync(new URL("../scripts/features.js", import.meta.url), "utf8");
  const start = source.indexOf("let connectionAttempt = 0;");
  const end = source.indexOf("export async function disconnectElm", start);
  assert.ok(start >= 0 && end > start);
  const window = { connected: false };
  const connectButton = { disabled: false };
  const notices = [];
  const attempts = attemptFixture({ window, connectButton, notices, emit });
  attempts.controller.activate(1);
  const context = {
    connectionAttempts: attempts.controller, window, connectButton, emit,
    addNotification: (...args) => notices.push(args),
    console: { error() {} },
  };
  runInNewContext(source.slice(start, end).replace("export async function", "async function") + "\nthis.connectElm = connectElm;", context);
  return { ...attempts, connect: context.connectElm };
}

test("only automatic connection attempts carry the current page grant", async () => {
  const page = "a".repeat(32);
  const sent = [];
  const fixture = connectFixture((name, data) => sent.push([name, structuredClone(data)]));
  await fixture.connect("38400", "SIMULATED", 0, page);
  await fixture.connect("38400", "SIMULATED", 0);
  assert.equal(sent.length, 1, "manual attempt cannot overtake automatic startup");
  fixture.controller.decline({ ticket: sent[0][1].ticket, reason: "missing" });
  await fixture.connect("38400", "SIMULATED", 0);
  const target = { baudRate: 38400, serialPort: "SIMULATED", protocol: 0 };
  assert.deepEqual(sent, [
    ["connect-elm", { ...target, automaticPage: page, ticket: { pageGeneration: 1, requestId: 1 } }],
    ["connect-elm", { ...target, ticket: { pageGeneration: 1, requestId: 2 } }],
  ]);
});

test("rejected connect dispatch restores controls and reports failure", async () => {
  const fixture = connectFixture(async () => { throw new Error("IPC rejected"); });
  await fixture.connect("38400", "COM1", "0");
  assert.equal(fixture.connectButton.disabled, false);
  assert.equal(fixture.window.connected, false);
  assert.equal(fixture.notices.length, 1);
});

test("successful dispatch leaves controls pending until backend status", async () => {
  const fixture = connectFixture(async () => {});
  await fixture.connect("38400", "COM1", "0");
  assert.equal(fixture.connectButton.disabled, true);
  assert.equal(fixture.window.connected, false);
  assert.equal(fixture.notices.length, 0);
});

test("late rejection cannot unlock a newer pending connection attempt", async () => {
  let rejectFirst;
  let calls = 0;
  const fixture = connectFixture(() => {
    if (++calls === 1) return new Promise((_, reject) => { rejectFirst = reject; });
    return Promise.resolve();
  });
  const first = fixture.connect("38400", "COM1", "0");
  fixture.advance(40_000);
  assert.equal(fixture.notices.length, 1);
  assert.match(fixture.notices.pop()[0], /UNCERTAIN/);
  await fixture.connect("38400", "COM2", "0");
  assert.equal(fixture.calls.filter(([name]) => name === "connect-elm").length, 2);
  rejectFirst(new Error("old request rejected"));
  await first;
  assert.equal(fixture.connectButton.disabled, true);
  assert.equal(fixture.notices.length, 0);
});

test("rejection after backend reports a connected session cannot unlock controls", async () => {
  let rejectDispatch;
  const fixture = connectFixture(() => new Promise((_, reject) => { rejectDispatch = reject; }));
  const pending = fixture.connect("38400", "COM1", "0");
  fixture.window.connected = true;
  rejectDispatch(new Error("late rejection"));
  await pending;
  assert.equal(fixture.connectButton.disabled, true);
  assert.equal(fixture.notices.length, 0);
});

function disconnectFixture(emit) {
  const source = readFileSync(new URL("../scripts/features.js", import.meta.url), "utf8");
  const start = source.indexOf("let connectionAttempt = 0;");
  const end = source.indexOf("export function clearObdView", start);
  assert.ok(start >= 0 && end > start);
  const window = { connected: true };
  const connectButton = { disabled: true };
  const disconnectButton = { disabled: false };
  const notices = [];
  const dtcSession = createDtcSessionGuard();
  dtcSession.observe({ connected: true, sessionId: "1" });
  const timers = new Map();
  let nextTimer = 0;
  const attempts = attemptFixture({ window, connectButton, notices, emit });
  attempts.controller.activate(1);
  const context = {
    connectionAttempts: attempts.controller, window, connectButton, disconnectButton, emit, dtcSession,
    setTimeout: (callback, delay) => {
      const id = ++nextTimer;
      timers.set(id, { callback, delay });
      return id;
    },
    clearTimeout: id => timers.delete(id),
    addNotification: (...args) => notices.push(args),
    console: { error() {} },
  };
  runInNewContext(
    source.slice(start, end).replaceAll("export async function", "async function")
      .replaceAll("export function", "function") +
      "\nthis.connectElm = connectElm; this.disconnectElm = disconnectElm; this.cancelDisconnectConfirmation = cancelDisconnectConfirmation;",
    context,
  );
  return {
    connect: context.connectElm, disconnect: context.disconnectElm,
    window, connectButton, disconnectButton, notices, dtcSession, timers,
    cancelConfirmation: context.cancelDisconnectConfirmation,
    expireConfirmation() {
      assert.equal(timers.size, 1);
      const [id, timer] = timers.entries().next().value;
      assert.equal(timer.delay, 30_000);
      timers.delete(id);
      timer.callback();
    },
  };
}

test("disconnect rejection restores retry controls without claiming disconnection", async () => {
  const events = [];
  const fixture = disconnectFixture(async (event, sessionId) => {
    events.push([event, sessionId]);
    throw new Error("IPC rejected");
  });
  await fixture.disconnect();
  assert.deepEqual(events, [["disconnect-elm", "1"]]);
  assert.equal(fixture.window.connected, true);
  assert.equal(fixture.connectButton.disabled, true);
  assert.equal(fixture.disconnectButton.disabled, false);
  assert.equal(fixture.notices.length, 1);
});

test("successful disconnect dispatch waits for backend and blocks duplicates", async () => {
  const events = [];
  let resolveDispatch;
  const fixture = disconnectFixture((event, sessionId) => {
    events.push([event, sessionId]);
    return new Promise((resolve) => { resolveDispatch = resolve; });
  });
  const pending = fixture.disconnect();
  assert.equal(fixture.disconnectButton.disabled, true);
  await fixture.disconnect();
  assert.deepEqual(events, [["disconnect-elm", "1"]]);
  resolveDispatch();
  await pending;
  assert.equal(fixture.window.connected, true);
  assert.equal(fixture.disconnectButton.disabled, true);
  assert.equal(fixture.notices.length, 0);
});

test("late disconnect rejection cannot change an already disconnected session", async () => {
  let rejectDispatch;
  const fixture = disconnectFixture(() => new Promise((_, reject) => { rejectDispatch = reject; }));
  const pending = fixture.disconnect();
  fixture.window.connected = false;
  fixture.connectButton.disabled = false;
  rejectDispatch(new Error("late rejection"));
  await pending;
  assert.equal(fixture.connectButton.disabled, false);
  assert.equal(fixture.disconnectButton.disabled, true);
  assert.equal(fixture.notices.length, 0);
  await fixture.disconnect();
});

test("late disconnect rejection cannot unlock a newer session's pending disconnect", async () => {
  const rejects = [];
  const fixture = disconnectFixture((event) => event === "disconnect-elm"
    ? new Promise((_, reject) => rejects.push(reject))
    : Promise.resolve());
  const old = fixture.disconnect();
  fixture.window.connected = false;
  await fixture.connect("38400", "COM2", "0");
  fixture.window.connected = true;
  fixture.dtcSession.observe({ connected: true, sessionId: "2" });
  fixture.disconnectButton.disabled = false;
  const current = fixture.disconnect();
  rejects[0](new Error("old request rejected"));
  await old;
  assert.equal(fixture.disconnectButton.disabled, true);
  assert.equal(fixture.notices.length, 0);
  rejects[1](new Error("current request rejected"));
  await current;
  assert.equal(fixture.disconnectButton.disabled, false);
  assert.equal(fixture.notices.length, 1);
});

test("disconnect without an accepted session never dispatches", async () => {
  const fixture = disconnectFixture(() => assert.fail("unexpected disconnect"));
  fixture.dtcSession.observe({ connected: false, sessionId: "1" });
  await fixture.disconnect();
  assert.equal(fixture.disconnectButton.disabled, false);
});

test("late disconnect rejection cannot unlock a replacement without a new connect attempt", async () => {
  const events = [];
  const rejects = [];
  const fixture = disconnectFixture((event, sessionId) => {
    events.push([event, sessionId]);
    return new Promise((_, reject) => rejects.push(reject));
  });
  const old = fixture.disconnect();
  fixture.dtcSession.observe({ connected: true, sessionId: "2" });
  fixture.disconnectButton.disabled = false;
  const current = fixture.disconnect();
  assert.deepEqual(events, [["disconnect-elm", "1"], ["disconnect-elm", "2"]]);
  rejects[0](new Error("old rejection"));
  await old;
  assert.equal(fixture.disconnectButton.disabled, true);
  assert.equal(fixture.notices.length, 0);
  rejects[1](new Error("current rejection"));
  await current;
  assert.equal(fixture.disconnectButton.disabled, false);
  assert.equal(fixture.notices.length, 1);
});

test("missing disconnect confirmation unlocks only a manual retry", async () => {
  const events = [];
  const fixture = disconnectFixture(async (event, id) => events.push([event, id]));
  await fixture.disconnect();
  assert.equal(fixture.disconnectButton.disabled, true);
  fixture.expireConfirmation();
  assert.equal(fixture.window.connected, true);
  assert.equal(fixture.connectButton.disabled, true);
  assert.equal(fixture.disconnectButton.disabled, false);
  assert.equal(fixture.notices[0][0], "DISCONNECTION NOT CONFIRMED");
  assert.equal(fixture.notices[0][2], "connection");
  assert.deepEqual(events, [["disconnect-elm", "1"]]);
  await fixture.disconnect();
  assert.deepEqual(events, [["disconnect-elm", "1"], ["disconnect-elm", "1"]]);
  assert.equal(fixture.timers.size, 1);
});

test("late dispatch rejection after deadline cannot unlock a retry of the same session", async () => {
  const rejects = [];
  const fixture = disconnectFixture(() => new Promise((_, reject) => rejects.push(reject)));
  const first = fixture.disconnect();
  fixture.expireConfirmation();
  const second = fixture.disconnect();
  rejects[0](new Error("late rejection"));
  await first;
  assert.equal(fixture.disconnectButton.disabled, true);
  assert.equal(fixture.notices.length, 1);
  assert.equal(fixture.timers.size, 1);
  rejects[1](new Error("current rejection"));
  await second;
  assert.equal(fixture.disconnectButton.disabled, false);
  assert.equal(fixture.notices.length, 2);
  assert.equal(fixture.timers.size, 0);
});

test("accepted connection transition cancels the outstanding deadline", async () => {
  const fixture = disconnectFixture(async () => {});
  await fixture.disconnect();
  const timer = fixture.timers.values().next().value;
  fixture.dtcSession.observe({ connected: false, sessionId: "1" });
  fixture.window.connected = false;
  fixture.cancelConfirmation();
  assert.equal(fixture.timers.size, 0);
  // Even a callback already queued before cancellation is harmless.
  timer.callback();
  assert.equal(fixture.disconnectButton.disabled, true);
  assert.equal(fixture.notices.length, 0);
  const source = readFileSync(new URL("../scripts/events.js", import.meta.url), "utf8");
  assert.match(source, /if \(transition === "ignore" \|\| transition === "duplicate"\) return;\s*cancelDisconnectConfirmation\(\);/);
});

test("stale deadline cannot modify a replacement session", async () => {
  const fixture = disconnectFixture(async () => {});
  await fixture.disconnect();
  const old = fixture.timers.values().next().value;
  fixture.dtcSession.observe({ connected: true, sessionId: "2" });
  fixture.cancelConfirmation();
  fixture.disconnectButton.disabled = false;
  await fixture.disconnect();
  old.callback();
  assert.equal(fixture.disconnectButton.disabled, true);
  assert.equal(fixture.notices.length, 0);
  assert.equal(fixture.timers.size, 1);
});

test("notification messages are rendered as literal text, not HTML", () => {
  const source = readFileSync(new URL("../scripts/features.js", import.meta.url), "utf8");
  const start = source.indexOf("const notifications = createNotificationCenter");
  const end = source.indexOf("export function listenExpandPID", start);
  assert.ok(start >= 0 && end > start);
  const fields = new Map([
    [".notification-title", { textContent: "" }],
    [".notification-desc", { textContent: "" }],
    [".notification-close", { addEventListener() {}, setAttribute() {} }],
  ]);
  const notification = {
    innerHTML: "", toggleAttribute() {}, contains: () => false, addEventListener() {},
    style: {},
    querySelector: (selector) => fields.get(selector),
    remove() {},
  };
  const container = {
    children: [],
    appendChild(node) { this.children.push(node); },
  };
  const timers = [];
  const context = {
    window: { hideNotifications: false, matchMedia: () => ({ matches: false }) },
    createNotificationCenter: options => createNotificationCenter({
      ...options, schedule: context.setTimeout, cancel() {}, now: () => 0,
    }),
    console: { log() {} },
    document: {
      getElementById: () => container,
      createElement: () => notification,
    },
    setTimeout: (callback, delay) => { timers.push({ callback, delay }); },
  };
  runInNewContext(
    source.slice(start, end).replaceAll("export ", "") +
      "\nthis.addNotification = addNotification;",
    context,
  );
  const title = "<b>Adapter</b>";
  const description = "<img src=x onerror=alert(1)>";
  context.addNotification(title, description);
  assert.equal(container.children.length, 1);
  assert.equal(fields.get(".notification-title").textContent, title);
  assert.equal(fields.get(".notification-desc").textContent, description);
  assert.ok(!notification.innerHTML.includes(title));
  assert.ok(!notification.innerHTML.includes(description));
  assert.equal(timers[0].delay, 6000);
  timers[0].callback();
  assert.equal(notification.style.transition, "opacity 0.2s");
  assert.equal(timers[1].delay, 200);
});

test("actual PID catalog listener deduplicates valid snapshots, rejects malformed and disconnected data, and renders literal values", () => {
  const source = readFileSync(new URL("../scripts/events.js", import.meta.url), "utf8");
  const helperStart = source.indexOf("let lastPidCatalogSignature = null;");
  const helperEnd = source.indexOf('listen("connection-status"', helperStart);
  const start = source.indexOf('listen("update-pids",');
  const end = source.indexOf("const dtcList", start);
  assert.ok(helperStart >= 0 && helperEnd > helperStart && start >= 0 && end > start);
  function receive(pids, sessionId = "2", overrides = {}) {
    const support = new Map([[true, "reported_supported"], [false, "reported_unsupported"]]);
    const report = {
      reportedProtocol: 6, continuationPending: false,
      ecus: [{
        source: { kind: "can11", identifier: 0x7E8 },
        pids: pids.map(item => ({ pid: Number.parseInt(item.pid, 16), support: support.get(item.supported) })),
      }],
    };
    handler({ payload: {
      sessionId, pids: pids.map(({ supported, ...metadata }) => metadata), report, ...overrides,
    } });
  }
  const custom = { custom: true };
  const rows = [custom];
  const header = { textContent: "" };
  const list = {
    querySelectorAll: () => rows.filter(row => !row.custom),
    appendChild: row => rows.push(row),
  };
  const window = { connected: true };
  const graphOptions = [];
  const resumed = [];
  const notifications = [];
  let handler;
  const dtcSession = createDtcSessionGuard();
  dtcSession.observe({ connected: true, sessionId: "2" });
  const context = {
    window, dtcSession, readPidCatalog,
    listen(name, callback) {
      assert.equal(name, "update-pids");
      handler = callback;
    },
    document: {
      querySelectorAll: () => [],
      getElementById: id => id === "pid-list" ? list : header,
      createElement() {
        const name = { textContent: "" };
        const container = { style: {} };
        const sources = { textContent: "" };
        const values = Array.from({ length: 5 }, () => ({ textContent: "" }));
        const row = {
          dataset: {}, innerHTML: "",
          querySelector: selector => selector === ".name" ? name : selector === ".pid-sources" ? sources : container,
          querySelectorAll: () => values,
          remove() { rows.splice(rows.indexOf(row), 1); },
        };
        return row;
      },
    },
    listenExpandPID() {}, addNotification: (...args) => notifications.push(args),
    stopGraphTracking() {}, resumeGraphTracking: rows => resumed.push(rows),
    addGraphDropdownOption: (...args) => graphOptions.push(args),
  };
  runInNewContext(source.slice(helperStart, helperEnd) + "\n" +
    source.slice(start, end) + "\nthis.clear = clearPidCatalog;", context);
  const entry = {
    mode: "01", pid: "0C", supported: true,
    pidName: "<img src=x onerror=alert(1)>", unit: "rpm", formula: "<b>A</b>",
  };
  receive([entry]);
  assert.equal(rows.length, 2);
  assert.equal(rows[1].querySelector(".name").textContent, "[SUPPORTED]  " + entry.pidName.toUpperCase());
  assert.equal(rows[1].querySelectorAll(".pid-value")[3].textContent, entry.formula);
  assert.doesNotMatch(rows[1].innerHTML, /onerror|<b>A|remove-pid/);
  assert.equal(rows[1].querySelector(".arrow-icon").ariaLabel, "PID 0C " + entry.pidName + " SUPPORTED");
  assert.match(rows[1].innerHTML, /aria-expanded="false"/);
  assert.equal(header.textContent, "VIEW PIDS (1)");
  assert.equal(graphOptions.length, 1);
  assert.equal(notifications.length, 1);
  assert.equal(resumed.at(-1)[0].pid, "0C");
  const firstRow = rows[1];
  for (const id of ["1", 2, "02", null]) {
    receive([], id);
    receive([{ ...entry, supported: false }], id);
  }
  handler({ payload: [] });
  handler({ payload: { pids: [] } });
  assert.equal(rows[1], firstRow);
  receive([{ ...entry }]);
  assert.equal(rows[1], firstRow);
  assert.equal(graphOptions.length, 1);
  assert.equal(notifications.length, 1);
  receive([{ ...entry, supported: false }]);
  assert.notEqual(rows[1], firstRow);
  assert.equal(rows[1].querySelector(".name").textContent, "[UNSUPPORTED]  " + entry.pidName.toUpperCase());
  assert.equal(rows[1].querySelector(".pid-sources").textContent, "CAN11 7E8 UNSUPPORTED");
  assert.equal(notifications.length, 2);
  assert.equal(graphOptions.length, 1);
  assert.equal(resumed.at(-1).length, 0);
  receive([entry, { ...entry, supported: "true" }]);
  assert.deepEqual(rows, [custom]);
  assert.equal(header.textContent, "VIEW PIDS (UNAVAILABLE)");
  assert.equal(graphOptions.length, 1);
  assert.equal(resumed.at(-1).length, 0);
  assert.equal(notifications.length, 2);
  receive([{ ...entry, supported: false }]);
  assert.equal(notifications.length, 3);
  receive([]);
  assert.deepEqual(rows, [custom]);
  assert.equal(header.textContent, "VIEW PIDS (UNAVAILABLE)");
  receive([{ ...entry, supported: false }]);
  assert.equal(notifications.length, 4);
  context.clear();
  window.connected = false;
  receive([entry]);
  assert.deepEqual(rows, [custom]);
  assert.equal(header.textContent, "VIEW PIDS (UNAVAILABLE)");
  assert.equal(graphOptions.length, 1);
  assert.equal(notifications.length, 4);
  window.connected = true;
  receive([{ ...entry, supported: false }]);
  assert.equal(graphOptions.length, 1);
  assert.equal(notifications.length, 5);
  receive([entry], "2", { report: undefined, failure: "timeout" });
  assert.equal(rows[1].querySelector(".name").textContent, "[UNKNOWN]  " + entry.pidName.toUpperCase());
  assert.equal(header.textContent, "VIEW PIDS (SUPPORT UNAVAILABLE)");
  assert.equal(rows[1].querySelector(".pid-sources").textContent, "TIMEOUT");
  assert.equal(resumed.at(-1).length, 0);
  receive([entry, { ...entry, pid: "0D", pidName: " " + entry.pidName.toUpperCase() }]);
  assert.equal(rows.length, 3);
  assert.equal(resumed.at(-1).length, 0);
  assert.equal(graphOptions.length, 1);
  const report = {
    reportedProtocol: 6, continuationPending: false, ecus: [
      { source: { kind: "can11", identifier: 0x7E8 }, pids: [{ pid: 12, support: "reported_supported" }] },
      { source: { kind: "can11", identifier: 0x7E9 }, pids: [{ pid: 12, support: "reported_unsupported" }] },
    ],
  };
  receive([entry], "2", { report });
  assert.match(rows[1].querySelector(".name").textContent, /^\[MIXED\]/);
  assert.equal(rows[1].querySelector(".pid-sources").textContent, "CAN11 7E8 SUPPORTED · CAN11 7E9 UNSUPPORTED");
  assert.equal(resumed.at(-1).length, 1);
  const mixed = rows[1];
  report.ecus[1].source.identifier = 0x7EA;
  receive([entry], "2", { report });
  assert.notEqual(rows[1], mixed);
  assert.match(rows[1].querySelector(".pid-sources").textContent, /7EA/);
  receive([entry], "1", { report: null });
  assert.match(rows[1].querySelector(".pid-sources").textContent, /7EA/);
  receive([entry], "2", { report: { ...report, continuationPending: true } });
  assert.deepEqual(rows, [custom]);

  // DEMO MODE has no ECU inventory. Its choices are manual and clearly simulated.
  const unprobed = { report: undefined, failure: "unavailable" };
  const options = graphOptions.length;
  dtcSession.observe({ connected: true, sessionId: "3", serialPort: "DEMO MODE" });
  receive([entry], "3", unprobed);
  assert.equal(graphOptions.length, options + 1);
  assert.equal(graphOptions.at(-1)[4], true);
  assert.equal(resumed.at(-1).length, 0);
  assert.match(rows[1].querySelector(".name").textContent, /^\[UNKNOWN\]/);
  assert.equal(header.textContent, "VIEW PIDS (DEMO MODE)");
  receive([entry, { ...entry, pid: "0D" }], "3", unprobed);
  assert.equal(graphOptions.length, options + 1);
  dtcSession.observe({ connected: true, sessionId: "4", serialPort: "FAKE" });
  dtcSession.observe({ connected: true, sessionId: "3", serialPort: "DEMO MODE" });
  receive([entry], "4", unprobed);
  assert.equal(graphOptions.length, options + 1);
  assert.equal(header.textContent, "VIEW PIDS (SUPPORT UNAVAILABLE)");
});

test("actual connection status clears catalog on both transitions", () => {
  const source = readFileSync(new URL("../scripts/events.js", import.meta.url), "utf8");
  assert.match(source, /window\.connected = true;[\s\S]*?clearPidCatalog\(\);\s*const generation/);
  assert.match(source, /window\.connected = false;[\s\S]*?clearPidCatalog\(\);\s*connectionGeneration\+\+/);
});

test("DTC display resets on both observed connection transitions", () => {
  const source = readFileSync(new URL("../scripts/events.js", import.meta.url), "utf8");
  assert.match(source, /window\.connected = true;[\s\S]*?clearDtcDisplay\(\);\s*clearPidCatalog\(\);/);
  assert.match(source, /window\.connected = false;[\s\S]*?clearDtcDisplay\(\);\s*clearPidCatalog\(\);/);
});

test("typed DTC rendering failure invalidates the previous batch and permits recovery", () => {
  const source = readFileSync(new URL("../scripts/events.js", import.meta.url), "utf8");
  const helper = source.indexOf("function clearDtcDisplay()");
  const helperEnd = source.indexOf('listen("connection-status"', helper);
  const start = source.indexOf('const dtcList = document.getElementById("dtc-list")');
  const end = source.indexOf('listen("update-serial-ports"', start);
  assert.ok(helper >= 0 && helperEnd > helper && start >= 0 && end > start);
  const rows = [];
  const header = { textContent: "" };
  const list = {
    replaceChildren(...next) { rows.splice(0, rows.length, ...next); },
  };
  const summary = {};
  const exports = [];
  const errors = [];
  const notices = [];
  const failure = new Error("synthetic row construction failure");
  let created = 0;
  let failAt = -1;
  let sequence = 0;
  const dtcSession = createDtcSessionGuard(() => (++sequence).toString(16).padStart(32, "0"));
  dtcSession.observe({ connected: true, sessionId: "1" });
  let handler;
  const { dtcReader, reply } = scanDriver(dtcSession);
  function deliver(scan) {
    handler({ payload: reply(scan) });
  }
  runInNewContext(source.slice(helper, helperEnd) + "\n" + source.slice(start, end), {
    window: { connected: true, autoSaveCodes: true },
    dtcSession, dtcReader, validateDtcScan, describeDtcScan, dismissNotification() {},
    document: {
      getElementById: id => id === "dtc-list" ? list : id === "dtc-service-summary" ? summary : header,
      createElement() {
        if (++created === failAt) throw failure;
        const fields = Object.fromEntries(["category", "name", "location", "description"]
          .map(key => [".dtc-" + key, { textContent: "" }]));
        return { innerHTML: "", querySelector: key => fields[key] };
      },
    },
    listen(name, callback) {
      assert.equal(name, "update-dtcs");
      handler = callback;
    },
    exportDtcs: auto => exports.push(auto),
    addNotification: (...args) => notices.push(args),
    console: { error: (...args) => errors.push(args) },
  });
  const code = { name: "P0123", category: "P", location: "Powertrain",
    description: "fixture", status: "confirmed", ecu: "7E8" };
  const services = ["confirmed", "pending", "permanent"].map(service =>
    ({ service, outcome: "read", ecus: 1, detail: "" }));
  const payload = { codes: [code, { ...code, name: "P0124" }], services };

  deliver({ codes: [code], services });
  assert.equal(rows.length, 1);
  assert.deepEqual(exports, [true]);

  // A failure in the second row must invalidate even an older valid snapshot.
  failAt = created + 2;
  assert.doesNotThrow(() => deliver(payload));
  assert.equal(rows.length, 0);
  assert.equal(header.textContent, "DIAGNOSTIC TROUBLE CODES (UNAVAILABLE)");
  assert.deepEqual(exports, [true]);
  assert.equal(errors.length, 1);
  assert.deepEqual(errors[0], ["DTC display failed"]);
  assert.deepEqual(notices.at(-1), ["TROUBLE CODES", "Could not display the trouble code result.", "dtc-scan"]);

  failAt = -1;
  deliver(payload);
  assert.equal(rows.length, 2);
  assert.equal(header.textContent, "DIAGNOSTIC TROUBLE CODES (2)");
  assert.equal(rows[1].querySelector(".dtc-location").textContent, "Powertrain · ECU 7E8");
  assert.deepEqual(exports, [true, true]);

  // Verified absence is displayable but must not overwrite an existing log.
  deliver({ codes: [], services });
  assert.equal(rows.length, 0);
  assert.equal(header.textContent, "DIAGNOSTIC TROUBLE CODES (0 — NONE REPORTED)");
  assert.equal(summary.textContent, "03 CONFIRMED — 1 ECU · 07 PENDING — 1 ECU · 0A PERMANENT — 1 ECU");
  assert.deepEqual(exports, [true, true]);
  assert.equal(errors.length, 1);
});
