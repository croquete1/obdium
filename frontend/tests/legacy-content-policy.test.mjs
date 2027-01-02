import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createHash } from "node:crypto";
import { test } from "node:test";
import { runInNewContext } from "node:vm";

const html = readFileSync(new URL("../index.html", import.meta.url), "utf8");
const config = JSON.parse(readFileSync(new URL("../../backend/tauri.conf.json", import.meta.url), "utf8"));
const features = readFileSync(new URL("../scripts/features.js", import.meta.url), "utf8");
const bootstrap = readFileSync(new URL("../scripts/bootstrap.js", import.meta.url), "utf8");

test("legacy content policy restricts remote code and preserves local IPC", () => {
  assert.equal(config.$schema, "https://schema.tauri.app/config/2");
  const csp = config.app.security.csp;
  assert.deepEqual(csp, {
    "base-uri": "'none'",
    "connect-src": "ipc: http://ipc.localhost https://ipc.localhost",
    "default-src": "'self'",
    "font-src": "'self'",
    "form-action": "'none'",
    "frame-src": "'none'",
    "img-src": "'self' data: blob:",
    "object-src": "'none'",
    "script-src": "'self'",
    "style-src": "'self' 'unsafe-inline'",
  });
  assert.match(html, /integrity="sha384-[A-Za-z0-9+/]{64}"/);
  assert.ok(html.includes('src="vendor/chart.umd.min.js"'));
  assert.ok(html.includes('integrity="sha384-jb8JQMbMoBUzgWatfe6COACi2ljcDdZQ2OxczGA3bGNeWe+6DChMTBJemed7ZnvJ"'));
  assert.doesNotMatch(html, /<(?:script|link)\b[^>]*(?:src|href)\s*=\s*["'](?:https?:)?\/\//i);
});

test("bundled Chart.js bytes match published SRI and include both MIT licenses", () => {
  const bundle = readFileSync(new URL("../vendor/chart.umd.min.js", import.meta.url));
  assert.equal(createHash("sha384").update(bundle).digest("base64"),
    "jb8JQMbMoBUzgWatfe6COACi2ljcDdZQ2OxczGA3bGNeWe+6DChMTBJemed7ZnvJ");
  assert.equal(createHash("sha256").update(bundle).digest("hex"),
    "48444a82d4edcb5bec0f1965faacdde18d9c17db3063d042abada2f705c9f54a");
  assert.match(bundle.toString("utf8"), /Chart\.js v4\.5\.1/);
  assert.match(bundle.toString("utf8"), /@kurkle\/color v0\.3\.2/);
  const notices = readFileSync(new URL("../vendor/THIRD_PARTY_NOTICES.md", import.meta.url), "utf8");
  assert.match(notices, /Chart\.js Contributors/);
  assert.match(notices, /Jukka Kurkela/);
  assert.equal((notices.match(/Permission is hereby granted/g) ?? []).length, 2);
});

test("application scripts are local and do not require inline execution", () => {
  const scripts = [...html.matchAll(/<script\b([^>]*)>([\s\S]*?)<\/script>/gi)];
  assert.ok(scripts.length > 0);
  for (const [, attributes, body] of scripts) {
    assert.match(attributes, /\bsrc\s*=\s*["'][^"'/:][^"']*["']/i);
    assert.equal(body.trim(), "");
  }
  assert.doesNotMatch(html, /\son[a-z]+\s*=/i);
  assert.match(html, /<script src="scripts\/bootstrap\.js"><\/script>/);
  assert.ok(html.indexOf('src="scripts/bootstrap.js"') >
    html.indexOf('id="refresh-serial-ports"'));
  assert.ok(html.indexOf('src="vendor/chart.umd.min.js"') <
    html.indexOf('src="scripts/bootstrap.js"'));
});

const tokens = new Map(
  [...readFileSync(new URL("../tokens.css", import.meta.url), "utf8")
    .matchAll(/(--color-[a-z-]+):\s*(#[0-9a-f]{6});/gi)]
    .map(([, name, value]) => [name, value]),
);

function contrast(first, second) {
  function luminance(color) {
    assert.match(color, /^#[0-9a-f]{6}$/i);
    const [r, g, b] = color.slice(1).match(/../g).map(hex => {
      const c = parseInt(hex, 16) / 255;
      return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
    });
    return 0.2126 * r + 0.7152 * g + 0.0722 * b;
  }
  const a = luminance(first);
  const b = luminance(second);
  return (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
}

function runChartBootstrap(chartConstructor, { full = false, missingContext = false } = {}) {
  const end = bootstrap.indexOf("/// Search bar functionality");
  assert.ok(end > 0);
  const status = { textContent: "VISUALIZE VARIOUS OBD DATA OVER TIME" };
  const buttons = Array.from({ length: 4 }, () => ({ disabled: false }));
  const window = { __TAURI__: { event: {} }, addEventListener(name, callback) {
    assert.equal(name, "resize");
    callback();
  } };
  window.getComputedStyle = () => ({ getPropertyValue: name => tokens.get(name) });
  const registered = [];
  const node = {
    addEventListener(name) { registered.push(name); },
    querySelector() { return this; },
  };
  const document = {
    getElementById(id) {
      if (id === "graphs-status") return status;
      if (id.startsWith("chart")) {
        return { id, getContext: () => missingContext && id === "chart2" ? null : { id } };
      }
      return node;
    },
    querySelector: () => node,
    querySelectorAll: selector => {
      if (selector === ".graph-dropdown-toggle") return buttons;
      assert.ok(full);
      return [];
    },
    createElement: () => node,
  };
  const context = { window, document, console: { error() {} } };
  if (chartConstructor) context.Chart = chartConstructor;
  runInNewContext(full ? bootstrap : bootstrap.slice(0, end), context);
  return { window, status, buttons, registered };
}

function livePlots() {
  const bundle = readFileSync(new URL("../vendor/chart.umd.min.js", import.meta.url), "utf8");
  const plots = [];
  runChartBootstrap(function Chart(ctx, config) {
    plots.push(config);
    return { resize() {} };
  });
  assert.equal(plots.length, 4);
  return { plots, library: runInNewContext(bundle + "\nChart") };
}

test("live graph labels, scale guides and readings stay distinct on dark panels", () => {
  const { plots, library: { defaults } } = livePlots();
  const panel = tokens.get("--color-surface");
  for (const { data, options } of plots) {
    const line = data.datasets[0].borderColor;
    const point = options.elements.point.backgroundColor;
    for (const scale of [options.scales.x, options.scales.y]) {
      assert.ok(contrast(scale.ticks.color, panel) >= 4.5);
      assert.ok(contrast(scale.title.color, panel) >= 4.5);
      const grid = scale.grid?.color ?? defaults.scale.grid.color;
      const axis = scale.border?.color ?? defaults.scale.border.color;
      for (const background of [grid, axis, panel]) {
        assert.ok(contrast(line, background) >= 3);
        assert.ok(contrast(point, background) >= 3);
      }
      assert.ok(contrast(grid, panel) >= 3);
      assert.ok(contrast(axis, panel) >= 3);
    }
  }
});

test("all four live plots preserve plateaus, zero and missing samples", () => {
  const { plots, library: { LineElement } } = livePlots();
  for (const { data } of plots) {
    const dataset = data.datasets[0];
    function trace(values) {
      const line = new LineElement();
      line.points = values.map((y, index) => ({ x: index * 30, y, skip: y === null }));
      line.options = { capBezierPoints: true, ...dataset };
      line.updateControlPoints({ left: 0, right: 90, top: 0, bottom: 100 }, "x");
      return line;
    }
    for (const level of [20, 80]) {
      const edge = 100 - level;
      const line = trace([edge, level, level, edge]);
      assert.equal(line.interpolate({ x: 45 }, "x").y, level);
    }
    assert.equal(trace([0, 0, 60]).interpolate({ x: 15 }, "x").y, 0);
    assert.equal(trace([20, null, 80]).interpolate({ x: 30 }, "x"), undefined);
  }
});

test("missing chart library does not abort initialization or fabricate a graph", () => {
  const { window, status, buttons, registered } = runChartBootstrap(undefined, { full: true });
  assert.equal(Object.keys(window.charts).length, 0);
  assert.match(status.textContent, /GRAPHS UNAVAILABLE/);
  assert.ok(buttons.every(button => button.disabled));
  assert.ok(registered.includes("input"));
  assert.ok(registered.includes("click"));
  assert.ok(registered.includes("animationend"));
});

test("available chart library initializes and resizes all four charts", () => {
  let created = 0;
  let resized = 0;
  class Chart {
    constructor() { created++; }
    resize() { resized++; }
  }
  const { window, status, buttons } = runChartBootstrap(Chart);
  assert.equal(created, 4);
  assert.equal(resized, 4);
  assert.equal(Object.keys(window.charts).length, 4);
  assert.equal(status.textContent, "VISUALIZE VARIOUS OBD DATA OVER TIME");
  assert.ok(buttons.every(button => !button.disabled));
});

test("constructor failure cleans even a partially registered chart and initializes other controls", () => {
  const instances = new Map();
  const destroyed = [];
  class Chart {
    constructor(ctx) {
      this.id = ctx.id;
      instances.set(this.id, this);
      if (this.id === "chart2") throw new Error("simulated initialization failure");
    }
    static getChart(id) { return instances.get(id); }
    destroy() { destroyed.push(this.id); instances.delete(this.id); }
    resize() { assert.fail("unexpected resize of unavailable chart"); }
  }
  const { window, status, buttons, registered } = runChartBootstrap(Chart, { full: true });
  assert.equal(window.graphsAvailable, false);
  assert.equal(Object.keys(window.charts).length, 0);
  assert.deepEqual(destroyed, ["chart1", "chart2"]);
  assert.equal(instances.size, 0);
  assert.match(status.textContent, /GRAPHS UNAVAILABLE/);
  assert.ok(buttons.every(button => button.disabled));
  assert.ok(registered.includes("input"));
  assert.ok(registered.includes("click"));
  assert.ok(registered.includes("animationend"));
});

test("a cleanup exception does not prevent remaining cleanup or other controls", () => {
  const instances = new Map();
  const attempted = [];
  class Chart {
    constructor(ctx) {
      this.id = ctx.id;
      instances.set(this.id, this);
      if (this.id === "chart2") throw new Error("simulated initialization failure");
    }
    static getChart(id) { return instances.get(id); }
    destroy() {
      attempted.push(this.id);
      if (this.id === "chart1") throw new Error("simulated cleanup failure");
      instances.delete(this.id);
    }
    resize() { assert.fail("unexpected resize"); }
  }
  const { window, buttons, registered } = runChartBootstrap(Chart, { full: true });
  assert.equal(window.graphsAvailable, false);
  assert.equal(Object.keys(window.charts).length, 0);
  assert.deepEqual(attempted, ["chart1", "chart2"]);
  assert.ok(buttons.every(button => button.disabled));
  assert.ok(registered.includes("animationend"));
});

test("missing canvas context disables graphs without aborting bootstrap", () => {
  let destroyed = 0;
  class Chart {
    destroy() { destroyed++; }
    resize() { assert.fail("unexpected resize"); }
  }
  const { window, buttons, registered } = runChartBootstrap(Chart, {
    full: true, missingContext: true,
  });
  assert.equal(window.graphsAvailable, false);
  assert.equal(destroyed, 1);
  assert.ok(buttons.every(button => button.disabled));
  assert.ok(registered.includes("input"));
});

test("graph requests fail closed without the library; cleanup still runs", async () => {
  const start = features.indexOf("export function stopGraphTracking()");
  const end = features.indexOf("export async function trackGraph", start);
  const trackEnd = features.indexOf("\nexport ", end + 1);
  assert.ok(start >= 0 && end > start && trackEnd > end);
  let stopped = 0;
  const graphSelections = new Map();
  const context = {
    graphSelections,
    activeTrackers: { stopAll() { stopped++; }, begin() { assert.fail("unexpected tracker"); } },
  };
  runInNewContext(features.slice(start, trackEnd).replaceAll("export ", "") +
    "\nthis.track = trackGraph; this.stop = stopGraphTracking;", context);
  await context.track("chart1", "RPM", "rpm");
  context.stop();
  assert.equal(graphSelections.size, 0);
  assert.equal(stopped, 1);
  context.Chart = { getChart() { assert.fail("unexpected lookup"); } };
  context.window = { graphsAvailable: false };
  await context.track("chart1", "RPM", "rpm");
  assert.equal(graphSelections.size, 0);
});
