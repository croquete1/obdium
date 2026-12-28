import { nextTerminalRequestId } from "./request-sequence.mjs";

const MAX_ENTRIES = 100;
const MAX_REPLY_BYTES = 2048;
const ACK_TIMEOUT_MS = 10000;
const idPattern = /^(?!0{32}$)[a-f0-9]{32}$/;
const failures = new Map([
  ["busy", "Terminal busy. Wait before requesting another read."],
  ["expired", "Request expired before dispatch."],
  ["disconnected", "Connection unavailable."],
  ["replayUnavailable", "The live terminal is unavailable during replay."],
  ["timeout", "Adapter timeout. No reply was confirmed."],
  ["noData", "No data returned."],
  ["invalidResponse", "Invalid or incomplete adapter reply."],
  ["tooLong", "Reply exceeds the display limit. No partial data shown."],
  ["readFailed", "Adapter read failed."],
]);

// This is an input hint. The bridge and core independently restrict the bytes
// that may reach the adapter. Do not truncate a longer input into a valid read.
function canonicalRead(value) {
  return typeof value === "string" && value.length <= 4 &&
    /^(?:ATI|(?:01|09)[0-9a-f]{2}|03|07|0a)$/i.test(value) ? value.toUpperCase() : null;
}

function validId(value) {
  return typeof value === "string" && idPattern.test(value);
}

export function createTerminal({
  document, session, mode, pageId, hiddenVin, emit, nextId = nextTerminalRequestId,
  now = () => performance.now(), schedule = setTimeout, cancel = clearTimeout,
}) {
  const byId = id => document.getElementById(id);
  const input = byId("terminal-input");
  const submit = byId("terminal-submit");
  const clear = byId("terminal-clear");
  const log = byId("terminal-output");
  const status = byId("terminal-status");
  let pending = null;

  function unavailable() {
    if (session.activeSessionId() === null) return "Connect an adapter to request a read.";
    if (!validId(pageId)) return "Terminal unavailable. Check session storage and reload.";
    if (session.isDemoSession() || mode() === "replay") return "The live terminal is unavailable in demo or replay.";
    const sourceGeneration = session.sourceGeneration();
    if (!["live", "record"].includes(mode()) || !Number.isInteger(sourceGeneration) ||
        sourceGeneration < 0 || sourceGeneration > 0xffffffff ||
        !session.acceptsMeasurement({ sessionId: session.activeSessionId(), sourceGeneration })) {
      return "Waiting for a confirmed data source.";
    }
    return "";
  }

  function render(message = "") {
    const reason = unavailable();
    input.disabled = !!reason;
    input.readOnly = !!pending;
    submit.disabled = !!reason || !!pending;
    clear.disabled = !log.childElementCount;
    status.textContent = reason || message;
  }

  function retire() {
    if (pending) cancel(pending.timer);
    pending = null;
  }

  function reset() {
    retire();
    input.value = "";
    log.replaceChildren();
    render();
  }

  function finish(request, message, text) {
    if (pending !== request) return;
    if (unavailable() || !session.acceptsMeasurement(request)) return reset();
    retire();
    const row = document.createElement("div");
    const timestamp = new Date().toLocaleTimeString();
    row.textContent = timestamp + "  " + request.command + "  " + (text ?? message);
    const follow = document.activeElement !== log && log.scrollTop + log.clientHeight >= log.scrollHeight - 1;
    if (log.childElementCount >= MAX_ENTRIES) log.firstElementChild.remove();
    log.appendChild(row);
    if (follow) log.scrollTop = log.scrollHeight;
    render(text ? "" : message);
  }

  function expire(request) {
    finish(request, "No reply confirmed within 10 seconds. No automatic retry.");
  }

  async function send(event) {
    event.preventDefault();
    if (pending) return;
    if (unavailable()) return reset();
    const command = canonicalRead(input.value);
    if (!command) return render("Enter a supported read-only query without spaces.");
    if (command === "0902" && hiddenVin()) return render("The VIN is hidden by the current privacy setting.");
    let requestId;
    try {
      requestId = nextId();
    } catch {
      // The reply cannot be correlated safely without an ordered request ID.
    }
    if (!validId(requestId)) return render("Read not sent. Check session storage.");
    const sessionId = session.activeSessionId();
    const sourceGeneration = session.sourceGeneration();
    const request = { sessionId, requestId, sourceGeneration, command, deadline: now() + ACK_TIMEOUT_MS };
    pending = request;
    request.timer = schedule(() => expire(request), ACK_TIMEOUT_MS);
    input.value = "";
    if (document.activeElement === submit) input.focus({ preventScroll: true });
    render("Waiting for " + command + "…");
    try {
      await emit("terminal-command", { pageId, request: { sessionId, requestId }, sourceGeneration, command });
    } catch {
      finish(request, "Request delivery could not be confirmed. No automatic retry.");
    }
  }

  function accept(payload) {
    const request = pending;
    if (!request || payload?.pageId !== pageId || payload.requestId !== request.requestId ||
        payload.sessionId !== request.sessionId || payload.sourceGeneration !== request.sourceGeneration ||
        !session.acceptsMeasurement(payload)) return;
    if (now() >= request.deadline) return expire(request);
    if (request.command === "0902" && hiddenVin()) return reset();
    if (payload.status === "raw") {
      const text = payload.text;
      if (typeof text !== "string" || text.length > MAX_REPLY_BYTES ||
          !text.trim() || /[^\x20-\x7E\r\n\t]/.test(text)) {
        return finish(request, failures.get("invalidResponse"));
      }
      return finish(request, "", text);
    }
    finish(request, failures.get(payload.status) ?? failures.get("invalidResponse"));
  }

  byId("terminal-form").addEventListener("submit", send);
  clear.addEventListener("click", () => {
    log.replaceChildren();
    if (!input.disabled) input.focus({ preventScroll: true });
    clear.disabled = true;
  });
  reset();
  return { accept, reset };
}
