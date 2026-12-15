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
READINESS_BUTTON_NAME = "Read readiness once"
VIN_BUTTON_NAME = "Read VIN once"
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
REQUIRED_TOP_COMBO_NAMES = {"DTC category", "Live parameter"}
REQUIRED_BOTTOM_COMBO_NAMES = {
    "Serial port",
    "Host serial baud rate",
    "Vehicle-side OBD protocol",
}
REQUIRED_ACTIVE_COMBO_NAMES = ("Recorded sensor", "Recorded DTC category")
SCROLL_STEP_COUNT = 24
SCROLL_SEARCH_BATCH = 4
SCROLL_EVENT_QUIET_SECONDS = 0.10
SCROLL_EVENT_SETTLE_LIMIT_SECONDS = 0.75
SAMPLE_RESPONSE_TIMEOUT_SECONDS = 5
# Fresh traversals allowed per UI transition when Slint replaces a subtree
# while it is being enumerated (#184). Bounded, logged, same deadline.
TRANSITION_RECOVERIES = 3


class DefunctDescendantError(RuntimeError):
    """A removed descendant invalidated a non-atomic tree enumeration."""


def atspi_failure(operation: str, path: str, error: Exception) -> RuntimeError:
    detail = str(error).replace("\r", " ").replace("\n", " ")[:160]
    message = f"AT-SPI {operation} failed at {path}: {type(error).__name__}: {detail}"
    # libatspi's RemoveAccessible disposes the proxy and clears its app
    # pointer. APPLICATION_GONE (0) can therefore refer to a removed child.
    if (
        operation in {"get_child_count", "get_name"}
        and path.startswith("application/0/")
        and isinstance(error, GLib.Error)
        and error.domain == "atspi_error"
        and error.code == 0
        and error.message == "The application no longer exists"
    ):
        return DefunctDescendantError(message)
    return RuntimeError(message)


def children_of(node: object, path: str) -> Iterator[tuple[int, object]]:
    try:
        count = node.get_child_count()
    except GLib.Error as error:
        raise atspi_failure("get_child_count", path, error) from error
    if count == -1 and path.startswith("application/0/"):
        # libatspi reports -1 for a descendant removed during enumeration
        # (#184); same condition as APPLICATION_GONE in atspi_failure.
        raise DefunctDescendantError(f"AT-SPI get_child_count returned -1 at {path}")
    if count < 0 or count > MAX_TREE_NODES:
        raise RuntimeError(f"AT-SPI child count outside limit: {count}")
    for index in range(count):
        try:
            child = node.get_child_at_index(index)
        except GLib.Error as error:
            raise atspi_failure(
                "get_child_at_index",
                f"{path}/{index}",
                error,
            ) from error
        if child is not None:
            yield index, child


def find_application(desktop: object, process_id: int) -> object | None:
    for _, application in children_of(desktop, "desktop"):
        try:
            if application.get_process_id() == process_id:
                return application
        except GLib.Error:
            continue
    return None


def find_registered_application(desktop: object, process_id: int) -> object | None:
    """Return the application only once its window is attached (#184).

    libatspi can list the application before its frame is registered; a tree
    read at that moment is empty (CI: original children=0, rediscovered
    children=1). Registration means the application exposes its window.
    """
    application = find_application(desktop, process_id)
    if application is None:
        return None
    try:
        child_count = application.get_child_count()
    except GLib.Error:
        return None
    return application if child_count >= 1 else None


def accessible_registration_status(
    desktop: object,
    process_id: int,
    application: object | None,
) -> str:
    def describe(candidate: object | None) -> str:
        if candidate is None:
            return "missing"
        try:
            candidate_pid = candidate.get_process_id()
            child_count = candidate.get_child_count()
        except Exception as error:
            detail = str(error).replace("\r", " ").replace("\n", " ")[:160]
            return f"unqueryable ({type(error).__name__}: {detail})"
        return f"present (pid={candidate_pid}, children={child_count})"

    original = describe(application)
    try:
        rediscovered = describe(find_application(desktop, process_id))
    except Exception as error:
        detail = str(error).replace("\r", " ").replace("\n", " ")[:160]
        rediscovered = f"lookup failed ({type(error).__name__}: {detail})"
    return f"original={original}; rediscovered={rediscovered}"


