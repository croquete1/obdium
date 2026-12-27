import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { runInNewContext } from "node:vm";
import { installHeaderSearch } from "../scripts/search.mjs";

function fixture() {
  const handlers = new Map();
  const elements = new Map();
  const observations = new Map();
  let selected = false;
  function element() {
    const listeners = new Map();
    return {
      value: "", maxLength: 128, children: [],
      setAttribute(name, value) { this[name] = value; },
      addEventListener(name, fn) {
        assert.equal(listeners.has(name), false, "only one listener per event");
        listeners.set(name, fn);
      },
      fire(name, event = {}) { listeners.get(name)({ currentTarget: this, ...event }); },
      focus() { document.activeElement = this; },
      select() { selected = true; },
      querySelectorAll(selector) {
        return this.children.filter(item => ":scope > " + item.selector === selector);
      },
    };
  }
  const get = id => {
    if (!elements.has(id)) elements.set(id, element());
    return elements.get(id);
  };
  const buttons = ["dashboard", "edit", "readiness-tests", "view-dtcs", "vin", "terminal"]
    .map(screen => ({ ...element(), dataset: { screen } }));
  const document = {
    getElementById: get, activeElement: null,
    querySelectorAll(selector) {
      assert.equal(selector, ".sidebar-button[data-screen]");
      return buttons;
    },
    addEventListener(name, fn) { handlers.set(name, fn); },
  };
  class Observer {
    constructor(run) { this.run = run; }
    observe(target, options) {
      assert.deepEqual(options, { childList: true });
      assert.equal(observations.size, 0);
      observations.set(target, this.run);
    }
    disconnect() { observations.clear(); }
  }
  const search = installHeaderSearch(document, Observer);
  const input = get("search");
  input.tagName = "INPUT";
  return {
    document, get, input, search, observations, count: get("search-count"),
    selected: () => selected,
    switchTo(screen) { buttons.find(button => button.dataset.screen === screen).fire("click"); },
    type(value) {
      input.focus();
      input.value = value;
      input.fire("input");
    },
    key(key, overrides) {
      let prevented = false;
      handlers.get("keydown")({ key, preventDefault() { prevented = true; }, ...overrides });
      return prevented;
    },
    replace(root, ...rows) {
      const target = get(root);
      target.children = rows;
      observations.get(target)?.();
    },
  };
}

function item(selector, text, fields = {}, values = []) {
  return {
    selector, textContent: text, filtered: false,
    querySelector: key => fields[key] ?? null,
    querySelectorAll: key => key === ".pid-value" ? values : [],
    toggleAttribute(name, value) {
      assert.equal(name, "data-search-hidden");
      this.filtered = value;
    },
    hasAttribute: () => false,
    contains: target => !!target && Object.values(fields).includes(target),
  };
}

test("filters stay local to the current screen and live list with no cross-screen dereference", () => {
  const app = fixture();
  const rpm = item(".card", "100 RPM", { h3: { textContent: "Engine Speed" } });
  const unnamed = item(".card", "");
  const monitor = item(".info-row", "NOT READY", { ".test-name": { textContent: "Catalyst" } });
  const dtc = item(".info-row", "P0010 pending");
  app.replace("dashboard-cards", rpm, unnamed);
  app.replace("readiness-tests-list", monitor);
  app.replace("dtc-list", dtc);
  app.type("  EnGiNe   SPEED  ");
  assert.equal(app.count.textContent, "1 of 2");
  assert.deepEqual([rpm.filtered, unnamed.filtered, monitor.filtered, dtc.filtered], [false, true, false, false]);
  for (let i = 0; i < 100; i++) {
    const other = item(".card", "Engine Speed", { h3: { textContent: "Voltage" } });
    app.replace("dashboard-cards", rpm, other);
    assert.equal(other.filtered, true);
    assert.equal(app.observations.size, 1);
    app.replace("dashboard-cards");
    assert.equal(app.count.textContent, "No matches");
  }
  app.replace("dashboard-cards", rpm, unnamed);
  app.switchTo("readiness-tests");
  assert.equal(unnamed.filtered, false);
  assert.equal(app.input.value, "");
  assert.equal(app.observations.size, 0);
  app.type("Misfire");
  assert.equal(monitor.filtered, true);
  assert.equal(dtc.filtered, false);
  assert.match(app.count.textContent, /No matches.*Export includes all/);
  app.switchTo("dashboard");
  assert.equal(monitor.filtered, false);
  assert.equal(app.input["aria-controls"], "dashboard-cards");
});

