import { createDtcSessionGuard } from "../scripts/dtc-session.mjs";
import { createSessionModes } from "../scripts/session-modes.mjs";
import { canAutoConnect } from "../scripts/serial-ports.mjs";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { serializeLegacyPreferences } from "../scripts/legacy-preferences-export.mjs";
import { test } from "node:test";
import { runInNewContext } from "node:vm";

const source = readFileSync(new URL("../scripts/settings.js", import.meta.url), "utf8")
  .replace(/^import .*$/gm, "").replace(/^export /gm, "");

function boot(raw, deliver = () => {}) {
  let sequence = 0;
  const nextId = () => (++sequence).toString(16).padStart(32, "0");
  const dtcSession = createDtcSessionGuard(undefined, undefined, nextId, nextId);
  const elements = new Map();
  const timers = new Set();
  const select = {
    dataset: { unit: "pressure" },
    addEventListener(type, fn) { this[type] = fn; },
  };
  const events = [];
  const saved = [];
  const visibility = [];
  const notifications = [];
  let cleared = 0;
  const storage = {
    getItem: () => raw,
    setItem(key, value) {
      writes++;
      raw = value;
      saved.push([key, JSON.parse(value)]);
    },
  };
  let start, writes = 0;
  const attempts = [];
  const window = {
    __TAURI__: { event: { emit(name, data) { events.push([name, structuredClone(data)]); return deliver(name, data); } } },
    addEventListener(_type, callback) { start = callback; },
    dispatchEvent(event) {
      if (event.type === "vin-privacy-changed") visibility.push(this.hideVin);
    },
  };
  const { saveUnitPreference: saveUnit, sessionModes, syncUnitPreferences, confirmUnitPreferences, saveConnectionConfig, restoreConnection } = runInNewContext(source + '\n({saveUnitPreference, sessionModes, syncUnitPreferences, confirmUnitPreferences, saveConnectionConfig, restoreConnection});', {
    window, Event, dtcSession, createSessionModes, canAutoConnect,
    setTimeout(callback, ms) {
      timers.add(callback);
      return callback;
    },
    clearTimeout: callback => timers.delete(callback),
    connectElm(...args) { attempts.push(args); },
    localStorage: storage,
    addNotification(title, message) { notifications.push([title, message]); },
    clearNotifications() { cleared++; },
    document: {
      querySelectorAll: selector => selector === "select[data-unit]" ? [select] : [],
      getElementById(id) {
        if (!elements.has(id)) elements.set(id, { style: {}, addEventListener(type, fn) { this[type] = fn; } });
        return elements.get(id);
      },
    },
  });
  return {
    window, elements, startOnly: start, restoreConnection, events, saved, saveUnit, visibility,
    storage, notifications, sessionModes,
    async start() {
      await start();
      restoreConnection({ pageId: "1".repeat(32), occupied: false, ports: ["COM3", "/dev/ttyUSB0", "SIMULATED"] });
    },
    saveConnectionConfig,
    cleared: () => cleared,
    timers, select, syncUnitPreferences, confirmUnitPreferences,
    observe(sessionId, connected = true) {
      const status = { connected, sessionId, requestMode: "live", serialPort: "FAKE" };
      dtcSession.observe(status);
      sessionModes.observe(status);
      window.connected = connected;
    },
    writes: () => writes, attempts, connections: () => attempts.length,
  };
}

test("hide notifications applies before startup yields, clears existing messages and persists", async () => {
  const app = boot('{"hideNotifications":true,"showPartialVin":true}');
  const loading = app.start();
  assert.equal(app.window.hideNotifications, true);
  assert.equal(app.cleared(), 1);
  await loading;
  const toggle = app.elements.get("hide-notifications");
  assert.equal(toggle.checked, true);
  assert.equal(app.writes(), 0);
  toggle.id = "hide-notifications";
  for (const hidden of [false, true]) {
    toggle.checked = hidden;
    await toggle.change({ target: toggle });
    assert.equal(app.window.hideNotifications, hidden);
    assert.equal(app.saved.at(-1)[1].hideNotifications, hidden);
    assert.equal(app.saved.at(-1)[1].showPartialVin, true);
    assert.equal(app.cleared(), hidden ? 2 : 1);
  }
});

