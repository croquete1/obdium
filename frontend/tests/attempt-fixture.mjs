import { createConnectionAttempts } from "../scripts/connection-attempt.mjs";

export function attemptFixture({ emit, window = {}, connectButton = {}, notices = [] } = {}) {
  const calls = [];
  const timers = new Map();
  const elements = new Map();
  const document = {
    getElementById(id) {
      if (!elements.has(id)) {
        const node = id === "btn-connect" ? connectButton : {};
        elements.set(id, Object.assign(node, {
          addEventListener(name, fn) { this[name] = fn; },
          removeEventListener(name, fn) { if (this[name] === fn) delete this[name]; },
          focus() { document.activeElement = this; },
        }));
      }
      return elements.get(id);
    },
  };
  let clock = 0;
  let index = 0;
  const controller = createConnectionAttempts({
    document, connected: () => !!window.connected,
    emit(name, payload) {
      calls.push([name, structuredClone(payload)]);
      return emit?.(name, payload);
    },
    notify: (...args) => notices.push(args),
    now: () => clock,
    schedule(fn, delay) {
      const id = ++index;
      timers.set(id, { fn, at: clock + delay });
      return id;
    },
    unschedule(id) { timers.delete(id); },
  });
  const button = document.getElementById("btn-cancel-connection");
  const controls = document.getElementById("connection-target");
  const details = document.getElementById("connection-details");
  return {
    controller, window, document, button, controls, details, connectButton, notices, calls, timers,
    delay(until) { clock = until; },
    advance(until) {
      clock = until;
      for (const [id, timer] of [...timers]) {
        if (timer.at > until) continue;
        timers.delete(id);
        timer.fn();
      }
    },
  };
}
