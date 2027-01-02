import assert from "node:assert/strict";
import { test } from "node:test";
import { verifyFrame } from "../../scripts/benchmarks/live-chart-frame.mjs";

const viewport = { innerWidth: 48, innerHeight: 24 };
const readings = [0, null, 8];

function fixture() {
  const box = { width: 48, height: 24, left: 0, top: 0, right: 48, bottom: 24 };
  const image = { ...box, data: new Uint8ClampedArray(48 * 24 * 4) };
  const points = [
    { x: 4, y: 20, skip: false },
    { x: 8, y: 20, skip: true },
    { x: 12, y: 12, skip: false },
  ];
  for (const { x, y, skip } of points) {
    if (!skip) image.data.set([247, 243, 255, 255], (48 * y + x) * 4);
  }
  const chart = {
    canvas: {
      ...box,
      getBoundingClientRect: () => box,
      checkVisibility: () => true,
      getContext: () => ({ getImageData: () => image }),
    },
    currentDevicePixelRatio: 1,
    chartArea: box,
    options: { scales: { x: { title: { text: "TIME" } }, y: { title: { text: "RPM" } } } },
    getDatasetMeta: () => ({ data: points }),
    isDatasetVisible: () => true,
    data: { datasets: [{ spanGaps: false }] },
    scales: {
      x: { getPixelForValue: (i) => 4 + 4 * i },
      y: { getPixelForValue: (v) => 20 - v },
    },
  };
  return { chart, image, points };
}

test("isolated zero and value render on either side of a gap", () => {
  const { chart, image } = fixture();
  assert.equal(verifyFrame(chart, readings, viewport), image);
  image.data.fill(0, 48 * 20 * 4);
  image.data.set([247, 243, 255, 255], (48 * 20 + 8) * 4);
  assert.throws(() => verifyFrame(chart, readings, viewport), /position 1/);
});

test("reject hidden and clipped canvases even with correct backing pixels", () => {
  const { chart } = fixture();
  assert.throws(() => verifyFrame(chart, readings, { ...viewport, innerWidth: 47 }), /clipped/);
  chart.canvas.checkVisibility = () => false;
  assert.throws(() => verifyFrame(chart, readings, viewport), /Missing/);
});

test("reject shifted values, invented zeros and interpolation across gaps", () => {
  const { chart, points } = fixture();
  assert.throws(() => verifyFrame(chart, [0, null, 7], viewport), /position 3/);
  assert.throws(() => verifyFrame(chart, [0, 0, 8], viewport), /gap/);
  chart.data.datasets[0].spanGaps = true;
  assert.throws(() => verifyFrame(chart, readings, viewport), /series/);
  chart.data.datasets[0].spanGaps = false;
  points[2].x -= 1;
  assert.throws(() => verifyFrame(chart, readings, viewport), /position 3/);
});

test("a skipped sample cannot retain a stale zero or a connecting stroke", () => {
  for (const y of [16, 20]) {
    const { chart, image } = fixture();
    image.data.set([247, 243, 255, 255], (48 * y + 8) * 4);
    assert.throws(() => verifyFrame(chart, readings, viewport), /stroke in gap 2/);
  }
});

test("a correct curve cannot stand in for the wrong quantity or time axis", () => {
  for (const axis of ["x", "y"]) {
    const { chart } = fixture();
    chart.options.scales[axis].title.text = "km/h";
    assert.throws(() => verifyFrame(chart, readings, viewport), /axis/);
  }
});