for (const method of ["getItem", "setItem"]) {
  test("notification switch restores the saved value after storage failure in " + method, async () => {
    for (const hidden of [false, true]) {
      const app = boot(JSON.stringify({ hideNotifications: hidden }));
      await app.start();
      const toggle = app.elements.get("hide-notifications");
      toggle.id = "hide-notifications";
      toggle.checked = !hidden;
      const original = app.storage[method];
      app.storage[method] = () => { throw new Error("private storage details"); };
      await toggle.change({ target: toggle });
      assert.equal(toggle.checked, hidden);
      assert.equal(app.window.hideNotifications, hidden);
      assert.equal(app.cleared(), Number(hidden));
      assert.equal(app.writes(), 0);
      const status = app.elements.get("notification-settings-status");
      assert.match(status.textContent, /could not save/i);
      assert.doesNotMatch(status.textContent, /private storage details/);
      app.storage[method] = original;
      toggle.checked = !hidden;
      await toggle.change({ target: toggle });
      assert.equal(status.textContent, "");
      assert.equal(app.window.hideNotifications, !hidden);
    }
  });
}

test("VIN privacy is applied on load and on each explicit setting change", async () => {
  const app = boot('{"showPartialVin":true}');
  await app.start();
  const toggle = app.elements.get("hide-vin");
  for (const checked of [false, true]) {
    await toggle.change({ target: { id: "hide-vin", checked } });
    assert.equal(app.window.hideVin, checked);
    assert.equal(app.saved.at(-1)[1].showPartialVin, checked);
  }
  assert.deepEqual(app.visibility, [true, false, true]);
});

test("connection replacement cannot turn an old mode change into unscoped work", async () => {
  const delivery = Promise.withResolvers();
  const app = boot("{}", () => delivery.promise);
  await app.start();
  app.observe("1");
  const record = app.elements.get("record-responses");
  record.checked = true;
  const change = record.change({ target: { id: "record-responses", checked: true } });
  assert.equal(record.checked, false);
  assert.equal(record.disabled, true);
  app.observe("1", false);
  assert.equal(record.disabled, true);
  app.observe("2");
  delivery.reject(new Error("delivery uncertain"));
  await change;
  assert.equal(app.events.length, 1);
  const [event, data] = app.events[0];
  assert.equal(event, "settings-changed");
  assert.equal(data.request.sessionId, "1");
  assert.equal(data.mode, "record");
  assert.equal(app.sessionModes.accept({ ...data.request, mode: "record", ok: true }), false);
  assert.equal(record.checked, false);
  assert.equal(record.disabled, false);
  assert.equal(app.writes(), 0);
});

for (const mode of ["record-responses", "replay-responses"]) {
  test(mode + " cannot undo a newer VIN privacy preference", async () => {
    const delivery = Promise.withResolvers();
    const app = boot('{"showPartialVin":false}', () => delivery.promise);
    await app.start();
    app.observe("42");
    const pending = app.elements.get(mode).change({ target: { id: mode, checked: true } });
    assert.equal(app.elements.get(mode).disabled, true);
    await app.elements.get("hide-vin").change({ target: { id: "hide-vin", checked: true } });
    delivery.resolve();
    await pending;

    const other = mode === "record-responses" ? "replay-responses" : "record-responses";
    const desired = mode === "record-responses" ? "record" : "replay";
    assert.equal(app.events.length, 1);
    const [event, data] = app.events[0];
    assert.equal(event, "settings-changed");
    assert.equal(data.mode, desired);
    assert.equal(data.request.sessionId, "42");
    assert.equal(app.elements.get(mode).checked, false);
    assert.equal(app.sessionModes.accept({ ...data.request, mode: desired, sourceGeneration: desired === "replay" ? 1 : 0, ok: true }), true);
    assert.equal(app.elements.get(mode).checked, true);
    assert.equal(app.elements.get(other).checked, false);
    const restarted = boot(app.storage.getItem("userSettings"));
    await restarted.start();
    assert.equal(restarted.window.hideVin, true);
    assert.equal(app.writes(), 1);
  });
}

