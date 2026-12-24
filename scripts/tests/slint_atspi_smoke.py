#!/usr/bin/env python3
"""Check the Linux Slint preview's AT-SPI tree and keyboard flow."""

from __future__ import annotations

import os
import re
import subprocess
import sys
import time
import traceback
from collections import deque
from pathlib import Path
from typing import Iterator

import gi

gi.require_version("Atspi", "2.0")
from gi.repository import Atspi, GLib

MAX_TREE_NODES = 256
MAX_TREE_DEPTH = 16
START_DEMO_NAME = "Start synthetic demo"
END_DEMO_NAME = "End synthetic demo"
READ_SAMPLE_NAME = "Read synthetic sample again"
SYNTHETIC_RPM_NAME = "1726 rpm (synthetic)"
ACTIVE_DEMO_NAME = "SYNTHETIC DEMO — no vehicle connected"
PRIVATE_ATSPI_BUS_ENV = "OBDIUM_PRIVATE_ATSPI_BUS"
WINDOW_TITLE = "OBDium | Slint preview"
INTERACTION_TIMEOUT_SECONDS = 8
REQUIRED_TEXT_NAMES = {
    "OBDium",
    "Engine speed",
    "Core: initialized, disconnected",
    "Unavailable",
}
REQUIRED_INITIAL_COMBO_NAMES = {"Serial port"}
REQUIRED_BOTTOM_COMBO_NAMES = {
    "Host serial baud rate",
    "Vehicle-side OBD protocol",
}
REQUIRED_ACTIVE_COMBO_NAMES = {
    "Recorded sensor",
    "Recorded DTC category",
}
SCROLL_STEP_COUNT = 24
MAX_ACCESSIBLE_NAME_SCROLL_STEPS = 12
SAMPLE_RESPONSE_TIMEOUT_SECONDS = 5
# Fresh snapshots allowed per sample search when Slint replaces a subtree
# while it is being enumerated (#184). Bounded, logged, same deadline.
SAMPLE_SNAPSHOT_RECOVERIES = 3


def children_of(node: object) -> Iterator[object]:
    count = node.get_child_count()
    if count < 0 or count > MAX_TREE_NODES:
        raise RuntimeError(f"AT-SPI child count outside limit: {count}")
    for index in range(count):
        child = node.get_child_at_index(index)
        if child is not None:
            yield child


def find_application(desktop: object, process_id: int) -> object | None:
    for application in children_of(desktop):
        try:
            if application.get_process_id() == process_id:
                return application
        except GLib.Error:
            continue
    return None


def accessible_tree(application: object) -> list[object]:
    pending = deque([(application, 0)])
    result: list[object] = []

    while pending:
        if len(result) + len(pending) > MAX_TREE_NODES:
            raise RuntimeError("AT-SPI tree exceeded the 256-node smoke-test limit")
        node, depth = pending.popleft()
        result.append(node)
        if depth < MAX_TREE_DEPTH:
            for child in children_of(node):
                if len(result) + len(pending) >= MAX_TREE_NODES:
                    raise RuntimeError("AT-SPI tree exceeded the 256-node smoke-test limit")
                pending.append((child, depth + 1))

    return result


def named_nodes(application: object) -> list[tuple[str, object]]:
    application.clear_cache()
    pending = deque([(application, 0)])
    named: list[tuple[str, object]] = []
    while pending:
        if len(named) + len(pending) > MAX_TREE_NODES:
            raise RuntimeError("AT-SPI tree exceeded the 256-node smoke-test limit")
        node, depth = pending.popleft()
        named.append((node.get_name() or "", node))
        if depth < MAX_TREE_DEPTH:
            for child in children_of(node):
                if len(named) + len(pending) >= MAX_TREE_NODES:
                    raise RuntimeError("AT-SPI tree exceeded the 256-node smoke-test limit")
                pending.append((child, depth + 1))
    return named


def require_combo_labels(application: object, required: set[str]) -> None:
    observed_labels = sorted(
        name
        for name, node in named_nodes(application)
        if name and node.get_role() == Atspi.Role.COMBO_BOX
    )
    missing = required - set(observed_labels)
    if missing:
        raise AssertionError(
            "AT-SPI combo boxes are missing labels: "
            f"{sorted(missing)}; observed combo labels: {observed_labels}"
        )


