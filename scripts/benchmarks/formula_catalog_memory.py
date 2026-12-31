"""Compare two inventory revisions using only synthetic offline SQLite fixtures.

Usage: python -B scripts/benchmarks/formula_catalog_memory.py BASELINE.py CANDIDATE.py
Windows/Linux; fresh interpreters, not a cold OS cache. Measure RSS and time
without tracemalloc, and Python peak allocation in a separate process.
"""

import hashlib
import importlib.util
import json
from pathlib import Path
import sqlite3
import statistics
import subprocess
import sys
import tempfile
import time
import tracemalloc
from contextlib import closing


def peak_rss_bytes():
    if sys.platform == "win32":
        import ctypes
        from ctypes import wintypes

        class Counters(ctypes.Structure):
            _fields_ = [("cb", wintypes.DWORD), ("PageFaultCount", wintypes.DWORD)] + [
                (name, ctypes.c_size_t) for name in (
                    "PeakWorkingSetSize", "WorkingSetSize", "QuotaPeakPagedPoolUsage",
                    "QuotaPagedPoolUsage", "QuotaPeakNonPagedPoolUsage", "QuotaNonPagedPoolUsage",
                    "PagefileUsage", "PeakPagefileUsage",
                )
            ]

        kernel = ctypes.WinDLL("kernel32", use_last_error=True)
        current = kernel.GetCurrentProcess
        current.restype = wintypes.HANDLE
        api = ctypes.WinDLL("psapi", use_last_error=True).GetProcessMemoryInfo
        api.argtypes = [wintypes.HANDLE, ctypes.POINTER(Counters), wintypes.DWORD]
        api.restype = wintypes.BOOL
        mem = Counters()
        mem.cb = ctypes.sizeof(mem)
        if not api(current(), ctypes.byref(mem), ctypes.sizeof(mem)):
            raise ctypes.WinError(ctypes.get_last_error())
        return mem.PeakWorkingSetSize
    if sys.platform == "linux":
        import resource
        return resource.getrusage(resource.RUSAGE_SELF).ru_maxrss * 1024
    raise SystemExit("Expected Windows or Linux")


def measure(source, fixture, mode):
    spec = importlib.util.spec_from_file_location("inventory_revision", source)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    if mode == "trace":
        tracemalloc.start()
    start = time.perf_counter()
    result = module.inventory(Path(fixture))
    encoded = (json.dumps(result, indent=2, sort_keys=True) + "\n").encode("utf-8")
    elapsed = (time.perf_counter() - start) * 1000
    if mode == "trace":
        peak = tracemalloc.get_traced_memory()[1]
        tracemalloc.stop()
    else:
        peak = peak_rss_bytes()
    return {"ms": elapsed, "peak_bytes": peak, "sha256": hashlib.sha256(encoded).hexdigest()}


def compare(baseline, candidate):
    sources = [str(Path(p).resolve()) for p in (baseline, candidate)]
    with tempfile.TemporaryDirectory(prefix="obdium-formula-memory-") as temporary:
        for name, count, width, unique in (("small", 127, 2, False),
                                           ("many_short", 10_000, 4, False),
                                           ("many_long", 10_000, 240, False),
                                           ("many_unique", 10_000, 240, True)):
            fixture = Path(temporary) / (name + ".sqlite")
            with closing(sqlite3.connect(fixture)) as db, db:
                db.execute("CREATE TABLE vehicle_pids(pid TEXT, equation TEXT, unit TEXT)")
                db.executemany("INSERT INTO vehicle_pids VALUES (?, ?, ?)", (
                    (f"synthetic-{i if unique else i % 127}",
                     "A" * width + str(i if unique else i % 4),
                     "unit" + str(i if unique else i % 7) + "u" * width) for i in range(count)
                ))
            samples = [{"rss": [], "trace": []} for _ in sources]
            for round_number in range(3):
                for mode in ("trace", "rss"):
                    order = (0, 1) if round_number % 2 == 0 else (1, 0)
                    for i in order:
                        command = [sys.executable, "-I", "-B", str(Path(__file__).resolve()),
                                   "--measure", sources[i], str(fixture), mode]
                        samples[i][mode].append(json.loads(subprocess.check_output(command, timeout=30)))
            digests = {sample["sha256"] for item in samples for mode in item.values() for sample in mode}
            if len(digests) != 1:
                raise ValueError("Inventory output changed")
            results = [{
                "peak_python_bytes": statistics.median(r["peak_bytes"] for r in item["trace"]),
                "peak_rss_bytes": statistics.median(r["peak_bytes"] for r in item["rss"]),
                "ms": round(statistics.median(r["ms"] for r in item["rss"]), 3),
            } for item in samples]
            print(json.dumps({"case": name, "rows": count, "database_bytes": fixture.stat().st_size,
                              "before": results[0], "after": results[1], "sha256": digests.pop()}), flush=True)


if __name__ == "__main__":
    if len(sys.argv) == 5 and sys.argv[1] == "--measure" and sys.argv[4] in ("rss", "trace"):
        print(json.dumps(measure(*sys.argv[2:])))
    elif len(sys.argv) == 3:
        compare(*sys.argv[1:])
    else:
        raise SystemExit(__doc__)
