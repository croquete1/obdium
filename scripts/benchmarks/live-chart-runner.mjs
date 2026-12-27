import { runLiveChartBenchmark } from "/__benchmark/live-chart-browser.mjs";

async function run() {
  try {
    const report = await runLiveChartBenchmark({ warmupCycles: 1, measuredCycles: 5 });
    window.__OBDIUM_CHART_BENCHMARK__ = { status: "passed", report };
    console.info("OBDIUM_CHART_BENCHMARK", JSON.stringify(report));
  } catch (error) {
    window.__OBDIUM_CHART_BENCHMARK__ = { status: "failed", error: String(error) };
    console.error("OBDIUM_CHART_BENCHMARK_FAILED", String(error));
  }
}

if (document.readyState === "complete") {
  void run();
} else {
  window.addEventListener("load", () => void run(), { once: true });
}