def wait_for_combo_labels(
    application: object,
    required: set[str],
    deadline: float,
) -> None:
    while time.monotonic() < deadline:
        try:
            require_combo_labels(application, required)
            return
        except AssertionError:
            time.sleep(0.05)
    require_combo_labels(application, required)


def wait_for_accepted_sample(
    application: object,
    window_id: str,
    sequence: int,
    deadline: float,
    *,
    down: bool,
    desktop: object | None = None,
    process: subprocess.Popen[bytes] | None = None,
) -> None:
    required = {SYNTHETIC_RPM_NAME, f"Synthetic sample #{sequence}"}
    observed_names: set[str] = set()
    steps = 0
    remaining_recoveries = SAMPLE_SNAPSHOT_RECOVERIES
    while time.monotonic() < deadline:
        try:
            observed_names = {current for current, _ in named_nodes(application) if current}
        except GLib.Error as error:
            # Discard the incomplete snapshot, never the sample assertions.
            if (
                remaining_recoveries <= 0
                or desktop is None
                or process is None
                or error.domain != "atspi_error"
                or error.code != 0
                or error.message != "The application no longer exists"
                or process.poll() is not None
                or time.monotonic() >= deadline
            ):
                raise
            fresh = find_application(desktop, process.pid)
            if (
                fresh is None
                or fresh.get_child_count() < 1
                or process.poll() is not None
                or time.monotonic() >= deadline
            ):
                raise
            remaining_recoveries -= 1
            application = fresh
            print(f"AT-SPI discarded unavailable sample snapshot: {error}", file=sys.stderr)
            continue
        if required <= observed_names:
            return
        if steps < MAX_ACCESSIBLE_NAME_SCROLL_STEPS:
            scroll_view(window_id, down=down, steps=1)
            steps += 1
        else:
            time.sleep(0.05)
    raise TimeoutError(
        f"AT-SPI did not expose a newly accepted sample {sequence}; "
        f"visible names: {sorted(observed_names)}"
    )


def wait_for_button(
    application: object,
    name: str,
    deadline: float,
    *,
    enabled: bool | None = None,
) -> object:
    while time.monotonic() < deadline:
        application.clear_cache()
        matches = [
            node
            for current, node in named_nodes(application)
            if current == name and node.get_role() == Atspi.Role.PUSH_BUTTON
        ]
        if len(matches) > 1:
            raise DuplicateButtonError(f"AT-SPI exposed duplicate buttons named {name!r}")
        if matches:
            states = matches[0].get_state_set()
            is_enabled = states.contains(Atspi.StateType.ENABLED)
            if enabled is None or is_enabled == enabled:
                return matches[0]
        time.sleep(0.05)
    raise TimeoutError(
        f"AT-SPI button {name!r} did not reach its expected enabled state"
    )


class DuplicateButtonError(AssertionError):
    """A snapshot exposes more than one matching button."""


def wait_for_transition_button(
    application: object,
    name: str,
    deadline: float,
    *,
    desktop: object,
    process: subprocess.Popen[bytes],
) -> object:
    try:
        return wait_for_button(application, name, deadline, enabled=True)
    except DuplicateButtonError as error:
        # The layout changes on activation. Discard the complete snapshot,
        # allow one fresh traversal of the same process, and require uniqueness.
        if process.poll() is not None or time.monotonic() >= deadline:
            raise
        fresh = find_application(desktop, process.pid)
        if (
            fresh is None
            or fresh.get_child_count() < 1
            or process.poll() is not None
            or time.monotonic() >= deadline
        ):
            raise
        print(f"AT-SPI discarded duplicate transition snapshot: {error}", file=sys.stderr)
        return wait_for_button(fresh, name, deadline, enabled=True)


def require_keyboard_focusable(button: object, name: str) -> None:
    states = button.get_state_set()
    if not states.contains(Atspi.StateType.FOCUSABLE):
        raise AssertionError(f"AT-SPI button {name!r} is not keyboard focusable")


