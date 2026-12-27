import assert from "node:assert/strict";
import test from "node:test";
import {
  parseCanvasSurfacePixels,
  sameChartSurfacePixels,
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
