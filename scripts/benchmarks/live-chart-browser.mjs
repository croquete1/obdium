import { verifyFrame } from "./live-chart-frame.mjs";
import { trackGraph, stopGraphTracking } from "/scripts/features.js";
import { dtcSession } from "/scripts/dtc-session.mjs";

const MAX_CHART_POINTS = 60;

function parseTrace(text) {
  const lines = text.trim().split(/\r?\n/);
  if (lines.shift() !== "sequence,elapsed_ms,source,status,value,unit") {
    throw new Error("Unexpected shared live chart trace header");
  }

  let previousElapsedMs = -1;
  const trace = lines.map((line, index) => {
    const fields = line.split(",");
    if (
      fields.length !== 6
      || fields[0] !== String(index + 1)
      || fields[2] !== "7E8"
    ) {
      throw new Error(`Invalid shared live chart trace row ${index + 1}`);
    }
    const [sequence, elapsed, source, status, value, unit] = fields;
    const elapsedMs = Number(elapsed);
    if (
      !/^(0|[1-9]\d*)$/.test(elapsed)
      || !Number.isSafeInteger(elapsedMs)
      || elapsedMs <= previousElapsedMs
    ) {
      throw new Error(`Invalid shared live chart timestamp at row ${index + 1}`);
    }
    previousElapsedMs = elapsedMs;
    if (
      status === "observed"
      && unit === "RPM"
      && /^(0|[1-9]\d*)(\.\d+)?$/.test(value)
      && Number.isFinite(Number(value))
      && Number(value) >= 0
    ) {
      return { sequence: Number(sequence), elapsedMs, source, value: Number(value), unit };
    }
    if (status === "no-data" && value === "" && unit === "NO DATA") {
      return { sequence: Number(sequence), elapsedMs, source, value: null, unit };
    }
    throw new Error(`Invalid shared live chart outcome at row ${index + 1}`);
  });

  if (
    trace.length !== 9
    || trace.filter((sample) => sample.value !== null).length !== 7
    || trace.filter((sample) => sample.value === null).length !== 2
  ) {
    throw new Error("Unexpected shared live chart workload");
  }
  return trace;
}

function parseCapacityTrace(text) {
  const lines = text.trim().split(/\r?\n/);
  if (lines.shift() !== "sequence,elapsed_ms,source,status,value,unit") {
    throw new Error("Unexpected shared chart capacity trace header");
  }
  const trace = lines.map((line, index) => {
    const fields = line.split(",");
    if (
      fields.length !== 6
      || fields[0] !== String(index + 1)
      || fields[2] !== "7E8"
      || fields[3] !== "observed"
      || fields[5] !== "RPM"
    ) {
      throw new Error(`Invalid shared chart capacity trace row ${index + 1}`);
    }
    const elapsedMs = Number(fields[1]);
    const value = Number(fields[4]);
    if (
      !/^(0|[1-9]\d*)$/.test(fields[1])
      || !Number.isSafeInteger(elapsedMs)
      || elapsedMs !== index * 1000
      || !/^(0|[1-9]\d*)$/.test(fields[4])
      || !Number.isFinite(value)
    ) {
      throw new Error(`Invalid shared chart capacity value at row ${index + 1}`);
    }
    return { sequence: index + 1, elapsedMs, source: fields[2], value, unit: fields[5] };
  });
  if (trace.length !== MAX_CHART_POINTS + 1 || trace[0].value !== 0) {
    throw new Error("Unexpected shared chart capacity workload");
  }
  return trace;
}

function percentile(samples, ratio) {
  const ordered = [...samples].sort((left, right) => left - right);
  return ordered[Math.ceil(ordered.length * ratio) - 1];
}

function pixelDigest(image) {
  const data = new Uint32Array(image.data.buffer, image.data.byteOffset, image.data.byteLength / 4);
  const stride = Math.max(1, Math.floor(data.length / 16_384));
  let digest = 2_166_136_261;
  for (let index = 0; index < data.length; index += stride) {
    digest = Math.imul(digest ^ data[index], 16_777_619) >>> 0;
  }
  return digest;
}

async function loadTrace() {
  const response = await fetch("/__benchmark/live-chart-parity.csv", { cache: "no-store" });
  if (!response.ok) {
    throw new Error("Could not load the versioned chart trace");
  }
  return parseTrace(await response.text());
}

async function loadCapacityTrace() {
  const response = await fetch("/__benchmark/live-chart-capacity.csv", { cache: "no-store" });
  if (!response.ok) {
    throw new Error("Could not load the versioned chart capacity trace");
  }
  return parseCapacityTrace(await response.text());
}