for (const method of ["getItem", "setItem"]) {
  test("VIN stays masked when preference storage fails during " + method, async () => {
    for (const hidden of [false, true]) {
      const app = boot(JSON.stringify({ showPartialVin: hidden }));
      await app.start();
      app.storage[method] = () => { throw new Error("private storage details"); };
      const toggle = app.elements.get("hide-vin");
      toggle.id = "hide-vin";
      toggle.checked = !hidden;
      await toggle.change({ target: toggle });
      assert.equal(toggle.checked, true);
      assert.equal(app.window.hideVin, true);
      assert.deepEqual(app.visibility, [hidden, true]);
      assert.equal(app.writes(), 0);
      assert.equal(app.notifications.length, 1);
      assert.doesNotMatch(app.notifications.flat().join(" "), /private storage details/);
    }
  });
}

test("unreadable preferences on startup do not leave the notification switch unusable", async () => {
  const app = boot('{"autoConnect":true}');
  app.storage.getItem = () => { throw new Error("private storage details"); };
  await app.start();
  assert.equal(app.connections(), 0);
  assert.equal(app.window.hideVin, true);
  const toggle = app.elements.get("hide-notifications");
  assert.equal(toggle.checked, false);
  assert.equal(typeof toggle.change, "function");
  assert.match(app.elements.get("notification-settings-status").textContent, /could not read/i);
  assert.equal(app.writes(), 0);
});

test("Tauri settings start with safe defaults after malformed storage", async () => {
  const app = boot('{"autoConnect":true,');
  await app.start();
  assert.equal(app.connections(), 0);
  assert.equal(app.elements.get("auto-connect").checked, false);
  assert.equal(app.window.unitPreferences.speed, "KilometersPerHour");
  assert.equal(app.writes(), 0);
});

test("older settings preserve custom units and fill missing defaults", async () => {
  const app = boot('{"unitPreferences":{"speed":"MilesPerHour"},"saveDtcs":true}');
  await app.start();
  assert.equal(app.window.unitPreferences.speed, "MilesPerHour");
  assert.equal(app.window.unitPreferences.temperature, "Celsius");
  assert.equal(app.elements.get("save-dtcs").checked, true);
  assert.equal(app.writes(), 0);
});

test("startup never connects using incomplete or malformed settings", async () => {
  for (const connectionConfig of [
    undefined, null, [], {}, { serialPort: "0", baudRate: "0" },
    { serialPort: "COM3", baudRate: "38400junk" },
    { serialPort: "COM3", baudRate: 4294967296 },
    { serialPort: "COM3", baudRate: 0 },
    { serialPort: "COM3", baudRate: 1234 },
    { serialPort: "COM3", baudRate: "1" },
    { serialPort: "  ", baudRate: 38400 },
    { serialPort: "COM3\n", baudRate: 38400 },
  ]) {
    const app = boot(JSON.stringify({ autoConnect: true, connectionConfig }));
    await app.start();
    assert.equal(app.connections(), 0, JSON.stringify(connectionConfig));
    assert.equal(app.writes(), 0);
  }
});

test("valid saved serial and demo connections still start once", async () => {
  for (const connectionConfig of [
    { serialPort: "COM3", baudRate: 38400 },
    { serialPort: "/dev/ttyUSB0", baudRate: "115200" },
    { serialPort: "DEMO MODE", baudRate: 0 },
  ]) {
    const app = boot(JSON.stringify({ autoConnect: true, connectionConfig }));
    await app.start();
    assert.equal(app.connections(), 1);
    assert.equal(app.writes(), 0);
  }
});

