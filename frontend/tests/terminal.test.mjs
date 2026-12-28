import assert from "node:assert/strict";
import { test } from "node:test";
import { createDtcSessionGuard } from "../scripts/dtc-session.mjs";
import { createTerminal } from "../scripts/terminal.mjs";

const id = value => String(value).padStart(32, "0");

function fixture(overrides = {}) {
  const elements = new Map();
  const timers = new Map();
  const events = [];
  const session = createDtcSessionGuard();
  let time = 0, sequence = 0, mode = "live", hidden = false;
  function element() {
    return {
      children: [], textContent: "", value: "", scrollTop: 0, clientHeight: 40,
      get scrollHeight() { return this.children.length * 20; },
      get childElementCount() { return this.children.length; },
      get firstElementChild() { return this.children[0]; },
      addEventListener(name, callback) { this[name] = callback; },
      replaceChildren() { this.children = []; },
      appendChild(child) {
        this.children.push(child);
        child.remove = () => this.children.splice(this.children.indexOf(child), 1);
      },
      focus() { document.activeElement = this; },
    };
  }
  const document = {
    createElement: element,
    getElementById(name) {
      if (!elements.has(name)) elements.set(name, element());
      return elements.get(name);
    },
  };
  const get = name => elements.get("terminal-" + name);
  const terminal = createTerminal({
    document, session, mode: () => mode, pageId: id(1), hiddenVin: () => hidden,
    emit: (name, payload) => {
      events.push({ name, payload });
      return overrides.delivery?.();
    },
    nextId: () => id(++sequence),
    now: () => time,
    schedule: (callback, ms) => { timers.set(callback, ms); return callback; },
    cancel: callback => timers.delete(callback),
    ...overrides,
  });
  const input = get("input");
  const log = get("output");
  const status = get("status");
  const send = async command => {
    input.value = command;
    let prevented = false;
    await get("form").submit({ preventDefault() { prevented = true; } });
    assert.ok(prevented);
  };
  const connect = (sessionId = "1", options = {}) => {
    mode = options.mode ?? "live";
    session.observe({ connected: true, sessionId, sourceGeneration: 0, ...options });
    terminal.reset();
  };
  const reply = (patch = {}, { payload } = events.at(-1)) => terminal.accept({
    ...payload.request, pageId: payload.pageId, sourceGeneration: payload.sourceGeneration,
    status: "raw", text: "7E8 04 41 0C 00 00", ...patch,
  });
  return {
    ...terminal, get, input, status, log, document, session, events, timers, send, connect, reply,
    last: () => log.children.at(-1)?.textContent,
    setMode(value) { mode = value; }, hideVin() { hidden = true; },
    advance(ms) { time += ms; },
  };
}

test("only explicit supported live reads dispatch, scoped to the current source", async () => {
  const app = fixture();
  assert.ok(app.input.disabled);
  await app.send("ATI");
  app.connect("1", { serialPort: "DEMO MODE" });
  await app.send("010C");
  app.connect("2", { mode: "replay" });
  await app.send("010C");
  app.connect("3", { sourceGeneration: 4 });
  for (const command of ["", "010c ", " 010C", "0902\n", "010C0", "01 0C", "04", "08", "ATZ", "22AB00"]) {
    await app.send(command);
  }
  assert.equal(app.events.length, 0);
  assert.equal(app.timers.size, 0);
  assert.equal(app.log.childElementCount, 0);
  for (const command of ["ati", "03", "07", "0a", "010c", "0902"]) {
    await app.send(command);
    assert.deepEqual(app.events.at(-1), {
      name: "terminal-command",
      payload: {
        pageId: id(1), request: { sessionId: "3", requestId: id(app.events.length) },
        sourceGeneration: 4, command: command.toUpperCase(),
      },
    });
    app.reply();
  }
  assert.equal(app.events.length, 6);
  assert.equal(app.timers.size, 0);
});

test("consume exactly one reply to a single in-flight query, including a genuine zero", async () => {
  const app = fixture();
  app.connect();
  app.get("submit").focus();
  await app.send("010C");
  assert.equal(app.document.activeElement, app.input);
  assert.ok(app.input.readOnly && app.get("submit").disabled);
  await app.send("ATI");
  assert.equal(app.events.length, 1);
  assert.equal(app.timers.size, 1);
  app.accept("late event");
  app.accept(null);
  for (const patch of [
    { pageId: id(2) }, { sessionId: "2" }, { requestId: id(2) },
    { sourceGeneration: 1 }, { sourceGeneration: "0" },
  ]) app.reply(patch);
  assert.equal(app.log.childElementCount, 0);
  app.reply();
  app.reply({ text: "obsolete" });
  assert.equal(app.log.childElementCount, 1);
  assert.match(app.last(), /010C  7E8 04 41 0C 00 00$/);
  assert.equal(app.timers.size, 0);
  assert.ok(!app.input.readOnly && !app.get("submit").disabled);
});