function browserDelivery() {
  const handlers = window.__TAURI__?.event?.__benchmarkHandlers?.get("update-graphs");
  if (!(handlers instanceof Set) || handlers.size !== 1) {
    throw new Error("Expected one production update-graphs listener");
  }
  return (payload) => {
    for (const listener of handlers) listener({ payload });
  };
}

function sample(row) {
  return { sessionId: "2", name: "RPM", value: row.value, unit: row.unit };
}

async function waitForVisibleFrame() {
  await new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)));
  if (document.visibilityState !== "visible") throw new Error("Hidden native chart");
}

async function verifyCapacityWindow(chart, delivery, capacity) {
  const trace = capacity ? parseCapacityTrace(capacity) : await loadCapacityTrace();
  const context = chart.canvas.getContext("2d");
  if (!context) throw new Error("The production chart has no Canvas2D context");
  let fullDigest;
  let retainedDigest;
  const beforeCapacityDigest = pixelDigest(context.getImageData(0, 0, chart.canvas.width, chart.canvas.height));
  const originalSetInterval = window.setInterval;
  let tick;
  window.setInterval = (callback) => {
    tick = callback;
    return 2_147_483_647;
  };
  try {
    dtcSession.observe({ connected: true, sessionId: "2" });
    window.connected = true;
    await trackGraph("chart1", "RPM", "RPM");
    const send = delivery();
    if (typeof tick !== "function") throw new Error("Missing production timer callback");
    for (const [index, row] of trace.entries()) {
      await send(sample(row));
      chart.startTime = performance.now() - row.elapsedMs;
      tick();
      const expected = trace.slice(Math.max(0, index + 1 - MAX_CHART_POINTS), index + 1);
      if (
        JSON.stringify(chart.data.datasets[0].data) !== JSON.stringify(expected.map((sample) => sample.value))
      ) {
        throw new Error(`Production chart capacity differs at row ${row.sequence}`);
      }
      const expectedLabels = expected.map((sample) => {
        const totalSeconds = sample.elapsedMs / 1000;
        return `${Math.floor(totalSeconds / 60)}:${String(totalSeconds % 60).padStart(2, "0")}`;
      });
      if (JSON.stringify(chart.data.labels) !== JSON.stringify(expectedLabels)) {
        throw new Error(`Production chart capacity labels differ at row ${row.sequence}`);
      }
      if (expected.length === MAX_CHART_POINTS) {
        if (capacity) await waitForVisibleFrame();
        const digest = pixelDigest(verifyFrame(chart, expected.map((sample) => sample.value), window));
        if (index === MAX_CHART_POINTS - 1) fullDigest = digest;
        else retainedDigest = digest;
      }
    }
    const visibleCanvasChanged = retainedDigest !== undefined && fullDigest !== undefined
      && beforeCapacityDigest !== retainedDigest && fullDigest !== retainedDigest;
    if (!visibleCanvasChanged) {
      throw new Error("Production chart did not visibly render the retained capacity window");
    }
    return {
      inputRows: trace.length,
      retainedRows: chart.data.datasets[0].data.length,
      oldestRetainedValue: chart.data.datasets[0].data[0],
      latestRetainedValue: chart.data.datasets[0].data.at(-1),
      visibleCanvasChanged,
    };
  } finally {
    window.setInterval = originalSetInterval;
    stopGraphTracking();
  }
}