def named_nodes(application: object) -> list[tuple[str, object]]:
    try:
        application.clear_cache()
    except GLib.Error as error:
        raise atspi_failure("clear_cache", "application", error) from error

    # Read each name during traversal, rather than retaining a complete tree
    # of proxies and querying them in a second pass after layout may change.
    pending = deque([(application, 0, "application")])
    named: list[tuple[str, object]] = []
    while pending:
        if len(named) + len(pending) > MAX_TREE_NODES:
            raise RuntimeError("AT-SPI tree exceeded the 256-node smoke-test limit")
        node, depth, path = pending.popleft()
        try:
            name = node.get_name() or ""
        except GLib.Error as error:
            raise atspi_failure("get_name", path, error) from error
        named.append((name, node))
        if depth < MAX_TREE_DEPTH:
            for index, child in children_of(node, path):
                if len(named) + len(pending) >= MAX_TREE_NODES:
                    raise RuntimeError("AT-SPI tree exceeded the 256-node smoke-test limit")
                pending.append((child, depth + 1, f"{path}/{index}"))
    return named


class TransitionSnapshots:
    """Bounded, read-only snapshot recovery during an explicit UI transition."""

    def __init__(
        self,
        application: object,
        desktop: object,
        process: subprocess.Popen[bytes],
        *,
        recoveries: int,
    ) -> None:
        self.application = application
        self.desktop = desktop
        self.process = process
        self.remaining = recoveries

    def read(self, deadline: float) -> list[tuple[str, object]]:
        # Bounded: at most `recoveries` fresh traversals of the same live
        # process within the same deadline (#184). No actions, scroll or
        # deadline reset; any other failure propagates unchanged.
        while True:
            try:
                return named_nodes(self.application)
            except DefunctDescendantError as failure:
                if (
                    self.remaining <= 0
                    or self.process.poll() is not None
                    or time.monotonic() >= deadline
                ):
                    raise
                fresh = find_application(self.desktop, self.process.pid)
                if (
                    fresh is None
                    or fresh.get_child_count() < 1
                    or self.process.poll() is not None
                    or time.monotonic() >= deadline
                ):
                    raise
                self.remaining -= 1
                self.application = fresh
                print(
                    f"AT-SPI discarded invalidated transition snapshot: {failure}",
                    file=sys.stderr,
                )


def read_names(
    application: object,
    deadline: float,
    reader: TransitionSnapshots | None,
) -> list[tuple[str, object]]:
    return reader.read(deadline) if reader is not None else named_nodes(application)


def require_combo_labels(
    application: object,
    required: set[str],
    *,
    reader: TransitionSnapshots | None = None,
    deadline: float = 0.0,
) -> None:
    named = read_names(application, deadline, reader)
    visible_names = {name for name, _ in named if name}
    observed_labels = {
        name
        for name, node in named
        if (
            name in required
            and _role_for_named_node(node, name) == Atspi.Role.COMBO_BOX
        )
    }
    missing = required - observed_labels
    if missing:
        raise AssertionError(
            "AT-SPI combo boxes are missing labels: "
            f"{sorted(missing)}; visible names: {sorted(visible_names)}"
        )


def _role_for_named_node(node: object, name: str) -> Atspi.Role:
    try:
        return node.get_role()
    except GLib.Error as error:
        raise atspi_failure("get_role", f"name {name!r}", error) from error


def require_combo_labels_after_transition(
    application: object,
    required: set[str],
    deadline: float,
    *,
    reader: TransitionSnapshots,
    process: subprocess.Popen[bytes],
    scroll_window: str,
) -> None:
    remaining_steps = SCROLL_STEP_COUNT
    last_missing: AssertionError | None = None
    while time.monotonic() < deadline:
        if process.poll() is not None:
            raise RuntimeError("Slint preview exited during combo verification")
        try:
            require_combo_labels(application, required, reader=reader, deadline=deadline)
            if process.poll() is not None or time.monotonic() >= deadline:
                raise TimeoutError("AT-SPI combo verification exceeded its deadline")
            return
        except AssertionError as error:
            last_missing = error
            if remaining_steps == 0:
                raise
            if time.monotonic() >= deadline:
                break
            steps = min(SCROLL_SEARCH_BATCH, remaining_steps)
            scroll_view(scroll_window, deadline, down=True, steps=steps)
            remaining_steps -= steps
    raise TimeoutError(f"AT-SPI combo labels not verified: {sorted(required)}") from last_missing


