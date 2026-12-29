"""Read the Linux session of a benchmark child without collecting its arguments."""

from dataclasses import dataclass
import os
from pathlib import Path
import time


@dataclass(frozen=True)
class Process:
    pid: int
    name: bytes
    session: int
    started: int
    ticks: int
    pages: int
    state: bytes


def process_stat(raw: bytes) -> Process:
    # Linux comm may itself contain spaces, newlines and parentheses.
    pid, sep, body = raw.partition(b" (")
    name, closing, rest = body.rpartition(b") ")
    fields = rest.split()
    if not sep or not closing or len(fields) < 22 or len(fields[0]) != 1:
        raise ValueError("invalid proc stat")
    user, system = int(fields[11]), int(fields[12])
    started, pages = int(fields[19]), int(fields[21])
    if not pid.isdigit() or int(pid) < 1 or min(user, system, started, pages) < 0:
        raise ValueError("invalid process counters")
    return Process(int(pid), name, int(fields[3]), started, user + system, pages, fields[0])


@dataclass(frozen=True)
class Snapshot:
    at: float
    members: dict[tuple[int, int], int]
    pages: int
    helpers: frozenset[bytes] = frozenset()


# Linux task names are truncated to 15 bytes in /proc/PID/stat.
WEBKIT = frozenset({b"WebKitNetworkPr", b"WebKitWebProces"})


def session_snapshot(leader: int, started: int, proc: Path = Path("/proc")) -> Snapshot:
    members = {}
    helpers = set()
    pages = 0
    count = 0
    for directory in proc.iterdir():
        if not directory.name.isdigit():
            continue
        count += 1
        if count > 256:
            raise RuntimeError("expected an isolated PID namespace")
        try:
            with (directory / "stat").open("rb") as stream:
                raw = stream.read(4097)
        except (FileNotFoundError, ProcessLookupError):
            continue  # Concurrent exit, including observer tools.
        if len(raw) > 4096:
            raise ValueError("oversized proc stat")
        process = process_stat(raw)
        if str(process.pid) != directory.name:
            raise ValueError("inconsistent process identity")
        if process.session != leader or process.state in (b"Z", b"X"):
            continue
        members[process.pid, process.started] = process.ticks
        pages += process.pages
        if process.pid != leader and process.name in WEBKIT:
            helpers.add(process.name)
    if (leader, started) not in members:
        raise RuntimeError("original application session is no longer live")
    return Snapshot(time.monotonic(), members, pages, frozenset(helpers))


def usage(start: float, first: Snapshot, last: Snapshot, legacy: bool) -> dict:
    if first.members.keys() != last.members.keys() or not first.members:
        raise RuntimeError("process set changed within idle interval")
    if legacy and (first.helpers != WEBKIT or last.helpers != WEBKIT):
        raise RuntimeError("missing WebKit helpers")
    if not legacy and (first.helpers or last.helpers):
        raise RuntimeError("unexpected WebKit helpers in native session")
    if not start < first.at < last.at:
        raise RuntimeError("invalid sampling interval")
    if any(last.members[key] < ticks for key, ticks in first.members.items()):
        raise RuntimeError("process counters moved backwards")
    # The observed live application cannot provide a useful zero aggregate RSS.
    # Individual processes may have zero pages, and zero idle CPU is legitimate.
    if last.pages <= 0:
        raise RuntimeError("missing resident memory counters")
    hz = os.sysconf("SC_CLK_TCK")
    page_size = os.sysconf("SC_PAGE_SIZE")
    cpu = sum(first.members.values())
    delta = sum(last.members.values()) - cpu
    duration = last.at - first.at
    return {
        "processes": len(first.members),
        "startup_interval_s": round(first.at - start, 4),
        "startup_cpu_s": round(cpu / hz, 4),
        "idle_interval_s": round(duration, 4),
        "idle_one_core_pct": round(100 * delta / (hz * duration), 3),
        "idle_rss_bytes": last.pages * page_size,
    }
