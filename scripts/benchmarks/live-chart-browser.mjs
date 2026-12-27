import { trackGraph, stopGraphTracking } from "/scripts/features.js";
import { dtcSession } from "/scripts/dtc-session.mjs";
import {
  MAX_LIVE_CHART_POINTS,
  parseLiveChartCapacityTrace,
  parseLiveChartTrace,
} from "/__benchmark/live-chart-trace.mjs";

const MAX_CHART_POINTS = MAX_LIVE_CHART_POINTS;

function percentile(samples, ratio) {
  const ordered = [...samples].sort((left, right) => left - right);
  return ordered[Math.ceil(ordered.length * ratio) - 1];
}

function pixelDigest(context, canvas) {
  const image = context.getImageData(0, 0, canvas.width, canvas.height);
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
  return parseLiveChartTrace(await response.text());
}

async function loadCapacityTrace() {
  const response = await fetch("/__benchmark/live-chart-capacity.csv", { cache: "no-store" });
  if (!response.ok) {
    throw new Error("Could not load the versioned chart capacity trace");
  }
  return parseLiveChartCapacityTrace(await response.text());
}

async function verifyCapacityWindow(chart, handlersByName) {
  const trace = await loadCapacityTrace();
  const context = chart.canvas.getContext("2d");
  if (!context) throw new Error("The production chart has no Canvas2D context");
  const beforeCapacityDigest = pixelDigest(context, chart.canvas);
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
    const handlers = handlersByName.get("update-graphs");
    if (!(handlers instanceof Set) || handlers.size !== 1 || typeof tick !== "function") {
      throw new Error("Expected one production chart listener and timer callback");
    }
    for (const [index, row] of trace.entries()) {
      chart.startTime = performance.now() - row.elapsedMs;
      for (const listener of handlers) {
        listener({
          payload: { sessionId: "2", name: "RPM", value: row.value, unit: row.unit },
        });
      }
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
    }
    const visibleCanvasChanged = beforeCapacityDigest !== pixelDigest(context, chart.canvas);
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

export async function runLiveChartBenchmark({ warmupCycles = 1, measuredCycles = 5 } = {}) {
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

  const trace = await loadTrace();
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
  const pixelDigests = new Set();
  const originalSetInterval = window.setInterval;
  let tick;
  window.setInterval = (callback) => {
    tick = callback;
    return 2_147_483_647;
  };
  const handlersByName = window.__TAURI__?.event?.__benchmarkHandlers;
  if (!(handlersByName instanceof Map)) {
    window.setInterval = originalSetInterval;
    throw new Error("The local Tauri event stub is missing");
  }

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
      const handlers = handlersByName.get("update-graphs");
      if (!(handlers instanceof Set) || handlers.size !== 1 || typeof tick !== "function") {
        throw new Error("Expected one production update-graphs listener");
      }
      const context = chart.canvas.getContext("2d");
      if (!context) throw new Error("The production chart has no Canvas2D context");
      if (cycle === warmupCycles) pixelDigests.add(pixelDigest(context, chart.canvas));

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
        chart.startTime = performance.now() - row.elapsedMs;
        for (const listener of handlers) {
          listener({
            payload: {
              sessionId: "2",
              name: "RPM",
              value: row.value,
              unit: row.unit,
            },
          });
        }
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
        if (cycle >= warmupCycles) {
          updates.push(cycleUpdates.at(-1));
        }
      }
      if (cycle === warmupCycles) pixelDigests.add(pixelDigest(context, chart.canvas));
    }
  } finally {
    pendingUpdate = null;
    Chart.prototype.update = originalUpdate;
    window.setInterval = originalSetInterval;
    stopGraphTracking();
  }
  const capacityVerification = await verifyCapacityWindow(chart, handlersByName);

  const rectangle = chart.canvas.getBoundingClientRect();
  return {
    renderer: "Chart.js Canvas2D in a local browser; Tauri IPC was stubbed locally",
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
    measuredCycles,
    updates: updates.length,
    capacityVerification,
    chartUpdateMs: { median: percentile(updates, 0.5), p95: percentile(updates, 0.95) },
    distinctCanvasDigests: pixelDigests.size,
  };
}