def wait_for_combo_labels(
    application: object,
    required: set[str],
    deadline: float,
    *,
    scroll_window: str | None = None,
) -> None:
    remaining_steps = SCROLL_STEP_COUNT if scroll_window is not None else 0
    while time.monotonic() < deadline:
        try:
            require_combo_labels(application, required)
            return
        except AssertionError:
            if scroll_window is not None and remaining_steps:
                steps = min(SCROLL_SEARCH_BATCH, remaining_steps)
                scroll_view(scroll_window, deadline, down=True, steps=steps)
                remaining_steps -= steps
            else:
                time.sleep(0.05)
    require_combo_labels(application, required)


def wait_for_visible_name(
    application: object,
    window_id: str,
    name: str,
    deadline: float,
    *,
    down: bool,
    reader: TransitionSnapshots | None = None,
) -> list[object]:
    observed_names: set[str] = set()
    remaining_steps = SCROLL_STEP_COUNT
    while time.monotonic() < deadline:
        named = read_names(application, deadline, reader)
        matches = [node for current, node in named if current == name]
        if matches:
            return matches
        observed_names.update(current for current, _ in named if current)
        if remaining_steps == 0:
            break
        steps = min(SCROLL_SEARCH_BATCH, remaining_steps)
        scroll_view(window_id, deadline, down=down, steps=steps)
        remaining_steps -= steps

    raise TimeoutError(
        f"AT-SPI name {name!r} did not appear after bounded scrolling; "
        f"visible names: {sorted(observed_names)}"
    )


def wait_for_accepted_sample(
    application: object,
    window_id: str,
    sequence: int,
    deadline: float,
    *,
    down: bool,
    reader: TransitionSnapshots | None = None,
) -> None:
    required = {SYNTHETIC_RPM_NAME, f"Synthetic sample #{sequence}"}
    observed_names: set[str] = set()
    remaining_steps = SCROLL_STEP_COUNT
    while time.monotonic() < deadline:
        observed_names = {name for name, _ in read_names(application, deadline, reader) if name}
        if sequence == 1 and "Synthetic sample #2" in observed_names:
            raise AssertionError("Second sample appeared before keyboard activation")
        if required <= observed_names:
            return
        if remaining_steps:
            steps = min(SCROLL_SEARCH_BATCH, remaining_steps)
            scroll_view(window_id, deadline, down=down, steps=steps)
            remaining_steps -= steps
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
    reader: TransitionSnapshots | None = None,
) -> object:
    while time.monotonic() < deadline:
        matches = [
            node
            for current, node in read_names(application, deadline, reader)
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
    reader: TransitionSnapshots,
) -> object:
    try:
        return wait_for_button(application, name, deadline, enabled=True, reader=reader)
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
        reader.application = fresh
        return wait_for_button(fresh, name, deadline, enabled=True, reader=reader)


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


def settle_scroll_events(deadline: float) -> None:
    # Slint updates visibility asynchronously and libatspi processes
    # RemoveAccessible/ChildrenChanged through the GLib main context.
    # Drain pending work before taking the next non-atomic tree snapshot.
    # This is not a retry: an unstable event stream fails within the
    # caller's original deadline, and all subsequent assertions remain strict.
    context = GLib.MainContext.default()
    now = time.monotonic()
    stop_at = min(deadline, now + SCROLL_EVENT_SETTLE_LIMIT_SECONDS)
    quiet_since = now
    while time.monotonic() < stop_at:
        if context.pending():
            context.iteration(False)
            quiet_since = time.monotonic()
            continue
        now = time.monotonic()
        if now - quiet_since >= SCROLL_EVENT_QUIET_SECONDS:
            return
        time.sleep(min(0.01, max(0.0, stop_at - now)))
    raise TimeoutError("AT-SPI event context did not settle after scrolling")


