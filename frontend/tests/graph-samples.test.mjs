import assert from "node:assert/strict";
import { test } from "node:test";
import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";
import { createTrackerRegistry } from "../scripts/connection-lifecycle.mjs";
import { createGraphSampler } from "../scripts/graph-samples.mjs";
import { createDtcSessionGuard } from "../scripts/dtc-session.mjs";

function activeSession() {
  const session = createDtcSessionGuard();
  session.observe({ connected: true, sessionId: "2" });
  return session;
}

test("an actual zero is a valid sample", () => {
  const sampler = createGraphSampler();
  sampler.push({ value: 0, unit: "rpm" });
  assert.deepEqual(sampler.take(), { value: 0, unit: "RPM" });
});

test("missing and nonfinite measurements produce gaps", () => {
  const sampler = createGraphSampler();
  for (const payload of [
    { value: 0, unit: "NO DATA" },
    { value: 42, unit: " no data " },
    { value: null, unit: "RPM" },
    { value: NaN, unit: "RPM" },
    { value: Infinity, unit: "RPM" },
    { value: "0", unit: "RPM" },
    { value: 0 },
    undefined,
  ]) {
    sampler.push(payload);
    assert.equal(sampler.take(), null);
  }
});

test("each observed sample is consumed at most once", () => {
  const sampler = createGraphSampler();
  assert.equal(sampler.take(), null);
  sampler.push({ value: 1200, unit: "RPM" });
  assert.equal(sampler.take().value, 1200);
  assert.equal(sampler.take(), null);
  assert.equal(sampler.take(), null);
});

test("an unavailable update invalidates an earlier pending measurement", () => {
  const sampler = createGraphSampler();
  sampler.push({ value: 1200, unit: "RPM" });
  sampler.push({ value: 0, unit: "NO DATA" });
  assert.equal(sampler.take(), null);
});

test("the latest valid observation replaces earlier pending observations", () => {
  const sampler = createGraphSampler();
  sampler.push({ value: 0, unit: "NO DATA" });
  sampler.push({ value: 10, unit: "km/h" });
  sampler.push({ value: 6, unit: "mph" });
  assert.deepEqual(sampler.take(), { value: 6, unit: "MPH" });
  assert.equal(sampler.take(), null);
});

test("dimensionless and negative measurements are preserved", () => {
  const sampler = createGraphSampler();
  sampler.push({ value: -2, unit: "" });
  assert.deepEqual(sampler.take(), { value: -2, unit: "" });
});

test("legacy graph displays the shared parity trace without inventing readings", async () => {
  const trace = readFileSync(
    new URL("../../scripts/benchmarks/fixtures/live-chart-parity.csv", import.meta.url),
    "utf8",
  ).trim().split(/\r?\n/).slice(1).map((line) => {
    const [sequence, elapsedMs, source, status, value, unit] = line.split(",");
    return { sequence: Number(sequence), elapsedMs: Number(elapsedMs), source, status, value, unit };
  });
  const source = readFileSync(new URL("../scripts/features.js", import.meta.url), "utf8");
  const start = source.indexOf("const activeTrackers = createTrackerRegistry();");
  const end = source.indexOf("const notifications = createNotificationCenter", start);
  assert.ok(start >= 0 && end > start);

  let monotonic = 0;
  let listener;
  let tick;
  let redraws = 0;
  const graph = {
    data: { labels: [], datasets: [{ data: [] }] },
    options: { scales: { x: { title: {} }, y: { title: { text: "RPM" } } } },
    config: { options: {} },
    update() { redraws++; },
  };
  const context = {
    createGraphSampler: () => createGraphSampler(() => monotonic),
    createTrackerRegistry,
    dtcSession: activeSession(), window: { connected: true },
    Chart: { getChart: () => graph },
    performance: { now: () => monotonic },
    listen: async (_name, callback) => { listener = callback; return () => {}; },
    setInterval(callback) { tick = callback; return 1; },
    clearInterval() {},
  };
  runInNewContext(
    source.slice(start, end).replaceAll("export ", "") + "\nthis.trackGraph = trackGraph;",
    context,
  );

  assert.deepEqual(trace.map((row) => row.sequence), trace.map((_row, index) => index + 1));
  assert.ok(trace.every((row) => row.source === "7E8"));
  await context.trackGraph("rpm", "RPM", "RPM");
  for (const row of trace) {
    monotonic = row.elapsedMs;
    listener({
      payload: {
        sessionId: "2", sourceGeneration: 0, viewGeneration: 0,
        name: "RPM",
        value: row.status === "observed" ? Number(row.value) : null,
        unit: row.unit,
      },
    });
    tick();
  }

  assert.deepEqual(
    Array.from(graph.data.datasets[0].data),
    trace.map((row) => row.status === "observed" ? Number(row.value) : null),
  );
  assert.deepEqual(
    Array.from(graph.data.labels),
    trace.map((row) => `0:${String(row.elapsedMs / 1000).padStart(2, "0")}`),
  );
  assert.equal(redraws, trace.length + 1);
  assert.equal(trace.length, 9);
});

