import assert from "node:assert/strict";
import { test } from "node:test";
import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";
import {
  LEGACY_PREFERENCES_FORMAT,
  LEGACY_PREFERENCES_VERSION,
  MAX_LEGACY_PREFERENCES_BYTES,
  serializeLegacyPreferences,
} from "../scripts/legacy-preferences-export.mjs";

function legacyExportHandler({ selectedPath, writeError } = {}) {
  const main = readFileSync(new URL("../scripts/main.js", import.meta.url), "utf8");
  const start = main.indexOf("const legacyPreferencesExportButton");
  const end = main.indexOf("// appWindow.listen", start);
  assert.ok(start >= 0 && end > start);
  const writes = [];
  const status = { textContent: "" };
  let handler;
  const button = {
    disabled: false,
    addEventListener(name, callback) {
      assert.equal(name, "click");
      handler = callback;
    },
  };
  runInNewContext(main.slice(start, end), {
    document: {
      getElementById(id) {
        return id === "legacy-preferences-export" ? button : status;
      },
    },
    localStorage: {
      getItem() {
        return JSON.stringify({ autoConnect: true, serialPort: "must not be copied", vin: "private" });
      },
    },
    save: async () => selectedPath,
    TextEncoder,
    writeFile: async (path, bytes) => {
      assert.equal(typeof path, "string");
      assert.ok(bytes instanceof Uint8Array);
      if (writeError) throw writeError;
      writes.push({ path, contents: new TextDecoder("utf-8", { fatal: true }).decode(bytes) });
    },
    serializeLegacyPreferences,
  });
  return { button, handler, status, writes };
}

test("export contains only the versioned allowlist and preserves valid zero values", () => {
  const source = {
    saveDtcs: true,
    autoCheckCodes: false,
    autoConnect: true,
    hideNotifications: true,
    connectionConfig: { protocol: 0, baudRate: "0", serialPort: "COM7" },
    showPartialVin: true,
    deleteLogsOnExit: false,
    unitPreferences: {
      speed: "MilesPerHour",
      distance: "Feet",
      temperature: "Fahrenheit",
      torque: "FootPounds",
      pressure: "Kilopascal",
      flowRate: "GallonsPerHour",
    },
    vin: "must not be copied",
    logFilePath: "must not be copied",
    customPids: [{ command: "must not be copied" }],
  };

  const result = JSON.parse(serializeLegacyPreferences(JSON.stringify(source)));
  assert.equal(result.format, LEGACY_PREFERENCES_FORMAT);
  assert.equal(result.version, LEGACY_PREFERENCES_VERSION);
  assert.deepEqual(result.settings, {
    saveDtcs: true,
    autoCheckCodes: false,
    autoConnect: true,
    hideNotifications: true,
    connectionConfig: { protocol: 0, baudRate: "0", serialPort: "COM7" },
    showPartialVin: true,
    deleteLogsOnExit: false,
    unitPreferences: {
      speed: "MilesPerHour",
      distance: "Feet",
      temperature: "Fahrenheit",
      torque: "FootPounds",
      pressure: "Kilopascal",
      flowRate: "GallonsPerHour",
    },
  });
  assert.equal(JSON.stringify(result).includes("must not be copied"), false);
});

test("missing legacy settings export documented defaults without mutating shared defaults", () => {
  const first = JSON.parse(serializeLegacyPreferences(null));
  first.settings.autoConnect = true;
  const second = JSON.parse(serializeLegacyPreferences(null));
  assert.equal(second.settings.autoConnect, false);
  assert.equal(second.settings.connectionConfig.serialPort, "0");
});

test("malformed objects and known fields with invalid values are rejected", () => {
  for (const raw of ["{", "[]", "null", JSON.stringify({ saveDtcs: "yes" })]) {
    assert.throws(() => serializeLegacyPreferences(raw));
  }

  const invalidUnits = JSON.stringify({ unitPreferences: { speed: "knots" } });
  assert.throws(() => serializeLegacyPreferences(invalidUnits), /unit/);
  const invalidConnection = JSON.stringify({ connectionConfig: { protocol: 10 } });
  assert.throws(() => serializeLegacyPreferences(invalidConnection), /protocol/);
  const controlPort = JSON.stringify({ connectionConfig: { serialPort: "/dev/tty\u0085" } });
  assert.throws(() => serializeLegacyPreferences(controlPort), /serial port/);
  const unpairedSurrogate = JSON.stringify({ connectionConfig: { serialPort: "\ud800" } });
  assert.throws(() => serializeLegacyPreferences(unpairedSurrogate), /serial port/);
});

test("UTF-8 input is capped before parsing", () => {
  assert.throws(
    () => serializeLegacyPreferences("é".repeat(MAX_LEGACY_PREFERENCES_BYTES / 2 + 1)),
    /size limit/,
  );
});

test("the settings action writes the sanitized export and keeps the selected path private", async () => {
  const action = legacyExportHandler({ selectedPath: "C:\\private\\preferences.json" });
  await action.handler();
  assert.equal(action.writes.length, 1);
  assert.equal(action.writes[0].path, "C:\\private\\preferences.json");
  assert.equal(JSON.parse(action.writes[0].contents).settings.autoConnect, true);
  assert.equal(action.writes[0].contents.includes("private"), false);
  assert.match(action.status.textContent, /Export complete/);
  assert.equal(action.status.textContent.includes("C:\\private"), false);
  assert.equal(action.button.disabled, false);
});

test("cancelled and failed writes do not expose paths or exception details", async () => {
  const cancelled = legacyExportHandler({ selectedPath: null });
  await cancelled.handler();
  assert.equal(cancelled.writes.length, 0);
  assert.equal(cancelled.status.textContent, "Export cancelled.");

  const failed = legacyExportHandler({
    selectedPath: "C:\\private\\preferences.json",
    writeError: new Error("C:\\private\\secret data"),
  });
  await failed.handler();
  assert.equal(failed.writes.length, 0);
  assert.equal(failed.status.textContent, "Could not export legacy preferences.");
  assert.equal(failed.status.textContent.includes("secret data"), false);
  assert.equal(failed.button.disabled, false);
});

test("exporter output matches the shared fixture imported by the Slint preview", () => {
  const source = {
    saveDtcs: true,
    autoCheckCodes: false,
    autoConnect: true,
    hideNotifications: false,
    connectionConfig: { protocol: 6, baudRate: "38400", serialPort: "COM4" },
    showPartialVin: false,
    deleteLogsOnExit: true,
    unitPreferences: {
      speed: "MilesPerHour",
      distance: "Miles",
      temperature: "Fahrenheit",
      torque: "FootPounds",
      pressure: "PSI",
      flowRate: "GallonsPerHour",
    },
    vin: "must not be copied",
  };
  const fixture = readFileSync(
    new URL("./fixtures/legacy-preferences-v1.json", import.meta.url),
    "utf8",
  );
  // experiments/slint-preview/src/preferences.rs imports this exact file.
  assert.equal(serializeLegacyPreferences(JSON.stringify(source)), fixture);
});
