import { runLiveChartBenchmark } from "./live-chart-browser.mjs";
import { trace, capacity } from "./traces.mjs";

async function run() {
  const { core, event } = window.__TAURI__;
  let report;
  let unlisten;
  let pending;
  let sequence = 0;
  try {
    unlisten = await event.listen("benchmark-delivered", ({ payload }) => {
      if (pending && payload === sequence) pending();
    });
    async function send({ value }) {
      const confirmed = new Promise((resolve) => { pending = resolve; });
      await core.invoke("sample", { value, sequence: ++sequence });
      await confirmed;
      pending = undefined;
    }
    report = await runLiveChartBenchmark({
      native: { trace, capacity, delivery: () => send },
    });
    if (sequence !== 115) throw new Error("Incomplete Tauri delivery");
    report.nativeEvents = sequence;
  } catch (error) {
    report = { error: String(error).slice(0, 256) };
  } finally {
    unlisten?.();
  }
  await core.invoke("finish", { report });
}

if (document.readyState === "complete") void run();
else window.addEventListener("load", run, { once: true });