test("legacy graph retains the same bounded 60-sample window as native history", async () => {
  const trace = readFileSync(
    new URL("../../scripts/benchmarks/fixtures/live-chart-capacity.csv", import.meta.url),
    "utf8",
  ).trim().split(/\r?\n/).slice(1).map((line) => {
    const [sequence, elapsedMs, source, status, value, unit] = line.split(",");
    return { sequence: Number(sequence), elapsedMs: Number(elapsedMs), source, status, value, unit };
  });
  const source = readFileSync(new URL("../scripts/features.js", import.meta.url), "utf8");
  const start = source.indexOf("const activeTrackers = createTrackerRegistry();");
  const end = source.indexOf("const notifications = createNotificationCenter", start);
  assert.ok(start >= 0 && end > start);

  let monotonic = 0;
  let listener;
  let tick;
  const graph = {
    data: { labels: [], datasets: [{ data: [] }] },
    options: { scales: { x: { title: {} }, y: { title: { text: "RPM" } } } },
    config: { options: {} },
    update() {},
  };
  const context = {
    createGraphSampler: () => createGraphSampler(() => monotonic),
    createTrackerRegistry,
    dtcSession: activeSession(), window: { connected: true },
    Chart: { getChart: () => graph },
    performance: { now: () => monotonic },
    listen: async (_name, callback) => { listener = callback; return () => {}; },
    setInterval(callback) { tick = callback; return 1; },
    clearInterval() {},
  };
  runInNewContext(
    source.slice(start, end).replaceAll("export ", "") + "\nthis.trackGraph = trackGraph;",
    context,
  );

  assert.equal(trace.length, 61);
  assert.ok(trace.every((row, index) => row.sequence === index + 1));
  assert.ok(trace.every((row) => row.source === "7E8" && row.status === "observed" && row.unit === "RPM"));
  await context.trackGraph("rpm", "RPM", "RPM");
  for (const [index, row] of trace.entries()) {
    monotonic = row.elapsedMs;
    listener({
      payload: {
        sessionId: "2", sourceGeneration: 0, viewGeneration: 0,
        name: "RPM",
        value: Number(row.value),
        unit: row.unit,
      },
    });
    tick();
    const expected = trace.slice(Math.max(0, index + 1 - 60), index + 1);
    assert.deepEqual(
      Array.from(graph.data.datasets[0].data),
      expected.map((sample) => Number(sample.value)),
    );
    assert.deepEqual(
      Array.from(graph.data.labels),
      expected.map((sample) => {
        const totalSeconds = sample.elapsedMs / 1000;
        return `${Math.floor(totalSeconds / 60)}:${String(totalSeconds % 60).padStart(2, "0")}`;
      }),
    );
  }
  assert.equal(graph.data.labels.length, 60);
  assert.equal(graph.data.datasets[0].data[0], 810);
  assert.equal(graph.data.datasets[0].data.at(-1), 1400);
});

