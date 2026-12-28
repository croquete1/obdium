// The page can finish loading before the WebView bridge is ready. Only the
// idempotent page announcement may repeat. Never retry a connection or a read.
const STARTUP_TIMEOUT_MS = 5000;
const ANNOUNCEMENTS_MS = [0, 100, 400, 1500];

export function createStartup({
  pageId, subscribe, emit, requestPorts, onReady, onFailure,
  schedule = setTimeout, cancel = clearTimeout, now = () => performance.now(),
}) {
  const registrations = [];
  let disposed = false;
  const releases = [];
  let phase = "loading";
  let deadline = 0;
  let timeout = null;
  let retry = null;

  async function release(unlisten) {
    try {
      await unlisten();
    } catch {
      // The WebView may already have gone away. Its callbacks are inert.
    }
  }

  function listen(name, handler) {
    // Observe rejections immediately, even before DOMContentLoaded.
    try {
      const registered = subscribe(name, event => {
        if (!disposed) return handler(event);
      });
      registrations.push(Promise.resolve(registered).then(unlisten => {
        if (typeof unlisten !== "function") return false;
        if (disposed) void release(unlisten);
        else releases.push(unlisten);
        return true;
      }, () => false));
    } catch {
      registrations.push(Promise.resolve(false));
    }
  }

  function finish() {
    phase = "done";
    if (timeout !== null) cancel(timeout);
    if (retry !== null) cancel(retry);
    timeout = retry = null;
  }

  function fail() {
    if (phase === "done") return;
    finish();
    onFailure();
  }

  function current(state) {
    if (phase !== state) return false;
    if (now() < deadline) return true;
    fail();
    return false;
  }

  async function accept(event) {
    const value = event?.payload;
    if (!current("waiting") || value?.pageId !== pageId ||
        !Number.isInteger(value.pageGeneration) || value.pageGeneration < 1 ||
        value.pageGeneration > 0xffffffff || typeof value.occupied !== "boolean") return;
    phase = "initializing";
    if (retry !== null) cancel(retry);
    retry = null;
    let ports;
    try {
      [ports] = await Promise.all([requestPorts(), emit("get-connection-status")]);
    } catch {
      fail();
      return;
    }
    if (!current("initializing")) return;
    finish();
    onReady({ occupied: value.occupied, pageId, pageGeneration: value.pageGeneration, ports });
  }

  async function announce(index) {
    if (!current("waiting")) return;
    const next = index + 1;
    if (next < ANNOUNCEMENTS_MS.length) {
      retry = schedule(() => announce(next), ANNOUNCEMENTS_MS[next] - ANNOUNCEMENTS_MS[index]);
    }
    try {
      await emit("frontend-loaded", pageId);
    } catch {
      // Delivery is uncertain. Only a matching bridge reply advances startup.
    }
  }

  async function start() {
    if (phase !== "loading") return;
    phase = "registering";
    deadline = now() + STARTUP_TIMEOUT_MS;
    timeout = schedule(fail, STARTUP_TIMEOUT_MS);
    const results = await Promise.all(registrations);
    if (!current("registering")) return;
    if (!results.every(Boolean) || typeof pageId !== "string" ||
        !/^(?:manual-)?(?!0{32}$)[a-f0-9]{32}$/.test(pageId)) return fail();
    phase = "waiting";
    void announce(0);
  }

  listen("frontend-ready", accept);
  function dispose() {
    disposed = true;
    finish();
    for (const unlisten of releases.splice(0)) void release(unlisten);
  }
  return { listen, start, dispose };
}