test("PID filters read live input values, raw PID codes and replacement catalogs without editing custom rows", () => {
  const app = fixture();
  const name = { value: "Coolant", textContent: "", tagName: "INPUT" };
  const custom = item(".pid-group", "", { ".name": name }, [{ value: "$01" }, { value: "05" }]);
  const catalog = item(".pid-group", "", { ".name": { textContent: "Engine Speed" } }, [
    { textContent: "$01" }, { textContent: "0C" }, { textContent: "010C" },
  ]);
  name.closest = () => custom;
  app.switchTo("edit");
  app.replace("pid-list", catalog, custom);
  app.type("010c");
  assert.deepEqual([catalog.filtered, custom.filtered], [false, true]);
  app.type("05");
  assert.deepEqual([catalog.filtered, custom.filtered], [true, false]);
  app.type("coolant");
  app.document.activeElement = name;
  name.value = "Temperature";
  app.replace("pid-list", custom);
  assert.equal(custom.filtered, false);
  app.document.activeElement = app.input;
  app.get("pid-list").fire("focusout", { target: name, relatedTarget: app.input });
  assert.equal(custom.filtered, true);
  app.type("temperature");
  app.replace("pid-list", custom, catalog);
  assert.deepEqual([catalog.filtered, custom.filtered], [true, false]);
  assert.equal(name.value, "Temperature");
  app.get("search-clear").fire("click");
  assert.equal(app.document.activeElement, app.input);
  assert.deepEqual([catalog.filtered, custom.filtered], [false, false]);
  assert.equal(app.count.textContent, "");
  assert.equal(app.observations.size, 0);
});

test("DTC and VIN search changes visibility only and preserves complete export input and order", () => {
  const app = fixture();
  const empty = item(".info-row", "P0100 permanent");
  const pending = item(".info-row", "P0010 pending");
  app.switchTo("view-dtcs");
  app.replace("dtc-list", empty, pending);
  app.type("p0010");
  assert.deepEqual([empty.filtered, pending.filtered], [true, false]);
  assert.match(app.count.textContent, /1 of 2.*Export includes all/);
  assert.deepEqual(app.get("dtc-list").children, [empty, pending]);
  app.switchTo("vin");
  assert.equal(empty.filtered, false);
  app.type("model");
  const make = item(".card", "Make Synthetic");
  const model = item(".card", "Model Fixture");
  app.replace("vin-container", make, model);
  assert.deepEqual([make.filtered, model.filtered], [true, false]);
  app.replace("vin-container");
  assert.match(app.count.textContent, /No matches/);
  app.switchTo("terminal");
  assert.equal(app.input.disabled, true);
  assert.equal(app.get("search-container").hidden, true);
  assert.equal(app.input.value, "");
  assert.equal(app.observations.size, 0);
});

test("search shortcuts respect text editing, inactive screens and input composition", () => {
  const app = fixture();
  assert.ok(app.key("/"));
  assert.equal(app.document.activeElement, app.input);
  assert.equal(app.selected(), true);
  app.type("RPM");
  assert.equal(app.key("Escape", { isComposing: true }), false);
  assert.equal(app.input.value, "RPM");
  assert.ok(app.key("Escape"));
  assert.equal(app.input.value, "");
  for (const tagName of ["INPUT", "SELECT", "TEXTAREA"]) {
    app.document.activeElement = { tagName };
    assert.equal(app.key("/"), false);
    assert.equal(app.key("f", { ctrlKey: true }), false);
  }
  app.document.activeElement = null;
  assert.ok(app.key("f", { ctrlKey: true }));
  app.switchTo("terminal");
  assert.equal(app.key("f", { ctrlKey: true }), false);
  app.switchTo("edit");
  assert.equal(app.input.disabled, false);
  assert.equal(app.get("search-container").hidden, false);
});

test("PID disclosure stays synchronized after 100 toggles without requiring transition events", () => {
  const source = readFileSync(new URL("../scripts/features.js", import.meta.url), "utf8");
  const start = source.indexOf("export function listenExpandPID(");
  const end = source.indexOf("export function btnHoldToActivate(", start);
  assert.ok(start >= 0 && end > start);
  let click, expanded = false;
  const toggle = { setAttribute(key, value) { this[key] = value; } };
  const details = { hidden: true };
  const row = {
    classList: { toggle() { return expanded = !expanded; } },
    querySelector: () => toggle,
    addEventListener(name, handler) {
      assert.equal(name, "click");
      assert.equal(click, undefined);
      click = handler;
    },
  };
  const group = { querySelector: selector => selector === ".info-row" ? row : details };
  runInNewContext(source.slice(start, end).replace("export ", "") + "\nlistenExpandPID(group);", { group });
  for (let i = 0; i < 100; i++) {
    click({ target: { closest: () => null } });
    assert.equal(expanded, i % 2 === 0);
    assert.equal(toggle["aria-expanded"], String(expanded));
    assert.equal(details.hidden, !expanded);
    click({ target: { closest: () => ({ tagName: "INPUT" }) } });
    assert.equal(expanded, i % 2 === 0);
  }
});
