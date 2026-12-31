#!/usr/bin/env python3
"""Exercise all import dialogs on a private X11 desktop with the GTK portal.

Use the isolated command in scripts/benchmarks/README.md. Add x11-utils,
xdg-desktop-portal and xdg-desktop-portal-gtk to the image. Pass
XDG_CURRENT_DESKTOP=GNOME GDK_BACKEND=x11 to env before xvfb-run, replace
the probe with /probe/tests/slint_import_dialogs.py and supply only the
Slint SHA-256 argument. Require a zero exit status and every dialog verification.
"""

from __future__ import annotations

import argparse
import json
from pathlib import Path
import re
import subprocess
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "benchmarks"))
try:
    from slint_startup_linux import RELEASE, checked_file, private_profile, require_container
finally:
    sys.path.pop(0)

GUIDANCE = " If the dialog did not open, check your system’s file chooser."
NO_FILE = "No file selected." + GUIDANCE
NO_FOLDER = "No folder selected." + GUIDANCE
RECORDING = "Import request recording…", "Open a request recording"


def parent_window(window: str) -> int:
    result = subprocess.run(
        ["xprop", "-id", window, "WM_TRANSIENT_FOR"], check=True,
        capture_output=True, text=True, timeout=2,
    )
    match = re.fullmatch(
        r"WM_TRANSIENT_FOR\(WINDOW\): window id # (0x[0-9a-fA-F]+)", result.stdout.strip(),
    )
    if not match:
        raise RuntimeError("chooser has no unique X11 parent")
    return int(match[1], 16)


class ImportDialogs:
    def __init__(self, smoke, desktop, child):
        self.smoke = smoke
        self.desktop = desktop
        self.child = child
        self.api = smoke.Atspi
        self.window = smoke.wait_for_window(child, time.monotonic() + 15)
        smoke.enable_atspi_for_smoke()
        for _ in self.wait():
            self.app = smoke.find_registered_application(desktop, child.pid)
            if self.app is not None:
                break
        smoke.focus_window(self.window)

    def wait(self):
        deadline = time.monotonic() + 8
        while time.monotonic() < deadline:
            if self.child.poll() is not None:
                raise RuntimeError("Slint exited before the end of the test")
            for _ in range(10):
                if not self.smoke.GLib.MainContext.default().iteration(False):
                    break
            yield deadline
            time.sleep(0.06)
        raise TimeoutError("native dialog transition timed out")

    def navigate(self, page: int) -> None:
        self.reader = self.smoke.navigate_to_page(
            self.app, page, time.monotonic() + 8, desktop=self.desktop, process=self.child,
        )

    def require(self, message: str, *, present: str = "", absent: str = "") -> None:
        for until in self.wait():
            names = {label for label, _ in self.reader.read(until) if label}
            if message in names and (not present or present in names) and absent not in names:
                return
            self.smoke.scroll_view(self.window, until, down=True, steps=1)

    def review_monitor(self, fixture: Path) -> None:
        # The portal shows exactly one file. Restore the original request
        # fixture before exercising the separate per-PID reader.
        request = fixture.read_bytes()
        monitor = json.dumps({
            "schema": "obdium.monitor.v1", "origin": "simulated", "scope": "retained",
            "completed_reads_in_run": 3, "selected_utc": "2026-01-03T12:23:54Z",
            "series": [{
                "pid": "010D", "ecu": "CAN 7E8", "unit": "km/h", "target_period_s": 2,
                "last_read_age_ns": 0, "last_read_latency_ns": 10_000_000, "latest_status": "missing",
                "samples": [
                    {"age_ns": 4_000_000_000, "value": 0, "gap_after": False},
                    {"age_ns": 2_000_000_000, "value": 42, "gap_after": True},
                ],
            }],
        }).encode()
        picker = "Open monitor JSON…", "Open a monitor JSON file"
        invalid = "Invalid monitor file. Choose a JSON export from the live monitor."

        def press(name: str) -> None:
            self.smoke.activate_workspace_button(self.window, self.reader, time.monotonic() + 8, name)

        self.choose(*picker, fixture=fixture)
        self.require(invalid, present="Request recordings")
        if fixture.read_bytes() != request:
            raise RuntimeError("the monitor reader modified the request fixture")
        press("Request recordings")
        self.require("No recording imported", present=picker[0])
        fixture.write_bytes(monitor)
        self.choose(*picker, fixture=fixture)
        self.require("Instant 1 of 3", present="File map")
        press("Next instant")
        self.require("Instant 2 of 3")
        if fixture.read_bytes() != monitor:
            raise RuntimeError("the monitor reader modified its file")
        fixture.write_bytes(request)
        self.choose(*picker, fixture=fixture)
        self.require(invalid + " The previous timeline is still open.", present="Instant 2 of 3")
        press("File map")
        self.require("Go to instant · 2 s", present="Paused · 00:02.000")
        press("Back to plot")
        self.require("Instant 2 of 3")
        press("Close file")
        self.require("Review a monitor recording")
        press("Recordings")
        self.require("No recording imported", present=RECORDING[0])
        if fixture.read_bytes() != request:
            raise RuntimeError("replacement changed the source fixture")
        print("Verified separate readers, direct monitor import, retained position and file map", flush=True)

    def find_chooser(self, title: str):
        for _ in self.wait():
            count = self.desktop.get_child_count()
            if count > 2:
                raise RuntimeError("unexpected application on private bus")
            for index in range(count):
                app = self.desktop.get_child_at_index(index)
                if app is None or app.get_process_id() == self.child.pid:
                    continue
                if app.get_name() != "xdg-desktop-portal-gtk":
                    raise RuntimeError("expected the GTK portal")
                if not app.get_child_count():
                    continue
                dialog = app.get_child_at_index(0)
                if dialog.get_role() != self.api.Role.FILE_CHOOSER or dialog.get_name() != title:
                    raise RuntimeError("unexpected native dialog")
                query = subprocess.run(
                    ["xdotool", "search", "--onlyvisible", "--pid", str(app.get_process_id())],
                    capture_output=True, timeout=2, text=True,
                )
                if query.returncode == 1 and not query.stderr:
                    continue
                window = query.stdout.strip()
                if query.returncode or not window.isdigit():
                    raise RuntimeError("expected one visible chooser")
                if parent_window(window) != int(self.window, 16):
                    raise RuntimeError("wrong parent for native chooser")
                return app, window

    def select_recording(self, chooser, fixture: Path) -> None:
        api = self.api
        for _ in self.wait():
            if any(node.get_state_set().contains(api.StateType.FOCUSED)
                   for _, node in self.smoke.named_nodes(chooser)):
                break
        # Select the single fixture in the portal's private home. Entering a
        # path while GTK replaces the location entry can target a disposed widget.
        self.smoke.send_key("alt+Home")
        for _ in self.wait():
            nodes = self.smoke.named_nodes(chooser)
            matches = [
                node for label, node in nodes
                if label == fixture.name and node.get_role() == api.Role.TABLE_CELL
                and all(node.get_state_set().contains(state)
                        for state in (api.StateType.SHOWING, api.StateType.SELECTED))
            ]
            if len(matches) != 1:
                continue
            actions = [
                node for name, node in nodes
                if name == "Select" and node.get_role() == api.Role.PUSH_BUTTON
                and all(node.get_state_set().contains(state)
                        for state in (api.StateType.SHOWING, api.StateType.ENABLED))
            ]
            if len(actions) == 1:
                if actions[0].get_n_actions() != 1 or not actions[0].do_action(0):
                    raise RuntimeError("selection failed")
                return

    def choose(self, label: str, title: str, fixture: Path | None = None) -> None:
        smoke = self.smoke
        until = time.monotonic() + 10
        smoke.wait_for_visible_name(
            self.reader.application, self.window, label, until, down=True, reader=self.reader,
        )
        observation = smoke.wait_for_button(
            self.reader.application, label, until, enabled=True, reader=self.reader,
        )
        if not isinstance(observation, smoke.ControlSnapshot):
            raise RuntimeError("expected an observed import button")
        # Only the read-only snapshot can be reacquired. Never repeat an action.
        button = observation.target
        if button.get_process_id() != self.child.pid:
            raise RuntimeError("unrelated import button")
        if button.get_n_actions() != 1 or not button.do_action(0):
            raise RuntimeError("could not open the import dialog")
        chooser, window = self.find_chooser(title)
        smoke.focus_window(window)
        if fixture is None:
            smoke.send_key("Escape")
        else:
            self.select_recording(chooser, fixture)
        for _ in self.wait():
            if smoke.window_status(window) == "missing":
                break
        smoke.focus_window(self.window)
        print(f"Verified {title} with its Slint parent", flush=True)

    def exercise(self, fixture: Path) -> None:
        loaded = "Recording loaded for offline replay"
        self.navigate(5)
        self.review_monitor(fixture)
        self.choose(*RECORDING)
        self.require("No recording imported", present=NO_FILE)
        self.choose(*RECORDING, fixture=fixture)
        self.require(loaded, absent=NO_FILE)
        self.choose(*RECORDING)
        self.require(loaded, present=NO_FILE)
        self.choose("Apply OEM profiles…", "Choose an OEM profile folder")
        self.require(NO_FOLDER, absent=NO_FILE)
        self.navigate(6)
        self.choose("Import legacy preferences…", "Open legacy preferences")
        self.require(NO_FILE)


