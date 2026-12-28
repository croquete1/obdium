// These are selectable host serial rates, never an inferred adapter speed.
export const SERIAL_BAUD_RATES = Object.freeze([38400, 9600, 115200, 57600, 230400, 4800]);
const DEMO = "DEMO MODE";
const MAX_PORTS = 256;
const MAX_NAME_BYTES = 512;
const SCAN_TIMEOUT_MS = 3000;
const encoder = new TextEncoder();

function validName(name) {
  return typeof name === "string" && name.length > 0 && name.length <= MAX_NAME_BYTES &&
    name !== DEMO && name === name.trim() && !/[\u0000-\u001f\u007f-\u009f\u202a-\u202e\u2066-\u2069]/.test(name) &&
    encoder.encode(name).length <= MAX_NAME_BYTES;
}

export function canAutoConnect(config) {
  const { serialPort, baudRate, protocol = 0 } = config ?? {};
  if (!Number.isInteger(protocol) || protocol < 0 || protocol > 9) return false;
  const decimal = typeof baudRate === "string" && /^[0-9]{1,10}$/.test(baudRate);
  if (typeof baudRate !== "number" && !decimal) return false;
  const rate = Number(baudRate);
  if (serialPort === DEMO) return rate === 0 && protocol === 0;
  return serialPort !== "0" && validName(serialPort) && SERIAL_BAUD_RATES.includes(rate);
}

function portNames(reply) {
  const names = reply?.ports;
  if (reply?.status !== "available" || !Array.isArray(names) || names.length > MAX_PORTS ||
      !names.every(validName) || new Set(names).size !== names.length) return null;
  return names.slice();
}

export function createPortControls({
  document, emit, pageId, connect, schedule = setTimeout, cancel = clearTimeout,
  now = () => performance.now(),
}) {
  const byId = id => document.getElementById(id);
  const port = byId("serial-port-selected");
  const rate = byId("baud-rate-selected");
  const protocol = byId("protocol-selected");
  const status = byId("port-status");
  const refreshButton = byId("refresh-serial-ports");
  const connectButton = byId("btn-connect");
  let next = 0;
  let pending = null;
  let listed = [];
  let listStatus = "";
  let active = null;
  let failed = false;

  function option(value, label) {
    const node = document.createElement("option");
    node.value = value;
    node.textContent = label;
    return node;
  }

  function showRates(selected) {
    const demo = port.value === DEMO;
    rate.disabled = demo || active !== null;
    rate.replaceChildren(option("", demo ? "Not used in demo" : "Choose baud rate"));
    if (!demo) {
      for (const baud of SERIAL_BAUD_RATES) rate.appendChild(option(String(baud), String(baud)));
      if (SERIAL_BAUD_RATES.includes(Number(selected))) rate.value = String(selected);
    }
  }

  function render() {
    const name = active?.serialPort ?? port.value;
    const previous = active?.baudRate ?? rate.value;
    port.replaceChildren(option(DEMO, DEMO));
    for (const item of listed) port.appendChild(option(item, item));
    if (active && name !== DEMO && !listed.includes(name) && validName(name)) {
      port.appendChild(option(name, name));
    }
    port.value = name === DEMO || active || listed.includes(name) ? name : DEMO;
    port.disabled = protocol.disabled = active !== null;
    showRates(previous);
  }

  function observe(connection) {
    if (failed) return;
    active = connection?.connected ? connection : null;
    if (active) protocol.value = String(active.protocol);
    render();
  }

  function complete(request, reply) {
    if (pending !== request) return;
    pending = null;
    cancel(request.timer);
    refreshButton.disabled = false;
    refreshButton.querySelector("svg").classList.remove("spinning");
    const names = portNames(reply);
    listed = names ?? [];
    render();
    if (names === null) {
      status.textContent = reply?.status === "limitExceeded"
        ? "The port list exceeds the display limits. Demo mode is available."
        : "Could not list serial ports. Refresh or use demo mode.";
    } else {
      status.textContent = names.length
        ? "These are system ports. Select your adapter and its baud rate."
        : "No serial ports reported. Demo mode is available.";
    }
    listStatus = status.textContent;
    request.resolve(listed.slice());
  }

  function accept(reply) {
    if (!pending || reply?.pageId !== pageId || reply.requestId !== pending.id) return;
    complete(pending, now() < pending.deadline ? reply : null);
  }

  function refresh() {
    if (failed) return Promise.resolve([]);
    if (pending) return pending.result;
    if (next === 0xffffffff) {
      status.textContent = "Reload the application to refresh the port list.";
      return Promise.resolve([]);
    }
    const request = { id: ++next, deadline: now() + SCAN_TIMEOUT_MS };
    request.result = new Promise(resolve => { request.resolve = resolve; });
    pending = request;
    refreshButton.disabled = true;
    status.textContent = "Listing system ports…";
    request.timer = schedule(() => complete(request, null), SCAN_TIMEOUT_MS);
    try {
      const delivery = emit("get-serial-ports", { pageId, requestId: request.id });
      Promise.resolve(delivery).catch(() => complete(request, null));
    } catch {
      complete(request, null);
    }
    return request.result;
  }

  function connectSelected() {
    if (failed || active || pending) return;
    const name = port.value;
    const demo = name === DEMO;
    if (!demo && !listed.includes(name)) {
      status.textContent = "Select a current serial port or refresh the list.";
      port.focus();
      return;
    }
    if (!demo && !SERIAL_BAUD_RATES.some(baud => String(baud) === rate.value)) {
      status.textContent = "Choose the baud rate configured on your adapter.";
      rate.focus();
      return;
    }
    if (!/^[0-9]$/.test(protocol.value)) {
      status.textContent = "Select a protocol.";
      protocol.focus();
      return;
    }
    status.textContent = demo ? "Demo mode selected." : "Selected baud rate is " + rate.value + ".";
    if (document.activeElement === connectButton) status.focus({ preventScroll: true });
    void connect(demo ? 0 : Number(rate.value), name, Number(protocol.value));
  }

  function dispose() {
    if (pending) complete(pending, null);
  }

  function unavailable() {
    failed = true;
    dispose();
    refreshButton.disabled = connectButton.disabled = true;
    port.disabled = rate.disabled = protocol.disabled = true;
    listStatus = "Port selection is unavailable. Reload the application to retry.";
    status.textContent = listStatus;
  }

  port.addEventListener("change", () => {
    showRates();
    if (!pending) status.textContent = listStatus;
  });
  rate.addEventListener("change", () => {
    if (!pending) status.textContent = listStatus;
  });
  connectButton.addEventListener("click", connectSelected);
  refreshButton.addEventListener("click", refresh);
  render();
  return { accept, observe, refresh, unavailable, dispose };
}