def scroll_view(
    window_id: str,
    deadline: float,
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
    settle_scroll_events(deadline)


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


def window_status(window_id: str | None) -> str:
    if window_id is None:
        return "not-found"
    try:
        result = subprocess.run(
            ["xwininfo", "-id", window_id],
            check=False,
            capture_output=True,
            text=True,
            timeout=1,
        )
    except (OSError, subprocess.SubprocessError) as error:
        return f"unknown ({type(error).__name__})"
    return "present" if result.returncode == 0 else "missing"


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
    *,
    reader: TransitionSnapshots | None = None,
) -> object:
    while time.monotonic() < deadline:
        matches = [
            node
            for current, node in read_names(application, deadline, reader)
            if current == name and node.get_role() == Atspi.Role.PUSH_BUTTON
        ]
        if len(matches) != 1:
            raise AssertionError(
                f"AT-SPI tree must expose one {name!r} button; found {len(matches)}"
            )
        if matches[0].get_state_set().contains(expected_state):
            return matches[0]
        time.sleep(0.05)
    raise TimeoutError(f"{state_description} did not reach {name!r}")


def wait_for_accessible_name(
    application: object,
    name: str,
    deadline: float,
    *,
    reader: TransitionSnapshots,
) -> object:
    while time.monotonic() < deadline:
        names = {current for current, _ in read_names(application, deadline, reader) if current}
        if name in names:
            return reader.application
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
    stage = "find native window"
    window_id: str | None = None
    application: object | None = None

    try:
        # Let Slint initialize its native adapter before enabling AT-SPI.
        stage = "wait for native window"
        window_id = wait_for_window(process, deadline)
        stage = "enable AT-SPI"
        enable_atspi_for_smoke()

        stage = "register application"
        while time.monotonic() < deadline:
            if process.poll() is not None:
                raise RuntimeError(
                    f"Slint preview exited before AT-SPI registration: {process.returncode}"
                )
            application = find_registered_application(desktop, process.pid)
            if application is not None:
                break
            time.sleep(0.1)

        if application is None:
            raise TimeoutError(
                "Slint preview did not register its window on the AT-SPI bus"
            )

        stage = "read initial accessibility tree"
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
                f"found {len(start)} and {len(sample)}; visible names: {sorted(names)}"
            )
        if not start[0].get_state_set().contains(Atspi.StateType.ENABLED):
            raise AssertionError("Start synthetic demo is not exposed as enabled")
        if sample[0].get_state_set().contains(Atspi.StateType.ENABLED):
            raise AssertionError("Read synthetic sample again must start disabled")

        stage = "verify top combo boxes"
        require_combo_labels(application, REQUIRED_TOP_COMBO_NAMES)
        require_keyboard_focusable(start[0], START_DEMO_NAME)
        focus_window(window_id)
        # Readiness precedes the adapter and preferences sections. Checking it
        # after scrolling to the bottom can skip its entire visible viewport.
        stage = "verify readiness control is accessible and gated while disconnected"
        readiness_nodes = wait_for_visible_name(
            application,
            window_id,
            READINESS_BUTTON_NAME,
            deadline,
            down=True,
        )
        readiness_buttons = [
            node
            for node in readiness_nodes
            if _role_for_named_node(node, READINESS_BUTTON_NAME)
            == Atspi.Role.PUSH_BUTTON
        ]
        if len(readiness_buttons) != 1:
            raise AssertionError(
                "AT-SPI must expose one Read readiness once button; "
                f"found {len(readiness_buttons)}"
            )
        if readiness_buttons[0].get_state_set().contains(Atspi.StateType.ENABLED):
            raise AssertionError(
                "Read readiness once must stay disabled while disconnected"
            )
        stage = "verify connection combo boxes"
        wait_for_combo_labels(
            application,
            REQUIRED_BOTTOM_COMBO_NAMES,
            deadline,
            scroll_window=window_id,
        )
        stage = "verify language selector accessibility"
        language_nodes = wait_for_visible_name(
            application, window_id, "Language", deadline, down=True
        )
        language_combos = [
            node
            for node in language_nodes
            if _role_for_named_node(node, "Language") == Atspi.Role.COMBO_BOX
        ]
        if len(language_combos) != 1:
            raise AssertionError("AT-SPI must expose exactly one Language combo box")
        stage = "verify VIN control is accessible and gated while disconnected"
        vin_nodes = wait_for_visible_name(
            application, window_id, VIN_BUTTON_NAME, deadline, down=True
        )
        vin_buttons = [
            node
            for node in vin_nodes
            if _role_for_named_node(node, VIN_BUTTON_NAME) == Atspi.Role.PUSH_BUTTON
        ]
        if len(vin_buttons) != 1:
            raise AssertionError("AT-SPI must expose exactly one Read VIN once button")
        if vin_buttons[0].get_state_set().contains(Atspi.StateType.ENABLED):
            raise AssertionError("Read VIN once must stay disabled while disconnected")
        stage = "restore top viewport"
        scroll_view(window_id, deadline, down=False)
        wait_for_combo_labels(application, REQUIRED_TOP_COMBO_NAMES, deadline)
        interaction_deadline = time.monotonic() + INTERACTION_TIMEOUT_SECONDS
        stage = "focus synthetic demo button"
        send_tab_key()
        wait_for_button_state(
            application,
            START_DEMO_NAME,
            Atspi.StateType.FOCUSED,
            "keyboard focus",
            interaction_deadline,
        )
        stage = "activate synthetic demo"
        send_space_key()
        demo_reader = TransitionSnapshots(
            application, desktop, process, recoveries=TRANSITION_RECOVERIES,
        )
        application = wait_for_accessible_name(
            application,
            ACTIVE_DEMO_NAME,
            interaction_deadline,
            reader=demo_reader,
        )
        end_demo = wait_for_transition_button(
            application,
            END_DEMO_NAME,
            interaction_deadline,
            desktop=desktop,
            process=process,
            reader=demo_reader,
        )
        require_keyboard_focusable(end_demo, END_DEMO_NAME)
        # Expanded capability rows move both recorded selectors below the
        # first viewport. Verify each accessible combo in document order.
        active_controls_deadline = time.monotonic() + INTERACTION_TIMEOUT_SECONDS
        for name in REQUIRED_ACTIVE_COMBO_NAMES:
            stage = f"verify active combo box {name!r}"
            require_combo_labels_after_transition(
                application,
                {name},
                active_controls_deadline,
                reader=demo_reader,
                process=process,
                scroll_window=window_id,
            )
        sample_deadline = time.monotonic() + SAMPLE_RESPONSE_TIMEOUT_SECONDS
        stage = "find first accepted synthetic sample"
        wait_for_accepted_sample(
            application,
            window_id,
            1,
            sample_deadline,
            down=False,
            reader=demo_reader,
        )
        # The active demo inserts several rows before this button in the scroll view.
        # Search intermediate viewports instead of jumping past the button.
        stage = "find active sample button"
        wait_for_visible_name(
            application,
            window_id,
            READ_SAMPLE_NAME,
            sample_deadline,
            down=True,
            reader=demo_reader,
        )
        sample_button = wait_for_button(
            application,
            READ_SAMPLE_NAME,
            sample_deadline,
            enabled=True,
            reader=demo_reader,
        )
        require_keyboard_focusable(sample_button, READ_SAMPLE_NAME)
        sample_interaction_deadline = time.monotonic() + INTERACTION_TIMEOUT_SECONDS
        stage = "activate sample with keyboard"
        send_tab_key()
        focused_sample = wait_for_button_state(
            application,
            READ_SAMPLE_NAME,
            Atspi.StateType.FOCUSED,
            "keyboard focus",
            sample_interaction_deadline,
            reader=demo_reader,
        )
        if not focused_sample.get_state_set().contains(Atspi.StateType.ENABLED):
            raise AssertionError("focused synthetic sample button is not enabled")
        run_xdotool("key", "--clearmodifiers", "Return")
        sample_reader = TransitionSnapshots(
            demo_reader.application, desktop, process, recoveries=TRANSITION_RECOVERIES,
        )
        stage = "find second accepted synthetic sample"
        wait_for_accepted_sample(
            application,
            window_id,
            2,
            sample_interaction_deadline,
            down=False,
            reader=sample_reader,
        )
        stage = "final process liveness"
        if process.poll() is not None:
            raise RuntimeError(f"Slint preview exited during smoke: {process.returncode}")

        print(
            "AT-SPI smoke passed: labelled controls, disconnected readiness "
            "gate, keyboard focus, and Space/Enter activation "
            f"({len(named)} accessible nodes)"
        )
        return 0
    except Exception:
        process_state = process.poll()
        process_status = "running" if process_state is None else f"exited ({process_state})"
        registration_status = accessible_registration_status(
            desktop,
            process.pid,
            application,
        )
        print(
            "AT-SPI diagnostics: "
            f"stage={stage}; process={process_status}; window={window_status(window_id)}; "
            f"registration={registration_status}",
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
