#!/usr/bin/env python3
"""Measure one reviewed Linux release in a disposable, offline Docker container."""

import argparse
import hashlib
import json
import lzma
import os
from pathlib import Path
import re
import stat
import subprocess
import sys
import tempfile
import time

from process_metrics import process_stat, session_snapshot, usage

RELEASE = Path("/bench/target/release")
EXECUTABLES = {"slint": "obdium-slint-preview", "tauri": "obdium"}
RESOURCES = {
    "code-descriptions.sqlite": "5ca15b3b087ccfc8c6eca2cb87c129c3ec263d7eec907bf1673f6902e382253e",
    "model-pids.sqlite": "ed1e3223a848c4ba157216af1c07d2c3252a9d34455e47f024c4e065550a1912",
    "requests.json": "f0bc40932b3c4fab71c298ac41f74c971f42c0b48deddb0074e164c72dc2be1a",
    "vpic.sqlite.xz": "50e2cbbd52d43901846c90f168c5a1bbac2446dab2574e52d81730d2553792e1",
}
DB_BYTES = 1_453_146_112
DB_DIGEST = "8e9914897c888543426033276fd560038e71fa64db4623509dad5725907b4bae"
POLL = 0.025
STARTUP_SECONDS = 15
IDLE_SECONDS = 5
MAX_DRIFT = 0.25


def require_container() -> None:
    if sys.platform != "linux" or not Path("/.dockerenv").is_file() or os.getuid() == 0:
        raise RuntimeError("requires an unprivileged Linux Docker container")
    mounts = [line.split()[1:3] for line in Path("/proc/mounts").read_text().splitlines()]
    if (
        os.getenv("OBDIUM_PRIVATE_ATSPI_BUS") != "1"
        or ["/tmp", "tmpfs"] not in mounts
        or not all(os.statvfs(p).f_flag & os.ST_RDONLY for p in ("/", RELEASE))
        or {p.name for p in Path("/sys/class/net").iterdir()} != {"lo"}
        or Path(f"/proc/{os.getppid()}/comm").read_text().strip() != "dbus-run-sessio"
        or not os.getenv("DBUS_SESSION_BUS_ADDRESS", "").startswith("unix:path=/tmp/dbus-")
        or not os.getenv("XAUTHORITY", "").startswith("/tmp/xvfb-run.")
        or not re.fullmatch(r":[0-9]+", os.getenv("DISPLAY", ""))
        or any(os.getenv(k) for k in ("AT_SPI_BUS_ADDRESS", "DBUS_SYSTEM_BUS_ADDRESS"))
        or any(Path("/dev").glob("tty[A-Za-z]*"))
    ):
        raise RuntimeError("requires offline, read-only mounts and private Xvfb/D-Bus")


def require_legacy_layout(release: Path) -> None:
    # tauri-utils recognises a Cargo output directory by this marker. Without
    # it, an existing database can hide a missing bundled resource directory.
    marker = release / ".cargo-lock"
    if not marker.is_file() or marker.is_symlink():
        raise RuntimeError("mount the Cargo release directory including .cargo-lock")


def checked_file(path: Path, expected: str, exact_size: int | None = None) -> None:
    info = path.lstat()
    if (
        not stat.S_ISREG(info.st_mode)
        or info.st_size > (exact_size or 512 * 1024 * 1024)
        or (exact_size is not None and info.st_size != exact_size)
    ):
        raise ValueError("unexpected file type or size")
    with path.open("rb") as stream:
        if hashlib.file_digest(stream, "sha256").hexdigest() != expected:
            raise ValueError("release or catalogue digest mismatch")