test("actual graph listener ignores malformed identities and uses monotonic elapsed time", async () => {
  const source = readFileSync(new URL("../scripts/features.js", import.meta.url), "utf8");
  const start = source.indexOf("const activeTrackers = createTrackerRegistry();");
  const end = source.indexOf("const notifications = createNotificationCenter", start);
  assert.ok(start >= 0 && end > start);
  const graph = {
    data: { labels: [], datasets: [{ data: [] }] },
    options: { scales: { x: { title: {} }, y: { title: { text: "RPM" } } } },
    config: { options: {} },
    update() {},
  };
  let monotonic = 100;
  let listener;
  let tick;
  let released = 0;
  const context = {
    createGraphSampler: () => createGraphSampler(() => monotonic),
    createTrackerRegistry,
    document: { getElementById: () => null },
    dtcSession: activeSession(), window: { connected: true },
    Chart: { getChart: () => graph },
    performance: { now: () => monotonic },
    Date: { now: () => { throw new Error("wall clock must not be used"); } },
    listen: async (name, callback) => {
      assert.equal(name, "update-graphs");
      listener = callback;
      return () => released++;
    },
    setInterval(callback) { tick = callback; return 1; },
    clearInterval() { released++; },
  };
  runInNewContext(
    source.slice(start, end).replaceAll("export ", "") +
      "\nthis.trackGraph = trackGraph; this.stopGraphTracking = stopGraphTracking;",
    context,
  );
  await context.trackGraph("rpm", "RPM", "RPM");
  listener({ payload: { sessionId: "2", sourceGeneration: 0, viewGeneration: 0, name: " rpm ", value: 0, unit: "rpm" } });
  for (const event of [undefined, {}, { payload: null }, { payload: { sessionId: "2", sourceGeneration: 0, viewGeneration: 0, name: 7 } },
    { payload: { sessionId: "2", sourceGeneration: 0, viewGeneration: 0, name: {} } }, { payload: { sessionId: "2", sourceGeneration: 0, viewGeneration: 0, name: "speed", value: 42, unit: "mph" } }]) {
    listener(event);
  }
  for (const sourceGeneration of [null, 1, undefined, "0"]) {
    listener({ payload: { sessionId: "2", sourceGeneration, viewGeneration: 0, name: "RPM", value: 900, unit: "RPM" } });
  }
  for (const sessionId of ["1", undefined, null, 2, "02"]) {
    listener({ payload: { sessionId, sourceGeneration: 0, viewGeneration: 0, name: "RPM", value: 900, unit: "RPM" } });
  }
  monotonic = 1100;
  tick();
  assert.deepEqual(Array.from(graph.data.labels), ["0:01"]);
  assert.deepEqual(Array.from(graph.data.datasets[0].data), [0]);
  listener({ payload: { sessionId: "2", sourceGeneration: 0, viewGeneration: 0, name: "RPM", value: 0, unit: "NO DATA" } });
  monotonic = 2100;
  tick();
  assert.deepEqual(Array.from(graph.data.labels), ["0:01", "0:02"]);
  assert.deepEqual(Array.from(graph.data.datasets[0].data), [0, null]);
  // A delayed timer must not present an old queued reading as current.
  listener({ payload: { sessionId: "2", sourceGeneration: 0, viewGeneration: 0, name: "RPM", value: 1200, unit: "RPM" } });
  monotonic = 4100;
  tick();
  assert.deepEqual(Array.from(graph.data.labels), ["0:01", "0:02", "0:04"]);
  assert.deepEqual(Array.from(graph.data.datasets[0].data), [0, null, null]);
  context.stopGraphTracking();
  assert.equal(released, 2);
  assert.deepEqual(Array.from(graph.data.labels), []);
  assert.deepEqual(Array.from(graph.data.datasets[0].data), []);
  listener({ payload: { sessionId: "2", sourceGeneration: 0, viewGeneration: 0, name: "RPM", value: 5000, unit: "RPM" } });
  monotonic = 5100;
  tick();
  assert.deepEqual(Array.from(graph.data.labels), []);
  assert.deepEqual(Array.from(graph.data.datasets[0].data), []);

  await context.trackGraph("rpm", "speed", " km/h ");
  assert.equal(graph.options.scales.y.title.text, "KM/H");
  monotonic = 6100;
  tick();
  assert.deepEqual(Array.from(graph.data.datasets[0].data), [null]);
  listener({ payload: { sessionId: "2", sourceGeneration: 0, viewGeneration: 0, name: "speed", value: 42, unit: "mph" } });
  monotonic = 7100;
  tick();
  assert.equal(graph.options.scales.y.title.text, "MPH");
  assert.deepEqual(Array.from(graph.data.datasets[0].data), [42]);
  // The card bridge sends Unit::Ratio as an empty unit string.
  const name = "O2 Sensor (1) AFR";
  await context.trackGraph("rpm", name, "ratio");
  listener({ payload: { sessionId: "2", sourceGeneration: 0, viewGeneration: 0, name, value: 0.98828125, unit: "" } });
  monotonic += 1000;
  tick();
  assert.equal(graph.options.scales.y.title.text, "RATIO");
  assert.deepEqual(Array.from(graph.data.datasets[0].data), [0.98828125]);

  await context.trackGraph("rpm", "ratio", "");
  assert.equal(graph.options.scales.y.title.text, "");
  listener({ payload: { sessionId: "2", sourceGeneration: 0, viewGeneration: 0, name: "ratio", value: 0.9, unit: "" } });
  context.dtcSession.observe({ connected: true, sessionId: "3" });
  monotonic = 8100;
  tick();
  assert.deepEqual(Array.from(graph.data.labels), []);
  assert.deepEqual(Array.from(graph.data.datasets[0].data), []);
});