def focus_window(window_id: str) -> None:
    try:
        subprocess.run(
            ["xdotool", "windowfocus", "--sync", window_id],
            check=True,
            capture_output=True,
            text=True,
            timeout=5,
        )
        focused = subprocess.run(
            ["xdotool", "getwindowfocus", "-f"],
            check=True,
            capture_output=True,
            text=True,
            timeout=5,
        )
    except (OSError, subprocess.SubprocessError) as error:
        raise RuntimeError("could not focus the Slint preview window") from error
    try:
        focused_id = int(focused.stdout.strip(), 0)
        expected_id = int(window_id, 0)
    except ValueError as error:
        raise RuntimeError("xdotool returned an invalid X11 window ID") from error
    if focused_id != expected_id:
        raise RuntimeError(
            f"X11 keyboard focus is on 0x{focused_id:x}, expected 0x{expected_id:x}"
        )


def send_space_key() -> None:
    try:
        subprocess.run(
            ["xdotool", "key", "--clearmodifiers", "space"],
            check=True,
            capture_output=True,
            text=True,
            timeout=5,
        )
    except (OSError, subprocess.SubprocessError) as error:
        raise RuntimeError("could not send Space to the focused Slint preview") from error


def send_tab_key() -> None:
    try:
        subprocess.run(
            ["xdotool", "key", "--clearmodifiers", "Tab"],
            check=True,
            capture_output=True,
            text=True,
            timeout=5,
        )
    except (OSError, subprocess.SubprocessError) as error:
        raise RuntimeError("could not send Tab to the focused Slint preview") from error


def scroll_view(
    window_id: str,
    *,
    down: bool,
    steps: int = SCROLL_STEP_COUNT,
) -> None:
    if not 1 <= steps <= SCROLL_STEP_COUNT:
        raise ValueError("scroll step count is outside the configured limit")
    button = "5" if down else "4"
    try:
        subprocess.run(
            ["xdotool", "mousemove", "--window", window_id, "700", "400"],
            check=True,
            capture_output=True,
            text=True,
            timeout=5,
        )
        subprocess.run(
            [
                "xdotool",
                "click",
                "--repeat",
                str(steps),
                "--delay",
                "25",
                button,
            ],
            check=True,
            capture_output=True,
            text=True,
            timeout=5,
        )
    except (OSError, subprocess.SubprocessError) as error:
        raise RuntimeError("could not scroll the Slint preview") from error


def stop_process(process: subprocess.Popen[bytes]) -> None:
    if process.poll() is not None:
        return
    process.terminate()
    try:
        process.wait(timeout=2)
    except subprocess.TimeoutExpired:
        process.kill()
        process.wait(timeout=2)


def wait_for_window(process: subprocess.Popen[bytes], deadline: float) -> str:
    while time.monotonic() < deadline:
        if process.poll() is not None:
            raise RuntimeError(
                f"Slint preview exited before showing its window: {process.returncode}"
            )
        try:
            result = subprocess.run(
                ["xwininfo", "-root", "-tree"],
                check=False,
                capture_output=True,
                text=True,
                timeout=1,
            )
        except subprocess.TimeoutExpired as error:
            raise RuntimeError("X11 window query timed out") from error
        if result.returncode != 0:
            raise RuntimeError(f"X11 window query failed: {result.stderr.strip()}")
        matches = []
        for line in result.stdout.splitlines():
            if WINDOW_TITLE not in line:
                continue
            match = re.match(r"^\s*(0x[0-9a-fA-F]+)\s+\"", line)
            if match is not None:
                matches.append(match.group(1))
        if len(matches) == 1:
            return matches[0]
        if len(matches) > 1:
            raise RuntimeError("multiple Slint preview windows matched the title")
        time.sleep(0.1)
    raise TimeoutError("Slint preview window did not appear")


def run_xdotool(*arguments: str) -> None:
    try:
        subprocess.run(
            ["xdotool", *arguments],
            check=True,
            capture_output=True,
            text=True,
            timeout=3,
        )
    except (
        FileNotFoundError,
        subprocess.CalledProcessError,
        subprocess.TimeoutExpired,
    ) as error:
        raise RuntimeError("synthetic keyboard input failed") from error