def private_profile(prepared: bool) -> tuple[dict[str, str], Path]:
    # The container owns this tmpfs until --rm, even on failure.
    home = Path(tempfile.mkdtemp(dir="/tmp"))
    env = {key: os.environ[key] for key in ("DISPLAY", "DBUS_SESSION_BUS_ADDRESS", "XAUTHORITY")}
    env.update(HOME=str(home), PATH="/usr/bin:/bin", LC_ALL="C.UTF-8")
    for suffix in ("CONFIG_HOME", "CACHE_HOME", "DATA_HOME", "RUNTIME_DIR"):
        folder = home / suffix.lower()
        folder.mkdir(mode=0o700)
        env[f"XDG_{suffix}"] = str(folder)
    db = Path(env["XDG_DATA_HOME"]) / "com.obdium.app/vpic.sqlite"
    if prepared:
        db.parent.mkdir(mode=0o700)
        archive = RELEASE / "data/vpic.sqlite.xz"
        remaining = DB_BYTES
        with lzma.open(archive, "rb") as source, db.open("xb") as target:
            while chunk := source.read(1024 * 1024):
                remaining -= len(chunk)
                if remaining < 0:
                    raise ValueError("catalogue exceeds fixed size")
                target.write(chunk)
        checked_file(db, DB_DIGEST, DB_BYTES)
    return env, db


def check_state(db: Path, legacy: bool, original: os.stat_result | None) -> None:
    # Tauri starts preparation automatically. Slint must not start it on its own.
    lock = db.with_suffix(".sqlite.lock")
    if lock.is_file() != legacy or db.with_suffix(".sqlite.installing").exists():
        raise RuntimeError("unexpected catalogue preparation state")
    expected = legacy or original is not None
    if db.exists() != expected or (expected and db.lstat().st_size != DB_BYTES):
        raise RuntimeError("unexpected catalogue presence or size")
    if original is not None and not os.path.samestat(original, db.lstat()):
        raise RuntimeError("prepared catalogue was replaced")
    if legacy and sys.platform == "linux":
        import fcntl
        # A pre-existing file alone cannot prove that verification has finished.
        with lock.open("rb") as stream:
            fcntl.flock(stream, fcntl.LOCK_SH | fcntl.LOCK_NB)


def require_control_owner(control, leader: int) -> None:
    # A WebKit control may be owned by the web process instead of the GTK host.
    pids = (control.get_process_id(), control.get_application().get_process_id())
    if any(pid <= 0 or os.getsid(pid) != leader for pid in pids):
        raise RuntimeError("unrelated accessibility control")


def check_alive(child, deadline: float) -> None:
    if child.poll() is not None:
        raise RuntimeError("application exited during measurement")
    if time.monotonic() >= deadline:
        raise TimeoutError("application did not reach the required state")


def visible_window(child, deadline: float) -> float:
    while True:
        check_alive(child, deadline)
        match = subprocess.run(
            ["xdotool", "search", "--all", "--onlyvisible", "--pid", str(child.pid),
             "--name", "^OBDium"],
            capture_output=True, timeout=2,
        )
        if match.returncode == 0 and match.stdout.strip().isdigit():
            return time.monotonic()
        if match.returncode != 1 or match.stderr:
            raise RuntimeError("ambiguous or unavailable native window")
        time.sleep(POLL)