test("non-boolean options never enable automatic actions", async () => {
  const app = boot(JSON.stringify({
    deleteLogsOnExit: "false", autoCheckCodes: 1, saveDtcs: [],
    hideNotifications: {}, showPartialVin: "false",
  }));
  await app.start();
  for (const key of ["deleteLogsOnExit", "autoCheckCodes", "autoSaveCodes", "hideNotifications", "hideVin"]) {
    assert.equal(app.window[key], false, key);
  }
  assert.equal(app.writes(), 0);
});

test("legacy pressure spelling migrates in memory and malformed units stay isolated", async () => {
  const app = boot(JSON.stringify({
    unitPreferences: { pressure: "Kilopascal", speed: "Celsius", temperature: "Fahrenheit", torque: null },
  }));
  await app.start();
  assert.equal(app.window.unitPreferences.pressure, "KiloPascal");
  assert.equal(app.window.unitPreferences.speed, "KilometersPerHour");
  assert.equal(app.window.unitPreferences.temperature, "Fahrenheit");
  assert.equal(app.window.unitPreferences.torque, "NewtonMeters");
  assert.equal(app.writes(), 0);
});

test("the pressure menu sends and saves the Rust unit only after explicit selection", async () => {
  const html = readFileSync(new URL("../index.html", import.meta.url), "utf8");
  const [, kpa] = html.match(/<option value="([^"]+)" selected>kPa<\/option>/);
  const app = boot('{"unitPreferences":{"pressure":"PSI"}}');
  await app.start();
  app.observe("9");
  await app.saveUnit("pressure", "Fahrenheit");
  assert.equal(app.events.length, 0);
  assert.equal(app.writes(), 0);
  assert.equal(app.select.value, "PSI");
  app.select.value = kpa;
  await app.select.change();
  assert.equal(app.events.length, 1);
  assert.equal(app.events[0][0], "set-unit-preferences");
  assert.equal(app.events[0][1].request?.sessionId, "9");
  assert.equal(app.events[0][1].preferences.pressure, "KiloPascal");
  assert.equal(app.writes(), 1);
  assert.equal(app.saved[0][0], "userSettings");
  assert.equal(app.saved[0][1].unitPreferences.pressure, "KiloPascal");
});

test("unit changes without a connection are persisted without unscoped work", async () => {
  const app = boot("{}");
  await app.start();
  await app.saveUnit("speed", "MilesPerHour");
  assert.equal(app.events.length, 0);
  assert.equal(app.saved.at(-1)[1].unitPreferences.speed, "MilesPerHour");
});

test("Slint export and legacy startup agree on missing and partial unit preferences", async () => {
  for (const raw of [null, '{"unitPreferences":{"speed":"MilesPerHour","pressure":"PSI"}}']) {
    const app = boot(raw);
    await app.start();
    const exported = JSON.parse(serializeLegacyPreferences(raw)).settings;
    assert.deepEqual(structuredClone(app.window.unitPreferences), exported.unitPreferences);
    assert.equal(app.writes(), 0);
    assert.equal(app.connections(), 0);
  }
});

test("a superseded unit confirmation or timer cannot resolve or fail a newer request", async () => {
  const app = boot("{}");
  await app.start();
  app.observe("22");
  await app.syncUnitPreferences();
  assert.equal(app.events.length, 1);
  const old = app.events[0][1].request;
  const expire = app.timers.values().next().value;
  await app.saveUnit("temperature", "Fahrenheit");
  const latest = app.events[1][1];
  assert.equal(latest.preferences.temperature, "Fahrenheit");
  assert.equal(latest.request.sessionId, "22");
  assert.notEqual(latest.request.requestId, old.requestId);
  app.confirmUnitPreferences(old);
  expire();
  assert.equal(app.timers.size, 1);
  assert.equal(app.elements.get("unit-status").textContent, "");
  app.confirmUnitPreferences(latest.request);
  assert.equal(app.timers.size, 0);
  assert.equal(app.elements.get("unit-status").textContent, "");
});