def wait_for_button_state(
    application: object,
    name: str,
    expected_state: Atspi.StateType,
    state_description: str,
    deadline: float,
) -> object:
    while time.monotonic() < deadline:
        application.clear_cache()
        matches = [
            node
            for node in accessible_tree(application)
            if node.get_role() == Atspi.Role.PUSH_BUTTON and node.get_name() == name
        ]
        if len(matches) != 1:
            raise AssertionError(
                f"AT-SPI tree must expose one {name!r} button; found {len(matches)}"
            )
        if matches[0].get_state_set().contains(expected_state):
            return matches[0]
        time.sleep(0.05)
    raise TimeoutError(f"{state_description} did not reach {name!r}")


def wait_for_accessible_name(application: object, name: str, deadline: float) -> None:
    while time.monotonic() < deadline:
        application.clear_cache()
        names = {node.get_name() or "" for node in accessible_tree(application)}
        if name in names:
            return
        time.sleep(0.05)
    raise TimeoutError(f"AT-SPI tree did not expose {name!r}")


def enable_atspi_for_smoke() -> None:
    if os.environ.get(PRIVATE_ATSPI_BUS_ENV) != "1":
        raise RuntimeError(
            "refusing to enable AT-SPI outside the private smoke-test bus"
        )

    try:
        # AccessKit lazily registers its tree when AT-SPI IsEnabled changes.
        subprocess.run(
            [
                "busctl",
                "--user",
                "set-property",
                "org.a11y.Bus",
                "/org/a11y/bus",
                "org.a11y.Status",
                "IsEnabled",
                "b",
                "true",
            ],
            check=True,
            timeout=5,
        )
    except (subprocess.CalledProcessError, subprocess.TimeoutExpired) as error:
        raise RuntimeError("could not enable AT-SPI for smoke test") from error


