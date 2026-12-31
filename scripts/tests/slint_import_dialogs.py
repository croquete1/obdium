#!/usr/bin/env python3
"""Exercise the Slint file dialogs on a private X11 desktop with the GTK portal.

Run a second time with --vehicle to prepare the verified private catalogue,
cancel a save and round-trip both vehicle formats without opening a serial port.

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

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "ci"))
try:
    from slint_package import _legacy_preferences
finally:
    sys.path.pop(0)

GUIDANCE = " If the dialog did not open, check your system’s file chooser."
NO_FILE = "Warning · No file selected." + GUIDANCE
NO_FOLDER = "Warning · No folder selected." + GUIDANCE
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

    def select_fixture(self, chooser, fixture: Path) -> None:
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

    def activate(self, label: str) -> None:
        smoke = self.smoke
        until = time.monotonic() + 10
        smoke.wait_for_visible_name(
            self.reader.application, self.window, label, until, down=True, reader=self.reader,
        )
        observation = smoke.wait_for_button(
            self.reader.application, label, until, enabled=True, reader=self.reader,
        )
        if not isinstance(observation, smoke.ControlSnapshot):
            raise RuntimeError("expected an observed import control")
        # Only the read-only snapshot can be reacquired. Never repeat an action.
        button = observation.target
        if button.get_process_id() != self.child.pid:
            raise RuntimeError("unrelated import control")
        if button.get_n_actions() != 1 or not button.do_action(0):
            raise RuntimeError("could not activate the import control")

    def choose(self, label: str, title: str, fixture: Path | None = None) -> None:
        self.activate(label)
        smoke = self.smoke
        chooser, window = self.find_chooser(title)
        smoke.focus_window(window)
        if fixture is None:
            smoke.send_key("Escape")
        else:
            self.select_fixture(chooser, fixture)
        for _ in self.wait():
            if smoke.window_status(window) == "missing":
                break
        smoke.focus_window(self.window)
        print(f"Verified {title} with its Slint parent", flush=True)

    def replace_recording(self, fixture: Path, loaded: str) -> None:
        # Keep the original bytes out of the chooser. A rejected selection
        # must leave the previous snapshot and its actions available.
        saved = fixture.with_name(".saved-recording.json")
        fixture.rename(saved)
        invalid = b'{"version":"unsupported"}'
        failure = "Error · The recording is invalid or uses an unsupported format. The previous recording is still open."
        fixture.write_bytes(invalid)
        self.choose(*RECORDING, fixture=fixture)
        self.require(failure, present=loaded, absent=NO_FILE)
        names = {label for label, _ in self.reader.read(time.monotonic() + 3) if label}
        if "Close recording" not in names or fixture.read_bytes() != invalid:
            raise RuntimeError("an invalid selection closed the active recording or changed the file")
        replacement = b'[{"request":"010D","request_type":"PIDCommand","response":"7E8 03 41 0D 00"}]'
        fixture.write_bytes(replacement)
        self.choose(*RECORDING, fixture=fixture)
        self.require("Entries: 1", absent=failure)
        if fixture.read_bytes() != replacement:
            raise RuntimeError("the reader changed the second recording")
        fixture.rename(fixture.with_name(".second-recording.json"))
        saved.rename(fixture)
        print("Verified failed and successful replacements of an active request recording", flush=True)

    def exercise(self, fixture: Path) -> None:
        loaded = "Recording loaded for offline replay"
        self.navigate(5)
        self.choose(*RECORDING)
        self.require("No recording imported", present=NO_FILE)
        self.choose(*RECORDING, fixture=fixture)
        self.require(loaded, absent=NO_FILE)
        self.choose(*RECORDING)
        self.require(loaded, present=NO_FILE)
        self.replace_recording(fixture, loaded)
        self.choose("Apply OEM profiles…", "Choose an OEM profile folder")
        self.require(NO_FOLDER, absent=NO_FILE)
        self.navigate(6)
        self.choose("Import legacy preferences…", "Open legacy preferences")
        self.require(NO_FILE)

    def review_preferences(self, source: Path, saved: Path) -> None:
        # The portal sees one private fixture. Compare the selected bytes
        # and both stored profiles after each completed transition.
        backup = saved.with_suffix(".json.bak")
        first = _legacy_preferences(True)
        second = _legacy_preferences(False)
        select = "Import legacy preferences…", "Open legacy preferences"
        restore = "Restore previous preference snapshot"
        consent = "Confirm restore. I understand that restoring replaces the current preference snapshot"

        with source.open("xb"):
            pass

        def choose(payload: bytes, result: str) -> None:
            if source.is_symlink() or not source.is_file():
                raise RuntimeError("expected the private preference fixture")
            source.write_bytes(payload)
            self.choose(*select, fixture=source)
            self.require(result)
            if source.read_bytes() != payload:
                raise RuntimeError("the import changed the source")
            if any("hidden-fixture-port" in name for name, _ in self.reader.read(time.monotonic() + 3) if name):
                raise RuntimeError("the import exposed a saved serial port")

        choose(json.dumps(first).encode(), "Review import")
        self.require("Cancel preference review", present="Quantity · Current · File · After applying")
        # A stray Return after closing the file picker must cancel, never save.
        for until in self.wait():
            if ("Cancel preference review", self.api.Role.PUSH_BUTTON) in self.smoke.focused_names(
                self.smoke.read_names(self.reader.application, until, self.reader),
            ):
                break
        self.smoke.send_key("Return")
        self.require("No valid preference backup is available")
        if saved.exists() or backup.exists():
            raise RuntimeError("cancelling an import must leave the profile empty")
        choose(json.dumps(first).encode(), "Review import")
        self.activate("Apply import")
        self.require("Preferences imported and verified.")
        original = saved.read_bytes()
        if json.loads(original) != first or backup.exists():
            raise RuntimeError("wrong first preference snapshot")
        failure = "Error · The preference file is not valid JSON"
        choose(b"{", failure)
        expected = {
            failure,
            "Preference snapshot loaded",
            "Units: speed mph, distance mi, temperature °F, torque ft·lbf, pressure PSI, flow rate US gal/h.",
        }
        # The error, saved values and reference settings must be available
        # together without scrolling or reopening the migration section.
        names = {label for label, _ in self.reader.read(time.monotonic() + 3) if label}
        if not expected <= names or not any(
            name.startswith("Save DTCs: yes. Check codes automatically: no.") for name in names
        ):
            raise RuntimeError("an invalid selection hid the verified profile")
        if saved.read_bytes() != original or backup.exists():
            raise RuntimeError("an invalid selection changed the profile")

        choose(json.dumps(second).encode(), "Review import")
        self.activate("Apply import")
        self.require("Preferences imported and verified.")
        if json.loads(saved.read_bytes()) != second or backup.read_bytes() != original:
            raise RuntimeError("the previous profile was not backed up")
        self.activate("Review backup")
        self.require(consent, present="Quantity · Current · Backup · After applying")
        self.smoke.wait_for_button(
            self.reader.application, restore, time.monotonic() + 4, enabled=False, reader=self.reader,
        )
        checkboxes = [
            node for label, node in self.reader.read(time.monotonic() + 3)
            if label == consent and node.get_role() == self.api.Role.CHECK_BOX
        ]
        if len(checkboxes) != 1 or checkboxes[0].get_process_id() != self.child.pid:
            raise RuntimeError("missing restore consent")
        check = checkboxes[0]
        if check.get_n_actions() != 1 or not check.do_action(0):
            raise RuntimeError("restore consent did not activate")
        self.activate(restore)
        self.require("Previous preferences restored and verified.")
        if json.loads(saved.read_bytes()) != first or json.loads(backup.read_bytes()) != second:
            raise RuntimeError("restoring did not preserve the displaced profile")
        print("Verified cancel, apply, invalid input, backup, explicit consent and restoration", flush=True)


    def save_vehicle(self, button: str, name: str) -> dict:
        path = Path("/tmp/user") / name
        if path.exists():
            raise RuntimeError("expected a fresh vehicle export")
        self.activate(button)
        chooser, window = self.find_chooser("Save vehicle profile")
        self.smoke.focus_window(window)
        self.smoke.send_key("alt+Home")
        for _ in self.wait():
            if any(
                node.get_role() in (self.api.Role.ENTRY, self.api.Role.TEXT)
                and self.api.Text.get_text(node, 0, -1) == name
                for _, node in self.smoke.named_nodes(chooser)
            ):
                break
        self.smoke.send_key("Return")
        for _ in self.wait():
            if self.smoke.window_status(window) == "missing":
                break
        self.smoke.focus_window(self.window)
        self.require("Vehicle profile saved and verified.")
        if path.is_symlink() or not path.is_file() or path.stat().st_size > 256 * 1024:
            raise RuntimeError("unexpected vehicle file")
        print("Verified a new local vehicle JSON through the native picker", flush=True)
        return json.loads(path.read_bytes())

    def export_vehicle(self) -> None:
        smoke = self.smoke
        self.navigate(3)
        smoke.wait_for_visible_name(
            self.reader.application, self.window, smoke.MANUAL_VIN_NAME,
            time.monotonic() + 8, down=True, reader=self.reader,
        )
        entry = smoke.tab_until_focused(
            self.reader.application, smoke.MANUAL_VIN_NAME, time.monotonic() + 8,
            role=self.api.Role.ENTRY, reader=self.reader,
        )
        if not isinstance(entry, smoke.ControlSnapshot) or entry.target.get_process_id() != self.child.pid:
            raise RuntimeError("unexpected manual input owner")
        # A manufacturer prefix and a zero-filled serial for offline lookup only.
        sample = "1M8" + "0" * 6 + "K" + "0" * 7
        for char in sample.lower():
            smoke.send_key(char)
        self.activate(smoke.CATALOGUE_NAME)
        self.require("Partial catalogue results. Check the status of each field.")
        print("Verified a partial manual lookup from the private catalogue", flush=True)
        self.activate("Save vehicle profile")
        self.require("Save without VIN")
        self.choose("Save without VIN", "Save vehicle profile")
        self.require("No file selected." + GUIDANCE)
        self.activate("Save vehicle profile")
        self.require("Save without VIN")
        redacted = self.save_vehicle("Save without VIN", "obdium-vehicle.json")
        fields = redacted["fields"]
        if (sample in json.dumps(redacted) or "vin" in redacted
                or len(fields) != 41 or not redacted["partial"]):
            raise RuntimeError("unverified catalogue fields or privacy")
        self.activate("Save vehicle profile")
        self.activate("Include VIN…")
        self.require("Save with VIN", absent="Save without VIN")
        self.activate("Omit VIN")
        self.require("Save without VIN", absent="Save with VIN")
        self.activate("Include VIN…")
        identified = self.save_vehicle("Save with VIN", "vin_details.json")
        if (identified.get("vin") != sample or not all(isinstance(v, str) for v in identified.values())
                or len(identified) < 2):
            raise RuntimeError("unexpected Tauri export")
        self.activate("Save vehicle profile")
        self.require("Save without VIN", absent="Save with VIN")
        self.activate("Cancel export")
        print("Verified vehicle export, cancellation and reset of the VIN choice", flush=True)


def run(digest: str, *, vehicle: bool = False) -> None:
    require_container()
    import slint_atspi_smoke as smoke

    binary = RELEASE / "obdium-slint-preview"
    checked_file(binary, digest)
    env, _ = private_profile(prepared=vehicle)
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
        dialogs = ImportDialogs(smoke, desktop, child)
        if vehicle:
            try:
                dialogs.export_vehicle()
            except Exception as error:
                # Desktop errors can include the entered identifier.
                raise RuntimeError(f"vehicle export failed ({type(error).__name__})") from None
            return
        dialogs.exercise(fixture)
        if child.poll() is not None or fixture.read_bytes() != payload:
            raise RuntimeError("import modified the fixture or closed the app")
        if (Path(env["XDG_CONFIG_HOME"]) / "obdium/preferences.json").exists():
            raise RuntimeError("no preference file was selected")
        # Retain the checked recording outside the chooser's directory.
        fixture.rename(home / "verified-recording.json")
        dialogs.review_preferences(
            Path("/tmp/user/profile.json"), Path(env["XDG_CONFIG_HOME"]) / "obdium/preferences.json",
        )
        if child.poll() is not None:
            raise RuntimeError("the preference review closed the app")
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
    parser.add_argument("--vehicle", action="store_true", help="test manual vehicle export with the verified catalogue")
    args = parser.parse_args()
    run(args.sha256, vehicle=args.vehicle)