test("units are synchronized after early connection or reload and uncertainty is visible", async () => {
  const app = boot('{"unitPreferences":{"pressure":"PSI"}}');
  app.observe("7");
  await app.start();
  assert.equal(app.events.length, 1);
  assert.equal(app.events[0][1].preferences.pressure, "PSI");
  assert.equal(app.events[0][1].request.sessionId, "7");
  app.timers.values().next().value();
  assert.match(app.elements.get("unit-status").textContent, /could not be confirmed/);
  assert.equal(app.events.length, 1);
  app.observe("7", false);
  await app.syncUnitPreferences();
  assert.equal(app.timers.size, 0);
  assert.equal(app.elements.get("unit-status").textContent, "");
  assert.equal(app.events.length, 1);
});

test("a failed unit preference save restores the menu without sending unsaved changes", async () => {
  const app = boot('{"unitPreferences":{"pressure":"PSI"}}');
  await app.start();
  app.observe("8");
  app.storage.setItem = () => { throw new Error("private storage details"); };
  app.select.value = "Pascal";
  await app.select.change();
  assert.equal(app.select.value, "PSI");
  assert.equal(app.window.unitPreferences.pressure, "PSI");
  assert.equal(app.events.length, 0);
  assert.equal(app.notifications.length, 1);
  assert.doesNotMatch(JSON.stringify(app.notifications), /private storage/);
});

const automatic = JSON.stringify({
  autoConnect: true, connectionConfig: { serialPort: "SIMULATED", baudRate: 38400 },
});

test("saved auto-connect waits for the current page before attempting a connection", async () => {
  const app = boot(automatic);
  await app.startOnly();
  assert.equal(app.connections(), 0);
});

for (const method of ["getItem", "setItem"]) {
  test("a failed connection preference " + method + " does not abort session initialization", async () => {
    const app = boot(null);
    await app.startOnly();
    app.window.connectionConfig = { serialPort: "SIMULATED", baudRate: 38400, protocol: 6 };
    app.storage[method] = () => { throw new Error("private storage details"); };
    assert.doesNotThrow(() => app.saveConnectionConfig());
    assert.equal(app.writes(), 0);
    const status = app.elements.get("notification-settings-status").textContent;
    assert.match(status, /could not save/i);
    assert.doesNotMatch(status, /private storage details/);
  });
}

test("automatic restore needs an idle page and the same valid saved target exactly once", async () => {
  const pageId = "1".repeat(32);
  for (const ready of [
    { pageId, occupied: true }, { pageId, occupied: null }, { pageId: null, occupied: false },
    { pageId: "0".repeat(32), occupied: false }, { pageId: "short", occupied: false },
  ]) {
    const app = boot(automatic);
    await app.startOnly();
    app.restoreConnection({ ...ready, ports: ["SIMULATED"] });
    app.restoreConnection({ pageId, occupied: false, ports: ["SIMULATED"] });
    assert.equal(app.connections(), 0);
  }
  for (const change of ["current", "ended", "disabled", "changed", "unreadable", "none"]) {
    const app = boot(automatic);
    await app.startOnly();
    if (change === "current" || change === "ended") app.observe("1", change === "current");
    if (change === "disabled") app.storage.getItem = () => "{}";
    if (change === "changed") app.storage.getItem = () => automatic.replace("SIMULATED", "OTHER");
    if (change === "unreadable") app.storage.getItem = () => { throw new Error("storage"); };
    for (let i = 0; i < 2; ++i) app.restoreConnection({ pageId, occupied: false, ports: ["SIMULATED"] });
    assert.deepEqual(app.attempts, change === "none" ? [[38400, "SIMULATED", 0, pageId]] : []);
    assert.equal(app.writes(), 0);
  }
});

