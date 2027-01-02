"""Run the real desktop chart with a synthetic, event-only Tauri host."""

import hashlib
import json
import math
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
PREFIX = "OBDIUM_CHART_BENCHMARK "


def stage(work):
    # Copy tracked application sources only. Never edit a development checkout
    # or include the synthetic IPC commands in the production binary.
    files = subprocess.check_output(
        ["git", "ls-files", "-z", "--", "backend", "frontend"], cwd=ROOT
    )
    for name in files.decode("utf-8").split("\0"):
        if not name:
            continue
        source = ROOT / name
        if source.is_symlink() or not source.is_file():
            raise ValueError("Unexpected application source")
        dest = work / name
        dest.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source, dest)

    config_path = work / "backend/tauri.conf.json"
    config = json.loads(config_path.read_text(encoding="utf-8"))
    config["identifier"] = "com.obdium.chartprobe"
    window, = config["app"]["windows"]
    window.update(width=960, height=540, minWidth=1, minHeight=1, title="OBDium · Synthetic chart")
    config_path.write_text(json.dumps(config), encoding="utf-8")
    examples = work / "backend/examples"
    examples.mkdir(exist_ok=True)
    shutil.copyfile(HERE / "native-chart.rs", examples / "native_chart.rs")

    assets = work / "frontend/__benchmark"
    assets.mkdir()
    for module in ("native-chart.mjs", "live-chart-browser.mjs", "live-chart-frame.mjs"):
        shutil.copyfile(HERE / module, assets / module)
    with (assets / "traces.mjs").open("w", encoding="utf-8") as output:
        for key, fixture in (("trace", "parity"), ("capacity", "capacity")):
            data = (HERE / f"fixtures/live-chart-{fixture}.csv").read_text(encoding="utf-8")
            output.write(f"export const {key} = {json.dumps(data)};\n")
    index = work / "frontend/index.html"
    html = index.read_text(encoding="utf-8")
    if html.count("</html>") != 1:
        raise ValueError("Unexpected dashboard entry point")
    runner = '<script type="module" src="__benchmark/native-chart.mjs"></script>'
    index.write_text(html.replace("</html>", runner + "\n</html>"), encoding="utf-8")


def measure(executable, profile, scale):
    result = subprocess.run(
        [executable, str(scale)], cwd=profile, capture_output=True, timeout=60, encoding="utf-8",
        env={**os.environ, "WEBVIEW2_USER_DATA_FOLDER": str(profile / "webview")},
    )
    reports = [json.loads(line[len(PREFIX):]) for line in result.stdout.splitlines()
               if line.startswith(PREFIX)]
    if result.returncode or len(reports) != 1:
        raise RuntimeError(f"Native chart failed ({result.returncode}): {reports}")
    report = reports[0]
    validate(report, scale)
    return report


def validate(report, scale):
    viewport = report["viewport"]
    if (viewport["width"] != 960 or viewport["height"] != 540
            or not math.isclose(viewport["deviceScaleFactor"], scale / 100, abs_tol=0.001)):
        raise ValueError(f"Unexpected WebView viewport: {viewport}")
    for key in ("chartUpdateMs", "nextFramePairMs"):
        stats = report[key]
        if (any(type(stats[k]) not in (int, float) for k in ("median", "p95"))
                or not 0 <= stats["median"] <= stats["p95"] < math.inf):
            raise ValueError("Invalid native timing")
    for key in ("median", "p95"):
        if report["nextFramePairMs"][key] < report["chartUpdateMs"][key]:
            raise ValueError("Frame interval shorter than the enclosed chart update")
    capacity = report["capacityVerification"]
    if (report["traceRowsPerCycle"] != 9 or report["measuredCycles"] != 5
            or type(report["warmupCycles"]) is not int or report["warmupCycles"] != 1
            or capacity["oldestRetainedValue"] != 810 or capacity["latestRetainedValue"] != 1400
            or report["updates"] != 45 or report["nativeEvents"] != 115
            or report["distinctCanvasDigests"] != 9 or capacity["inputRows"] != 61
            or capacity["retainedRows"] != 60 or capacity["visibleCanvasChanged"] is not True):
        raise ValueError("Incomplete native chart evidence")


def main():
    if os.name != "nt":
        raise SystemExit("The WebView2 probe requires Windows")
    with tempfile.TemporaryDirectory(prefix="obdium-chart-") as directory:
        work = Path(directory)
        stage(work)
        target = Path(os.environ.get("CARGO_TARGET_DIR", work / "target")).resolve()
        subprocess.run(
            ["cargo", "build", "--release", "--locked", "--offline", "--example",
             "native_chart", "--features", "custom-protocol", "--target-dir", target],
            cwd=work / "backend", check=True,
        )
        executable = target / "release/examples/native_chart.exe"
        with executable.open("rb") as binary:
            digest = hashlib.file_digest(binary, "sha256").hexdigest()
        for index, scale in enumerate((100, 150, 150, 100, 150, 100, 100, 150)):
            profile = work / f"run-{index}"
            profile.mkdir()
            report = measure(executable, profile, scale)
            print(json.dumps({**report, "sha256": digest}), flush=True)


if __name__ == "__main__":
    main()
