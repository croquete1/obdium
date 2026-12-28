import { nextCustomPidRequestId } from "./request-sequence.mjs";

const MAX_TRACKED = 32;
const MAX_COUNTER = 0xffffffff;
const ACK_TIMEOUT_MS = 5000;
const unavailable = new Map([
  ["noData", "N/A"],
  ["timeout", "TIMEOUT"],
  ["invalidResponse", "INVALID REPLY"],
  ["formulaError", "FORMULA ERROR"],
  ["rejected", "REJECTED BY ECU"],
  ["replayMissing", "NOT RECORDED"],
  ["replayEnded", "REPLAY ENDED"],
  ["readFailed", "READ FAILED"],
]);

// One listener per window, independent of both the number of rows and reconnects.
// A row ID survives an edit. A request ID identifies exactly one version of it.
export function createCustomPids({
  session, emit, clearCard, nextId = nextCustomPidRequestId,
  schedule = setTimeout, cancel = clearTimeout,
}) {
  const rows = new Map();
  // Reuse the ordered, reload-persistent sequence. A storage failure must
  // leave the rest of the application available without starting custom reads.
  let pageId = null;
  try {
    pageId = nextId();
  } catch {
    // The editor explains the failure when an action is requested.
  }

  function finish(row) {
    if (row.pending) cancel(row.pending.timer);
    row.pending = null;
  }

  function retire(row, message, removed = false) {
    finish(row);
    if (row.id) {
      rows.delete(row.id);
      clearCard(row.id);
    }
    row.removed = removed;
    row.id = null;
    row.active = null;
    row.uncertain = false;
    row.render({ message, removed });
  }

  function sync() {
    for (const row of rows.values()) {
      if (row.sessionId !== session.activeSessionId() ||
          row.sourceGeneration !== session.sourceGeneration()) {
        retire(row, "Data source changed. Select Track to start again.");
      }
    }
  }

  function uncertain(row, requestId) {
    if (row.pending?.requestId !== requestId) return;
    finish(row);
    row.uncertain = true;
    row.render({ locked: true, message: "No confirmation. Select Track or Remove to confirm the current setting." });
  }

  async function send(row, definition) {
    if (row.pending || row.removed) return;
    if (!definition && !row.id) {
      retire(row, "", true);
      return;
    }
    if (!pageId) {
      row.render({ message: "Tracking unavailable. Check session storage and reload." });
      return;
    }
    const sessionId = session.activeSessionId();
    const sourceGeneration = session.sourceGeneration();
    const scope = { sessionId, sourceGeneration };
    if (!session.acceptsMeasurement(scope) || (row.id &&
        (row.sessionId !== sessionId || row.sourceGeneration !== sourceGeneration))) {
      row.render({ locked: !!row.id, message: "Request not sent. A confirmed connection is required." });
      return;
    }
    if (!row.id && rows.size >= MAX_TRACKED) {
      row.render({ message: "Remove a custom PID first. Up to 32 can be tracked." });
      return;
    }
    let requestId;
    try {
      requestId = nextId();
    } catch {
      row.render({ locked: !!row.id, message: "Could not start the request. Check session storage." });
      return;
    }
    row.id ??= requestId;
    row.sessionId = sessionId;
    row.sourceGeneration = sourceGeneration;
    rows.set(row.id, row);
    clearCard(row.id);
    row.pending = {
      requestId, definition,
      timer: schedule(() => uncertain(row, requestId), ACK_TIMEOUT_MS),
    };
    row.render({ locked: !!row.active || row.uncertain, waiting: true, message: "Waiting for confirmation…" });
    const envelope = { pageId, request: { sessionId, requestId }, sourceGeneration, rowId: row.id };
    try {
      if (definition) await emit("track-custom-pid", { ...envelope, definition });
      else await emit("remove-custom-pid", envelope);
    } catch {
      // The reply may have overtaken IPC completion. Never retry a change automatically.
      uncertain(row, requestId);
    }
  }

  function accept(status) {
    const row = rows.get(status?.rowId);
    if (!row?.pending || typeof status.ok !== "boolean" ||
        row.pending.requestId !== status.requestId ||
        status.sessionId !== row.sessionId || status.sourceGeneration !== row.sourceGeneration ||
        status.sessionId !== session.activeSessionId() || status.sourceGeneration !== session.sourceGeneration()) return false;
    const { requestId, definition } = row.pending;
    finish(row);
    if (!status.ok) {
      if (row.uncertain) {
        row.render({ locked: true, message: "Request rejected. Tracking remains unconfirmed." });
      } else if (row.active) {
        row.render({ locked: true, message: "Change rejected. Still tracking the previous definition." });
      } else {
        retire(row, "Tracking rejected. Check the name, definition and tracking limit.");
      }
    } else if (!definition) {
      retire(row, "", true);
    } else {
      row.active = { requestId, name: definition.name, sequence: 0 };
      row.uncertain = false;
      row.render({ locked: true, name: definition.name, message: "Tracking " + definition.command });
    }
    return true;
  }

  function reading(payload) {
    const row = rows.get(payload?.rowId);
    if (!row?.active || row.pending || row.uncertain || !session.acceptsMeasurement(payload) ||
        row.sessionId !== payload.sessionId || row.sourceGeneration !== payload.sourceGeneration ||
        row.active.requestId !== payload.requestId || !Number.isInteger(payload.sequence) ||
        payload.sequence <= row.active.sequence || payload.sequence > MAX_COUNTER) return null;
    const { status, value, unit } = payload;
    const reason = unavailable.get(status);
    if (status === "measurement") {
      if (!Number.isFinite(value) || typeof unit !== "string" || unit.length > 128 ||
          /[\u0000-\u001f\u007f]/.test(unit) || unit.trim().toUpperCase() === "NO DATA") return null;
    } else if (!reason || value !== undefined || unit !== undefined) return null;
    row.active.sequence = payload.sequence;
    return {
      rowId: row.id, name: row.active.name + " (custom)",
      text: reason ? "—" : value.toString(), unit: reason ?? unit,
    };
  }

  return {
    pageId, sync, accept, reading,
    editor(render) {
      const row = { render };
      return { track: definition => send(row, definition), remove: () => send(row, null) };
    },
  };
}
