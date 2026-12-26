import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { serializeLegacyPreferences } from "../scripts/legacy-preferences-export.mjs";
import { test } from "node:test";
import { runInNewContext } from "node:vm";

const source = readFileSync(new URL("../scripts/settings.js", import.meta.url), "utf8")
  .replace(/^import .*$/m, "").replace(/^export /gm, "");

function boot(raw, schedule = callback => callback()) {
  const elements = new Map();
  const events = [];
  const saved = [];
  const visibility = [];
  const notifications = [];
  const storage = {
    getItem: () => raw,
    setItem(key, value) {
      writes++;
      raw = value;
      saved.push([key, JSON.parse(value)]);
    },
  };
  let start, writes = 0, connections = 0;
  const window = {
    __TAURI__: { event: { emit(name, data) { events.push([name, structuredClone(data)]); } } },
    addEventListener(_type, callback) { start = callback; },
    dispatchEvent(event) {
      if (event.type === "vin-privacy-changed") visibility.push(this.hideVin);
    },
  };
  const saveUnit = runInNewContext(source + '\nsaveUnitPreference;', {
    window, Event, setTimeout: schedule,
    connectElm() { connections++; },
    localStorage: storage,
    addNotification(title, message) { notifications.push([title, message]); },
    document: {
      querySelectorAll: () => [],
      getElementById(id) {
        if (!elements.has(id)) elements.set(id, { addEventListener(type, fn) { this[type] = fn; } });
        return elements.get(id);
      },
    },
  });
  return {
    window, elements, start, events, saved, saveUnit, visibility, storage, notifications,
    writes: () => writes, connections: () => connections,
  };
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

for (const mode of ["record-responses", "replay-responses"]) {
  test(mode + " cannot undo a newer VIN privacy preference", async () => {
    let resume;
    let ready = false;
    const app = boot('{"showPartialVin":false}', callback => {
      if (ready) resume = callback;
      else callback();
    });
    await app.start();
    ready = true;
    const pending = app.elements.get(mode).change({ target: { id: mode, checked: true } });
    assert.equal(typeof resume, "function");
    await app.elements.get("hide-vin").change({ target: { id: "hide-vin", checked: true } });
    resume();
    await pending;

    const other = mode === "record-responses" ? "replay-responses" : "record-responses";
    assert.deepEqual(app.events.map(([name, data]) => [name, data.tId, data.checked]), [
      ["settings-changed", other, false], ["settings-changed", mode, true],
    ]);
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
  const [, kpa] = html.match(/<li data-value="([^"]+)">KPA<\/li>/);
  const app = boot('{"unitPreferences":{"pressure":"PSI"}}');
  await app.start();
  await app.saveUnit("pressure", "Fahrenheit");
  assert.equal(app.events.length, 0);
  assert.equal(app.writes(), 0);
  await app.saveUnit("pressure", kpa);
  assert.equal(app.events.length, 1);
  assert.equal(app.events[0][0], "set-unit-preferences");
  assert.equal(app.events[0][1].pressure, "KiloPascal");
  assert.equal(app.writes(), 1);
  assert.equal(app.saved[0][0], "userSettings");
  assert.equal(app.saved[0][1].unitPreferences.pressure, "KiloPascal");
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