test("pause freezes chart history and retires queued graph samples across rapid resume", async () => {
  const source = readFileSync(new URL("../scripts/features.js", import.meta.url), "utf8");
  const start = source.indexOf("const activeTrackers = createTrackerRegistry();");
  const end = source.indexOf("const notifications = createNotificationCenter", start);
  let monotonic = 0, listener, tick, redraws = 0;
  const graph = {
    data: { labels: [], datasets: [{ data: [] }] },
    options: { scales: { x: { title: {} }, y: { title: { text: "RPM" } } } },
    config: { options: {} },
    update() { redraws++; },
  };
  const window = { connected: true, obdViewPaused: false, obdViewGeneration: 0 };
  const context = {
    createGraphSampler: () => createGraphSampler(() => monotonic),
    createTrackerRegistry, dtcSession: activeSession(), window,
    Chart: { getChart: () => graph }, performance: { now: () => monotonic },
    listen: async (_name, callback) => { listener = callback; return () => {}; },
    setInterval(callback) { tick = callback; return 1; }, clearInterval() {},
  };
  runInNewContext(source.slice(start, end).replaceAll("export ", "") +
    "\nthis.trackGraph = trackGraph;", context);
  const sample = (value, viewGeneration = window.obdViewGeneration) =>
    listener({ payload: { sessionId: "2", sourceGeneration: 0, viewGeneration, name: "RPM", value, unit: "RPM" } });
  const points = () => Array.from(graph.data.datasets[0].data);
  await context.trackGraph("rpm", "RPM", "RPM");
  sample(100);
  monotonic = 1000;
  tick();
  assert.deepEqual(points(), [100]);
  sample(900);
  window.obdViewPaused = true;
  window.obdViewGeneration = 1;
  monotonic = 2000;
  const before = redraws;
  tick();
  sample(555, 0);
  for (let second = 3; second <= 65; second++) {
    monotonic = second * 1000;
    tick();
  }
  assert.deepEqual(points(), [100], "pause must not append gaps or evict history");
  assert.equal(redraws, before);
  window.obdViewPaused = false;
  window.obdViewGeneration = 2;
  sample(700, 0);
  monotonic = 66000;
  tick();
  assert.deepEqual(points(), [100, null]);
  sample(0);
  monotonic = 67000;
  tick();
  assert.deepEqual(points(), [100, null, 0]);
  sample(123);
  // Both transitions can occur between two rendering ticks.
  window.obdViewPaused = true;
  window.obdViewGeneration = 3;
  window.obdViewPaused = false;
  window.obdViewGeneration = 4;
  sample(42);
  sample(777, 2);
  monotonic = 68000;
  tick();
  assert.deepEqual(points(), [100, null, 0, null, 42]);
  assert.equal(graph.data.labels.at(-2), "PAUSE");
});

test("queued measurement expires at the exclusive age boundary", () => {
  let now = 100;
  const sampler = createGraphSampler(() => now);
  sampler.push({ value: 0, unit: "RPM" });
  now = 2099;
  assert.deepEqual(sampler.take(), { value: 0, unit: "RPM" });
  sampler.push({ value: 1200, unit: "RPM" });
  now = 4099;
  assert.equal(sampler.take(), null);
  assert.equal(sampler.take(), null);
  sampler.push({ value: 800, unit: "RPM" });
  now = 4100;
  assert.deepEqual(sampler.take(), { value: 800, unit: "RPM" });
});

