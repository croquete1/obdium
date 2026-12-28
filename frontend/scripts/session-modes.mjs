const MODE_TIMEOUT_MS = 10000;
const labels = new Map([
  ["live", "Live readings"],
  ["record", "Recording responses"],
  ["replay", "Replaying saved responses"],
]);

// A checkbox represents the last confirmed state. Neither an IPC send nor a
// file picker result confirms that the adapter accepted a change.
export function createSessionModes({
  session, document, emit, schedule = setTimeout, unschedule = clearTimeout,
  onSuspend = () => {}, onResume = () => {},
}) {
  const byId = id => document.getElementById(id);
  const channel = session.modes;
  let mode = null;
  let selected = null;
  let picker = null;
  let pending = null;
  let timer = null;
  let suspended = false;
  let interrupted = false;
  let focusAfterWait = null;

  function suspend() {
    if (suspended) return;
    suspended = true;
    session.suspendReadings();
    onSuspend();
  }

  function available() {
    return session.activeSessionId() !== null && !session.isDemoSession();
  }

  function render(message = "") {
    const active = available();
    const waiting = pending !== null;
    const disabled = !active || waiting || picker !== null || mode === null;
    const record = byId("record-responses");
    const replay = byId("replay-responses");
    const choose = byId("log-file-button");
    const refresh = byId("refresh-mode");
    if ((waiting || picker) && [record, replay, choose, refresh].includes(document.activeElement)) {
      focusAfterWait = document.activeElement;
    }
    record.disabled = disabled;
    replay.disabled = disabled;
    record.checked = active && mode === "record";
    replay.checked = active && mode === "replay";
    choose.disabled = disabled || mode !== "live";
    byId("log-file-path").textContent = selected ?? "";
    refresh.hidden = !active || waiting || mode !== null;
    if (focusAfterWait && !waiting && !picker) {
      // Disabling a focused control moves focus to the document body. Avoid
      // stealing it back if the user moved elsewhere while IPC was pending.
      if (active && document.activeElement === document.body) {
        const control = !refresh.hidden ? refresh : focusAfterWait === refresh ? record : focusAfterWait;
        control.focus({ preventScroll: true });
      }
      focusAfterWait = null;
    }
    byId("recording-status").textContent = active
      ? message || labels.get(mode) || "Mode unknown. Check the current mode."
      : "";
    const banner = byId("demo-status");
    const notice = session.isDemoSession() ? "DEMO MODE ACTIVE | READING FAKE DATA"
      : !active ? "" : waiting ? "CHECKING RECORDING AND REPLAY MODE"
      : mode === null ? "DATA SOURCE UNCONFIRMED"
      : mode === "replay" ? "REPLAY ACTIVE | READING SAVED DATA" : "";
    banner.textContent = notice;
    banner.style.display = notice ? "flex" : "none";
  }

  function clearPending() {
    if (timer !== null) unschedule(timer);
    timer = null;
    pending = null;
  }

  function observe(status) {
    if (pending) channel.cancel(pending);
    clearPending();
    picker = null;
    selected = null;
    focusAfterWait = null;
    suspended = false;
    interrupted = false;
    mode = available() && labels.has(status.requestMode) ? status.requestMode : null;
    render();
  }

  function uncertain(request, refresh) {
    if (!channel.cancel(request)) return;
    clearPending();
    mode = null;
    suspend();
    render();
    // Never re-send a mutation whose acknowledgement might have been lost.
    if (refresh) void send();
  }

  async function send(desired) {
    const changing = desired !== undefined;
    if (!available() || pending || picker || (changing && (!mode || !labels.has(desired)))) {
      render();
      return;
    }
    try {
      pending = channel.begin();
    } catch {
      pending = null;
    }
    if (!pending) {
      render("Could not start the request. Check session storage.");
      return;
    }
    if (changing && (desired === "replay" || mode === "replay")) suspend();
    const request = pending;
    const payload = { request };
    if (changing) payload.mode = desired;
    if (changing && desired !== "live" && selected) payload.path = selected;
    render("Waiting for confirmation…");
    timer = schedule(() => uncertain(request, changing), MODE_TIMEOUT_MS);
    try {
      await emit("settings-changed", payload);
    } catch {
      uncertain(request, changing);
    }
  }

  function accept(status) {
    if (!pending || typeof status?.ok !== "boolean" || !labels.has(status.mode) ||
        !Number.isInteger(status.sourceGeneration) || status.sourceGeneration > 0xffffffff ||
        status.sourceGeneration < session.sourceGeneration() || !channel.accept(status)) return false;
    clearPending();
    if (status.sourceGeneration !== session.sourceGeneration()) suspend();
    mode = status.mode;
    if (suspended) {
      session.resumeReadings(status.sourceGeneration);
      suspended = false;
      onResume();
    }
    const stopped = interrupted && mode === "live";
    interrupted = false;
    render(stopped ? "Recording stopped. Verify the file before using it."
      : status.ok ? "" : "Change failed. Current mode is " + labels.get(mode).toLowerCase() + ".");
    return true;
  }

  async function selectFile(choose) {
    if (!available() || pending || picker || mode !== "live") return;
    const token = { sessionId: session.activeSessionId() };
    picker = token;
    render();
    let message = "";
    try {
      const file = await choose();
      if (picker === token && session.activeSessionId() === token.sessionId &&
          typeof file === "string" && file.length) selected = file;
    } catch {
      message = "Could not select the recording file.";
    } finally {
      if (picker === token) {
        picker = null;
        render(message);
      }
    }
  }

  function recordingInterrupted(sessionId) {
    if (!available() || sessionId !== session.activeSessionId()) return;
    // A write failure can race the initial acknowledgement. Re-observe the
    // authoritative state once, without re-sending a file operation.
    if (pending) {
      channel.cancel(pending);
      clearPending();
    }
    interrupted = true;
    void send();
  }

  return {
    observe, accept, selectFile, change: send, refresh: () => send(),
    interrupted: recordingInterrupted, currentMode: () => mode,
  };
}
