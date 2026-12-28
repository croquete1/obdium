import assert from "node:assert/strict";
import { test } from "node:test";
import { createNotificationCenter } from "../scripts/notifications.mjs";

function fixture(reduced = false) {
  let time = 0;
  let id = 0;
  const timers = new Map();
  const children = [];
  const window = { hideNotifications: false, matchMedia: () => ({ matches: reduced }) };

  function advance(ms) {
    const until = time + ms;
    while (timers.size) {
      const [key, next] = [...timers].sort((a, b) => a[1].at - b[1].at)[0];
      if (next.at > until) break;
      timers.delete(key);
      time = next.at;
      next.run();
    }
    time = until;
  }

  function focus(target) {
    const from = document.activeElement;
    if (from === target) return;
    from?.parent?.focusout({ relatedTarget: target });
    document.activeElement = target;
    target?.parent?.focusin({ relatedTarget: from });
  }

  const outside = { isConnected: true, focus: () => focus(outside) };
  const container = {
    contains: target => children.some(node => node.contains(target)),
    appendChild(node) { children.push(node); },
  };
  const document = {
    activeElement: outside,
    getElementById: name => name === "notification-container" ? container : null,
    createElement() {
      const node = {
        style: {},
        contains(target) { return target === this || target?.parent === this; },
        querySelector(selector) { return this[selector.slice(".notification-".length)]; },
        addEventListener(type, callback) { this[type] = callback; },
        toggleAttribute(name, state) { this[name] = state; },
        remove() {
          const index = children.indexOf(this);
          assert.notEqual(index, -1);
          children.splice(index, 1);
          if (this.contains(document.activeElement)) focus(null);
        },
        title: {},
        desc: {},
      };
      node.body = { parent: node, focus: () => focus(node.body) };
      node.close = {
        parent: node,
        focus: () => focus(node.close),
        addEventListener(type, callback) { this[type] = callback; },
        setAttribute(name, value) { this[name] = value; },
      };
      return node;
    },
  };
  const center = createNotificationCenter({
    document, window, now: () => time,
    schedule(run, ms) {
      timers.set(++id, { run, at: time + ms });
      return id;
    },
    cancel: key => timers.delete(key),
  });
  const titles = () => children.map(node => node.title.textContent);
  return { ...center, window, document, outside, timers, advance, children, titles };
}

test("a burst never leaves more than three messages or three scheduled callbacks", () => {
  const ui = fixture();
  for (let i = 1; i <= 200; i++) {
    ui.add("Notice " + i, "Read-only test");
    assert.equal(ui.children.length, Math.min(3, i));
    assert.equal(ui.timers.size, ui.children.length);
  }
  assert.deepEqual(ui.titles(), ["Notice 198", "Notice 199", "Notice 200"]);
  ui.advance(5999);
  assert.ok(ui.children.every(node => !node.inert));
  ui.advance(1);
  assert.ok(ui.children.every(node => node.inert && node.close.disabled));
  ui.add("Replacement", "Current session");
  assert.equal(ui.children.length, 3);
  assert.equal(ui.timers.size, 3);
  ui.advance(200);
  assert.deepEqual(ui.titles(), ["Replacement"]);
  ui.advance(6000);
  assert.equal(ui.children.length, 0);
  assert.equal(ui.timers.size, 0);
});

test("replacing a connection warning does not discard other messages, even for an empty snapshot", () => {
  const ui = fixture();
  ui.add("VIN", "No database");
  ui.add("Timeout", "Uncertain", "connection");
  ui.add("Units", "Applied");
  const expired = [...ui.timers.values()][1].run;
  for (let i = 0; i < 100; i++) {
    ui.add("Connect", "Connected", "connection");
    ui.add("Disconnect", "Ended", "connection");
    assert.deepEqual(ui.titles(), ["VIN", "Units", "Disconnect"]);
    assert.equal(ui.timers.size, 3);
  }
  expired();
  ui.advance(200);
  assert.deepEqual(ui.titles(), ["VIN", "Units", "Disconnect"]);
  ui.add("Snapshot", "", "connection");
  assert.deepEqual(ui.titles(), ["VIN", "Units"]);
  assert.equal(ui.timers.size, 2);
});