test("invalid or reversed receipt clock cannot publish a measurement", () => {
  let now = 100;
  const sampler = createGraphSampler(() => now);
  sampler.push({ value: 1200, unit: "RPM" });
  now = 99;
  assert.equal(sampler.take(), null);
  now = NaN;
  sampler.push({ value: 1200, unit: "RPM" });
  now = 100;
  assert.equal(sampler.take(), null);
  sampler.push({ value: 1200, unit: "RPM" });
  now = Infinity;
  assert.equal(sampler.take(), null);
});

test("disconnect clears every selected chart and dataset after releasing trackers", async () => {
  const source = readFileSync(new URL("../scripts/features.js", import.meta.url), "utf8");
  const start = source.indexOf("const activeTrackers = createTrackerRegistry();");
  const end = source.indexOf("const notifications = createNotificationCenter", start);
  assert.ok(start >= 0 && end > start);
  let released = 0;
  const redraws = [];
  const toggle = { dataset: { value: "0C" }, textContent: "RPM" };
  const makeGraph = (id) => ({
    data: { labels: [], datasets: [{ data: [] }, { data: [] }] },
    options: { scales: { x: { title: {} }, y: { title: { text: "RPM" } } } },
    config: { options: {} },
    update() { redraws.push([id, released]); },
  });
  const charts = new Map([["first", makeGraph("first")], ["second", makeGraph("second")]]);
  const context = {
    createTrackerRegistry,
    createGraphSampler,
    document: { getElementById: id => id === "first-selected" ? toggle : null },
    dtcSession: activeSession(), window: { connected: true },
    Chart: { getChart: (id) => charts.get(id) },
    performance: { now: () => 100 },
    listen: async () => () => released++,
    setInterval: () => 1,
    clearInterval: () => released++,
  };
  runInNewContext(
    source.slice(start, end).replaceAll("export ", "") +
      "\nthis.trackGraph = trackGraph; this.stopGraphTracking = stopGraphTracking; this.graphSelections = graphSelections;",
    context,
  );
  await context.trackGraph("first", "RPM", "RPM", "0C");
  await context.trackGraph("missing", "RPM", "RPM");
  await context.trackGraph("second", "RPM", "RPM");
  for (const chart of charts.values()) {
    chart.data.labels = ["0:01"];
    chart.data.datasets[0].data = [1000];
    chart.data.datasets[1].data = [2000];
  }
  redraws.length = 0;
  context.stopGraphTracking();
  assert.equal(released, 4);
  assert.deepEqual(redraws, [["first", 4], ["second", 4]]);
  for (const chart of charts.values()) {
    assert.deepEqual(Array.from(chart.data.labels), []);
    for (const dataset of chart.data.datasets) {
      assert.deepEqual(Array.from(dataset.data), []);
    }
  }
  assert.deepEqual(Array.from(context.graphSelections.keys()), ["first", "missing", "second"]);
  const signal = { pid: "0C", pidName: "RPM", unit: "rpm" };
  for (const catalog of [[], [{ ...signal, pid: "0D" }], [signal, signal]]) {
    context.resumeGraphTracking(catalog);
    assert.equal(redraws.length, 2);
    assert.equal(toggle.textContent, "NONE SELECTED");
    assert.equal(toggle.dataset.value, "0");
    assert.equal(charts.get("first").options.scales.y.title.text, "");
  }
  context.resumeGraphTracking([{ ...signal, unit: "rev/min" }]);
  assert.equal(redraws.length, 3);
  assert.equal(toggle.textContent, "RPM");
  assert.equal(toggle.dataset.value, "0C");
  assert.equal(charts.get("first").options.scales.y.title.text, "REV/MIN");
  context.stopGraphTracking();
  context.dtcSession.observe({ connected: true, sessionId: "3", serialPort: "DEMO MODE" });
  await context.trackGraph("first", "RPM", "RPM", "0C");
  context.stopGraphTracking();
  const before = redraws.length;
  context.dtcSession.observe({ connected: true, sessionId: "4", serialPort: "FAKE" });
  context.resumeGraphTracking([signal]);
  assert.equal(redraws.length, before);
  assert.equal(toggle.textContent, "NONE SELECTED");
});

