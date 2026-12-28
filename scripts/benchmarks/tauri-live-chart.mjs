import { createHash } from "node:crypto";
import { spawn, execFileSync } from "node:child_process";
import { createReadStream } from "node:fs";
import { get as httpGet } from "node:http";
import { readFile, lstat, realpath, writeFile } from "node:fs/promises";
import { performance } from "node:perf_hooks";
import { cpus, arch, release } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import {
  parseLiveChartCapacityTrace,
  parseLiveChartTrace,
} from "./live-chart-trace.mjs";

const SCRIPT_DIR = dirname(fileURLToPath(import.meta.url));
const REPOSITORY_ROOT = resolve(SCRIPT_DIR, "../..");
const EXPECTED_PROFILE_HASH = "8e9914897c888543426033276fd560038e71fa64db4623509dad5725907b4bae";
const EXPECTED_TAURI_DOCUMENT_TITLE = "OBDII Dashboard";
const EXPECTED_DISCONNECTED_LABEL = "ELM327 NOT CONNECTED";
const EXPECTED_DISCONNECTED_DETAILS = "NO CONNECTION ESTABLISHED";
const DISCONNECTED_UI_TIMEOUT_MS = 15_000;
const DISCONNECTED_UI_POLL_INTERVAL_MS = 100;
const MIN_CHART_SURFACE_PIXELS = 144;
const MAX_CHART_SURFACE_PIXELS = 2048;
const TRACE_FILES = {
  parity: "scripts/benchmarks/fixtures/live-chart-parity.csv",
  capacity: "scripts/benchmarks/fixtures/live-chart-capacity.csv",
};

export function parseWebViewDebugPort(value) {
  if (typeof value !== "string" || !/^[0-9]{1,5}$/.test(value)) {
    throw new Error("Hosted WebView2 debug port is missing or invalid");
  }
  const port = Number(value);
  if (!Number.isInteger(port) || port < 1024 || port > 65_535) {
    throw new Error("Hosted WebView2 debug port is outside the permitted range");
  }
  return port;
}

export function isDisconnectedBenchmarkProfile(connected, settingsText) {
  if (connected !== false) return false;
  if (settingsText !== null && typeof settingsText !== "string") return false;
  let settings;
  try {
    settings = settingsText === null ? {} : JSON.parse(settingsText);
  } catch {
    return false;
  }
  return !settings?.autoConnect;
}

export function isDisconnectedBenchmarkUi(state) {
  return state !== null && typeof state === "object"
    && state.ready === "complete"
    && state.title === EXPECTED_TAURI_DOCUMENT_TITLE
    && state.connectionLabel === EXPECTED_DISCONNECTED_LABEL
    && state.connectionDetails === EXPECTED_DISCONNECTED_DETAILS
    && isDisconnectedBenchmarkProfile(state.connected, state.settings);
}

export function parseCanvasSurfacePixels(canvas) {
  if (canvas === null || typeof canvas !== "object") {
    throw new Error("Tauri chart benchmark returned no canvas dimensions");
  }
  const { pixelWidth, pixelHeight } = canvas;
  if (![pixelWidth, pixelHeight].every((dimension) => Number.isSafeInteger(dimension)
    && dimension >= MIN_CHART_SURFACE_PIXELS
    && dimension <= MAX_CHART_SURFACE_PIXELS)) {
    throw new Error("Tauri chart canvas dimensions are outside the permitted range");
  }
  return { width: pixelWidth, height: pixelHeight };
}

export function sameChartSurfacePixels(canvas, slintPixels) {
  const target = parseCanvasSurfacePixels(canvas);
  return Array.isArray(slintPixels)
    && slintPixels.length === 2
    && slintPixels[0] === target.width
    && slintPixels[1] === target.height;
}

// A successful report must contain both integrity evidence and its full timing workload.
// Never infer a measurement from a count alone or allow JSON null to count as zero.
function validTimingSummary(summary, sampleCount) {
  return summary !== null && typeof summary === "object"
    && Number.isFinite(summary.median) && summary.median >= 0
    && Number.isFinite(summary.p95) && summary.p95 >= summary.median
    && (sampleCount === undefined || summary.samples === sampleCount);
}

function hasChangedPixels(count) {
  return Number.isSafeInteger(count) && count >= 2;
}

