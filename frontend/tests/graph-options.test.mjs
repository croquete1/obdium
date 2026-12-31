import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { runInNewContext } from "node:vm";

test("graph menus keep both signals of a PID across repeated catalog deliveries", async () => {
  const source = readFileSync(new URL("../scripts/features.js", import.meta.url), "utf8");
  const start = source.indexOf("export async function addGraphDropdownOption");
  const end = source.indexOf("const activeTrackers", start);
  assert.ok(start >= 0 && end > start);
  const charts = [{ id: "chart1" }, { id: "chart2" }];
  const menus = new Map(charts.map(({ id }) => [id + "-menu", {
    children: [],
    appendChild(node) {
      this.children.push(node);
      node.parentElement = this;
      node.remove = () => {
        this.children.splice(this.children.indexOf(node), 1);
        node.parentElement = null;
      };
    },
    querySelector(selector) {
      return this.children.find(node => selector === 'li[data-value="' + node.dataset.value + '"]');
    },
  }]));
  const selections = [];
  const context = {
    document: {
      querySelectorAll: selector => selector === "canvas" ? charts : [],
      getElementById: id => menus.get(id),
      createElement: tag => ({
        tag, dataset: {},
        addEventListener(event, callback) {
          assert.equal(event, "click");
          this.select = callback;
        },
      }),
    },
    trackGraph: (...args) => selections.push(args),
  };
  runInNewContext(source.slice(start, end).replace("export ", ""), context);
  const ratio = "O2 Sensor (1) AFR";
  const voltage = "O2 Sensor (1) Voltage (2)";
  for (let delivery = 0; delivery < 3; delivery++) {
    await context.addGraphDropdownOption("24", ratio, "ratio", "2/65536(256A+B)");
    await context.addGraphDropdownOption("24", voltage, "V", "8/65536(256C+D)");
    await context.addGraphDropdownOption("01", "Monitor status", "", "");
  }
  for (const { id } of charts) {
    const { children } = menus.get(id + "-menu");
    assert.deepEqual(children.map(item => item.textContent), [ratio.toUpperCase(), voltage.toUpperCase()]);
    for (const item of children) {
      assert.equal(item.dataset.value, "24");
      item.select();
    }
  }
  assert.deepEqual(selections, [
    ["chart1", ratio, "ratio", "24"], ["chart1", voltage, "V", "24"],
    ["chart2", ratio, "ratio", "24"], ["chart2", voltage, "V", "24"],
  ]);

  const events = readFileSync(new URL("../scripts/events.js", import.meta.url), "utf8");
  const clear = events.slice(events.indexOf("function clearPidCatalog()"), events.indexOf("function clearDtcDisplay()"));
  context.document.getElementById = id => menus.get(id) ?? { querySelectorAll: () => [] };
  context.document.querySelectorAll = selector => {
    if (selector === "canvas") return charts;
    assert.equal(selector, ".graph-dropdown-menu [data-obd-catalog]");
    return [...menus.values()].flatMap(menu => menu.children.filter(item => "obdCatalog" in item.dataset));
  };
  runInNewContext("let lastPidCatalogSignature; " + clear, context);
  const custom = { dataset: { value: "custom" } };
  menus.get("chart1-menu").appendChild(custom);
  for (let cycle = 0; cycle < 100; cycle++) {
    const stale = menus.get("chart2-menu").children[0];
    const count = selections.length;
    context.clearPidCatalog();
    stale.select();
    assert.equal(selections.length, count);
    assert.deepEqual(menus.get("chart1-menu").children, [custom]);
    assert.deepEqual(menus.get("chart2-menu").children, []);
    const unit = cycle % 2 ? "V" : "mV";
    await context.addGraphDropdownOption("24", voltage, unit, "A");
    menus.get("chart2-menu").children[0].select();
    assert.deepEqual(selections.at(-1), ["chart2", voltage, unit, "24"]);
  }
  context.clearPidCatalog();
  await context.addGraphDropdownOption("24", voltage, "V", "A", true);
  const demo = menus.get("chart2-menu").children[0];
  assert.equal(demo.textContent, "DEMO · " + voltage.toUpperCase());
  demo.select();
  assert.deepEqual(selections.at(-1), ["chart2", voltage, "V", "24"]);
});

test("a bubbled click cannot restore the selection of a just-disabled chart", () => {
  const main = readFileSync(new URL("../scripts/main.js", import.meta.url), "utf8");
  const start = main.indexOf("function handleDropdown(");
  const end = main.indexOf("clearObdButton.addEventListener", start);
  assert.ok(start >= 0 && end > start);
  const toggle = { id: "chart1-selected", dataset: { value: "0" }, textContent: "UNAVAILABLE",
    disabled: true, addEventListener() {} };
  let click;
  const menu = { style: { display: "block" }, addEventListener(name, fn) { click = fn; } };
  const dropdown = { querySelector: selector => selector === ".toggle" ? toggle : menu };
  runInNewContext(main.slice(start, end) + '\nhandleDropdown(dropdown, ".toggle", ".menu");', { dropdown });
  const event = { target: { tagName: "LI", textContent: "RPM", dataset: { value: "0C" } } };
  click(event);
  assert.equal(toggle.textContent, "UNAVAILABLE");
  assert.equal(toggle.dataset.value, "0");
  assert.equal(menu.style.display, "none");
  toggle.disabled = false;
  click(event);
  assert.equal(toggle.textContent, "RPM");
  assert.equal(toggle.dataset.value, "0C");
});
