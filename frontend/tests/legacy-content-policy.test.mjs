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

function runChartBootstrap(chartConstructor, { full = false, missingContext = false } = {}) {
  const end = bootstrap.indexOf("/// Search bar functionality");
  assert.ok(end > 0);
  const status = { textContent: "VISUALIZE VARIOUS OBD DATA OVER TIME" };
  const buttons = Array.from({ length: 4 }, () => ({ disabled: false }));
  const window = { __TAURI__: { event: {} }, addEventListener(name, callback) {
    assert.equal(name, "resize");
    callback();
  } };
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

test("terminal preserves literal text and line breaks without rebuilding history", () => {
  const start = features.indexOf("export function appendTerminalOutput");
  const end = features.indexOf("export function removeNotification", start);
  assert.ok(start >= 0 && end > start);
  const output = [];
  let fragments = 0;
  const terminalOutput = {
    scrollHeight: 34,
    append(...items) { output.push(...(items[0]?.parts ?? items)); }
  };
  const document = {
    createElement: tag => ({ tag }),
    createDocumentFragment() {
      fragments++;
      return { parts: [], append(...items) { this.parts.push(...items); } };
    }
  };
  const append = runInNewContext(features.slice(start, end).replace("export ", "") +
    "\nappendTerminalOutput", { document, terminalOutput, terminalTimestamp: () => "T" });
  append("<b>RPM</b>");
  assert.equal(fragments, 0);
  append("A\r\nB\rC\n");
  assert.deepEqual(output.map(part => part.tag ?? part),
    ["T <b>RPM</b>", "br", "T A", "br", "B", "br", "C", "br", "", "br"]);
  assert.equal(terminalOutput.scrollTop, 34);
});

test("repeated presses share one timer and release cancels the hold", () => {
  const start = features.indexOf("export function btnHoldToActivate(");
  const end = features.indexOf("export function addCustomPIDRow", start);
  assert.ok(start >= 0 && end > start);
  const timers = new Set();
  const events = {};
  const hold = runInNewContext(features.slice(start, end).replace("export ", "") +
    "\nbtnHoldToActivate", {
    setInterval(fn) { timers.add(fn); return fn; },
    clearInterval(fn) { timers.delete(fn); },
  });
  const button = { addEventListener(name, fn) { events[name] = fn; } };
  let activations = 0;
  hold(button, { style: {} }, () => activations++, { holdTime: 20 });
  events.mousedown();
  events.mousedown();
  assert.equal(timers.size, 1);
  const tick = () => [...timers].forEach(fn => fn());
  tick();
  assert.equal(activations, 0);
  events.mouseup();
  assert.equal(timers.size, 0);
  events.mousedown();
  tick();
  tick();
  assert.equal(activations, 1);
  assert.equal(timers.size, 0);
  events.mousedown();
  events.mouseleave();
  assert.equal(timers.size, 0);
});

test("rapid PID toggles use one listener and ignore nested transitions", () => {
  const start = features.indexOf("export function listenExpandPID");
  const end = features.indexOf("export function btnHoldToActivate", start);
  assert.ok(start >= 0 && end > start);
  const listeners = [];
  let click;
  const classes = new Set();
  const row = {
    classList: { contains: k => classes.has(k), add: k => classes.add(k), remove: k => classes.delete(k) },
    querySelector: () => null,
    addEventListener: (_, fn) => { click = fn; }
  };
  const details = { style: {}, scrollHeight: 40, addEventListener: (_, fn) => listeners.push(fn) };
  const bind = runInNewContext(features.slice(start, end).replace("export ", "") +
    "\nlistenExpandPID", { requestAnimationFrame: fn => fn() });
  bind({ querySelector: selector => selector === ".info-row" ? row : details });
  for (let i = 0; i < 20; i++) click();
  assert.equal(listeners.length, 1);
  listeners[0]({ target: row, propertyName: "height" });
  assert.equal(details.style.display, "block");
  listeners[0]({ target: details, propertyName: "height" });
  assert.equal(details.style.display, "none");
});
