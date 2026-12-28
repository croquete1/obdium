// IPC dispatch is not acknowledgement. Keep the read bound to the same
// page, source and request even when delivery settles after the result.
export function createDiagnosticRead({
  session, channel, pageId, dispatch, emit, cancelEvent, timeoutMs, onState,
  now = () => performance.now(), schedule = setTimeout, unschedule = clearTimeout,
}) {
  let pending = null;
  let latest = null;

  function current(work) {
    return channel.isActive(work.ticket.request) &&
      session.acceptsMeasurement({
        sessionId: work.ticket.request.sessionId,
        sourceGeneration: work.ticket.sourceGeneration,
      });
  }

  function finish(work, reason, stop) {
    if (!work || pending !== work) return;
    pending = latest = null;
    unschedule(work.timer);
    work.release();
    if (reason !== "accepted") channel.cancel(work.ticket.request);
    if (stop) {
      // Retire locally even if the notification cannot reach the worker.
      // An already-sent adapter command cannot be recalled.
      try {
        void Promise.resolve(emit(cancelEvent, work.ticket)).catch(() => {});
      } catch {
        // The confirmation may already have been lost. Never retry a read.
      }
    }
    onState(reason);
  }

  function expire(work) {
    if (pending === work) finish(work, current(work) ? "expired" : "reset", true);
  }

  async function start() {
    if (pending && current(pending)) return;
    if (pending) finish(pending, "reset", true);
    const attempt = {};
    latest = attempt;
    const started = now();
    const sourceGeneration = session.sourceGeneration();
    if (!Number.isFinite(started) || !Number.isInteger(sourceGeneration) ||
        sourceGeneration < 0 || sourceGeneration > 0xffffffff ||
        typeof pageId !== "string" || !/^(?!0{32}$)[a-f0-9]{32}$/.test(pageId)) {
      onState("failed");
      return;
    }
    let work;
    try {
      await dispatch((event, request) => {
        let release;
        const retired = new Promise(resolve => { release = resolve; });
        const ticket = Object.freeze({ pageId, sourceGeneration, request });
        work = { ticket, release, started };
        pending = work;
        work.timer = schedule(() => expire(work), timeoutMs);
        onState("waiting");
        return Promise.race([retired, emit(event, ticket)]);
      }, channel);
      if (!work && latest === attempt) onState("failed");
    } catch {
      // A late rejection cannot erase an accepted result or a newer request.
      if (!work && latest === attempt) onState("failed");
      else if (pending === work) finish(work, "failed", true);
    }
  }

  function accept(payload) {
    const work = pending;
    if (!work || payload?.pageId !== pageId || !current(work) ||
        payload.sourceGeneration !== work.ticket.sourceGeneration || !channel.isActive(payload)) {
      return false;
    }
    const age = now() - work.started;
    if (!Number.isFinite(age) || age < 0 || age >= timeoutMs) {
      expire(work);
      return false;
    }
    if (!channel.accept(payload)) return false;
    const expired = payload.status === "expired";
    finish(work, expired ? "expired" : "accepted", false);
    return !expired;
  }

  return {
    start, accept,
    cancel: () => finish(pending, "cancelled", true),
    reset() {
      latest = null;
      finish(pending, "reset", true);
    },
  };
}
