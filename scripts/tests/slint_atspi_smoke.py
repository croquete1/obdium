#!/usr/bin/env python3
"""Check the Linux Slint preview's AT-SPI tree and keyboard flow."""

from __future__ import annotations

import os
import re
import subprocess
import sys
import time
import traceback
from pathlib import Path
from typing import Collection, Iterator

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
MANUAL_VIN_NAME = "Manual VIN (17 characters)"
CHECK_VIN_NAME = "Check VIN"
CATALOGUE_NAME = "Look up VIN"
SYNTHETIC_RPM_NAME = "1726 rpm (synthetic)"
ACTIVE_DEMO_NAME = "SYNTHETIC DEMO — no vehicle connected"
PRIVATE_ATSPI_BUS_ENV = "OBDIUM_PRIVATE_ATSPI_BUS"
WINDOW_TITLE = "OBDium | Slint preview"
INTERACTION_TIMEOUT_SECONDS = 8
DISCONNECTED_BANNER_NAME = "DISCONNECTED — no vehicle connected"
SYNTHETIC_HEADING_NAME = "SYNTHETIC EXAMPLES — not vehicle data"
NO_LIVE_RESULT_NAME = "No live result in this session."
# The workbench opens on the Live page (#131). Hidden pages are not exposed to
# AT-SPI, so every other control is verified on its own page after keyboard
# navigation instead of in one scrolling view.
REQUIRED_TEXT_NAMES = {
    "OBDium",
    "Core: initialized, disconnected",
    DISCONNECTED_BANNER_NAME,
    "Vehicle reads require a connected diagnostic session.",
    NO_LIVE_RESULT_NAME,
}
# Never exposed before the synthetic demo is explicitly started.
FORBIDDEN_STARTUP_NAMES = {
    ACTIVE_DEMO_NAME,
    SYNTHETIC_HEADING_NAME,
    SYNTHETIC_RPM_NAME,
    START_DEMO_NAME,
    READ_SAMPLE_NAME,
}
# Navigation button names; Ctrl+<page> selects each page (WorkbenchShortcutScope).
WORKBENCH_PAGES = {
    1: "Live data",
    2: "Diagnostics",
    3: "Vehicle and ECUs",
    4: "Synthetic demo",
    5: "Offline recordings",
    6: "Settings",
    7: "Read-only console",
}
RECORDING_IMPORT_NAME = "Import request recording…"
# Offline recordings: replay is local and read-only, never an adapter (#154).
REQUIRED_RECORDING_PAGE_NAMES = {
    "Offline recording summary",
    "Replay is local and read-only. It does not open an adapter. Each PID "
    "advances independently; no global recording chronology is reconstructed.",
    "No recording imported",
}
TAB_TRAVERSAL_LIMIT = 24
TAB_FOCUS_SETTLE_SECONDS = 0.4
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
        operation in {"get_child_count", "get_name", "get_role", "get_state_set"}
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


class ControlSnapshot:
    """Read role and state before the traversal loses the descendant's exact path."""

    def __init__(self, target: object, path: str, *, focus_only: bool = False) -> None:
        self.target = target
        self.tree_path = path
        self._role = None
        try:
            self._states = target.get_state_set()
        except GLib.Error as error:
            raise atspi_failure("get_state_set", path, error) from error
        if not focus_only or self._states.contains(Atspi.StateType.FOCUSED):
            try:
                self._role = target.get_role()
            except GLib.Error as error:
                raise atspi_failure("get_role", path, error) from error

    def get_role(self) -> Atspi.Role:
        if self._role is None:
            raise RuntimeError("The requested role was not part of this focus observation")
        return self._role

    def get_state_set(self) -> Atspi.StateSet:
        return self._states


def named_nodes(
    application: object,
    *,
    controls: Collection[str] | None = (),
    focus_target: str | None = None,
) -> list[tuple[str, object]]:
    try:
        application.clear_cache()
    except GLib.Error as error:
        raise atspi_failure("clear_cache", "application", error) from error

    # Resolve each subtree before fetching its siblings. A queued proxy can
    # already be defunct by the time a changing page has been enumerated.
    named: list[tuple[int, str, object]] = []

    def visit(node: object, depth: int, path: str) -> None:
        if len(named) >= MAX_TREE_NODES:
            raise RuntimeError("AT-SPI tree exceeded the 256-node smoke-test limit")
        try:
            name = node.get_name() or ""
        except GLib.Error as error:
            raise atspi_failure("get_name", path, error) from error
        # None captures every control (including unlabelled focus targets).
        # An empty collection requests only names and leaves live nodes untouched.
        if focus_target is not None:
            # One traversal per key. Keep every state including unlabelled
            # focus stops, and the role of the focused and target nodes.
            value = ControlSnapshot(node, path, focus_only=name != focus_target)
        else:
            value = ControlSnapshot(node, path) if controls is None or name in controls else node
        named.append((depth, name, value))
        if depth < MAX_TREE_DEPTH:
            for index, child in children_of(node, path):
                visit(child, depth + 1, f"{path}/{index}")

    visit(application, 0, "application")
    # Keep the original breadth-first order for consumers of the snapshot.
    named.sort(key=lambda entry: entry[0])
    return [(name, value) for _, name, value in named]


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
        self.focus_changes: FocusChanges | None = None

    def read(
        self, deadline: float, *, controls: Collection[str] | None = (), focus_target: str | None = None,
    ) -> list[tuple[str, object]]:
        # Bounded: at most `recoveries` fresh traversals of the same live
        # process within the same deadline (#184). No actions, scroll or
        # deadline reset; any other failure propagates unchanged.
        while True:
            try:
                observed = named_nodes(self.application, controls=controls, focus_target=focus_target)
                if self.process.poll() is not None:
                    raise RuntimeError("Slint exited during the AT-SPI observation")
                if time.monotonic() >= deadline:
                    raise TimeoutError("AT-SPI observation exceeded the transition deadline")
                return observed
            except DefunctDescendantError as failure:
                if (
                    self.remaining <= 0
                    or self.process.poll() is not None
                    or time.monotonic() >= deadline
                ):
                    raise
                fresh = find_registered_application(self.desktop, self.process.pid)
                if (
                    fresh is None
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
    *,
    controls: Collection[str] | None = None,
    focus_target: str | None = None,
) -> list[tuple[str, object]]:
    if reader is None:
        return named_nodes(application)
    return reader.read(deadline, controls=controls, focus_target=focus_target)