def run(digest: str) -> None:
    require_container()
    import slint_atspi_smoke as smoke

    binary = RELEASE / "obdium-slint-preview"
    checked_file(binary, digest)
    env, _ = private_profile(prepared=False)
    home = Path(env["HOME"])
    if Path.home().resolve(strict=True) != Path("/tmp/user"):
        raise RuntimeError("expected the private portal home")
    fixture = Path("/tmp/user/recording.json")
    payload = json.dumps([
        {"request": "010D", "request_type": "PIDCommand", "response": "41 0D 2A"},
        {"request": "010C", "request_type": "PIDCommand", "response": ""},
    ]).encode()
    with fixture.open("xb") as stream:
        stream.write(payload)
    smoke.Atspi.init()
    desktop = smoke.Atspi.get_desktop(0)
    if desktop.get_child_count():
        raise RuntimeError("expected an empty private desktop")
    child = subprocess.Popen(
        [str(binary)], cwd=home, env=env, stdin=subprocess.DEVNULL,
        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
    )
    try:
        ImportDialogs(smoke, desktop, child).exercise(fixture)
        if child.poll() is not None or fixture.read_bytes() != payload:
            raise RuntimeError("import modified the fixture or closed the app")
        if (Path(env["XDG_CONFIG_HOME"]) / "obdium/preferences.json").exists():
            raise RuntimeError("no preference file was selected")
    finally:
        if child.poll() is None:
            child.terminate()
        try:
            child.wait(timeout=4)
        except subprocess.TimeoutExpired:
            child.kill()
            child.wait(timeout=2)
            raise


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("sha256", help="expected SHA-256 of the Slint executable")
    run(parser.parse_args().sha256)