export function validateTauriChartReport(pageResult) {
  if (pageResult === null || typeof pageResult !== "object"
    || pageResult.parityTraceRows !== 9 || pageResult.warmupCycles !== 1
    || pageResult.measuredCycles !== 5 || pageResult.measuredUpdates !== 45
    || pageResult.capacityTraceRows !== 61 || pageResult.retainedCapacity !== 60
    || pageResult.exactDisplayedTail !== true
    || !hasChangedPixels(pageResult.distinctCanvasDigests)
    || !hasChangedPixels(pageResult.distinctCapacityCanvasDigests)) {
    throw new Error("Tauri chart benchmark postconditions failed");
  }
  parseCanvasSurfacePixels(pageResult.canvas);
  for (const key of ["chartUpdateMs", "eventToChartUpdateMs", "eventToCanvasReadMs"]) {
    if (!validTimingSummary(pageResult[key], 45)) {
      throw new Error(`Tauri chart benchmark invalid timing evidence: ${key}`);
    }
  }
}

export function validateSlintChartReport(slintResult, capacityTrace) {
  const capacity = slintResult?.capacityVerification;
  if (!Array.isArray(capacityTrace) || capacityTrace.length !== 61
    || slintResult?.traceRowsPerCycle !== 9 || slintResult.warmupCycles !== 1
    || slintResult.measuredCycles !== 5 || slintResult.measuredUpdates !== 45
    || capacity?.inputRows !== 61 || capacity.retainedRows !== 60
    || capacity.oldestRetainedValue !== capacityTrace[1].value
    || capacity.latestRetainedValue !== capacityTrace.at(-1).value
    || capacity.visibleSnapshotVerified !== true
    || !hasChangedPixels(slintResult.distinctRenderedPixelDigests)
    || !hasChangedPixels(slintResult.distinctChartSurfacePixelDigests)) {
    throw new Error("Slint chart benchmark postconditions failed");
  }
  const pixels = slintResult.canvasSurfacePixels;
  if (!Array.isArray(pixels) || pixels.length !== 2) {
    throw new Error("Slint chart benchmark returned invalid physical dimensions");
  }
  parseCanvasSurfacePixels({ pixelWidth: pixels[0], pixelHeight: pixels[1] });
  for (const key of ["modelUpdateMs", "wholeWindowSnapshotMs", "chartSurfaceSnapshotMs", "updatePlusSnapshotMs"]) {
    if (!validTimingSummary(slintResult[key])) {
      throw new Error(`Slint chart benchmark invalid timing evidence: ${key}`);
    }
  }
}

export function parseSlintChartOutput(output) {
  const lines = output.split(/\r?\n/).map((line) => line.trim());
  let result;
  for (const line of lines) {
    if (!line.startsWith("{")) continue;
    let candidate;
    try {
      candidate = JSON.parse(line);
    } catch {
      throw new Error("Slint chart benchmark returned a malformed JSON report");
    }
    if (typeof candidate.renderer !== "string" || !candidate.renderer.startsWith("Slint software renderer")) continue;
    if (result !== undefined) throw new Error("Slint chart benchmark returned duplicate JSON reports");
    result = candidate;
  }
  if (result === undefined) throw new Error("Slint chart benchmark returned no verified JSON report");
  return result;
}

export async function writeChartComparisonReport(output, report) {
  // Refuse to publish a success artifact even if a caller supplied a stale flag.
  if (report.sameSurfaceResolution !== true
    || !sameChartSurfacePixels(report.tauri.canvas, report.slint.canvasSurfacePixels)) {
    throw new Error("Tauri and Slint chart surfaces differ in physical dimensions; comparison remains incomplete");
  }
  await writeFile(output, `${JSON.stringify(report, null, 2)}\n`, { flag: "wx" });
}

function requireHostedWindowsDispatch() {
  const expected = {
    GITHUB_ACTIONS: "true",
    RUNNER_ENVIRONMENT: "github-hosted",
    RUNNER_OS: "Windows",
    GITHUB_EVENT_NAME: "workflow_dispatch",
    GITHUB_REPOSITORY: "croquete1/obdium",
  };
  for (const [name, value] of Object.entries(expected)) {
    if (process.env[name] !== value) throw new Error(`Requires hosted Windows workflow_dispatch: ${name}`);
  }
  const nodeMajor = Number(process.versions.node.split(".")[0]);
  if (!Number.isInteger(nodeMajor) || nodeMajor < 22 || typeof WebSocket !== "function") {
    throw new Error(`Requires Node.js 22+ WebSocket support; found ${process.versions.node}`);
  }
}

