import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";
import {
  isDisconnectedBenchmarkUi,
  isDisconnectedBenchmarkProfile,
  parseWebViewDebugPort,
} from "../../scripts/benchmarks/tauri-live-chart.mjs";
import {
  MAX_LIVE_CHART_POINTS,
  parseLiveChartCapacityTrace,
  parseLiveChartTrace,
} from "../../scripts/benchmarks/live-chart-trace.mjs";

test("hosted WebView2 debug port accepts only a bounded numeric loopback port", () => {
  assert.equal(parseWebViewDebugPort("55554"), 55_554);
  assert.throws(() => parseWebViewDebugPort(undefined));
  assert.throws(() => parseWebViewDebugPort("80"));
  assert.throws(() => parseWebViewDebugPort("65536"));
  assert.throws(() => parseWebViewDebugPort("55554;whoami"));
});

test("chart benchmark requires an observed disconnected non-autoconnecting profile", () => {
  assert.equal(isDisconnectedBenchmarkProfile(undefined, null), false);
  assert.equal(isDisconnectedBenchmarkProfile(null, null), false);
  assert.equal(isDisconnectedBenchmarkProfile(false, '{"autoConnect":false}'), true);
  assert.equal(isDisconnectedBenchmarkProfile(true, null), false);
  assert.equal(isDisconnectedBenchmarkProfile(false, '{"autoConnect":true}'), false);
  assert.equal(isDisconnectedBenchmarkProfile(false, "not-json"), false);
});

test("chart benchmark waits for the packaged production UI's confirmed disconnected state", () => {
  const state = {
    ready: "complete",
    title: "OBDII Dashboard",
    connected: false,
    settings: null,
    connectionLabel: "ELM327 NOT CONNECTED",
    connectionDetails: "NO CONNECTION ESTABLISHED",
  };
  assert.equal(isDisconnectedBenchmarkUi(state), true);
  assert.equal(isDisconnectedBenchmarkUi({ ...state, connected: undefined }), false);
  assert.equal(isDisconnectedBenchmarkUi({ ...state, connected: true }), false);
  assert.equal(isDisconnectedBenchmarkUi({ ...state, title: "OBDium" }), false);
  assert.equal(isDisconnectedBenchmarkUi({ ...state, connectionDetails: "" }), false);
});

const parityTrace = await readFile(
  new URL("../../scripts/benchmarks/fixtures/live-chart-parity.csv", import.meta.url),
  "utf8",
);
const capacityTrace = await readFile(
  new URL("../../scripts/benchmarks/fixtures/live-chart-capacity.csv", import.meta.url),
  "utf8",
);

test("parity fixture preserves zero, no-data gaps, and sequence timing", () => {
  const trace = parseLiveChartTrace(parityTrace);
  assert.equal(trace.length, 9);
  assert.deepEqual(trace.map((sample) => sample.value), [
    0, 750, null, 1000, 1250, 500, null, 1500, 1000,
  ]);
  assert.deepEqual(trace.map((sample) => sample.elapsedMs), [
    1000, 2000, 3000, 4000, 5000, 6000, 7000, 8000, 9000,
  ]);
});

test("parity fixture rejects reordered or ambiguous observations", () => {
  assert.throws(() => parseLiveChartTrace(parityTrace.replace("2,2000", "3,2000")));
  assert.throws(() => parseLiveChartTrace(parityTrace.replace("3,3000,7E8,no-data,,NO DATA", "3,3000,7E8,observed,,RPM")));
  assert.throws(() => parseLiveChartTrace(parityTrace.replace("1,1000", "1,0")));
});

test("capacity fixture is one entry over the production window", () => {
  const trace = parseLiveChartCapacityTrace(capacityTrace);
  assert.equal(MAX_LIVE_CHART_POINTS, 60);
  assert.equal(trace.length, MAX_LIVE_CHART_POINTS + 1);
  assert.equal(trace[0].value, 0);
  assert.equal(trace.at(-1).value, 1400);
});

test("capacity fixture rejects missing, reordered, and nonnumeric rows", () => {
  assert.throws(() => parseLiveChartCapacityTrace(capacityTrace.split("\n").slice(0, -2).join("\n")));
  assert.throws(() => parseLiveChartCapacityTrace(capacityTrace.replace("2,1000", "3,1000")));
  assert.throws(() => parseLiveChartCapacityTrace(capacityTrace.replace(",810,RPM", ",Infinity,RPM")));
});
