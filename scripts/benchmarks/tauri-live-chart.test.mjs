import assert from "node:assert/strict";
import test from "node:test";
import { mkdtemp, readFile, rm, rmdir } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  parseCanvasSurfacePixels,
  sameChartSurfacePixels,
  validateTauriChartReport,
  validateSlintChartReport,
  parseSlintChartOutput,
  writeChartComparisonReport,
} from "./tauri-live-chart.mjs";

test("accepts bounded integer dimensions from the Chart.js backing canvas", () => {
  assert.deepEqual(parseCanvasSurfacePixels({ pixelWidth: 359, pixelHeight: 206 }), {
    width: 359,
    height: 206,
  });
});

test("rejects malformed or oversized canvas dimensions", () => {
  for (const canvas of [
    null,
    {},
    { pixelWidth: 143, pixelHeight: 206 },
    { pixelWidth: 359, pixelHeight: 2049 },
    { pixelWidth: 359.5, pixelHeight: 206 },
    { pixelWidth: Number.NaN, pixelHeight: 206 },
  ]) {
    assert.throws(() => parseCanvasSurfacePixels(canvas));
  }
});

test("requires an exact Chart.js canvas and Slint surface pixel match", () => {
  const canvas = { pixelWidth: 359, pixelHeight: 206 };
  assert.equal(sameChartSurfacePixels(canvas, [359, 206]), true);
  assert.equal(sameChartSurfacePixels(canvas, [359, 700]), false);
  assert.equal(sameChartSurfacePixels(canvas, [359, 206, 1]), false);
  assert.equal(sameChartSurfacePixels(canvas, null), false);
});

const capacityTrace = Array.from({ length: 61 }, (_, index) => ({
  value: index === 0 ? 0 : 800 + index * 10,
}));
const metrics = { median: 2, p95: 3 };
const tauriReport = () => ({
  parityTraceRows: 9, warmupCycles: 1, measuredCycles: 5, measuredUpdates: 45,
  capacityTraceRows: 61, retainedCapacity: 60, exactDisplayedTail: true,
  distinctCanvasDigests: 2, distinctCapacityCanvasDigests: 2,
  canvas: { pixelWidth: 359, pixelHeight: 206 },
  chartUpdateMs: { ...metrics, samples: 45 },
  eventToChartUpdateMs: { median: 965, p95: 1003, samples: 45 },
  eventToCanvasReadMs: { median: 1000, p95: 1038, samples: 45 },
});
const slintReport = () => ({
  renderer: "Slint software renderer via Window::take_snapshot; not compositor presentation",
  traceRowsPerCycle: 9, warmupCycles: 1, measuredCycles: 5, measuredUpdates: 45,
  capacityVerification: { inputRows: 61, retainedRows: 60, oldestRetainedValue: 810,
    latestRetainedValue: 1400, visibleSnapshotVerified: true },
  distinctRenderedPixelDigests: 2, distinctChartSurfacePixelDigests: 2,
  canvasSurfacePixels: [359, 206],
  modelUpdateMs: { ...metrics }, wholeWindowSnapshotMs: { ...metrics },
  chartSurfaceSnapshotMs: { ...metrics }, updatePlusSnapshotMs: { median: 4, p95: 6 },
});

test("complete reports preserve the measured workload and valid timing evidence", () => {
  assert.doesNotThrow(() => validateTauriChartReport(tauriReport()));
  assert.doesNotThrow(() => validateSlintChartReport(slintReport(), capacityTrace));
  assert.doesNotThrow(() => validateTauriChartReport({ ...tauriReport(), chartUpdateMs: { median: 0, p95: 0, samples: 45 } }));
});

test("rejects Tauri reports with omitted or inconsistent workload and pixel evidence", () => {
  for (const change of [ { parityTraceRows: 8 }, { warmupCycles: 0 }, { measuredCycles: 4 },
    { distinctCanvasDigests: 1 }, { distinctCapacityCanvasDigests: undefined },
    { canvas: { pixelWidth: 359, pixelHeight: 0 } } ]) {
    assert.throws(() => validateTauriChartReport({ ...tauriReport(), ...change }), JSON.stringify(change));
  }
});

test("rejects Tauri latency missing, nonfinite, reversed or lacking 45 samples", () => {
  for (const bad of [undefined, { median: null, p95: 3, samples: 45 },
    { median: "2", p95: 3, samples: 45 }, { median: -1, p95: 3, samples: 45 }, { median: 4, p95: 3, samples: 45 },
    { median: 2, p95: Infinity, samples: 45 }, { median: 2, p95: 3, samples: 44 }]) {
    assert.throws(() => validateTauriChartReport({ ...tauriReport(), chartUpdateMs: bad }));
  }
});

test("rejects Slint reports missing independent chart pixels and capacity endpoints", () => {
  for (const change of [{ distinctRenderedPixelDigests: undefined },
    { distinctChartSurfacePixelDigests: 1 }, { traceRowsPerCycle: 8 }, { measuredCycles: 4 },
    { canvasSurfacePixels: [359, 0] }]) {
    assert.throws(() => validateSlintChartReport({ ...slintReport(), ...change }, capacityTrace));
  }
  for (const change of [{ oldestRetainedValue: 0 }, { latestRetainedValue: 1390 },
    { visibleSnapshotVerified: false }, { visibleSnapshotVerified: undefined }]) {
    const report = slintReport(); Object.assign(report.capacityVerification, change);
    assert.throws(() => validateSlintChartReport(report, capacityTrace));
  }
});

test("rejects Slint results without finite ordered timings from each measured operation", () => {
  for (const key of ["modelUpdateMs", "wholeWindowSnapshotMs", "chartSurfaceSnapshotMs", "updatePlusSnapshotMs"]) {
    for (const bad of [undefined, { median: 2, p95: null }, { median: 3, p95: 2 }, { median: -1, p95: 2 }]) {
      assert.throws(() => validateSlintChartReport({ ...slintReport(), [key]: bad }, capacityTrace));
    }
  }
});


test("Slint stdout cannot conceal duplicate or malformed report records", () => {
  const valid = JSON.stringify(slintReport());
  assert.deepEqual(parseSlintChartOutput(`Startup note\n${valid}\n`), slintReport());
  assert.throws(() => parseSlintChartOutput(`${valid}\n${valid}\n`));
  assert.throws(() => parseSlintChartOutput(`${valid}\n{"renderer": "Slint software renderer"\n`));
});


test("mismatched surfaces leave no success artifact; valid comparison writes exactly once", async () => {
  const directory = await mkdtemp(join(tmpdir(), "obdium-chart-report-"));
  try {
    const path = join(directory, "report.json");
    const tauri = tauriReport();
    const slint = slintReport();
    const mismatch = { tauri, slint: { ...slint, canvasSurfacePixels: [359, 207] }, sameSurfaceResolution: false };
    await assert.rejects(writeChartComparisonReport(path, mismatch));
    await assert.rejects(readFile(path), { code: "ENOENT" });
    await assert.rejects(writeChartComparisonReport(path, { ...mismatch, sameSurfaceResolution: true }));
    await assert.rejects(readFile(path), { code: "ENOENT" });
    const report = { tauri, slint, sameSurfaceResolution: true };
    await writeChartComparisonReport(path, report);
    assert.deepEqual(JSON.parse(await readFile(path, "utf8")), report);
    await assert.rejects(writeChartComparisonReport(path, report), { code: "EEXIST" });
  } finally {
    await rm(join(directory, "report.json"), { force: true });
    await rmdir(directory);
  }
});
