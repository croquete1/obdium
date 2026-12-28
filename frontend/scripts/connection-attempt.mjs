import { canAutoConnect } from "./serial-ports.mjs";
import { parsePositiveU64 } from "./request-sequence.mjs";

// The backend allows 35 s including the queue and adapter initialization.
// A lost acknowledgement is uncertain. Check status once, never reconnect.
const CONFIRMATION_MS = 40_000;

const refusal = new Map([
  ["missing", "The selected port is no longer available. Refresh and select your adapter."],
  ["unavailable", "Could not verify the connection. Check the port list and try manually."],
  ["invalid", "Check the selected port, baud rate and protocol."],
  ["openFailed", "Could not open the port. Check the adapter, permissions and other applications."],
  ["busy", "Another connection is still pending. Wait for it to finish."],
  ["active", "A session is already active. Reload the application if it is not shown."],
  ["expired", "The connection request expired. Check the adapter before trying again."],
  ["timeout", "The adapter did not respond in time. Check the port and baud rate."],
  ["writeUnconfirmed", "Adapter setup was not confirmed. Check the adapter before trying again."],
  ["initializationFailed", "Adapter setup failed. Check the equipment and selected protocol."],
  ["cancelled", "Connection attempt cancelled."],
]);

function validCounter(value) {
  return Number.isInteger(value) && value >= 1 && value <= 0xffffffff;
}

function sameTicket(ticket, request) {
  return !!request && ticket?.pageGeneration === request.ticket.pageGeneration &&
    ticket.requestId === request.ticket.requestId;
}

function validSession(status) {
  if (typeof status?.connected !== "boolean" || parsePositiveU64(status.sessionId) === null) return false;
  if (!status.connected) return true;
  return Number.isInteger(status.sourceGeneration) && status.sourceGeneration >= 0 &&
    status.sourceGeneration <= 0xffffffff && ["live", "record", "replay"].includes(status.requestMode) &&
    Number.isInteger(status.baudRate) && Number.isInteger(status.protocol) &&
    canAutoConnect(status) && (status.serialPort !== "DEMO MODE" || status.requestMode === "replay");
}

export function createConnectionAttempts({
  document, emit, connected, notify, now = () => performance.now(),
  schedule = setTimeout, unschedule = clearTimeout,
}) {
  const button = document.getElementById("btn-connect");
  const cancel = document.getElementById("btn-cancel-connection");
  const details = document.getElementById("connection-details");
  const controls = document.getElementById("connection-target");
  let page = null;
  let next = 0;
  let pending = null;
  let disposed = false;

  function activate(generation) {
    if (disposed || page !== null || !validCounter(generation)) return false;
    page = generation;
    return true;
  }

  function advisory(name, payload) {
    try {
      return Promise.resolve(emit(name, payload)).then(() => true, () => false);
    } catch {
      return Promise.resolve(false);
    }
  }

  function finish() {
    if (!pending) return;
    unschedule(pending.timer);
    pending = null;
    controls.disabled = false;
    const focused = document.activeElement === cancel;
    cancel.hidden = true;
    if (focused && !disposed) details.focus({ preventScroll: true });
  }

  function report(message, title = "CONNECTION NOT ESTABLISHED") {
    finish();
    if (connected() || disposed) return;
    details.textContent = message;
    button.disabled = false;
    notify(title, message, "connection");
  }

  function expire(request) {
    if (pending !== request) return;
    report("No confirmation was received. Check the connection before trying again.",
      "CONNECTION STATUS UNCERTAIN");
    if (!request.cancelling) void advisory("cancel-connection", request.ticket);
    void advisory("get-connection-status");
  }

  async function cancelPending() {
    const request = pending;
    if (!request || request.cancelling) return;
    request.cancelling = true;
    details.textContent = "Cancellation requested. Waiting for confirmation…";
    if (document.activeElement === cancel) details.focus({ preventScroll: true });
    cancel.disabled = true;
    const sent = await advisory("cancel-connection", request.ticket);
    if (!sent && pending === request) {
      details.textContent = "Could not confirm cancellation. Waiting for the connection status…";
    }
  }

  async function start(baudRate, serialPort, protocol, automaticPage) {
    if (disposed || pending || connected() || page === null) return;
    if (next === 0xffffffff) return report("Reload the application to make a new request.");
    const selection = typeof protocol === "string" && /^[0-9]$/.test(protocol) ? Number(protocol) : protocol;
    if (!Number.isInteger(selection) || !canAutoConnect({ serialPort, baudRate, protocol: selection }) ||
        (automaticPage !== undefined && (typeof automaticPage !== "string" ||
          !/^(?!0{32}$)[a-f0-9]{32}$/.test(automaticPage)))) {
      return report(refusal.get("invalid"));
    }
    const ticket = Object.freeze({ pageGeneration: page, requestId: ++next });
    const target = { serialPort, baudRate: Number(baudRate), protocol: selection };
    const request = { ticket, target, deadline: now() + CONFIRMATION_MS, cancelling: false };
    pending = request;
    request.timer = schedule(() => expire(request), CONFIRMATION_MS);
    const focused = document.activeElement === button;
    button.disabled = controls.disabled = true;
    cancel.hidden = cancel.disabled = false;
    details.textContent = serialPort === "DEMO MODE" ? "Starting demo mode…" : "Connecting to the adapter…";
    if (focused) cancel.focus({ preventScroll: true });
    try {
      await emit("connect-elm", {
        ticket, ...target,
        ...(automaticPage === undefined ? {} : { automaticPage }),
      });
    } catch {
      if (pending !== request || connected()) return;
      report("Could not confirm dispatch. Check the connection before trying again.",
        "CONNECTION REQUEST FAILED");
      if (!request.cancelling) void advisory("cancel-connection", ticket);
      void advisory("get-connection-status");
    }
  }

  function decline(payload) {
    if (disposed || !sameTicket(payload?.ticket, pending) || !refusal.has(payload.reason)) return;
    if (now() >= pending.deadline) return expire(pending);
    const { reason } = payload;
    const title = reason === "cancelled" ? "CANCELLED" :
      reason === "active" || reason === "busy" ? "CONNECTION STATUS" : undefined;
    report(refusal.get(reason), title);
    if (reason === "active" || reason === "busy") void advisory("get-connection-status");
  }

  function accepts(status) {
    if (disposed || !validSession(status)) return false;
    if (status.ticket === undefined) {
      // Always record an authoritative retirement, even if it overtook
      // confirmation. An unsolicited snapshot cannot confirm an attempt.
      return !status.connected || !pending;
    }
    if (!status.connected || !sameTicket(status.ticket, pending)) return false;
    const target = pending.target;
    if (status.serialPort !== target.serialPort || status.baudRate !== target.baudRate ||
        status.protocol !== target.protocol || status.sourceGeneration !== 0 ||
        status.requestMode !== (target.serialPort === "DEMO MODE" ? "replay" : "live")) return false;
    if (now() >= pending.deadline) {
      expire(pending);
      return false;
    }
    return true;
  }

  function retired(ticket) {
    if (sameTicket(ticket, pending)) report("This connection ended before confirmation.");
  }

  function dispose() {
    if (disposed) return;
    disposed = true;
    if (pending && !pending.cancelling) void advisory("cancel-connection", pending.ticket);
    finish();
    cancel.removeEventListener("click", cancelPending);
  }

  cancel.addEventListener("click", cancelPending);
  return { activate, start, decline, accepts, retired, isPending: () => pending !== null, finish, dispose };
}
