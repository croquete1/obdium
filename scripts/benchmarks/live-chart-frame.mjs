// The production chart has a two-pixel pale stroke and adaptive point radii.
// Search only around the expected observation, never across ticks or titles.
function hasStroke(image, x, y, scale) {
  const radius = Math.ceil(scale);
  for (let row = Math.max(0, y - radius); row <= Math.min(y + radius, image.height - 1); row++) {
    for (let col = Math.max(0, x - radius); col <= Math.min(x + radius, image.width - 1); col++) {
      const offset = (row * image.width + col) * 4;
      const { data } = image;
      if (data[offset] >= 235 && data[offset + 1] >= 230
        && data[offset + 2] >= 245 && data[offset + 3] >= 180) return true;
    }
  }
  return false;
}

// This checks the Canvas2D backing store, not compositor presentation time.
export function verifyFrame(chart, expected, viewport) {
  const { canvas, chartArea, currentDevicePixelRatio: scale } = chart;
  const box = canvas.getBoundingClientRect();
  if (!canvas.checkVisibility({ opacityProperty: true, visibilityProperty: true })
    || !(box.left >= 0 && box.top >= 0 && box.width > 0 && box.height > 0
      && box.right <= viewport.innerWidth && box.bottom <= viewport.innerHeight)
    || !(scale > 0 && scale <= 8 && canvas.width > 0 && canvas.height > 0
      && canvas.width * canvas.height <= 16_777_216)) {
    throw new Error("Missing, clipped or oversized production chart");
  }
  const points = chart.getDatasetMeta(0).data;
  if (!chart.isDatasetVisible(0) || chart.data.datasets[0].spanGaps !== false
    || points.length !== expected.length || !expected.length) {
    throw new Error("Unexpected production chart series");
  }
  const image = canvas.getContext("2d").getImageData(0, 0, canvas.width, canvas.height);
  for (const [index, value] of expected.entries()) {
    const { x, y, skip } = points[index];
    if (skip !== (value === null)) throw new Error(`Incorrect gap at position ${index + 1}`);
    if (skip) continue;
    if (!Number.isFinite(value)
      || !(x >= chartArea.left && x <= chartArea.right && y >= chartArea.top && y <= chartArea.bottom)
      || !(Math.abs(x - chart.scales.x.getPixelForValue(index)) < 0.5
        && Math.abs(y - chart.scales.y.getPixelForValue(value)) < 0.5)
      || !hasStroke(image, Math.round(x * scale), Math.round(y * scale), scale)) {
      throw new Error(`Missing or displaced reading at position ${index + 1}`);
    }
  }
  return image;
}