function sha256(bytes) {
  return createHash("sha256").update(bytes).digest("hex");
}

async function readVerifiedFile(path) {
  const details = await lstat(path);
  if (!details.isFile() || details.isSymbolicLink()) throw new Error("Unexpected benchmark file type");
  const bytes = await readFile(path);
  if (bytes.length === 0) throw new Error("Benchmark file is empty");
  return { bytes, sha256: sha256(bytes) };
}

async function hashVerifiedFile(path) {
  const details = await lstat(path);
  if (!details.isFile() || details.isSymbolicLink() || details.size === 0) {
    throw new Error("Unexpected benchmark file type or size");
  }
  const digest = createHash("sha256");
  for await (const chunk of createReadStream(path)) digest.update(chunk);
  return { size: details.size, sha256: digest.digest("hex") };
}

function safeApplicationEnvironment() {
  const allowed = [
    "PATH", "SystemRoot", "WINDIR", "TEMP", "TMP", "USERPROFILE",
    "APPDATA", "LOCALAPPDATA", "ProgramFiles", "ProgramFiles(x86)",
    "ProgramW6432", "PUBLIC", "COMSPEC", "HOMEDRIVE", "HOMEPATH",
    "USERNAME", "USERDOMAIN",
  ];
  const environment = {};
  for (const name of allowed) {
    if (process.env[name] !== undefined) environment[name] = process.env[name];
  }
  return environment;
}

async function fetchWebViewTargets(port) {
  const response = await new Promise((resolvePromise, rejectPromise) => {
    const request = httpGet({
      hostname: "127.0.0.1",
      port,
      path: "/json/list",
      headers: { accept: "application/json" },
    }, resolvePromise);
    request.setTimeout(2_000, () => request.destroy(new Error("WebView2 debug request timed out")));
    request.once("error", rejectPromise);
  });
  if (response.statusCode !== 200) {
    response.resume();
    throw new Error(`WebView2 target list returned HTTP ${response.statusCode ?? "unknown"}`);
  }
  response.setEncoding("utf8");
  const chunks = [];
  let bytes = 0;
  for await (const chunk of response) {
    bytes += Buffer.byteLength(chunk);
    if (bytes > 1_048_576) throw new Error("WebView2 target list exceeded its size limit");
    chunks.push(chunk);
  }
  try {
    return JSON.parse(chunks.join(""));
  } catch {
    throw new Error("WebView2 returned an invalid target list");
  }
}

function describeError(error) {
  const messages = [];
  let current = error;
  while (current instanceof Error && messages.length < 3) {
    messages.push(`${current.name}: ${current.message}`);
    current = current.cause;
  }
  return messages.join(" <- ") || "unknown WebView2 startup error";
}

async function findWebViewTarget(port, child) {
  const started = Date.now();
  let lastError = "no WebView2 debugging target";
  while (Date.now() - started < 45_000) {
    if (child.exitCode !== null || child.signalCode !== null) {
      throw new Error(`Tauri exited before WebView2 was ready (${child.exitCode ?? child.signalCode})`);
    }
    try {
      const targets = await fetchWebViewTargets(port);
      if (!Array.isArray(targets)) throw new Error("WebView2 returned an unexpected target list");
      const target = targets.find((entry) =>
        entry.type === "page"
        && /^https?:\/\/tauri\.localhost(?:\/|$)/.test(entry.url)
        && typeof entry.webSocketDebuggerUrl === "string"
      );
      if (target) {
        const debuggerUrl = new URL(target.webSocketDebuggerUrl);
        if (
          debuggerUrl.protocol !== "ws:"
          || debuggerUrl.port !== String(port)
          || !new Set(["127.0.0.1", "localhost", "::1"]).has(debuggerUrl.hostname)
        ) {
          throw new Error("WebView2 exposed an unexpected debugging endpoint");
        }
        return target;
      }
    } catch (error) {
      lastError = describeError(error);
    }
    await new Promise((resolvePromise) => setTimeout(resolvePromise, 250));
  }
  throw new Error(`Could not attach to the packaged Tauri WebView2: ${lastError}`);
}

class CdpConnection {
  #socket;
  #sequence = 0;
  #pending = new Map();

