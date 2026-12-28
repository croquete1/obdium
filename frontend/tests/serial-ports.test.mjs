import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

import { canAutoConnect, createPortControls, SERIAL_BAUD_RATES } from "../scripts/serial-ports.mjs";

const read = path => readFileSync(new URL(path, import.meta.url), "utf8");

test("listing ports never reaches the old adapter reset loop", () => {
  const events = read("../../backend/src/bridge/events.rs");
  const start = events.indexOf("pub fn listen_send_ports(");
  const end = events.indexOf("#[derive", start);
  assert.ok(start >= 0 && end > start);
  const listener = events.slice(start, end);
  for (const active of ["get_open_serial_ports", "send_command(", "connect_obd(", "write_all(", "serialport::new("]) {
    assert.equal(listener.includes(active), false, "active operation in inventory: " + active);
  }
  assert.equal(read("../../backend/core/src/obd.rs").includes("fn get_open_serial_ports("), false);
});

test("port and rate can be selected with native keyboard controls", () => {
  const html = read("../index.html");
  for (const id of ["serial-port-selected", "baud-rate-selected"]) {
    assert.equal(html.includes('<label for="' + id + '">'), true, "label " + id);
    assert.equal(html.includes('<select id="' + id + '"'), true, "select " + id);
  }
  assert.ok(html.includes('id="port-status" role="status"'));
});

const pageId = "1".repeat(32);

function fixture(deliver = () => {}) {
  const elements = new Map();
  const timers = new Set();
  const calls = [];
  const scans = [];
  let now = 0;
  let focused = "";
  function element(id) {
    return {
      value: "", children: [], disabled: false, textContent: "",
      addEventListener(action, fn) { this[action] = fn; },
      appendChild(child) { this.children.push(child); },
      replaceChildren(...children) { this.children = children; this.value = children[0]?.value ?? ""; },
      querySelector() { return { classList: { remove() {} } }; },
      focus() { focused = id; },
    };
  }
  function getElementById(id) {
    if (!elements.has(id)) elements.set(id, element(id));
    return elements.get(id);
  }
  const controls = createPortControls({
    document: { createElement: element, getElementById }, pageId,
    emit(name, query) { scans.push([name, query]); return deliver(query); },
    connect(...args) { calls.push(args); },
    schedule(fn) { timers.add(fn); return fn; }, cancel: fn => timers.delete(fn),
    now: () => now,
  });
  const reply = (ports, extra) => controls.accept({
    ...scans.at(-1)[1], status: "available", ports, ...extra,
  });
  const port = getElementById("serial-port-selected");
  const rate = getElementById("baud-rate-selected");
  const protocol = getElementById("protocol-selected");
  protocol.value = "0";
  const refresh = getElementById("refresh-serial-ports");
  return {
    ...controls, scans, calls, timers, reply, port, rate, protocol, refreshButton: refresh,
    status: getElementById("port-status"), click: getElementById("btn-connect").click,
    focus: () => focused, advance: ms => { now += ms; },
  };
}

test("discovery displays exact text and never supplies a baud rate or opens a device", async () => {
  const f = fixture();
  const names = ["/dev/ports/Device Name", "COM3", "text <item>"];
  const first = f.refresh();
  assert.equal(first, f.refresh());
  assert.equal(f.refreshButton.disabled, true);
  assert.deepEqual(f.scans, [["get-serial-ports", { pageId, requestId: 1 }]]);
  f.reply(names);
  assert.deepEqual(await first, names);
  assert.deepEqual(f.port.children.map(option => option.textContent), ["DEMO MODE", ...names]);
  assert.equal(f.refreshButton.disabled, false);
  assert.equal(f.timers.size, 0);
  f.port.value = names[0];
  f.port.change();
  assert.equal(f.rate.value, "");
  assert.equal(f.rate.disabled, false);
  assert.deepEqual(f.rate.children.slice(1).map(item => item.value), SERIAL_BAUD_RATES.map(String));
  f.click();
  assert.equal(f.focus(), "baud-rate-selected");
  assert.deepEqual(f.calls, []);
  f.rate.value = "115200";
  f.protocol.value = "7";
  f.click();
  assert.deepEqual(f.calls, [[115200, names[0], 7]]);
  f.observe({ connected: true, serialPort: names[0], baudRate: 115200, protocol: 7 });
  const update = f.refreshButton.click();
  f.reply([]);
  await update;
  assert.equal(f.port.value, names[0]);
  assert.equal(f.rate.value, "115200");
  assert.ok(f.rate.disabled && f.port.disabled && f.protocol.disabled);
  f.click();
  assert.equal(f.calls.length, 1);
  f.observe({ connected: false });
  assert.equal(f.port.value, "DEMO MODE");
  assert.equal(f.rate.disabled, true);
  assert.equal(f.port.disabled, false);
  assert.equal(f.calls.length, 1);
});