test("a chart redraw failure cannot interrupt disconnect cleanup", () => {
  const source = readFileSync(new URL("../scripts/features.js", import.meta.url), "utf8");
  const start = source.indexOf("export function stopGraphTracking()");
  const end = source.indexOf("export function resumeGraphTracking(", start);
  assert.ok(start >= 0 && end > start);
  const order = [];
  const errors = [];
  const failure = new Error("synthetic redraw failure");
  const makeGraph = (id) => ({
    data: { labels: ["0:01"], datasets: [{ data: [1000] }] },
    options: { scales: { y: { title: {} } } },
    update() {
      order.push(id);
      if (id === "first") throw failure;
    },
  });
  const charts = new Map([["first", makeGraph("first")], ["second", makeGraph("second")]]);
  const context = {
    activeTrackers: { stopAll() { order.push("stop"); } },
    document: { getElementById: () => null },
    graphSelections: charts,
    Chart: { getChart: (id) => charts.get(id) },
    console: { error: (...args) => errors.push(args) },
  };
  runInNewContext(source.slice(start, end).replace("export ", "") +
    "\nthis.stopGraphTracking = stopGraphTracking;", context);
  assert.doesNotThrow(() => context.stopGraphTracking());
  assert.deepEqual(order, ["stop", "first", "second"]);
  assert.equal(errors.length, 1);
  assert.equal(errors[0][1], failure);
  for (const chart of charts.values()) {
    assert.deepEqual(Array.from(chart.data.labels), []);
    assert.deepEqual(Array.from(chart.data.datasets[0].data), []);
  }
});

test("all four real chart controls retire failed graphs without interrupting cleanup", async () => {
  const read = path => readFileSync(new URL("../" + path, import.meta.url), "utf8");
  const html = read("index.html");
  const bootstrap = read("scripts/bootstrap.js");
  const source = read("scripts/features.js");
  const nodes = new Map([...html.matchAll(/\bid="([^"]+)"/g)].map(([, id]) =>
    [id, { style: {}, dataset: {}, getContext: () => id }]));
  const destroyed = [];
  const released = [];
  const timers = new Set();
  const window = { connected: true, __TAURI__: { event: {} }, addEventListener() {} };
  class Chart {
    static getChart(id) { return window.charts[id]; }
    constructor(id, config) {
      this.id = id;
      this.config = config;
      this.options = config.options;
      this.data = config.data;
    }
    update() { if (this.fail) throw new Error("synthetic redraw failure"); }
    destroy() { destroyed.push(this.id); }
  }
  const context = {
    Chart, window, createTrackerRegistry, createGraphSampler, dtcSession: activeSession(),
    performance: { now: () => 10 },
    document: { getElementById: id => nodes.get(id) ?? null },
    setInterval(callback) { timers.add(callback); return callback; },
    clearInterval(callback) { timers.delete(callback); },
  };
  window.__TAURI__.event.listen = async (_, callback) => () => released.push(callback);
  // The graph module imports its own listener. The classic startup script
  // no longer creates a global alias for the serial refresh button.
  context.listen = window.__TAURI__.event.listen;
  runInNewContext(bootstrap.split("/// Toggle different screens")[0], context);
  const start = source.indexOf("const activeTrackers = createTrackerRegistry();");
  const end = source.indexOf("const notifications = createNotificationCenter", start);
  runInNewContext(source.slice(start, end).replaceAll("export ", ""), context);
  const ids = ["chart3", "chart4", "chart1", "chart2"];
  for (const id of ids) {
    await context.trackGraph(id, "RPM", "rpm", "0C");
    window.charts[id].fail = true;
  }
  assert.equal(timers.size, 4);
  context.stopGraphTracking();
  assert.equal(timers.size, 0);
  assert.equal(new Set(released).size, 4);
  assert.deepEqual(destroyed, ids);
  for (const id of ids) {
    assert.equal(nodes.get(id + "-selected").disabled, true);
    assert.equal(nodes.get(id).style.visibility, "hidden");
  }
});

