"""Compare archive-reader RAM and latency using only synthetic offline archives.

Usage: python -B scripts/benchmarks/obdb_archive_memory.py BASELINE.py CANDIDATE.py
Requires Windows or Linux. Reports process peak RSS and Python allocations;
'cold' means a fresh interpreter, not an empty OS filesystem cache.
"""

import hashlib
import importlib.util
import io
import json
from pathlib import Path
import random
import statistics
import subprocess
import sys
import tarfile
import tempfile
import time
import tracemalloc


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


def measure(source, fixture, rounds):
    spec = importlib.util.spec_from_file_location("reader", source)
    reader = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(reader)
    tracemalloc.start()
    results = []
    for _ in range(rounds):
        tracemalloc.reset_peak()
        start = time.perf_counter()
        with open(fixture, "rb") as stream:
            result = reader.read_inputs(stream)
        encoded = json.dumps(result).encode("utf-8")
        elapsed = time.perf_counter() - start
        results.append({"ms": elapsed * 1000, "python_bytes": tracemalloc.get_traced_memory()[1],
                        "rss_bytes": peak_rss_bytes(), "sha": hashlib.sha256(encoded).hexdigest()})
    return results


class SyntheticBody:
    def __init__(self, noisy):
        self.rng = random.Random(29) if noisy else None

    def read(self, size):
        return self.rng.randbytes(size) if self.rng is not None else b"x" * size


def make_fixture(path, size, noisy):
    with tarfile.open(path, "w:gz", compresslevel=6) as archive:
        for name, body in (("LICENSE", b"Attribution-ShareAlike 4.0 International"),
                           ("signalsets/v3/default.json", b"{}\n")):
            info = tarfile.TarInfo("repo/" + name)
            info.size = len(body)
            archive.addfile(info, io.BytesIO(body))
        info = tarfile.TarInfo("repo/ignored.bin")
        info.size = size
        archive.addfile(info, SyntheticBody(noisy))


def summarize(source, fixture):
    command = [sys.executable, "-I", "-B", str(Path(__file__).resolve()), "--measure",
               str(Path(source).resolve()), str(fixture)]
    cold = [json.loads(subprocess.check_output(command + ["1"], timeout=30))[0]
            for _ in range(3)]
    warm = json.loads(subprocess.check_output(command + ["4"], timeout=30))
    digests = {result["sha"] for result in cold + warm}
    if len(digests) != 1:
        raise ValueError("non-deterministic output")
    return {"cold_ms": round(statistics.median(r["ms"] for r in cold), 2),
            "warm_ms": round(statistics.median(r["ms"] for r in warm[1:]), 2),
            "peak_python_bytes": max(r["python_bytes"] for r in cold + warm),
            "peak_rss_bytes": max(r["rss_bytes"] for r in cold + warm), "sha": digests.pop()}


def compare(baseline, candidate):
    with tempfile.TemporaryDirectory(prefix="obdium-archive-memory-") as temporary:
        for label, size, noisy in (("small", 128 * 1024, False),
                                   ("random16", 16 * 1024 * 1024, True),
                                   ("large48", 48 * 1024 * 1024, False)):
            fixture = Path(temporary) / (label + ".tar.gz")
            make_fixture(fixture, size, noisy)
            before = summarize(baseline, fixture)
            after = summarize(candidate, fixture)
            if before["sha"] != after["sha"]:
                raise ValueError("reader output changed")
            print(json.dumps({"case": label, "compressed_bytes": fixture.stat().st_size,
                              "before": before, "after": after}), flush=True)


if __name__ == "__main__":
    if len(sys.argv) == 5 and sys.argv[1] == "--measure":
        print(json.dumps(measure(sys.argv[2], sys.argv[3], int(sys.argv[4]))))
    elif len(sys.argv) == 3:
        compare(*sys.argv[1:])
    else:
        raise SystemExit(__doc__)