def run(executable: Path) -> int:
    if not executable.is_file():
        raise FileNotFoundError(f"Slint preview executable not found: {executable}")

    environment = os.environ.copy()
    environment.pop("NO_AT_BRIDGE", None)

    Atspi.init()
    desktop = Atspi.get_desktop(0)
    process = subprocess.Popen([str(executable)], env=environment)
    deadline = time.monotonic() + 20

    stage = "window discovery"
    try:
        # Let Slint initialize its native adapter before enabling AT-SPI.
        window_id = wait_for_window(process, deadline)
        stage = "AT-SPI registration"
        enable_atspi_for_smoke()

        application = None
        while time.monotonic() < deadline:
            if process.poll() is not None:
                raise RuntimeError(
                    f"Slint preview exited before AT-SPI registration: {process.returncode}"
                )
            application = find_application(desktop, process.pid)
            if application is not None:
                break
            time.sleep(0.1)

        if application is None:
            raise TimeoutError("Slint preview did not register on the AT-SPI bus")

        stage = "initial accessible tree and controls"
        named = named_nodes(application)
        names = {name for name, _ in named if name}
        missing_names = REQUIRED_TEXT_NAMES - names
        if missing_names:
            raise AssertionError(f"AT-SPI tree is missing text names: {sorted(missing_names)}")

        buttons = [
            (name, node)
            for name, node in named
            if node.get_role() == Atspi.Role.PUSH_BUTTON
        ]
        start = [node for name, node in buttons if name == START_DEMO_NAME]
        sample = [node for name, node in buttons if name == READ_SAMPLE_NAME]
        if len(start) != 1 or len(sample) != 1:
            raise AssertionError(
                "AT-SPI tree must expose one start button and one sample button; "
                f"found {len(start)} and {len(sample)}"
            )
        if not start[0].get_state_set().contains(Atspi.StateType.ENABLED):
            raise AssertionError("Start synthetic demo is not exposed as enabled")
        if sample[0].get_state_set().contains(Atspi.StateType.ENABLED):
            raise AssertionError("Read synthetic sample again must start disabled")

        require_combo_labels(application, REQUIRED_INITIAL_COMBO_NAMES)
        require_keyboard_focusable(start[0], START_DEMO_NAME)
        stage = "scroll to adapter controls"
        focus_window(window_id)
        scroll_view(window_id, down=True)
        wait_for_combo_labels(
            application,
            REQUIRED_BOTTOM_COMBO_NAMES,
            deadline,
        )
        stage = "scroll back to initial controls"
        scroll_view(window_id, down=False)
        wait_for_combo_labels(application, REQUIRED_INITIAL_COMBO_NAMES, deadline)
        stage = "keyboard focus and demo activation"
        interaction_deadline = time.monotonic() + INTERACTION_TIMEOUT_SECONDS
        send_tab_key()
        wait_for_button_state(
            application,
            START_DEMO_NAME,
            Atspi.StateType.FOCUSED,
            "keyboard focus",
            interaction_deadline,
        )
        send_space_key()
        stage = "active demo accessible tree"
        wait_for_accessible_name(application, ACTIVE_DEMO_NAME, interaction_deadline)
        end_demo = wait_for_transition_button(
            application,
            END_DEMO_NAME,
            interaction_deadline,
            desktop=desktop,
            process=process,
        )
        require_keyboard_focusable(end_demo, END_DEMO_NAME)
        require_combo_labels(application, REQUIRED_ACTIVE_COMBO_NAMES)
        stage = "first synthetic sample"
        sample_deadline = time.monotonic() + SAMPLE_RESPONSE_TIMEOUT_SECONDS
        wait_for_accepted_sample(
            application,
            window_id,
            1,
            sample_deadline,
            down=True,
        )
        if any(name == "Synthetic sample #2" for name, _ in named_nodes(application)):
            raise AssertionError("Second sample appeared before keyboard activation")
        stage = "scroll to repeat-sample control"
        # The active demo inserts several rows before this button in the scroll view.
        scroll_view(window_id, down=True)
        sample_button = wait_for_button(
            application,
            READ_SAMPLE_NAME,
            sample_deadline,
            enabled=True,
        )
        require_keyboard_focusable(sample_button, READ_SAMPLE_NAME)
        stage = "repeat-sample keyboard focus"
        sample_interaction_deadline = time.monotonic() + INTERACTION_TIMEOUT_SECONDS
        send_tab_key()
        focused_sample = wait_for_button_state(
            application,
            READ_SAMPLE_NAME,
            Atspi.StateType.FOCUSED,
            "keyboard focus",
            sample_interaction_deadline,
        )
        if not focused_sample.get_state_set().contains(Atspi.StateType.ENABLED):
            raise AssertionError("focused synthetic sample button is not enabled")
        run_xdotool("key", "--clearmodifiers", "Return")
        stage = "second synthetic sample"
        wait_for_accepted_sample(
            application,
            window_id,
            2,
            sample_interaction_deadline,
            down=False,
            desktop=desktop,
            process=process,
        )

        stage = "final process liveness"
        if process.poll() is not None:
            raise RuntimeError(f"Slint preview exited during smoke: {process.returncode}")

        print(
            "AT-SPI smoke passed: labelled controls, keyboard focus, "
            "and Space/Enter activation "
            f"({len(named)} accessible nodes)"
        )
        return 0
    except (AssertionError, OSError, RuntimeError, GLib.Error):
        # Observe the child before teardown, which would otherwise obscure
        # whether the application exited or only its accessible tree vanished.
        returncode = process.poll()
        print(
            f"AT-SPI failure stage: {stage}; child pid={process.pid}; "
            f"returncode={returncode!r} (None means still running)",
            file=sys.stderr,
            flush=True,
        )
        traceback.print_exc()
        raise
    finally:
        stop_process(process)


def main() -> int:
    if len(sys.argv) != 2:
        print(f"usage: {Path(sys.argv[0]).name} SLINT_PREVIEW_EXECUTABLE", file=sys.stderr)
        return 2
    try:
        return run(Path(sys.argv[1]).resolve())
    except (AssertionError, FileNotFoundError, RuntimeError, TimeoutError, GLib.Error) as error:
        print(f"AT-SPI smoke failed: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