  constructor(socket) {
    this.#socket = socket;
    socket.addEventListener("message", (event) => {
      let message;
      try {
        message = JSON.parse(String(event.data));
      } catch {
        this.#rejectAll(new Error("Invalid WebView2 CDP message"));
        return;
      }
      if (!Number.isInteger(message.id)) return;
      const pending = this.#pending.get(message.id);
      if (!pending) return;
      this.#pending.delete(message.id);
      clearTimeout(pending.timer);
      if (message.error) pending.reject(new Error(`WebView2 CDP ${message.error.message}`));
      else pending.resolve(message.result ?? {});
    });
    socket.addEventListener("close", () => this.#rejectAll(new Error("WebView2 CDP closed")));
    socket.addEventListener("error", () => this.#rejectAll(new Error("WebView2 CDP failed")));
  }

  #rejectAll(error) {
    for (const pending of this.#pending.values()) {
      clearTimeout(pending.timer);
      pending.reject(error);
    }
    this.#pending.clear();
  }

  call(method, params = {}, timeoutMs = 10_000) {
    const id = ++this.#sequence;
    return new Promise((resolvePromise, rejectPromise) => {
      const timer = setTimeout(() => {
        this.#pending.delete(id);
        rejectPromise(new Error(`WebView2 CDP timed out: ${method}`));
      }, timeoutMs);
      this.#pending.set(id, { resolve: resolvePromise, reject: rejectPromise, timer });
      this.#socket.send(JSON.stringify({ id, method, params }));
    });
  }

  close() {
    if (this.#socket.readyState === WebSocket.OPEN) this.#socket.close();
  }
}

async function connectToTarget(target) {
  const socket = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((resolvePromise, rejectPromise) => {
    const timer = setTimeout(() => rejectPromise(new Error("WebView2 CDP connection timed out")), 10_000);
    socket.addEventListener("open", () => {
      clearTimeout(timer);
      resolvePromise();
    }, { once: true });
    socket.addEventListener("error", () => {
      clearTimeout(timer);
      rejectPromise(new Error("WebView2 CDP connection failed"));
    }, { once: true });
  });
  return new CdpConnection(socket);
}

async function evaluate(cdp, expression, timeoutMs = 10_000) {
  const response = await cdp.call("Runtime.evaluate", {
    expression,
    awaitPromise: true,
    returnByValue: true,
  }, timeoutMs);
  if (response.exceptionDetails) {
    throw new Error(response.exceptionDetails.text || "WebView2 script failed");
  }
  if (!Object.hasOwn(response.result ?? {}, "value")) {
    throw new Error("WebView2 returned no benchmark value");
  }
  return response.result.value;
}

async function waitForDisconnectedTauriUi(cdp) {
  const deadline = performance.now() + DISCONNECTED_UI_TIMEOUT_MS;
  let state;
  while (performance.now() < deadline) {
    const remaining = deadline - performance.now();
    state = await evaluate(cdp, `({
      ready: document.readyState,
      title: document.title,
      connected: window.connected,
      settings: localStorage.getItem("userSettings"),
      connectionLabel: document.getElementById("connection-label")?.textContent?.trim() ?? null,
      connectionDetails: document.getElementById("connection-details")?.textContent?.trim() ?? null,
    })`, Math.min(2_000, remaining));
    if (isDisconnectedBenchmarkUi(state)) return state;
    const delay = Math.min(DISCONNECTED_UI_POLL_INTERVAL_MS, deadline - performance.now());
    if (delay > 0) await new Promise((resolvePromise) => setTimeout(resolvePromise, delay));
  }
  throw new Error(`Packaged Tauri window did not reach an explicit disconnected production UI (${JSON.stringify(state)})`);
}

function buildPageProgram(parityTrace, capacityTrace) {
  return `(async () => {
    const parityTrace = ${JSON.stringify(parityTrace)};
    const capacityTrace = ${JSON.stringify(capacityTrace)};
    const settingsText = localStorage.getItem("userSettings");
    let settings = {};
    try { settings = settingsText === null ? {} : JSON.parse(settingsText); }
    catch { throw new Error("Stored Tauri benchmark settings are invalid"); }
    if (settings?.autoConnect || window.connected !== false) {
      throw new Error("Benchmark requires a disconnected, non-autoconnecting profile");
    }
    if (!window.__TAURI__?.event?.emit || typeof Chart !== "function") {
      throw new Error("Packaged Tauri events or production Chart.js are unavailable");
    }
    const [{ trackGraph, stopGraphTracking }, { dtcSession }] = await Promise.all([
      import("/scripts/features.js"),
      import("/scripts/dtc-session.mjs"),
    ]);
    const pageButton = document.querySelector('[data-screen="graphs"]');
    if (!(pageButton instanceof HTMLElement)) throw new Error("Production graphs page is missing");
    pageButton.click();
    await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));
    const chart = window.charts?.chart1;
    if (!window.graphsAvailable || !chart) throw new Error("Production chart instance is unavailable");
    chart.resize();
    if (chart.canvas.width <= 0 || chart.canvas.height <= 0) {
      throw new Error("Production chart has no drawable viewport");
    }

    const equal = (left, right) => left.length === right.length
      && left.every((value, index) => Object.is(value, right[index]));
    const digest = () => {
      const context = chart.canvas.getContext("2d");
      if (!context) throw new Error("Production chart has no Canvas2D context");
      const image = context.getImageData(0, 0, chart.canvas.width, chart.canvas.height);
      const data = new Uint32Array(image.data.buffer, image.data.byteOffset, image.data.byteLength / 4);
      const stride = Math.max(1, Math.floor(data.length / 16_384));
      let value = 2_166_136_261;
      for (let index = 0; index < data.length; index += stride) {
        value = Math.imul(value ^ data[index], 16_777_619) >>> 0;
      }
      return value;
    };
    const label = (elapsedMs) => {
      const minutes = Math.floor(elapsedMs / 60_000);
      const seconds = Math.floor((elapsedMs % 60_000) / 1_000);
      return String(minutes) + ":" + String(seconds).padStart(2, "0");
    };
    let expectedValues = null;
    let updateMs = null;
    let updateAt = null;
    const originalUpdate = Chart.prototype.update;
    Chart.prototype.update = function (...args) {
      const started = performance.now();
      const result = originalUpdate.apply(this, args);
      if (this === chart && expectedValues !== null && equal(this.data.datasets[0].data, expectedValues)) {
        updateMs = performance.now() - started;
        updateAt = performance.now();
      }
      return result;
    };
    const samples = [];
    const digests = new Set();
    const waitForRender = (expected, sentAt, expectedLabel, timeoutMs = 2_500) => new Promise((resolve, reject) => {
      const deadline = performance.now() + timeoutMs;
      let settled = false;
      const failTimer = setTimeout(() => {
        settled = true;
        reject(new Error("Production chart did not render the synthetic event before its deadline"));
      }, timeoutMs);
      const inspect = () => {
        if (settled) return;
        if (equal(chart.data.datasets[0].data, expected)
          && chart.data.labels.length === expected.length
          && chart.data.labels.at(-1) === expectedLabel
          && updateAt !== null) {
          requestAnimationFrame(() => requestAnimationFrame(() => {
            if (settled) return;
            try {
              const pixels = digest();
              settled = true;
              clearTimeout(failTimer);
              resolve({
                chartUpdateMs: updateMs,
                eventToChartUpdateMs: updateAt - sentAt,
                eventToCanvasReadMs: performance.now() - sentAt,
                pixelDigest: pixels,
              });
            } catch (error) {
              settled = true;
              clearTimeout(failTimer);
              reject(error);
            }
          }));
          return;
        }
        if (performance.now() > deadline) {
          settled = true;
          clearTimeout(failTimer);
          reject(new Error("Production chart data or elapsed-time labels differ from the trace"));
          return;
        }
        requestAnimationFrame(inspect);
      };
      requestAnimationFrame(inspect);
    });
    const emitAndWait = async (sample, sessionId, expected, expectedLabel) => {
      expectedValues = expected;
      updateMs = null;
      updateAt = null;
      const sentAt = performance.now();
      await window.__TAURI__.event.emit("update-graphs", {
        sessionId,
        name: "RPM",
        value: sample.value,
        unit: sample.unit,
        sequence: sample.sequence,
        elapsedMs: sample.elapsedMs,
      });
      const result = await waitForRender(expected, sentAt, expectedLabel);
      samples.push(result);
      digests.add(result.pixelDigest);
    };
    const measured = [];
    const capacityDigests = new Set();
    try {
      for (let cycle = 0; cycle < 6; cycle += 1) {
        if (cycle > 0) stopGraphTracking();
        const sessionId = String(20 + cycle);
        if (dtcSession.observe({ connected: true, sessionId }) !== "connected") {
          throw new Error("Could not establish an isolated synthetic chart session");
        }
        window.connected = true;
        await trackGraph("chart1", "RPM", "RPM");
        if (chart.data.datasets[0].data.length !== 0) throw new Error("Chart did not reset between runs");
        for (let index = 0; index < parityTrace.length; index += 1) {
          const sample = parityTrace[index];
          const expected = parityTrace.slice(0, index + 1).map((entry) => entry.value);
          await emitAndWait(sample, sessionId, expected, label(sample.elapsedMs));
          if (cycle > 0) measured.push(samples.at(-1));
        }
      }
      if (measured.length !== 45) throw new Error("Incomplete repeated Tauri chart measurements");

      stopGraphTracking();
      const capacitySession = "30";
      if (dtcSession.observe({ connected: true, sessionId: capacitySession }) !== "connected") {
        throw new Error("Could not start the synthetic capacity session");
      }
      window.connected = true;
      await trackGraph("chart1", "RPM", "RPM");
      chart.startTime = performance.now() + 990;
      for (let index = 0; index < capacityTrace.length; index += 1) {
        const sample = capacityTrace[index];
        const allValues = capacityTrace.slice(0, index + 1).map((entry) => entry.value);
        const expected = allValues.slice(-60);
        await emitAndWait(sample, capacitySession, expected, label(sample.elapsedMs));
        capacityDigests.add(samples.at(-1).pixelDigest);
      }
      const expectedTail = capacityTrace.slice(-60).map((entry) => entry.value);
      if (!equal(chart.data.datasets[0].data, expectedTail)
        || chart.data.datasets[0].data.includes(0)
        || chart.data.datasets[0].data.length !== 60) {
        throw new Error("Tauri chart did not retain the exact latest 60 observations");
      }
      if (digests.size < 2 || capacityDigests.size < 2) {
        throw new Error("Production canvas pixels did not change across the traces");
      }
      const summarize = (items, key) => {
        const values = items.map((item) => item[key]).sort((a, b) => a - b);
        const percentile = (ratio) => values[Math.ceil((values.length - 1) * ratio)];
        return { median: percentile(0.5), p95: percentile(0.95), samples: values.length };
      };
      const rectangle = chart.canvas.getBoundingClientRect();
      return {
        renderer: "Production Chart.js Canvas2D in packaged Tauri 2 / WebView2; app surface, not desktop compositor",
        browser: navigator.userAgent,
        viewport: {
          width: window.innerWidth,
          height: window.innerHeight,
          deviceScaleFactor: window.devicePixelRatio,
          physicalWidth: Math.round(window.innerWidth * window.devicePixelRatio),
          physicalHeight: Math.round(window.innerHeight * window.devicePixelRatio),
        },
        canvas: {
          cssWidth: rectangle.width,
          cssHeight: rectangle.height,
          pixelWidth: chart.canvas.width,
          pixelHeight: chart.canvas.height,
        },
        parityTraceRows: parityTrace.length,
        warmupCycles: 1,
        measuredCycles: 5,
        measuredUpdates: measured.length,
        capacityTraceRows: capacityTrace.length,
        retainedCapacity: chart.data.datasets[0].data.length,
        exactDisplayedTail: equal(chart.data.datasets[0].data, expectedTail),
        distinctCanvasDigests: digests.size,
        distinctCapacityCanvasDigests: capacityDigests.size,
        chartUpdateMs: summarize(measured, "chartUpdateMs"),
        eventToChartUpdateMs: summarize(measured, "eventToChartUpdateMs"),
        eventToCanvasReadMs: summarize(measured, "eventToCanvasReadMs"),
      };
    } finally {
      stopGraphTracking();
      window.connected = false;
      Chart.prototype.update = originalUpdate;
    }
  })()`;
}

async function startTauri(executable) {
  const child = spawn(executable, [], {
    cwd: process.env.RUNNER_TEMP,
    env: safeApplicationEnvironment(),
    stdio: "ignore",
    windowsHide: false,
  });
  await new Promise((resolvePromise, rejectPromise) => {
    child.once("spawn", resolvePromise);
    child.once("error", rejectPromise);
  });
  return child;
}

async function waitForChildExit(child, timeoutMs) {
  if (child.exitCode !== null || child.signalCode !== null) return true;
  return new Promise((resolvePromise) => {
    const timer = setTimeout(() => {
      child.removeListener("exit", onExit);
      resolvePromise(false);
    }, timeoutMs);
    const onExit = () => {
      clearTimeout(timer);
      resolvePromise(true);
    };
    child.once("exit", onExit);
  });
}

async function stopChild(child, requestGracefulClose) {
  if (child.exitCode !== null || child.signalCode !== null) return;
  try {
    await requestGracefulClose?.();
  } catch {
    // Fall back to bounded process termination if the Tauri window is unavailable.
  }
  if (await waitForChildExit(child, 5_000)) return;
  child.kill();
  if (await waitForChildExit(child, 5_000)) return;
  child.kill("SIGKILL");
  if (!(await waitForChildExit(child, 5_000))) {
    throw new Error("Tauri process did not stop after the bounded close attempts");
  }
}

async function runSlint(executable, canvasPixels) {
  const child = spawn(
    executable,
    ["--chart-benchmark", String(canvasPixels.width), String(canvasPixels.height)],
    {
      cwd: process.env.RUNNER_TEMP,
      env: safeApplicationEnvironment(),
      stdio: ["ignore", "pipe", "pipe"],
      windowsHide: false,
    },
  );
  const stdout = [];
  const stderr = [];
  let bytes = 0;
  for (const stream of [child.stdout, child.stderr]) {
    stream.on("data", (chunk) => {
      bytes += chunk.length;
      if (bytes > 64 * 1024) child.kill("SIGKILL");
      (stream === child.stdout ? stdout : stderr).push(chunk);
    });
  }
  const exitCode = await new Promise((resolvePromise, rejectPromise) => {
    const timer = setTimeout(() => {
      child.kill("SIGKILL");
      rejectPromise(new Error("Slint chart benchmark exceeded 60 seconds"));
    }, 60_000);
    child.once("error", (error) => {
      clearTimeout(timer);
      rejectPromise(error);
    });
    child.once("exit", (code) => {
      clearTimeout(timer);
      resolvePromise(code);
    });
  });
  if (exitCode !== 0) {
    throw new Error(`Slint chart benchmark failed (${exitCode}): ${Buffer.concat(stderr).toString("utf8").slice(-4096)}`);
  }
  return parseSlintChartOutput(Buffer.concat(stdout).toString("utf8"));
}

async function main() {
  requireHostedWindowsDispatch();
  const [workspace, repositoryRoot] = await Promise.all([
    realpath(process.env.GITHUB_WORKSPACE ?? ""),
    realpath(REPOSITORY_ROOT),
  ]);
  if (workspace.toLowerCase() !== repositoryRoot.toLowerCase() || !process.env.RUNNER_TEMP) {
    throw new Error("Unexpected hosted checkout or runner temporary directory");
  }
  const head = execFileSync("git", ["-C", workspace, "rev-parse", "HEAD"], { encoding: "utf8" }).trim();
  if (!/^[0-9a-f]{40}$/.test(head) || head !== process.env.GITHUB_SHA) {
    throw new Error("Benchmark checkout does not match the hosted workflow SHA");
  }

  const tempBuild = join(process.env.RUNNER_TEMP, "f22-windows-release");
  const tauriExecutable = join(tempBuild, "obdium.exe");
  const slintExecutable = join(tempBuild, "obdium-slint-preview.exe");
  const tauriSource = join(workspace, "backend/target/release/obdium.exe");
  const slintSource = join(workspace, "experiments/slint-preview/target/release/obdium-slint-preview.exe");
  const [tauriCopy, slintCopy, tauriBuild, slintBuild] = await Promise.all([
    readVerifiedFile(tauriExecutable), readVerifiedFile(slintExecutable),
    readVerifiedFile(tauriSource), readVerifiedFile(slintSource),
  ]);
  if (tauriCopy.sha256 !== tauriBuild.sha256 || slintCopy.sha256 !== slintBuild.sha256) {
    throw new Error("Startup fixture binaries differ from the checked-out release builds");
  }
  const cataloguePath = join(process.env.APPDATA ?? "", "com.obdium.app", "vpic.sqlite");
  const catalogue = await hashVerifiedFile(cataloguePath);
  if (catalogue.size !== 1_453_146_112 || catalogue.sha256 !== EXPECTED_PROFILE_HASH) {
    throw new Error("Tauri startup benchmark did not prepare the expected disposable profile");
  }

  const traceResults = await Promise.all(Object.entries(TRACE_FILES).map(async ([name, relativePath]) => {
    const file = await readVerifiedFile(join(workspace, relativePath));
    return [name, { text: file.bytes.toString("utf8"), sha256: file.sha256 }];
  }));
  const traceInputs = Object.fromEntries(traceResults);
  const parityTrace = parseLiveChartTrace(traceInputs.parity.text);
  const capacityTrace = parseLiveChartCapacityTrace(traceInputs.capacity.text);
  const featureFile = await readVerifiedFile(join(workspace, "frontend/scripts/features.js"));

  const port = parseWebViewDebugPort(process.env.OBDIUM_WEBVIEW2_DEBUG_PORT);
  const app = await startTauri(tauriExecutable);
  let cdp;
  let tauriResult;
  try {
    const target = await findWebViewTarget(port, app);
    cdp = await connectToTarget(target);
    await cdp.call("Runtime.enable");
    await cdp.call("Page.enable");
    await waitForDisconnectedTauriUi(cdp);
    const pageResult = await evaluate(cdp, buildPageProgram(parityTrace, capacityTrace), 210_000);
    validateTauriChartReport(pageResult);
    tauriResult = { targetUrl: target.url, ...pageResult };
  } finally {
    try {
      await stopChild(app, cdp ? async () => {
        const requested = await evaluate(cdp, `(() => {
          const appWindow = window.__TAURI__?.window?.getCurrentWindow?.();
          if (!appWindow || typeof appWindow.close !== "function") return false;
          void appWindow.close().catch(() => undefined);
          return true;
        })()`, 5_000);
        if (requested !== true) throw new Error("Tauri window close API is unavailable");
      } : undefined);
    } finally {
      cdp?.close();
    }
  }

  const canvasPixels = parseCanvasSurfacePixels(tauriResult.canvas);
  const slintResult = await runSlint(slintExecutable, canvasPixels);
  validateSlintChartReport(slintResult, capacityTrace);
  const sameSurfaceResolution = sameChartSurfacePixels(
    tauriResult.canvas,
    slintResult.canvasSurfacePixels,
  );
  const report = {
    head,
    host: {
      os: `Windows ${release()}`,
      architecture: arch(),
      cpu: cpus()[0]?.model ?? "unknown",
      node: process.versions.node,
    },
    binaries: {
      tauriSha256: tauriCopy.sha256,
      slintSha256: slintCopy.sha256,
    },
    inputs: {
      parityTraceSha256: traceInputs.parity.sha256,
      capacityTraceSha256: traceInputs.capacity.sha256,
      productionFeaturesSha256: featureFile.sha256,
    },
    tauri: tauriResult,
    slint: slintResult,
    sameSurfaceResolution,
    limitations: [
      "No desktop-compositor or physical-display presentation timestamp is claimed.",
      "Tauri event-to-canvas latency includes the production one-second graph sampling interval.",
      "The chart-only Slint component matches the Chart.js canvas dimensions, but the software renderers are different.",
      "The full-window Slint snapshot is reported separately from the chart-only surface.",
      "The production Tauri graph event has no ECU identity field; this fixture covers one CAN 7E8 source only.",
    ],
  };
  const output = join(process.env.RUNNER_TEMP, "tauri-live-chart.json");
  await writeChartComparisonReport(output, report);
  process.stdout.write(`OBDIUM_TAURI_CHART ${JSON.stringify(report)}\n`);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main().catch(async (error) => {
    const message = error instanceof Error ? error.message : "Tauri chart benchmark failed";
    process.stderr.write(`${message}\n`);
    const runnerTemp = process.env.RUNNER_TEMP;
    if (runnerTemp) {
      try {
        await writeFile(
          join(runnerTemp, "tauri-live-chart-failure.json"),
          `${JSON.stringify({
            head: process.env.GITHUB_SHA ?? "unknown",
            status: "failed",
            error: message,
          }, null, 2)}\n`,
          { flag: "wx" },
        );
      } catch (writeError) {
        if (!(writeError instanceof Error && "code" in writeError && writeError.code === "EEXIST")) {
          process.stderr.write("Could not save the bounded chart failure report\n");
        }
      }
    }
    process.exitCode = 1;
  });
}
