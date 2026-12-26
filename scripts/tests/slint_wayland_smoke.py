"""Run the native synthetic smoke on a private, software-only Weston display.

Ubuntu 24.04's weston package supplies the headless backend, Pixman renderer,
kiosk shell and readiness module. No systemd service or Xwayland is started.
The server trace proves buffer submission, not physical display or usability.
"""
from pathlib import Path
import re
import socket
import subprocess
import sys
import tempfile

DISPLAY_NAME = "wayland-obdium"
LOG_LIMIT = 4 * 1024 * 1024
RELEASE = (Path(__file__).resolve().parents[2] /
           "experiments/slint-preview/target/release/obdium-slint-preview")
RESULT = (b"Native window smoke passed: disconnected probe/live/DTC/VIN guards, "
          b"startup, repeat, cancellation, restart, staleness and shutdown")
SURFACE = re.compile(
    rb"xdg_wm_base@[0-9]+\.get_xdg_surface\(new id (xdg_surface@[0-9]+), (wl_surface@[0-9]+)\)"
)
TOPLEVEL = re.compile(rb"get_toplevel\(new id (xdg_toplevel@[0-9]+)\)")
BUFFER = re.compile(rb"attach\((wl_buffer@[0-9]+), -?[0-9]+, -?[0-9]+\)")


def isolated_environment(root: Path) -> dict[str, str]:
    return {
        "HOME": str(root), "PATH": "/usr/bin:/bin", "LC_ALL": "C.UTF-8",
        "XDG_RUNTIME_DIR": str(root), "WAYLAND_DISPLAY": DISPLAY_NAME,
        "XDG_CONFIG_HOME": str(root / "config"), "XDG_DATA_HOME": str(root / "data"),
        "XDG_CACHE_HOME": str(root / "cache"), "XDG_STATE_HOME": str(root / "state"),
    }


def verify_window(trace: bytes, client: bytes) -> None:
    if max(len(trace), len(client)) >= LOG_LIMIT:
        raise ValueError("Incomplete Wayland evidence at the output limit")
    if client.splitlines().count(RESULT) != 1:
        raise ValueError("Missing or ambiguous native smoke result")

    # A compositor connection or a cursor buffer alone proves no window.
    # Follow the xdg_toplevel, its own wl_surface and one committed buffer
    # until Weston releases that buffer. Never print raw protocol traffic.
    surface = xdg = top = pending = None
    configured = titled = False
    submitted: set[bytes] = set()
    for line in trace.splitlines():
        message = line.partition(b"] ")[2].strip()
        if match := SURFACE.fullmatch(message):
            xdg, surface = match.groups()
            top = pending = None
            configured = titled = False
            submitted.clear()
            continue
        sender, _, action = message.partition(b".")
        if sender in (surface, xdg, top) and action == b"destroy()":
            surface = xdg = top = pending = None
            submitted.clear()
        elif sender == xdg and (match := TOPLEVEL.fullmatch(action)):
            top = match.group(1)
        elif sender == top and action == b'set_title("OBDium | Slint preview")':
            titled = True
        elif sender == xdg and top and re.fullmatch(rb"ack_configure\([0-9]+\)", action):
            configured = True
        elif sender == surface and action.startswith(b"attach("):
            match = BUFFER.fullmatch(action)
            pending = match.group(1) if match else None
        elif sender == surface and action == b"commit()":
            if titled and configured and pending:
                submitted.add(pending)
            pending = None
        elif sender.startswith(b"-> ") and action == b"release()" and sender[3:] in submitted:
            return
        elif action == b"destroy()":
            submitted.discard(sender)
    raise ValueError("No complete Wayland buffer submission for the configured OBDium window")


def stop_weston(process: subprocess.Popen) -> None:
    if process.poll() is not None:
        raise RuntimeError("The private compositor stopped prematurely")
    process.terminate()
    try:
        status = process.wait(timeout=5)
    except subprocess.TimeoutExpired:
        process.kill()
        process.wait(timeout=5)
        raise
    if status != 0:
        raise RuntimeError(f"Weston exited with status {status}")


def run(root: Path) -> None:
    env = isolated_environment(root)
    notify = root / "ready"
    command = [
        "/usr/bin/weston", "--backend=headless", "--renderer=pixman",
        "--shell=kiosk-shell.so", "--modules=systemd-notify.so", "--no-config",
        "--idle-time=0", "--width=1440", "--height=880", f"--socket={DISPLAY_NAME}",
    ]
    with (socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM) as notifications,
          tempfile.TemporaryFile(dir=root) as trace,
          tempfile.TemporaryFile(dir=root) as client):
        notifications.bind(str(notify))
        notifications.settimeout(8)
        server = subprocess.Popen(
            command, cwd=root, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
            stderr=trace, env={**env, "NOTIFY_SOCKET": str(notify), "WAYLAND_DEBUG": "server"},
        )
        try:
            # The packaged Weston module signals the private socket directly.
            # No system service, arbitrary startup delay or client retry.
            if (notifications.recv(256) != b"READY=1" or server.poll() is not None
                    or not (root / DISPLAY_NAME).is_socket()):
                raise RuntimeError("The private Wayland display was not ready")
            subprocess.run(
                [RELEASE, "--smoke-test"], cwd=root, env=env, stdin=subprocess.DEVNULL,
                stdout=client, stderr=subprocess.STDOUT, timeout=30, check=True,
            )
        finally:
            stop_weston(server)
        trace.seek(0)
        client.seek(0)
        verify_window(trace.read(LOG_LIMIT), client.read(LOG_LIMIT))


def main() -> None:
    if sys.platform != "linux" or not RELEASE.is_file() or RELEASE.resolve() != RELEASE:
        raise SystemExit("Requires the local Linux Slint release executable")
    import resource
    soft, hard = resource.getrlimit(resource.RLIMIT_FSIZE)
    bound = LOG_LIMIT if soft == resource.RLIM_INFINITY else min(soft, LOG_LIMIT)
    resource.setrlimit(resource.RLIMIT_FSIZE, (bound, hard))
    with tempfile.TemporaryDirectory(prefix="slint-wl-", dir="/tmp") as name:
        run(Path(name))
    print("Wayland smoke passed: private Weston, configured window, released buffer and demo")


if __name__ == "__main__":
    main()