test("disconnect, replay and reconnect retire pending reads, input and history", async () => {
  const app = fixture();
  app.connect();
  await app.send("ATI");
  app.reply({ text: "Adapter" });
  await app.send("010C");
  const old = app.events.at(-1);
  const [delayed] = app.timers.keys();
  app.session.suspendReadings();
  app.reset();
  assert.ok(app.input.disabled);
  assert.equal(app.log.childElementCount, 0);
  assert.equal(app.timers.size, 0);
  app.session.resumeReadings(1);
  app.setMode("replay");
  app.reset();
  assert.ok(app.input.disabled);
  app.setMode("live");
  app.session.resumeReadings(2);
  app.reset();
  await app.send("010C");
  app.reply({}, old);
  delayed();
  assert.equal(app.log.childElementCount, 0);
  assert.equal(app.timers.size, 1);
  app.reply({ status: "noData" });
  assert.match(app.last(), /No data/);
  await app.send("03");
  app.session.observe({ connected: false, sessionId: "1" });
  app.reset();
  assert.equal(app.log.childElementCount, 0);
  assert.ok(app.input.disabled);
  app.connect("2");
  app.reply();
  assert.equal(app.events.length, 4);
  assert.equal(app.log.childElementCount, 0);
});

test("deadline wins over delayed timers, late replies and an uncertain dispatch rejection", async () => {
  const deferred = Promise.withResolvers();
  const app = fixture({ delivery: () => deferred.promise });
  app.connect();
  const first = app.send("010C");
  const [late] = app.timers.keys();
  assert.equal(app.timers.get(late), 10000);
  app.advance(10000);
  app.reply();
  assert.match(app.last(), /No reply confirmed/);
  assert.equal(app.timers.size, 0);
  assert.equal(app.events.length, 1);
  const second = app.send("ATI");
  late();
  assert.equal(app.timers.size, 1);
  app.reply({ text: "ELM" });
  deferred.reject(new Error("private path"));
  await Promise.all([first, second]);
  assert.match(app.last(), /ATI  ELM$/);
  assert.equal(app.log.childElementCount, 2);
  assert.equal(app.timers.size, 0);
  await app.send("03");
  assert.match(app.last(), /could not be confirmed/);
  assert.doesNotMatch(app.last(), /private path/);
  assert.equal(app.events.length, 3);
});

test("missing correlation or privacy prevents dispatch, hidden VIN replies never appear", async () => {
  for (const options of [{ pageId: null }, { nextId: () => id(0) }, { nextId: () => { throw new Error("storage"); } }]) {
    const app = fixture(options);
    app.connect();
    await app.send("010C");
    assert.equal(app.events.length, 0);
    assert.equal(app.timers.size, 0);
    assert.match(app.status.textContent, /storage/i);
  }
  const app = fixture();
  app.connect();
  await app.send("0902");
  app.hideVin();
  app.reply({ text: "private identifier" });
  assert.equal(app.log.childElementCount, 0);
  await app.send("0902");
  assert.equal(app.events.length, 1);
  assert.match(app.status.textContent, /hidden/);
});

test("bounded plain-text log rejects malformed replies and distinguishes error states", async () => {
  const app = fixture();
  app.connect();
  for (const text of [null, [], "", "  ", "x".repeat(2049), "\0", "invalid\u202e"]) {
    await app.send("ATI");
    app.reply({ text });
    assert.match(app.last(), /Invalid or incomplete/);
  }
  for (const [status, message] of [
    ["expired", /expired before dispatch/], ["busy", /busy/], ["noData", /No data/],
    ["timeout", /timeout/], ["invalidResponse", /incomplete/], ["tooLong", /display limit/],
    ["readFailed", /read failed/], ["disconnected", /unavailable/], ["unexpected", /Invalid/],
  ]) {
    await app.send("010C");
    app.reply({ status, text: "private driver error" });
    assert.match(app.last(), message);
    assert.doesNotMatch(app.last(), /private/);
  }
  for (let i = 0; i < 125; i++) {
    await app.send("ATI");
    app.reply({ text: "<b>line " + i + "</b>" });
    assert.ok(app.log.childElementCount <= 100);
  }
  assert.equal(app.log.childElementCount, 100);
  assert.match(app.log.firstElementChild.textContent, /<b>line 25<\/b>/);
  assert.match(app.last(), /<b>line 124<\/b>/);
  app.get("clear").click();
  assert.equal(app.log.childElementCount, 0);
  assert.equal(app.document.activeElement, app.input);
  assert.equal(app.events.length, 141);
});