test("pointer and keyboard independently pause the remaining lifetime, including internal tabbing", () => {
  const ui = fixture(true);
  ui.add("Status", "Current reading");
  const [node] = ui.children;
  ui.advance(4500);
  node.pointerenter();
  ui.advance(6000);
  node.close.focus();
  node.pointerleave();
  node.body.focus();
  assert.equal(ui.timers.size, 0);
  assert.equal(node["data-paused"], true);
  ui.advance(6000);
  ui.outside.focus();
  assert.equal(node["data-paused"], false);
  assert.equal(ui.timers.size, 1);
  ui.advance(1499);
  assert.deepEqual(ui.titles(), ["Status"]);
  ui.advance(1);
  assert.equal(ui.children.length, 0);
  assert.equal(ui.timers.size, 0);
});

test("a burst preserves the focused message and dismissing restores the initiating control", () => {
  const ui = fixture();
  ui.add("Focus", "Long message");
  const [first] = ui.children;
  first.body.focus();
  for (let i = 0; i < 20; i++) ui.add("Notice " + i, "Background event");
  assert.deepEqual(ui.titles(), ["Focus", "Notice 18", "Notice 19"]);
  assert.equal(ui.document.activeElement, first.body);
  assert.equal(ui.timers.size, 2);
  assert.equal(first.close["aria-label"], "Dismiss notification Focus");
  first.close.focus();
  first.close.click();
  assert.equal(ui.document.activeElement, ui.children[0].close);
  ui.children[1].body.focus();
  ui.children[1].close.focus();
  ui.children[1].close.click();
  ui.children[0].close.click();
  assert.equal(ui.document.activeElement, ui.outside);
  assert.equal(ui.timers.size, 0);
});

test("a second dismissal, hiding and late callbacks cannot reanimate a retired message", () => {
  const ui = fixture();
  ui.add("A", "Dismiss");
  ui.add("B", "Keep");
  const [a, b] = ui.children;
  a.close.click();
  ui.remove(a);
  assert.equal(ui.timers.size, 2);
  b.pointerenter();
  const [late] = ui.timers.values();
  ui.window.hideNotifications = true;
  ui.clear();
  b.pointerleave();
  ui.add("Hidden", "Hidden");
  assert.equal(ui.children.length, 0);
  assert.equal(ui.timers.size, 0);
  ui.window.hideNotifications = false;
  ui.add("Visible", "Visible");
  late.run();
  assert.deepEqual(ui.titles(), ["Visible"]);
  assert.equal(ui.timers.size, 1);
});

test("invalid inputs do not evict real notices and literal text is bounded at code point boundaries", () => {
  const ui = fixture();
  ui.add("First", "Positive");
  ui.add("Second", "Positive");
  ui.add("Third", "Positive");
  for (const bad of [false, null, 2, {}, [], "   ", undefined]) {
    ui.add("Title", bad);
    ui.add(bad, "Description");
  }
  assert.deepEqual(ui.titles(), ["First", "Second", "Third"]);
  ui.add("T".repeat(127) + "🔧", "X".repeat(2047) + "🔧");
  assert.equal(ui.children.at(-1).title.textContent, "T".repeat(127) + "…");
  assert.equal(ui.children.at(-1).desc.textContent, "X".repeat(2047) + "…");
  ui.add("T".repeat(126) + "🔧!", "X".repeat(2046) + "🔧!");
  assert.equal(ui.children.at(-1).title.textContent, "T".repeat(126) + "…");
  assert.equal(ui.children.at(-1).desc.textContent, "X".repeat(2046) + "…");
  ui.add("<status>", "<b>message</b>");
  const last = ui.children.at(-1);
  assert.equal(last.title.textContent, "<status>");
  assert.equal(last.desc.textContent, "<b>message</b>");
  assert.ok(!last.innerHTML.includes("<b>"));
});

test("retiring a diagnostic scan drops just its own notice and timer", () => {
  const ui = fixture();
  ui.add("Connection", "Current", "connection");
  ui.add("Codes", "Read complete", "dtc-scan");
  ui.add("VIN", "No database");
  const retired = [...ui.timers.values()][1].run;
  ui.dismiss("dtc-scan");
  ui.dismiss("dtc-scan");
  ui.dismiss();
  assert.deepEqual(ui.titles(), ["Connection", "VIN"]);
  assert.equal(ui.timers.size, 2);
  ui.add("New scan", "Reading", "dtc-scan");
  retired();
  ui.advance(200);
  assert.deepEqual(ui.titles(), ["Connection", "VIN", "New scan"]);
  assert.equal(ui.timers.size, 3);
});
