import assert from "node:assert/strict";
import { test } from "node:test";
import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";
import { saveJsonExport } from "../scripts/json-export.mjs";
import {
  LEGACY_PREFERENCES_FORMAT,
  LEGACY_PREFERENCES_VERSION,
  MAX_LEGACY_PREFERENCES_BYTES,
  serializeLegacyPreferences,
} from "../scripts/legacy-preferences-export.mjs";

function legacyExportHandler({ selectedPath, writeError, pick } = {}) {
  const main = readFileSync(new URL("../scripts/main.js", import.meta.url), "utf8");
  const start = main.indexOf("const legacyPreferencesExportButton");
  const end = main.indexOf("const input =", start);
  assert.ok(start >= 0 && end > start);
  const writes = [];
  const storage = {
    value: JSON.stringify({ autoConnect: true, serialPort: "must not be copied", vin: "private" }),
    getItem(key) {
      assert.equal(key, "userSettings");
      return this.value;
    },
  };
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
    localStorage: storage,
    saveJsonExport,
    save: pick ?? (async () => selectedPath),
    writeTextFile: async (path, contents) => {
      assert.equal(typeof path, "string");
      assert.equal(typeof contents, "string");
      assert.equal(contents, serializeLegacyPreferences(storage.value));
      if (writeError) throw writeError;
      writes.push({ path, contents });
    },
    serializeLegacyPreferences,
  });
  return { button, handler, status, writes, storage };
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

test("settings share the picker reservation and cannot export a superseded snapshot", async () => {
  let choose;
  const action = legacyExportHandler({
    pick(options) {
      assert.equal(options.defaultPath, "obdium-legacy-preferences.json");
      assert.equal(options.title, "Export legacy preferences for Slint");
      return new Promise((resolve) => { choose = resolve; });
    },
  });
  const pending = action.handler();
  assert.equal(action.button.disabled, true);
  try {
    await assert.rejects(saveJsonExport({
      data: [], defaultPath: "readiness_tests.json",
      save: () => assert.fail("second picker opened"),
      writeTextFile: () => assert.fail("unexpected write"),
    }), /Another manual export picker/);
  } finally {
    action.storage.value = JSON.stringify({ autoConnect: false });
    choose("/chosen/preferences.json");
    await pending;
  }
  assert.equal(action.writes.length, 0);
  assert.match(action.status.textContent, /settings changed/i);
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

test("obviously oversized input is rejected without allocating its UTF-8 bytes", (t) => {
  const encode = t.mock.method(TextEncoder.prototype, "encode");
  assert.throws(
    () => serializeLegacyPreferences("x".repeat(1024 * 1024)),
    { name: "RangeError", message: "Legacy settings exceed the file size limit" },
  );
  assert.equal(encode.mock.callCount(), 0);
});

test("exact UTF-8 byte limit is preserved across UTF-16 representations", () => {
  const encoder = new TextEncoder();
  const prefix = '{"ignored":"';
  const suffix = '"}';
  const available = MAX_LEGACY_PREFERENCES_BYTES - encoder.encode(prefix + suffix).byteLength;
  const expected = serializeLegacyPreferences("{}");
  for (const character of ["x", "é", "😀", "\ud800", "\udc00"]) {
    const width = encoder.encode(character).byteLength;
    const value = character.repeat(Math.floor(available / width)) + "x".repeat(available % width);
    const exact = prefix + value + suffix;
    const excess = prefix + value + "x" + suffix;
    assert.equal(encoder.encode(exact).byteLength, MAX_LEGACY_PREFERENCES_BYTES);
    assert.equal(serializeLegacyPreferences(exact), expected);
    assert.equal(encoder.encode(excess).byteLength, MAX_LEGACY_PREFERENCES_BYTES + 1);
    assert.throws(
      () => serializeLegacyPreferences(excess),
      { name: "RangeError", message: "Legacy settings exceed the file size limit" },
    );
  }
});

test("oversized settings fail the export action before opening a picker", async () => {
  let picks = 0;
  const action = legacyExportHandler({ pick: async () => { picks++; return null; } });
  action.storage.value = JSON.stringify({ ignored: "x".repeat(1024 * 1024) });
  const snapshot = action.storage.value;
  await action.handler();
  assert.equal(picks, 0);
  assert.equal(action.writes.length, 0);
  assert.equal(action.storage.value, snapshot);
  assert.equal(action.status.textContent, "Could not export legacy preferences.");
  assert.equal(action.button.disabled, false);
});