def require_combo_labels(
    application: object,
    required: set[str],
    *,
    reader: TransitionSnapshots | None = None,
    deadline: float = 0.0,
) -> None:
    named = read_names(application, deadline, reader, controls=required)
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


def require_workbench_landmarks(named: list[tuple[str, object]]) -> None:
    # AccessKit maps both navigation and main to the same AT-SPI role.
    for name in ("Main navigation", "Main content"):
        nodes = [node for label, node in named if label == name]
        if len(nodes) != 1:
            raise AssertionError(f"Expected one {name!r} landmark, found {len(nodes)}")
        if _role_for_named_node(nodes[0], name) != Atspi.Role.LANDMARK:
            raise AssertionError(f"{name!r} is not exposed as an AT-SPI landmark")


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
        named = read_names(application, deadline, reader, controls={name})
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
        observed_names = {name for name, _ in read_names(application, deadline, reader, controls=()) if name}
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
            for current, node in read_names(application, deadline, reader, controls={name})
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
        fresh = find_registered_application(desktop, process.pid)
        if (
            fresh is None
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


def verify_language_popup(
    selector: ControlSnapshot, reader: TransitionSnapshots, deadline: float,
) -> None:
    """Open and dismiss without choosing a language or repeating an action."""
    options = {"English", "Português (Portugal)"}
    for opening in (True, False):
        require_keyboard_focusable(selector, "Language")
        control = selector.target
        if (
            not selector.get_state_set().contains(Atspi.StateType.ENABLED)
            or control.get_process_id() != reader.process.pid
            or control.get_n_actions() != 1
            or control.get_localized_name(0) != "click"
        ):
            raise AssertionError("Expected the enabled Language selector's single click action")
        if reader.process.poll() is not None or time.monotonic() >= deadline:
            raise RuntimeError("Language selector is no longer available")
        if not control.do_action(0):
            raise AssertionError("Language selector refused its default action")

        while time.monotonic() < deadline:
            named = reader.read(deadline, controls=options | {"Language"})
            selectors = [
                node for name, node in named
                if name == "Language" and node.get_role() == Atspi.Role.COMBO_BOX
            ]
            entries = [
                (name, node) for name, node in named
                if name in options and node.get_role() == Atspi.Role.LIST_ITEM
            ]
            if len(selectors) > 1 or len(entries) != len({name for name, _ in entries}):
                raise AssertionError("Duplicate language selector or option")
            if len(selectors) == 1:
                selector = selectors[0]
                if opening and len(entries) == len(options):
                    selected = [
                        name for name, node in entries
                        if node.get_state_set().contains(Atspi.StateType.SELECTED)
                    ]
                    if selected != ["English"]:
                        raise AssertionError("Opening the list changed the selected language")
                    break
                if (
                    not opening and not entries
                    and selector.get_state_set().contains(Atspi.StateType.FOCUSED)
                ):
                    break
            time.sleep(0.05)
        else:
            raise TimeoutError("Language list or focus did not reach the requested state")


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
            for current, node in read_names(application, deadline, reader, controls={name})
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
        names = {current for current, _ in read_names(application, deadline, reader, controls=()) if current}
        if name in names:
            return reader.application
        time.sleep(0.05)
    raise TimeoutError(f"AT-SPI tree did not expose {name!r}")


def send_key(keysym: str) -> None:
    try:
        subprocess.run(
            ["xdotool", "key", "--clearmodifiers", keysym],
            check=True,
            capture_output=True,
            text=True,
            timeout=5,
        )
    except (OSError, subprocess.SubprocessError) as error:
        raise RuntimeError(f"could not send {keysym} to the focused Slint preview") from error


def focused_names(named: list[tuple[str, object]]) -> set[tuple[str, object]]:
    focused = set()
    for name, node in named:
        if node.get_state_set().contains(Atspi.StateType.FOCUSED):
            focused.add((name, node.get_role()))
    return focused


def navigate_to_page(
    application: object,
    page: int,
    deadline: float,
    *,
    desktop: object,
    process: subprocess.Popen[bytes],
) -> TransitionSnapshots:
    """Select a workbench page with its keyboard shortcut and prove the result.

    Exactly one navigation toggle button per page; the selected one is focused
    and pressed (AT-SPI's state for `accessible-checked` on a toggle button),
    every other one is not pressed, and the page heading label is exposed.
    """
    send_key(f"ctrl+{page}")
    reader = TransitionSnapshots(
        application, desktop, process, recoveries=TRANSITION_RECOVERIES,
    )
    expected = WORKBENCH_PAGES[page]
    last_state = "no snapshot"
    while time.monotonic() < deadline:
        if process.poll() is not None:
            raise RuntimeError("Slint preview exited during page navigation")
        named = read_names(reader.application, deadline, reader, controls=WORKBENCH_PAGES.values())
        navigation = {
            name: [
                node
                for current, node in named
                if current == name and node.get_role() == Atspi.Role.TOGGLE_BUTTON
            ]
            for name in WORKBENCH_PAGES.values()
        }
        duplicated = sorted(name for name, nodes in navigation.items() if len(nodes) > 1)
        if duplicated:
            raise AssertionError(f"AT-SPI exposed duplicate navigation buttons: {duplicated}")
        missing = sorted(name for name, nodes in navigation.items() if not nodes)
        if missing:
            raise AssertionError(f"AT-SPI navigation buttons are missing: {missing}")
        states = {name: nodes[0].get_state_set() for name, nodes in navigation.items()}
        pressed = sorted(
            name for name, state in states.items() if state.contains(Atspi.StateType.PRESSED)
        )
        heading = [
            node
            for current, node in named
            if current == expected and node.get_role() == Atspi.Role.LABEL
        ]
        if (
            pressed == [expected]
            and states[expected].contains(Atspi.StateType.FOCUSED)
            and len(heading) == 1
        ):
            return reader
        last_state = f"pressed={pressed}; headings={len(heading)}"
        time.sleep(0.05)
    raise TimeoutError(f"Ctrl+{page} did not select the {expected!r} page ({last_state})")


class FocusChanges:
    """Intermediate focus stops cannot activate anything or prove success."""

    event_type = "object:state-changed:focused"

    def __init__(self, reader: TransitionSnapshots) -> None:
        self.reader = reader
        self.source = None
        self.listener = Atspi.EventListener.new(self.observe)

    def observe(self, event, *unused) -> None:
        if event.detail1:
            self.source = event.source

    def __enter__(self) -> None:
        if self.listener.register_with_app(self.event_type, None, self.reader.application):
            self.reader.focus_changes = self

    def __exit__(self, *_exc) -> None:
        if self.reader.focus_changes is self:
            self.reader.focus_changes = None
            self.listener.deregister(self.event_type)
        self.listener = None

    def intermediate(self, target: str, deadline: float) -> set[tuple[str, object]] | None:
        # Only skip a whole-tree read when the same live application
        # confirms focus on a different control. Queued or unavailable
        # events always fall back to a fresh, bounded tree observation.
        context = GLib.MainContext.default()
        while context.pending() and time.monotonic() < deadline:
            context.iteration(False)
        source = self.source
        self.source = None
        if source is None or self.reader.process.poll() is not None or time.monotonic() >= deadline:
            return None
        try:
            if not hasattr(source, "clear_cache_single"):
                return None
            source.clear_cache_single()
            if source.get_process_id() != self.reader.process.pid:
                return None
            name = source.get_name() or ""
            if name != target and source.get_state_set().contains(Atspi.StateType.FOCUSED):
                return {(name, source.get_role())}
        except GLib.Error:
            return None
        return None


def tab_until_focused(
    application: object,
    name: str,
    deadline: float,
    *,
    reader: TransitionSnapshots,
    backwards: bool = False,
    role: Atspi.Role | None = None,
    initial_focus: set[tuple[str, object]] | None = None,
) -> object:
    """Move focus to a named control without activating it."""
    if role is None:
        role = Atspi.Role.PUSH_BUTTON
    # The settled snapshot from the previous key is the next baseline.
    # Only keep the names, never a proxy to an old button.
    before = initial_focus
    if before is None:
        before = focused_names(read_names(application, deadline, reader, focus_target=name))
    for _ in range(TAB_TRAVERSAL_LIMIT):
        if time.monotonic() >= deadline:
            break
        send_key("shift+Tab" if backwards else "Tab")
        settle = min(deadline, time.monotonic() + TAB_FOCUS_SETTLE_SECONDS)
        events = reader.focus_changes
        if events:
            intermediate = events.intermediate(name, settle)
            if intermediate and intermediate != before:
                before = intermediate
                continue
        while True:
            named = read_names(application, deadline, reader, focus_target=name)
            matches = [
                node
                for current, node in named
                if current == name and node.get_role() == role
            ]
            if len(matches) > 1:
                raise DuplicateButtonError(f"AT-SPI exposed duplicate controls named {name!r}")
            if matches and matches[0].get_state_set().contains(Atspi.StateType.FOCUSED):
                return matches[0]
            after = focused_names(named)
            if after != before or time.monotonic() >= settle:
                before = after
                break
            time.sleep(0.03)
    raise TimeoutError(
        f"keyboard focus did not reach {name!r} within {TAB_TRAVERSAL_LIMIT} Tab presses"
    )


def require_absent_names(
    named: list[tuple[str, object]], forbidden: set[str], context: str,
) -> None:
    present = sorted(forbidden & {name for name, _ in named if name})
    if present:
        raise AssertionError(f"{context}: AT-SPI exposed forbidden names {present}")


def require_single_button(
    named: list[tuple[str, object]], name: str, *, enabled: bool,
) -> object:
    buttons = [
        node
        for current, node in named
        if current == name and node.get_role() == Atspi.Role.PUSH_BUTTON
    ]
    if len(buttons) != 1:
        raise AssertionError(f"AT-SPI must expose one {name!r} button; found {len(buttons)}")
    if buttons[0].get_state_set().contains(Atspi.StateType.ENABLED) != enabled:
        state = "enabled" if enabled else "disabled"
        raise AssertionError(f"{name!r} must be {state} here")
    return buttons[0]


def workspace_state(
    reader: TransitionSnapshots, deadline: float, *expected: str, target: str | None = None,
) -> list[tuple[str, object]]:
    """One owned snapshot must contain every label and the focus baseline for the next key."""
    required = set(expected)
    if target is not None:
        required.add(target)
    while time.monotonic() < deadline:
        entries = read_names(reader.application, deadline, reader, controls=(), focus_target=target)
        if required.issubset({name for name, _ in entries}):
            return entries
        time.sleep(0.03)
    raise TimeoutError(f"AT-SPI did not present {sorted(required)!r} together")


def activate_workspace_button(
    window_id: str, reader: TransitionSnapshots, deadline: float, name: str, *,
    backwards: bool = False, visible: tuple[str, ...] = (),
) -> None:
    initial = None
    if visible:
        named = workspace_state(reader, deadline, *visible, target=name)
        button = require_single_button(named, name, enabled=True)
        initial = focused_names(named)
    else:
        button = wait_for_button(reader.application, name, deadline, enabled=True, reader=reader)
    require_keyboard_focusable(button, name)
    if not button.get_state_set().contains(Atspi.StateType.FOCUSED):
        tab_until_focused(
            reader.application, name, deadline, reader=reader, backwards=backwards, initial_focus=initial,
        )
    # Re-read the current focus before issuing Space. A stale focus must
    # never activate a different target, in particular a native picker.
    button = require_single_button(read_names(reader.application, deadline, reader, controls={name}), name, enabled=True)
    if not button.get_state_set().contains(Atspi.StateType.FOCUSED):
        raise AssertionError(f"Keyboard focus left {name!r} before activation")
    focus_window(window_id)
    send_space_key()


def exercise_timeline(window_id: str, reader: TransitionSnapshots, deadline: float) -> None:
    """Keyboard-only navigation on the private X11 display, with no file picker or adapter."""
    def activate(name: str) -> None:
        activate_workspace_button(window_id, reader, deadline, name)

    activate("Monitor timeline…")
    activate("Try an example")
    wait_for_accessible_name(reader.application, "Instant 1 of 29", deadline, reader=reader)
    named = read_names(reader.application, deadline, reader)
    require_single_button(named, "Previous instant", enabled=False)
    require_single_button(named, "Play", enabled=True)
    require_combo_labels(reader.application, {"Playback speed"}, reader=reader, deadline=deadline)
    activate("Next instant")
    wait_for_accessible_name(reader.application, "Instant 2 of 29", deadline, reader=reader)
    require_single_button(read_names(reader.application, deadline, reader), "Previous instant", enabled=True)


def exercise_file_map(window_id: str, reader: TransitionSnapshots, deadline: float) -> None:
    """Check both forms of the marker while the transport remains at two seconds."""
    activate_workspace_button(window_id, reader, deadline, "File map", backwards=True)

    def verify(*names: str) -> None:
        workspace_state(reader, deadline, "Paused · 00:02.000", *names)

    prefix = "Inspect the entire recording · Instant "
    first = prefix + "2 of 29 · 2 s"
    verify(first)
    focus_window(window_id)
    send_key("Page_Down")
    verify("Cursor · 10 s", "Go to instant · 10 s")
    send_key("Right")
    speed = "Expand Vehicle speed from CAN 7E9 · 010D · No reply"
    activate_workspace_button(
        window_id, reader, deadline, speed, backwards=True, visible=("Paused · 00:02.000", "Cursor · 12 s"),
    )
    verify(prefix + "7 of 29 · 12 s · CAN 7E9 · 010D", "Go to maximum · 46 s", "Go to minimum · 34 s")
    send_key("Escape")
    verify(speed, "Cursor · 12 s")
    send_key("Escape")
    wait_for_accessible_name(reader.application, "Instant 2 of 29", deadline, reader=reader)
    named = read_names(reader.application, deadline, reader, controls={"File map"})
    if not require_single_button(named, "File map", enabled=True).get_state_set().contains(Atspi.StateType.FOCUSED):
        raise AssertionError("Keyboard focus did not return to the file map button")


def exercise_cards(window_id: str, reader: TransitionSnapshots, deadline: float) -> None:
    """Hold only the second speed reading and reopen the same ECU's chart."""
    caption = "Search all cards by parameter, PID or ECU"
    target = "Vehicle speed · CAN 7E9 · 010D"

    tab_until_focused(reader.application, "Chart layout", deadline, reader=reader, role=Atspi.Role.COMBO_BOX)
    focus_window(window_id)
    send_key("End")
    named = workspace_state(reader, deadline, "Back to charts", "Hold · " + target, "Instant 2 of 29", target=caption)
    editors = [node for name, node in named if name == caption]
    if len(editors) != 1 or not editors[0].get_state_set().contains(Atspi.StateType.FOCUSED):
        raise AssertionError("The dashboard search must receive keyboard focus")
    for key in ("7", "e", "9"):
        send_key(key)
    name = "Hold · " + target
    filtered = workspace_state(reader, deadline, "1 of 6 cards", target=name)
    role = Atspi.Role.TOGGLE_BUTTON
    tab_until_focused(
        reader.application, name, deadline, reader=reader, role=role, initial_focus=focused_names(filtered),
    )
    controls = read_names(reader.application, deadline, reader, controls={name})
    buttons = [node for label, node in controls if label == name and node.get_role() == role]
    if len(buttons) != 1:
        raise AssertionError("Ambiguous hold control")
    states = buttons[0].get_state_set()
    if not states.contains(Atspi.StateType.FOCUSED) or not states.contains(Atspi.StateType.ENABLED):
        raise AssertionError("The hold action is unavailable")
    focus_window(window_id)
    send_space_key()
    activate_workspace_button(
        window_id, reader, deadline, "Open current chart · " + target,
        visible=("Release · " + target, target + " · 0 km/h · Held · 2 s", "Instant 2 of 29"),
    )
    chart = workspace_state(reader, deadline, "Instant 2 of 29", target="Chart layout")
    if ("Chart layout", Atspi.Role.COMBO_BOX) not in focused_names(chart):
        raise AssertionError("Focus did not return to chart layout after opening a card")


def exercise_time_pin(window_id: str, reader: TransitionSnapshots, deadline: float) -> None:
    """Compare two observed times without seeking the synthetic replay."""
    def verify(*names: str) -> None:
        workspace_state(reader, deadline, *names)

    def toggle(
        name: str, *visible: str, pressed: bool = False, backwards: bool = False, retained: bool = False,
    ) -> None:
        role = Atspi.Role.TOGGLE_BUTTON
        # Co-observe readings and focus. No input is sent between this
        # observation and using it as the starting point for Tab.
        named = workspace_state(reader, deadline, *visible, target=name)
        if not retained:
            tab_until_focused(
                reader.application, name, deadline, reader=reader, backwards=backwards, role=role,
                initial_focus=focused_names(named),
            )
            # Never activate a control using the snapshot from before Tab.
            named = read_names(reader.application, deadline, reader, controls={name})
        buttons = [node for label, node in named if label == name and node.get_role() == role]
        if len(buttons) != 1:
            raise AssertionError(f"Expected a single {name!r} toggle")
        states = buttons[0].get_state_set()
        if not states.contains(Atspi.StateType.FOCUSED) or not states.contains(Atspi.StateType.ENABLED):
            raise AssertionError(f"Lost focus or availability of {name!r}")
        if states.contains(Atspi.StateType.PRESSED) != pressed:
            raise AssertionError(f"Incorrect pressed state for {name!r}")
        focus_window(window_id)
        send_space_key()

    tab_until_focused(reader.application, "Chart layout", deadline, reader=reader, role=Atspi.Role.COMBO_BOX)
    labelled = read_names(reader.application, deadline, reader, controls={"Chart layout"})
    combos = [node for label, node in labelled if label == "Chart layout" and node.get_role() == Atspi.Role.COMBO_BOX]
    if len(combos) != 1 or not combos[0].get_state_set().contains(Atspi.StateType.FOCUSED):
        raise AssertionError("Focus left the chart selector before choosing Compare")
    focus_window(window_id)
    send_key("Down")
    toggle("Separate traces on the same time axis")
    activate_workspace_button(window_id, reader, deadline, "Inspect readings")
    toggle("Pin cursor time as reference A", "Cursor · 2 s", backwards=True)
    activate_workspace_button(
        window_id, reader, deadline, "Earlier comparison time", visible=("Clear time reference · A 2 s · Δt 0 s",),
    )
    position = ("Cursor · 0 s", "Instant 2 of 29")
    show = "Show interval statistics · A 2 s · Δt 2 s"
    hide = "Show lanes · A 2 s · Δt 2 s"
    clear = "Clear time reference · A 2 s · Δt 2 s"
    toggle(show, clear, *position)
    toggle(
        hide, *position,
        "Interval from A at 2 s to cursor at 0 s, including both endpoints",
        "Vehicle speed · CAN 7E8 · 010D · Min 0 · Mean 0 · Max 0 km/h · Samples 2 · Marked gaps 0",
        "Vehicle speed · CAN 7E9 · 010D · Min 0 · Mean 0 · Max 0 km/h · Samples 2 · Marked gaps 0",
        pressed=True, retained=True,
    )
    toggle(show, clear, *position, retained=True)
    action = "Inspect interval for Vehicle speed from CAN 7E9"
    activate_workspace_button(window_id, reader, deadline, action, backwards=True, visible=(hide, *position))
    # Both samples are genuine zeros. A tied extremum retains the most
    # recent timestamp, even with the cursor to the left of the pin.
    verify(
        hide, clear, *position, "Back to interval table", "Sample mean 0",
        "Min 0 · Last occurrence at 2 s", "Max 0 · Last occurrence at 2 s",
        "A · 0 km/h", "Cursor · 0 km/h", "Δ 0 km/h",
    )
    probe = "Inspect interval samples · 3 · CAN 7E9 · 010D · km/h · "
    latest = probe + "2/2 · 2 s · 0 km/h"
    earliest = probe + "1/2 · 0 s · 0 km/h"
    tab_until_focused(reader.application, latest, deadline, reader=reader, backwards=True, role=Atspi.Role.SLIDER)
    send_key("Home")
    verify(hide, clear, earliest, *position)
    send_key("Right")
    verify(hide, clear, latest, *position)
    send_key("Escape")
    verify(hide, clear, "Back to interval table", *position)
    send_key("Escape")
    toggle(hide, clear, action, *position, pressed=True)
    toggle(clear, show, *position, pressed=True, backwards=True)
    verify("Pin cursor time as reference A", *position)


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

        stage = "read initial accessibility tree (Live page)"
        named = named_nodes(application)
        names = {name for name, _ in named if name}
        missing_names = REQUIRED_TEXT_NAMES - names
        if missing_names:
            raise AssertionError(f"AT-SPI tree is missing text names: {sorted(missing_names)}")
        require_workbench_landmarks(named)
        require_absent_names(named, FORBIDDEN_STARTUP_NAMES, "startup")
        require_combo_labels(application, {"Live parameter"})
        require_combo_labels(application, REQUIRED_BOTTOM_COMBO_NAMES)
        focus_window(window_id)

        stage = "navigate to Diagnostics with Ctrl+2"
        page_deadline = time.monotonic() + INTERACTION_TIMEOUT_SECONDS
        reader = navigate_to_page(
            application, 2, page_deadline, desktop=desktop, process=process,
        )
        application = reader.application
        require_combo_labels(application, {"DTC category"}, reader=reader, deadline=page_deadline)
        stage = "verify DTC export is unavailable without an observation"
        wait_for_visible_name(
            application, window_id, "Export DTCs to JSON", page_deadline, down=True, reader=reader,
        )
        require_single_button(
            read_names(application, page_deadline, reader), "Export DTCs to JSON", enabled=False,
        )
        stage = "verify disconnected local DTC search controls"
        search_fields = wait_for_visible_name(
            application, window_id, "DTC to look up", page_deadline, down=True, reader=reader,
        )
        entries = [
            node for node in search_fields
            if _role_for_named_node(node, "DTC to look up") == Atspi.Role.ENTRY
        ]
        if len(entries) != 1 or not entries[0].get_state_set().contains(Atspi.StateType.ENABLED):
            raise AssertionError("Expected one enabled local DTC search field")
        require_keyboard_focusable(entries[0], "DTC to look up")
        wait_for_visible_name(
            application, window_id, "Look up DTC", page_deadline, down=True, reader=reader,
        )
        require_single_button(
            read_names(application, page_deadline, reader), "Look up DTC", enabled=False,
        )

        stage = "verify readiness control is accessible and gated while disconnected"
        wait_for_visible_name(
            application, window_id, READINESS_BUTTON_NAME, page_deadline, down=True, reader=reader,
        )
        require_single_button(
            read_names(application, page_deadline, reader), READINESS_BUTTON_NAME, enabled=False,
        )

        stage = "verify readiness export is unavailable without an observation"
        wait_for_visible_name(
            application, window_id, "Export readiness to JSON", page_deadline, down=True, reader=reader,
        )
        require_single_button(
            read_names(application, page_deadline, reader), "Export readiness to JSON", enabled=False,
        )

        stage = "navigate to Vehicle and ECUs with Ctrl+3"
        page_deadline = time.monotonic() + INTERACTION_TIMEOUT_SECONDS
        reader = navigate_to_page(
            application, 3, page_deadline, desktop=desktop, process=process,
        )
        application = reader.application
        stage = "verify disconnected PID inventory gate"
        inventory_name = "Check PID support by ECU"
        wait_for_visible_name(
            application, window_id, inventory_name, page_deadline, down=True, reader=reader,
        )
        require_single_button(
            read_names(application, page_deadline, reader), inventory_name, enabled=False,
        )
        stage = "verify VIN control is accessible and gated while disconnected"
        wait_for_visible_name(
            application, window_id, VIN_BUTTON_NAME, page_deadline, down=True, reader=reader,
        )
        require_single_button(
            read_names(application, page_deadline, reader), VIN_BUTTON_NAME, enabled=False,
        )
        stage = "verify the offline VIN field is accessible without a connection"
        wait_for_visible_name(
            application, window_id, CHECK_VIN_NAME, page_deadline, down=True, reader=reader,
        )
        named = read_names(application, page_deadline, reader)
        entries = [
            node for name, node in named
            if name == MANUAL_VIN_NAME and node.get_role() == Atspi.Role.ENTRY
        ]
        if len(entries) != 1 or not entries[0].get_state_set().contains(Atspi.StateType.ENABLED):
            raise AssertionError("Expected one enabled manual VIN field")
        require_keyboard_focusable(entries[0], MANUAL_VIN_NAME)
        require_single_button(named, CHECK_VIN_NAME, enabled=False)
        require_single_button(named, "Clear input", enabled=False)
        stage = "verify the manual catalogue lookup starts disabled for empty input"
        wait_for_visible_name(
            application, window_id, CATALOGUE_NAME, page_deadline, down=True, reader=reader,
        )
        named = read_names(application, page_deadline, reader)
        require_single_button(named, CATALOGUE_NAME, enabled=False)
        if any(name == "Confirm installation" for name, _ in named):
            raise AssertionError("Catalogue installation offered without a lookup")

        stage = "navigate to Offline recordings with Ctrl+5"
        page_deadline = time.monotonic() + INTERACTION_TIMEOUT_SECONDS
        reader = navigate_to_page(
            application, 5, page_deadline, desktop=desktop, process=process,
        )
        application = reader.application
        stage = "verify offline recording page and import control (not activated)"
        named = read_names(application, page_deadline, reader)
        missing = REQUIRED_RECORDING_PAGE_NAMES - {name for name, _ in named if name}
        if missing:
            raise AssertionError(f"Offline recordings page is missing {sorted(missing)}")
        recording_import = require_single_button(named, RECORDING_IMPORT_NAME, enabled=True)
        require_keyboard_focusable(recording_import, RECORDING_IMPORT_NAME)
        require_single_button(named, "Compare next recorded VIN replies (0902)", enabled=False)
        require_absent_names(
            named, {SYNTHETIC_RPM_NAME, ACTIVE_DEMO_NAME}, "Offline recordings page",
        )

        stage = "navigate the monitor timeline and step once by keyboard"
        exercise_timeline(window_id, reader, time.monotonic() + INTERACTION_TIMEOUT_SECONDS)
        stage = "compare two replay times and clear the reference with the keyboard"
        with FocusChanges(reader):
            exercise_time_pin(window_id, reader, time.monotonic() + INTERACTION_TIMEOUT_SECONDS)
        stage = "inspect a missing reply on the file map and return to the paused timeline"
        exercise_file_map(window_id, reader, time.monotonic() + INTERACTION_TIMEOUT_SECONDS)
        stage = "hold one card and restore its ECU chart"
        with FocusChanges(reader):
            exercise_cards(window_id, reader, time.monotonic() + INTERACTION_TIMEOUT_SECONDS)
        application = reader.application

        stage = "verify read-only console access with Ctrl+7"
        page_deadline = time.monotonic() + INTERACTION_TIMEOUT_SECONDS
        reader = navigate_to_page(
            application, 7, page_deadline, desktop=desktop, process=process,
        )
        application = reader.application
        named = read_names(application, page_deadline, reader)
        codes = [
            node for name, node in named
            if name == "Read code" and node.get_role() == Atspi.Role.ENTRY
        ]
        if len(codes) != 1 or not codes[0].get_state_set().contains(Atspi.StateType.ENABLED):
            raise AssertionError("Expected one enabled read code field")
        require_keyboard_focusable(codes[0], "Read code")
        require_single_button(named, "Run one read", enabled=False)

        stage = "navigate to Settings with Ctrl+6"
        page_deadline = time.monotonic() + INTERACTION_TIMEOUT_SECONDS
        reader = navigate_to_page(
            application, 6, page_deadline, desktop=desktop, process=process,
        )
        application = reader.application
        stage = "open the connection form on the local Settings page with Shift+Tab and Space"
        require_absent_names(
            read_names(application, page_deadline, reader),
            REQUIRED_BOTTOM_COMBO_NAMES | {"Disconnect adapter", "Cancel operation and close session"},
            "idle Settings before expanding the form",
        )
        activate_workspace_button(window_id, reader, page_deadline, "Show connection panel", backwards=True)
        application = wait_for_accessible_name(
            reader.application, "Hide connection panel", page_deadline, reader=reader,
        )
        require_combo_labels(application, REQUIRED_BOTTOM_COMBO_NAMES, reader=reader, deadline=page_deadline)
        stage = "verify language selector accessibility"
        language_nodes = wait_for_visible_name(
            application, window_id, "Language", page_deadline, down=True, reader=reader,
        )
        language_combos = [
            node
            for node in language_nodes
            if _role_for_named_node(node, "Language") == Atspi.Role.COMBO_BOX
        ]
        if len(language_combos) != 1:
            raise AssertionError("AT-SPI must expose exactly one Language combo box")
        stage = "open and dismiss the language selector without changing the selection"
        verify_language_popup(language_combos[0], reader, page_deadline)
        application = reader.application
        stage = "verify connection combo boxes stay exposed after dismissing the language popup"
        require_combo_labels(
            application, REQUIRED_BOTTOM_COMBO_NAMES, reader=reader, deadline=page_deadline,
        )

        stage = "collapse the form without changing the selected language or adapter"
        activate_workspace_button(window_id, reader, page_deadline, "Hide connection panel", backwards=True)
        application = wait_for_accessible_name(
            reader.application, "Show connection panel", page_deadline, reader=reader,
        )
        require_absent_names(
            read_names(application, page_deadline, reader), REQUIRED_BOTTOM_COMBO_NAMES, "collapsed Settings",
        )
        stage = "verify display unit selectors and unchanged settings"
        for label in (
            "Speed unit", "Temperature unit", "Distance unit", "Torque unit",
            "Pressure unit", "Fuel flow unit",
        ):
            unit_nodes = wait_for_visible_name(
                application, window_id, label, page_deadline, down=True, reader=reader,
            )
            selectors = [
                node for node in unit_nodes
                if _role_for_named_node(node, label) == Atspi.Role.COMBO_BOX
            ]
            if len(selectors) != 1:
                raise AssertionError(f"Expected one labelled {label} combo box")
            require_keyboard_focusable(selectors[0], label)
        wait_for_visible_name(
            application, window_id, "Save display units", page_deadline, down=True, reader=reader,
        )
        named = read_names(application, page_deadline, reader)
        require_single_button(named, "Save display units", enabled=False)

        stage = "verify restore confirmation name and role"
        restore_name = (
            "Confirm restore. I understand that restoring replaces the current preference snapshot"
        )
        restore_nodes = wait_for_visible_name(
            application, window_id, restore_name, page_deadline, down=True, reader=reader,
        )
        if len(restore_nodes) != 1 or _role_for_named_node(restore_nodes[0], restore_name) != Atspi.Role.CHECK_BOX:
            raise AssertionError("Expected one labelled restore confirmation checkbox")

        stage = "navigate to Synthetic demo with Ctrl+4"
        interaction_deadline = time.monotonic() + INTERACTION_TIMEOUT_SECONDS
        reader = navigate_to_page(
            application, 4, interaction_deadline, desktop=desktop, process=process,
        )
        application = reader.application
        named = read_names(application, interaction_deadline, reader)
        require_absent_names(
            named, {ACTIVE_DEMO_NAME, SYNTHETIC_HEADING_NAME, SYNTHETIC_RPM_NAME},
            "demo page before activation",
        )
        start = require_single_button(named, START_DEMO_NAME, enabled=True)
        require_single_button(named, READ_SAMPLE_NAME, enabled=False)
        require_keyboard_focusable(start, START_DEMO_NAME)
        stage = "focus synthetic demo button with Tab"
        tab_until_focused(application, START_DEMO_NAME, interaction_deadline, reader=reader)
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
        stage = "verify the synthetic value is labelled as synthetic"
        named = read_names(application, sample_deadline, demo_reader, controls=())
        visible = {name for name, _ in named if name}
        for required in (SYNTHETIC_HEADING_NAME, ACTIVE_DEMO_NAME, "Engine speed"):
            if required not in visible:
                raise AssertionError(f"synthetic sample shown without {required!r}")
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
        stage = "focus sample button with Tab"
        focused_sample = tab_until_focused(
            application, READ_SAMPLE_NAME, sample_interaction_deadline, reader=demo_reader,
        )
        if not focused_sample.get_state_set().contains(Atspi.StateType.ENABLED):
            raise AssertionError("focused synthetic sample button is not enabled")
        stage = "activate sample with keyboard"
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
        application = sample_reader.application

        stage = "return to Live data with Ctrl+1"
        page_deadline = time.monotonic() + INTERACTION_TIMEOUT_SECONDS
        reader = navigate_to_page(
            application, 1, page_deadline, desktop=desktop, process=process,
        )
        application = reader.application
        named = read_names(application, page_deadline, reader)
        visible = {name for name, _ in named if name}
        # The demo stays active and labelled on every page; its samples never
        # become live results and no synthetic value is shown on the Live page.
        for required in (ACTIVE_DEMO_NAME, SYNTHETIC_HEADING_NAME, NO_LIVE_RESULT_NAME):
            if required not in visible:
                raise AssertionError(f"Live page during the demo is missing {required!r}")
        require_absent_names(
            named, {SYNTHETIC_RPM_NAME, DISCONNECTED_BANNER_NAME}, "Live page during the demo",
        )

        stage = "final process liveness"
        if process.poll() is not None:
            raise RuntimeError(f"Slint preview exited during smoke: {process.returncode}")

        print(
            "AT-SPI smoke passed: all seven workbench pages via Ctrl+1..7, labelled "
            "controls, disconnected gates, Tab focus, Space/Enter activation, "
            "two synthetic samples, timed replay comparison and reference, labelled return to Live "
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