for (const stage of ["selection", "tick", "resize", "disconnect", "pending", "disposed", "listener", "stale-listener"]) {
  const title = stage === "stale-listener"
    ? "a stale listener rejection cannot disable a newer graph selection"
    : `chart failure during ${stage} isolates the failed canvas and releases tracking`;
  test(title, async () => {
    const read = file => readFileSync(new URL("../scripts/" + file, import.meta.url), "utf8");
    const bootstrap = read("bootstrap.js");
    const source = read("features.js");
    const nodes = new Map();
    const timers = new Set();
    const listeners = new Set();
    let resize;
    let fail = false;
    let failListener = false;
    let listenerCalls = 0;
    let rejectPendingListener;
    const window = {
      connected: true,
      __TAURI__: { event: {} },
      addEventListener(name, callback) {
        assert.equal(name, "resize");
        resize = callback;
      },
    };
    class Chart {
      static getChart(id) { return window.charts[id]; }
      constructor(id, config) {
        this.id = id;
        this.config = config;
        this.options = config.options;
        this.data = config.data;
      }
      update() {
        if (fail && this.id === "chart1") throw new Error("render failed");
      }
      resize() { this.update(); }
      destroy() {
        this.destroyed = true;
        if (stage === "disposed") throw new Error("already disposed");
      }
    }
    const context = {
      Chart, window, createTrackerRegistry, createGraphSampler, dtcSession: activeSession(),
      performance: { now: () => 1000 },
      document: {
        getElementById(id) {
          if (!nodes.has(id)) nodes.set(id, { style: {}, dataset: {}, getContext: () => id });
          return nodes.get(id);
        },
      },
      listen: async (_, callback) => {
        listenerCalls++;
        if (stage === "stale-listener" && listenerCalls === 2) {
          return new Promise((_resolve, reject) => {
            rejectPendingListener = reject;
          });
        }
        if (failListener) {
          failListener = false;
          throw new Error("event listener unavailable");
        }
        listeners.add(callback);
        return () => listeners.delete(callback);
      },
      setInterval(callback) { timers.add(callback); return callback; },
      clearInterval(callback) { timers.delete(callback); },
    };
    window.__TAURI__.event.listen = context.listen;
    runInNewContext(bootstrap.split("/// Toggle different screens")[0], context);
    const start = source.indexOf("const activeTrackers = createTrackerRegistry();");
    const end = source.indexOf("const notifications = createNotificationCenter", start);
    runInNewContext(source.slice(start, end).replaceAll("export ", "") +
      "\nthis.track = trackGraph; this.stop = stopGraphTracking;", context);
    const failed = window.charts.chart1;
    await context.track("chart2", "RPM", "rpm");
    if (stage === "stale-listener") {
      const stale = context.track("chart1", "RPM", "rpm");
      assert.equal(typeof rejectPendingListener, "function");
      await context.track("chart1", "Speed", "km/h");
      rejectPendingListener(new Error("old subscription failed"));
      await stale;
      assert.ok(window.charts.chart1);
      assert.equal(nodes.has("chart1-selected"), false);
      assert.notEqual(context.document.getElementById("chart1").style.visibility, "hidden");
      assert.equal(timers.size, 2);
      assert.equal(listeners.size, 2);
      context.stop();
      assert.equal(timers.size + listeners.size, 0);
      return;
    }
    fail = stage === "selection";
    failListener = stage === "listener";
    const registration = context.track("chart1", "RPM", "rpm");
    if (stage === "pending") {
      fail = true;
      resize();
    }
    await registration;
    fail = true;
    if (stage === "disposed") failed.config = null;
    if (stage === "resize") resize();
    if (stage === "tick" || stage === "disposed") {
      for (const tick of timers) tick();
    }
    if (stage === "disconnect") context.stop();
    assert.equal(failed.destroyed, true);
    assert.equal(nodes.get("chart1-selected").disabled, true);
    assert.equal(nodes.get("chart1-selected").dataset.value, "0");
    assert.equal(nodes.get("chart1-selected").textContent, "UNAVAILABLE");
    assert.equal(nodes.get("chart1").style.visibility, "hidden");
    assert.match(nodes.get("graphs-status").textContent, /UNAVAILABLE/);
    assert.ok(window.charts.chart2);
    await context.track("chart1", "RPM", "rpm");
    resize();
    const remaining = stage === "disconnect" ? 0 : 1;
    assert.equal(timers.size, remaining);
    assert.equal(listeners.size, remaining);
    context.stop();
    assert.equal(timers.size + listeners.size, 0);
  });
}