export async function runLiveChartBenchmark({
  warmupCycles = 1, measuredCycles = 5, native,
} = {}) {
  if (
    !Number.isInteger(warmupCycles)
    || warmupCycles < 0
    || warmupCycles > 5
    || !Number.isInteger(measuredCycles)
    || measuredCycles < 3
    || measuredCycles > 10
  ) {
    throw new Error("Use 0–5 warmup cycles and 3–10 measured cycles");
  }

  const trace = native ? parseTrace(native.trace) : await loadTrace();
  const capacity = native?.capacity;
  const delivery = native ? native.delivery : browserDelivery;
  const frames = [];
  const chart = window.charts?.chart1;
  if (
    !window.graphsAvailable
    || !chart
    || typeof Chart !== "function"
  ) {
    throw new Error("The production Chart.js instance is not available");
  }
  if (trace.length !== 9) throw new Error("Expected the nine-sample parity window");

  const graphButton = document.querySelector('[data-screen="graphs"]');
  if (!(graphButton instanceof HTMLElement)) {
    throw new Error("The production graphs page is missing");
  }
  graphButton.click();
  await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));
  chart.resize();
  if (chart.canvas.width <= 0 || chart.canvas.height <= 0) {
    throw new Error("The production chart has no drawable viewport");
  }

  const updates = [];
  const pixelDigests = [];
  const originalSetInterval = window.setInterval;
  let tick;
  window.setInterval = (callback) => {
    tick = callback;
    return 2_147_483_647;
  };
  const originalUpdate = Chart.prototype.update;
  let pendingUpdate = null;
  let completedUpdateMs = null;
  Chart.prototype.update = function (...args) {
    const started = performance.now();
    const result = originalUpdate.apply(this, args);
    const elapsedMs = performance.now() - started;
    if (
      this === chart
      && pendingUpdate !== null
      && JSON.stringify(this.data.datasets[0].data) === JSON.stringify(pendingUpdate.expected)
    ) {
      completedUpdateMs = elapsedMs;
      pendingUpdate = null;
    }
    return result;
  };

  try {
    const totalCycles = warmupCycles + measuredCycles;
    for (let cycle = 0; cycle < totalCycles; cycle += 1) {
      dtcSession.observe({ connected: true, sessionId: "2" });
      window.connected = true;
      await trackGraph("chart1", "RPM", "RPM");
      const send = delivery();
      if (typeof tick !== "function") throw new Error("Missing production timer callback");
      const context = chart.canvas.getContext("2d");
      if (!context) throw new Error("The production chart has no Canvas2D context");

      const cycleUpdates = [];
      for (let index = 0; index < trace.length; index += 1) {
        const row = trace[index];
        const expected = trace.slice(0, index + 1).map((sample) => sample.value);
        const expectedLabels = trace.slice(0, index + 1).map((sample) => {
          const minutes = Math.floor(sample.elapsedMs / 60_000);
          const seconds = Math.floor((sample.elapsedMs % 60_000) / 1_000);
          return `${minutes}:${String(seconds).padStart(2, "0")}`;
        });
        pendingUpdate = { expected };
        completedUpdateMs = null;
        await send(sample(row));
        chart.startTime = performance.now() - row.elapsedMs;
        const frameStart = performance.now();
        tick();
        if (pendingUpdate !== null || completedUpdateMs === null) {
          throw new Error(`Production chart update ${row.sequence} did not run`);
        }
        cycleUpdates.push(completedUpdateMs);

        const actual = chart.data.datasets[0].data;
        if (JSON.stringify(actual) !== JSON.stringify(expected)) {
          throw new Error(
            `Displayed readings differ at trace row ${row.sequence}: `
            + `${JSON.stringify(actual)} != ${JSON.stringify(expected)}`,
          );
        }
        if (JSON.stringify(chart.data.labels) !== JSON.stringify(expectedLabels)) {
          throw new Error(
            `Displayed time labels differ at trace row ${row.sequence}`,
          );
        }
        if (native) {
          await waitForVisibleFrame();
          if (cycle >= warmupCycles) frames.push(performance.now() - frameStart);
        }
        const frame = verifyFrame(chart, expected, window);
        if (cycle >= warmupCycles) {
          const digest = pixelDigest(frame);
          if (cycle === warmupCycles) pixelDigests.push(digest);
          else if (pixelDigests[index] !== digest) {
            throw new Error(`Inconsistent chart image at trace row ${row.sequence}`);
          }
          updates.push(cycleUpdates.at(-1));
        }
      }
    }
  } finally {
    pendingUpdate = null;
    Chart.prototype.update = originalUpdate;
    window.setInterval = originalSetInterval;
    stopGraphTracking();
  }
  const distinctCanvasDigests = new Set(pixelDigests).size;
  if (distinctCanvasDigests !== trace.length) {
    throw new Error("Expected nine distinct measured chart images");
  }
  const capacityVerification = await verifyCapacityWindow(chart, delivery, capacity);

  const rectangle = chart.canvas.getBoundingClientRect();
  return {
    ...(native ? {
      nextFramePairMs: { median: percentile(frames, 0.5), p95: percentile(frames, 0.95) },
    } : {}),
    renderer: native ? "Tauri native WebView / Chart.js Canvas2D"
      : "Chart.js Canvas2D in a local browser; Tauri IPC was stubbed locally",
    browser: navigator.userAgent,
    viewport: {
      width: window.innerWidth,
      height: window.innerHeight,
      deviceScaleFactor: window.devicePixelRatio,
    },
    canvas: {
      cssWidth: rectangle.width,
      cssHeight: rectangle.height,
      pixelWidth: chart.canvas.width,
      pixelHeight: chart.canvas.height,
    },
    traceRowsPerCycle: trace.length,
    warmupCycles,
    measuredCycles,
    updates: updates.length,
    capacityVerification,
    chartUpdateMs: { median: percentile(updates, 0.5), p95: percentile(updates, 0.95) },
    distinctCanvasDigests,
  };
}
