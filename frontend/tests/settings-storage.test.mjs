import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { runInNewContext } from "node:vm";

const source = readFileSync(new URL("../scripts/settings.js", import.meta.url), "utf8")
  .replace(/^import .*$/m, "").replace(/^export /gm, "");

function boot(raw) {
  const elements = new Map();
  let start, writes = 0, connections = 0;
  const window = {
    __TAURI__: { event: { emit() {} } },
    addEventListener(_type, callback) { start = callback; },
  };
  runInNewContext(source, {
    window, setTimeout: (callback) => callback(),
    connectElm() { connections++; },
    localStorage: { getItem: () => raw, setItem() { writes++; } },
    document: {
      querySelectorAll: () => [],
      getElementById(id) {
        if (!elements.has(id)) elements.set(id, { addEventListener() {} });
        return elements.get(id);
      },
    },
  });
  return { window, elements, start, writes: () => writes, connections: () => connections };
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