def settings(child, legacy: bool, desktop, smoke, deadline: float) -> tuple[float, float, int]:
    atspi = smoke.Atspi
    visible = visible_window(child, deadline)
    smoke.enable_atspi_for_smoke()
    button = "Settings", atspi.Role.PUSH_BUTTON if legacy else atspi.Role.TOGGLE_BUTTON
    if legacy:
        result = "EXPORT PREFERENCES FOR SLINT", atspi.Role.PUSH_BUTTON
    else:
        result = "Language", atspi.Role.COMBO_BOX
    activated = False
    reader = None
    while True:
        check_alive(child, deadline)
        for _ in range(10):
            if not smoke.GLib.MainContext.default().iteration(False):
                break
        count = desktop.get_child_count()
        if count > 1:
            raise RuntimeError("expected exactly one application on the private bus")
        app = desktop.get_child_at_index(0) if count == 1 else None
        if app is not None:
            if app.get_process_id() != child.pid:
                raise RuntimeError("accessibility application identity mismatch")
            if reader is None:
                reader = smoke.TransitionSnapshots(
                    app, desktop, child, recoveries=smoke.TRANSITION_RECOVERIES,
                )
            named = reader.read(deadline)
            if not activated and any(
                label == result[0] and node.get_role() == result[1] for label, node in named
            ):
                raise RuntimeError("settings page was already open")
            name, role = result if activated else button
            matches = [
                node for label, node in named if label == name and node.get_role() == role
            ]
            if len(matches) > 1:
                raise RuntimeError("ambiguous settings control")
            if matches:
                control = matches[0]
                require_control_owner(control, child.pid)
                states = control.get_state_set()
                if all(states.contains(s) for s in (
                    atspi.StateType.SHOWING, atspi.StateType.VISIBLE, atspi.StateType.ENABLED,
                )):
                    check_alive(child, deadline)
                    if activated:
                        return visible, time.monotonic(), smoke.TRANSITION_RECOVERIES - reader.remaining
                    if control.get_n_actions() != 1 or not control.do_action(0):
                        raise RuntimeError("settings action failed")
                    activated = True
        time.sleep(POLL)


def sample_at(child, started: int, target: float):
    if (remaining := target - time.monotonic()) > 0:
        time.sleep(remaining)
    check_alive(child, target + MAX_DRIFT)
    snap = session_snapshot(child.pid, started)
    if abs(snap.at - target) > MAX_DRIFT:
        raise TimeoutError("resource snapshot outside sampling window")
    return snap


def measure(app: str, profile: str, digest: str) -> dict:
    require_container()
    sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tests"))
    try:
        import slint_atspi_smoke as smoke
    finally:
        sys.path.pop(0)

    binary = RELEASE / EXECUTABLES[app]
    checked_file(binary, digest)
    for filename, sha in RESOURCES.items():
        checked_file(RELEASE / "data" / filename, sha)
    legacy = app == "tauri"
    if legacy:
        require_legacy_layout(RELEASE)
    env, db = private_profile(profile == "prepared")
    original = db.lstat() if db.exists() else None
    smoke.Atspi.init()
    desktop = smoke.Atspi.get_desktop(0)
    if desktop.get_child_count():
        raise RuntimeError("expected an empty accessibility bus")
    start = time.monotonic()
    child = subprocess.Popen(
        [str(binary)], cwd=env["HOME"], env=env, start_new_session=True,
        stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
    )
    try:
        leader = process_stat(Path(f"/proc/{child.pid}/stat").read_bytes())
        if leader.pid != child.pid or leader.session != child.pid:
            raise RuntimeError("missing private application session")
        target = start + STARTUP_SECONDS
        visible, ready, recoveries = settings(child, legacy, desktop, smoke, target)
        first = sample_at(child, leader.started, target)
        check_state(db, legacy, original)
        last = sample_at(child, leader.started, target + IDLE_SECONDS)
        check_state(db, legacy, original)
        result = usage(start, first, last, legacy)
    finally:
        if child.poll() is None:
            child.terminate()
        try:
            child.wait(timeout=4)
        except subprocess.TimeoutExpired:
            child.kill()
            child.wait(timeout=2)
            raise
    check_state(db, legacy, original)
    if db.exists():
        checked_file(db, DB_DIGEST, DB_BYTES)
    return {
        "app": app, "profile": profile, "sha256": digest,
        "visible_ms": round(1000 * (visible - start), 2),
        "settings_ms": round(1000 * (ready - start), 2),
        "atspi_recoveries": recoveries,
        "verified_catalogue": db.exists(), **result,
    }


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("app", choices=EXECUTABLES)
    parser.add_argument("profile", choices=["empty", "prepared"])
    parser.add_argument("sha256", help="expected SHA-256 of the reviewed executable")
    args = parser.parse_args()
    print(json.dumps(measure(args.app, args.profile, args.sha256), sort_keys=True))


if __name__ == "__main__":
    main()