test("toggling auto-connect while the bridge loads cannot authorize a delayed attempt", async () => {
  const app = boot(automatic);
  await app.startOnly();
  const toggle = app.elements.get("auto-connect");
  toggle.id = "auto-connect";
  for (const checked of [false, true]) {
    toggle.checked = checked;
    await toggle.change({ target: toggle });
    assert.equal(app.saved.at(-1)[1].autoConnect, checked);
    assert.equal(app.saved.at(-1)[1].connectionConfig.serialPort, "SIMULATED");
  }
  app.restoreConnection({ pageId: "a".repeat(32), occupied: false, ports: ["SIMULATED"] });
  assert.equal(app.connections(), 0);
});

test("connection settings take effect immediately only after persistence succeeds", async () => {
  for (const [id, key, field] of [
    ["save-dtcs", "saveDtcs", "autoSaveCodes"],
    ["auto-check-codes", "autoCheckCodes", "autoCheckCodes"],
    ["del-logs", "deleteLogsOnExit", "deleteLogsOnExit"],
    ["auto-connect", "autoConnect", "autoConnect"],
  ]) {
    const app = boot(null);
    await app.startOnly();
    const toggle = app.elements.get(id);
    toggle.id = id;
    for (const checked of [true, false]) {
      toggle.checked = checked;
      await toggle.change({ target: toggle });
      assert.equal(app.window[field], checked);
      assert.equal(app.saved.at(-1)[1][key], checked);
      for (const method of ["getItem", "setItem"]) {
        const previous = app.storage[method];
        app.storage[method] = () => { throw new Error("private storage details"); };
        toggle.checked = !checked;
        await toggle.change({ target: toggle });
        app.storage[method] = previous;
        assert.equal(toggle.checked, checked);
        assert.equal(app.window[field], checked);
        assert.match(app.elements.get("notification-settings-status").textContent, /could not save/i);
        assert.equal(app.saved.at(-1)[1][key], checked);
      }
    }
    assert.equal(app.writes(), 2);
    assert.equal(app.connections(), 0);
  }
});

test("connection status avoids rewriting an identical config or overwriting malformed settings", async () => {
  for (const raw of ["{", '{"autoConnect":true,', "[]", "false", "null"]) {
    const app = boot(raw);
    await app.start();
    app.window.connectionConfig = { serialPort: "FAKE", baudRate: 38400, protocol: 6 };
    app.saveConnectionConfig();
    assert.equal(app.writes(), 0, raw);
  }
  const app = boot(null);
  await app.start();
  app.window.connectionConfig = { serialPort: "FAKE", baudRate: 38400, protocol: 6 };
  app.saveConnectionConfig();
  app.saveConnectionConfig();
  assert.equal(app.writes(), 1);
  app.window.connectionConfig.protocol = 7;
  app.saveConnectionConfig();
  assert.equal(app.writes(), 2);
});

test("an absent or differently named port never triggers a saved connection", async () => {
  for (const ports of [undefined, [], ["OTHER"], ["simulated"]]) {
    const app = boot(automatic);
    await app.startOnly();
    app.restoreConnection({ pageId: "1".repeat(32), occupied: false, ports });
    assert.equal(app.connections(), 0);
  }
});

test("startup preserves the saved selection and refuses invalid or changed protocols", async () => {
  const pageId = "1".repeat(32);
  const saved = protocol => JSON.stringify({
    autoConnect: true, connectionConfig: { serialPort: "SIMULATED", baudRate: 38400, protocol },
  });
  for (const protocol of [6, 9, 0, undefined]) {
    const app = boot(saved(protocol));
    await app.start();
    assert.deepEqual(app.attempts, [[38400, "SIMULATED", protocol ?? 0, pageId]]);
  }
  for (const protocol of [-1, 10, 1.5, null, true, "6", "6junk", [6], {}]) {
    const app = boot(saved(protocol));
    await app.start();
    assert.deepEqual(app.attempts, []);
  }
  const changed = boot(saved(6));
  await changed.startOnly();
  changed.storage.getItem = () => saved(7);
  changed.restoreConnection({ pageId, occupied: false, ports: ["SIMULATED"] });
  assert.deepEqual(changed.attempts, []);
});