test("replaced, delayed and malformed inventory events cannot select a destination", async () => {
  const f = fixture();
  const first = f.refresh();
  f.reply(["COM3"], { pageId: "2".repeat(32) });
  f.reply(["COM4"], { requestId: "1" });
  assert.equal(f.timers.size, 1);
  f.advance(3000);
  f.reply(["COM5"]);
  assert.deepEqual(await first, []);
  assert.match(f.status.textContent, /could not list/i);
  const next = f.refresh();
  f.reply(["COM3"], { requestId: 1 });
  f.reply(["COM6"]);
  assert.deepEqual(await next, ["COM6"]);
  f.reply(["COM3"]);
  assert.equal(f.port.children.length, 2);
  assert.equal(f.port.children[1].value, "COM6");
  for (const names of [null, 1, "COM3", [[]], ["", "COM4"], ["COM3", "COM3"], ["COM1\n"],
    ["\u202eCOM4"], ["é".repeat(257)], ["DEMO MODE"], Array.from({ length: 257 }, (_, i) => String(i))]) {
    const listing = f.refresh();
    f.reply(names);
    assert.deepEqual(await listing, []);
    assert.match(f.status.textContent, /could not list/i);
    assert.equal(f.port.children.length, 1);
  }
  assert.deepEqual(f.calls, []);
});

test("enumeration failure, empty results and oversized inventories are distinct and allow demo", async () => {
  for (const [status, message] of [
    ["available", /no serial ports/i],
    ["unavailable", /could not list/i],
    ["limitExceeded", /display limits/i],
  ]) {
    const f = fixture();
    const result = f.refresh();
    f.reply([], { status });
    assert.deepEqual(await result, []);
    assert.match(f.status.textContent, message);
    f.click();
    assert.deepEqual(f.calls, [[0, "DEMO MODE", 0]]);
  }
});

test("failed, stalled or retired requests release refresh exactly once", async () => {
  for (const mode of ["throws", "rejects", "timeout", "retired"]) {
    const f = fixture(() => {
      if (mode === "throws") throw new Error("private");
      if (mode === "rejects") return Promise.reject(new Error("private"));
      return new Promise(() => {});
    });
    const listing = f.refresh();
    if (mode === "timeout") for (const callback of [...f.timers]) callback();
    if (mode === "retired") f.dispose();
    assert.deepEqual(await listing, []);
    f.reply(["COM1"]);
    assert.equal(f.timers.size, 0);
    assert.equal(f.refreshButton.disabled, false);
    assert.doesNotMatch(f.status.textContent, /private/);
    assert.deepEqual(f.calls, []);
  }
});

test("saved target and native controls use the same supported serial rates", () => {
  const source = read("../../backend/core/src/adapter_discovery.rs");
  const match = source.match(/SERIAL_BAUD_RATES:\s*\[u32;\s*6\]\s*=\s*\[([0-9_,\s]+)\]/);
  assert.ok(match);
  assert.deepEqual(match[1].replaceAll("_", "").split(",").map(Number), SERIAL_BAUD_RATES);
  for (const rate of SERIAL_BAUD_RATES) {
    assert.ok(canAutoConnect({ serialPort: "COM3", baudRate: String(rate) }));
  }
  for (const name of ["0", " COM3", "COM3 ", "bad\nname", "a".repeat(513)]) {
    assert.equal(canAutoConnect({ serialPort: name, baudRate: 38400 }), false);
  }
});

test("failed startup ends the wait, disables the picker and ignores late replies", async () => {
  for (const inFlight of [true, false]) {
    const f = fixture();
    const listing = inFlight ? f.refresh() : null;
    f.unavailable();
    if (listing) {
      f.reply(["COM3"]);
      assert.deepEqual(await listing, []);
    }
    assert.equal(f.timers.size, 0);
    assert.ok(f.refreshButton.disabled && f.port.disabled && f.protocol.disabled && f.rate.disabled);
    assert.match(f.status.textContent, /unavailable/i);
    assert.deepEqual(await f.refresh(), []);
    f.click();
    assert.equal(f.scans.length, Number(inFlight));
    assert.deepEqual(f.calls, []);
  }
});
