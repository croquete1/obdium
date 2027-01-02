"""Measure synthetic chart updates at the Windows Graphics Capture boundary."""
import ctypes
import hashlib
import json
import math
import os
from pathlib import Path
import queue
import statistics
import subprocess
import threading
import time

import native_chart


def check(status):
    if status < 0:
        raise RuntimeError(f"Windows frame observer failed: 0x{status & 0xFFFFFFFF:08x}")


class Capture:
    def __init__(self, path):
        self.active = False
        self.dll = ctypes.WinDLL(str(path.resolve(strict=True)))
        self.dll.begin_chart.argtypes = [ctypes.c_uint32, ctypes.c_int, ctypes.c_int]
        self.dll.read_chart.argtypes = [ctypes.c_int] * 4 + [
            ctypes.POINTER(ctypes.c_int64), ctypes.POINTER(ctypes.c_uint64)]
        self.dll.end_chart.argtypes = []
        self.frequency = ctypes.c_int64()
        if not ctypes.windll.kernel32.QueryPerformanceFrequency(ctypes.byref(self.frequency)):
            raise OSError("No performance counter")

    def now(self):
        ticks = ctypes.c_int64()
        if not ctypes.windll.kernel32.QueryPerformanceCounter(ctypes.byref(ticks)):
            raise OSError("No performance counter")
        return ticks.value * 10_000_000 // self.frequency.value

    def read(self, rect):
        timestamp = ctypes.c_int64()
        digest = ctypes.c_uint64()
        result = self.dll.read_chart(*rect, ctypes.byref(timestamp), ctypes.byref(digest))
        check(result)
        if result == 0:
            return timestamp.value, digest.value
        return None

    def start(self, child, width, height):
        check(self.dll.begin_chart(child.pid, width, height))
        self.active = True
        # Capture activation can animate the initial client. Require stable
        # pixels before releasing the first observation, outside all timings.
        deadline = time.monotonic() + 5
        stable_since = None
        previous = None
        while time.monotonic() < deadline:
            item = self.read((0, 0, width, height))
            if item and item[1] != previous:
                previous = item[1]
                stable_since = time.monotonic()
            elif stable_since is not None and time.monotonic() - stable_since >= 0.3:
                return
            time.sleep(0.002)
        raise TimeoutError("No stable initial window frame")

    def collect(self, start, rect):
        deadline = time.monotonic() + 0.12
        frames = []
        while time.monotonic() < deadline and len(frames) < 128:
            item = self.read(rect)
            if item is None:
                time.sleep(0.002)
            elif item[0] > start:
                frames.append(item)
        # WGC can deliver the last image just before its scheduled tick.
        # Keep the sample gated until QPC reaches it. Bound the lead to
        # one 60 Hz interval and never move or discard the timestamp.
        closed = self.now()
        latest = max((timestamp for timestamp, _ in frames), default=closed)
        if latest > closed:
            lead = (latest - closed) / 10_000_000
            if lead > 1 / 60:
                raise ValueError("Frame clock exceeds one refresh interval")
            time.sleep(lead)
            if latest > self.now():
                raise ValueError("Frame time is ahead of the observer")
        return frames


def observe(frames, start, previous, expected):
    last = start
    for timestamp, _ in frames:
        if timestamp <= last:
            raise ValueError("Non-monotonic frame time")
        last = timestamp
    if not frames or frames[-1][1] == previous:
        raise ValueError("No new chart frame")
    settled = frames[-1][1]
    if expected is not None and settled != expected:
        raise ValueError("Frame differs from the same measured observation")
    first = len(frames) - 1
    while first > 0 and frames[first - 1][1] == settled:
        first -= 1
    latency = (frames[first][0] - start) / 10_000
    if not 0 < latency < 3000:
        raise ValueError("Invalid presentation timestamp")
    return settled, latency


def read_lines(pipe, events):
    for line in iter(lambda: pipe.readline(8192), b""):
        if len(line) == 8192:
            events.put_nowait("OVERFLOW")
            return
        if line.startswith((b"OBDIUM_", b"{")):
            events.put_nowait(line.decode("utf-8").strip())
    events.put_nowait(None)


def marker(events, name, sequence, width, height):
    try:
        line = events.get(timeout=10)
    except queue.Empty as exc:
        raise TimeoutError(f"Missing {name} {sequence} at {width}x{height}") from exc
    if line is None:
        raise RuntimeError(f"Child exited before {name} {sequence}")
    fields = line.split()
    if fields[:3] != ["OBDIUM_FRAME", name, str(sequence)]:
        raise ValueError(f"Expected {name} {sequence}")
    if name == "READY" and len(fields) == 3:
        return None
    if name != "HOLD" or len(fields) != 7:
        raise ValueError("Invalid frame marker")
    x, y, w, h = map(int, fields[3:])
    if min(x, y) < 0 or min(w, h) < 16 or x + w > width or y + h > height:
        raise ValueError(f"Chart outside client: {x} {y} {w} {h}")
    return x, y, w, h


