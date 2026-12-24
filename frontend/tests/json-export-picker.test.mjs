import assert from "node:assert/strict";
import { test } from "node:test";
import { saveJsonExport } from "../scripts/json-export.mjs";

function deferredPicker() {
  let resolve;
  const promise = new Promise((done) => { resolve = done; });
  return { promise, resolve };
}

function pickerExport(save, writeTextFile = async () => {}, isCurrent = () => true) {
  return saveJsonExport({ data: { test: true }, defaultPath: "test.json", save, writeTextFile, isCurrent });
}

test("one manual picker at a time; automatic export and cancellation remain available", async () => {
  const gate = deferredPicker();
  let calls = 0;
  const paths = [];
  const first = pickerExport(() => { calls++; return gate.promise; }, async (path) => paths.push(path));
  try {
    await assert.rejects(
      pickerExport(async () => { calls++; return "/unexpected.json"; }, async (path) => paths.push(path)),
      /Another manual export picker/
    );
    assert.equal(calls, 1);
    assert.equal(await saveJsonExport({
      data: [], defaultPath: "dtc_log.json", automatic: true, appDataBaseDir: 14,
      writeTextFile: async (path) => paths.push(path),
    }), true);
    assert.deepEqual(paths, ["dtc_log.json"]);
  } finally {
    gate.resolve(null);
    await first;
  }
  assert.equal(await pickerExport(async () => "/valid.json", async (path) => paths.push(path)), true);
  assert.deepEqual(paths, ["dtc_log.json", "/valid.json"]);
});

test("picker error releases reservation; stale requests never open a dialog", async () => {
  await assert.rejects(pickerExport(async () => { throw new Error("picker failure"); }), /picker failure/);
  let calls = 0;
  assert.equal(await pickerExport(
    async () => { calls++; return "/stale.json"; },
    async () => assert.fail("unexpected write"),
    () => false
  ), false);
  assert.equal(calls, 0);
  assert.equal(await pickerExport(async () => "/valid.json"), true);
});

test("snapshot invalidated while picker is open never writes and next picker works", async () => {
  const gate = deferredPicker();
  let current = true;
  const pending = pickerExport(() => gate.promise, async () => assert.fail("stale write"), () => current);
  current = false;
  gate.resolve("/stale.json");
  assert.equal(await pending, false);
  assert.equal(await pickerExport(async () => "/valid.json"), true);
});

test("unexpected picker values fail without a filesystem call or a retained reservation", async () => {
  for (const invalid of ["", "  ", 42, ["/chosen/multiple.json"], "bad\0path"]) {
    await assert.rejects(pickerExport(
      async () => invalid,
      () => assert.fail("invalid destination reached the filesystem"),
    ), /Invalid export destination/);
  }
  assert.equal(await pickerExport(async () => "/chosen/current.json"), true);
});