def series(child, capture, events, width, height):
    warmup = set()
    reference = []
    timings = []
    bounds = []
    previous = None
    for sequence in range(1, 55):
        marker(events, "READY", sequence, width, height)
        if sequence == 1:
            capture.start(child, width, height)
        start = capture.now()
        child.stdin.write(b"+")
        child.stdin.flush()
        rect = marker(events, "HOLD", sequence, width, height)
        # Slint can reflow during warm-up. Bind the rectangle and the
        # digest together on the first measured pass for each update.
        if 10 <= sequence <= 18:
            bounds.append(rect)
        elif sequence > 18 and bounds[(sequence - 1) % 9] != rect:
            raise ValueError("Chart geometry changed across repetitions")
        frames = capture.collect(start, rect)
        expected = reference[(sequence - 1) % 9] if sequence > 18 else None
        try:
            previous, elapsed = observe(frames, start, previous, expected)
        except ValueError as exc:
            raise ValueError(f"Update {sequence} {rect}, {len(frames)} frames: {exc}") from exc
        if sequence <= 9:
            warmup.add(previous)
        else:
            if sequence <= 18:
                reference.append(previous)
            timings.append(elapsed)
        child.stdin.write(b"+")
        child.stdin.flush()
    if len(warmup) != 9 or len(set(reference)) != 9:
        raise ValueError("Missing distinct chart states")
    return timings


def update_cost(report, tauri):
    # These are deliberately different scopes. Neither includes the pipe
    # wait that the observer adds to the enclosing snapshot/frame metrics.
    key = "chartUpdateMs" if tauri else "modelUpdateMs"
    stats = report[key]
    median, p95 = stats["median"], stats["p95"]
    if (type(median) not in (float, int) or type(p95) not in (float, int)
            or not 0 <= median <= p95 < math.inf):
        raise ValueError(f"Invalid {key}")
    return {key: {"median": median, "p95": p95}}


def run(executable, profile, scale, capture, tauri):
    width, height = 960 * scale // 100, 540 * scale // 100
    env = dict(os.environ, WEBVIEW2_USER_DATA_FOLDER=str(profile / "webview"),
               SLINT_SCALE_FACTOR=str(scale / 100))
    args = [executable, str(scale) if tauri else "--chart-benchmark"]
    with subprocess.Popen(args, cwd=profile, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          env=env) as child:
        events = queue.Queue(maxsize=128)
        threading.Thread(target=read_lines, args=(child.stdout, events), daemon=True).start()
        try:
            timings = series(child, capture, events, width, height)
            line = events.get(timeout=15)
            if not line or child.wait(timeout=10) or events.get(timeout=3) is not None:
                raise RuntimeError("Missing or repeated native report")
        except (TimeoutError, queue.Empty, subprocess.TimeoutExpired) as exc:
            detail = str(exc) or "Incomplete final report"
            raise TimeoutError(f"{executable.name} at {scale}%: {detail}") from exc
        finally:
            if child.poll() is None:
                child.kill()
                child.wait(timeout=5)
            if capture.active:
                capture.active = False
                check(capture.dll.end_chart())
    if tauri and not line.startswith(native_chart.PREFIX):
        raise ValueError("Missing WebView report prefix")
    report = json.loads(line.removeprefix(native_chart.PREFIX))
    if tauri:
        native_chart.validate(report, scale)
    elif (report["traceRowsPerCycle"] != 9 or report["measuredCycles"] != 5
          or report["warmupCycles"] != 1 or report["windowPixels"] != [width, height]
          or report["scaleFactor"] != scale / 100
          or report["measuredUpdates"] != 45 or report["verifiedTraceUpdates"] != 45
          or report["distinctTraceMasks"] != 9 or report["distinctRenderedPixelDigests"] != 9
          or report["capacityVerification"]["visibleSnapshotVerified"] is not True):
        raise ValueError("Incomplete Slint evidence")
    return {"app": "tauri" if tauri else "slint", "scale": scale,
            "median": statistics.median(timings), "p95": sorted(timings)[42],
            **update_cost(report, tauri),
            "samples": timings, "capacity": report["capacityVerification"]}


def benchmark(paths, work):
    # The observer lives in this child only. Exit releases the loaded DLL
    # before the build directory is removed by the parent.
    check(ctypes.windll.combase.RoInitialize(1))
    try:
        return collect_pairs(paths, work)
    finally:
        ctypes.windll.combase.RoUninitialize()


def collect_pairs(paths, work):
    import tempfile

    slint, tauri, dll = paths
    if not ctypes.windll.user32.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4)):
        raise OSError("Per-monitor DPI awareness unavailable")
    capture = Capture(dll)
    hashes = {}
    for binary in paths:
        with binary.open("rb") as stream:
            hashes[binary.name] = hashlib.file_digest(stream, "sha256").hexdigest()
    results = []
    for scale in (100, 150):
        for index in range(4):
            pair = []
            for app in ((False, True) if index in (0, 3) else (True, False)):
                profile = Path(tempfile.mkdtemp(dir=work))
                pair.append(run(tauri if app else slint, profile, scale, capture, app))
            for key in ("inputRows", "retainedRows", "oldestRetainedValue", "latestRetainedValue"):
                if pair[0]["capacity"][key] != pair[1]["capacity"][key]:
                    raise ValueError(f"Different capacity evidence for {key}")
            results.extend(pair)
    return {"sha256": hashes, "runs": results}


def main():
    import multiprocessing
    import platform
    import tempfile
    import frame_stage

    if os.name != "nt":
        raise SystemExit("Requires an interactive Windows desktop")
    root = native_chart.ROOT
    revision = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=root, text=True).strip()
    if subprocess.check_output(["git", "status", "--porcelain", "--untracked-files=normal"], cwd=root):
        raise SystemExit("Use a clean combined checkout")
    with tempfile.TemporaryDirectory(prefix="obdium-frames-") as directory:
        work = Path(directory)
        paths = frame_stage.build(work)
        with multiprocessing.get_context("spawn").Pool(1) as pool:
            report = pool.apply_async(benchmark, (paths, work)).get(timeout=600)
        print(json.dumps({"revision": revision, "windows": platform.version(), **report}))


if __name__ == "__main__":
    main()
