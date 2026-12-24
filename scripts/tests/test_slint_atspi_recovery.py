"""Unit tests for the bounded AT-SPI snapshot recovery (#184).

The smoke harness needs PyGObject and a live AT-SPI bus; these tests replace
`gi` with a minimal stand-in so the classifier and the recovery bound run in
the governance job without graphical dependencies.
"""

from __future__ import annotations

import importlib.util
import inspect
import sys
import time
import types
import unittest
from unittest.mock import patch
from pathlib import Path

SCRIPT = Path(__file__).with_name("slint_atspi_smoke.py")


class _GLibError(Exception):
    def __init__(self, domain: str, code: int, message: str) -> None:
        super().__init__(message)
        self.domain = domain
        self.code = code
        self.message = message


def _load_smoke_module() -> types.ModuleType:
    gi = types.ModuleType("gi")
    gi.require_version = lambda *_args: None
    repository = types.ModuleType("gi.repository")
    repository.GLib = types.SimpleNamespace(Error=_GLibError)
    repository.Atspi = types.SimpleNamespace(
        Role=types.SimpleNamespace(
            PUSH_BUTTON="push-button", TOGGLE_BUTTON="toggle-button",
            LABEL="label", COMBO_BOX="combo-box", LANDMARK="landmark",
        ),
        StateType=types.SimpleNamespace(
            FOCUSED="focused", PRESSED="pressed", ENABLED="enabled", FOCUSABLE="focusable",
        ),
    )
    gi.repository = repository
    saved = {name: sys.modules.get(name) for name in ("gi", "gi.repository")}
    sys.modules["gi"] = gi
    sys.modules["gi.repository"] = repository
    try:
        spec = importlib.util.spec_from_file_location("slint_atspi_smoke_under_test", SCRIPT)
        module = importlib.util.module_from_spec(spec)
        assert spec.loader is not None
        spec.loader.exec_module(module)
        return module
    finally:
        for name, previous in saved.items():
            if previous is None:
                sys.modules.pop(name, None)
            else:
                sys.modules[name] = previous


smoke = _load_smoke_module()


class _Node:
    def __init__(self, name: str = "", children: list | None = None, count: int | None = None):
        self.name = name
        self.children = children or []
        self.count = count

    def get_child_count(self) -> int:
        return len(self.children) if self.count is None else self.count

    def get_child_at_index(self, index: int):
        return self.children[index]

    def get_name(self) -> str:
        return self.name

    def clear_cache(self) -> None:
        pass


class _Process:
    pid = 4242

    def __init__(self, alive: bool = True) -> None:
        self.alive = alive

    def poll(self):
        return None if self.alive else 0


class _Desktop:
    """Returns a freshly registered application for each lookup."""

    def __init__(self, fresh_apps: list) -> None:
        self.fresh_apps = list(fresh_apps)

    def get_child_count(self) -> int:
        return 1

    def get_child_at_index(self, _index: int):
        app = self.fresh_apps.pop(0) if self.fresh_apps else None
        if app is not None:
            app.get_process_id = lambda: _Process.pid
        return app


def _defunct_tree() -> _Node:
    # application -> window (application/0) -> removed descendant (-1 count)
    return _Node("app", [_Node("window", [_Node("gone", count=-1)])])


def _healthy_tree() -> _Node:
    return _Node("app", [_Node("window", [_Node("OBDium")])])


class ChildCountClassifierTests(unittest.TestCase):
    def test_minus_one_under_the_window_is_a_defunct_descendant(self):
        with self.assertRaises(smoke.DefunctDescendantError):
            list(smoke.children_of(_Node(count=-1), "application/0/3"))

    def test_other_negative_or_oversized_counts_stay_fatal(self):
        for path, count in (
            ("application", -1),
            ("application/0/3", -2),
            ("application/0/3", smoke.MAX_TREE_NODES + 1),
        ):
            with self.subTest(path=path, count=count):
                with self.assertRaises(RuntimeError) as raised:
                    list(smoke.children_of(_Node(count=count), path))
                self.assertNotIsInstance(raised.exception, smoke.DefunctDescendantError)


class TransitionRecoveryBoundTests(unittest.TestCase):
    def _reader(self, application, fresh_apps, recoveries, alive=True):
        return smoke.TransitionSnapshots(
            application, _Desktop(fresh_apps), _Process(alive), recoveries=recoveries,
        )

    def test_active_combos_share_snapshot_recovery_without_scrolling(self):
        first, second = smoke.REQUIRED_ACTIVE_COMBO_NAMES
        combo_role = object()
        combo = _Node(first)
        combo.get_role = lambda: combo_role
        fresh = _Node("app", [_Node("window", [combo])])
        initial = _defunct_tree()
        reader = self._reader(initial, [fresh, _healthy_tree()], recoveries=1)
        with (
            patch.object(smoke.Atspi, "Role", types.SimpleNamespace(COMBO_BOX=combo_role), create=True),
            patch.object(smoke, "scroll_view") as scroll,
            patch.object(smoke.time, "monotonic", side_effect=[1.0] * 100),
        ):
            smoke.require_combo_labels_after_transition(
                initial, {first}, 2.0, reader=reader, process=reader.process, scroll_window="synthetic",
            )
            self.assertEqual(reader.remaining, 0)
            # The replacement tree also becomes stale before the next control.
            combo.count = -1
            with self.assertRaises(smoke.DefunctDescendantError):
                smoke.require_combo_labels_after_transition(
                    initial, {second}, 2.0, reader=reader, process=reader.process, scroll_window="synthetic",
                )
            scroll.assert_not_called()

    def test_active_combo_rejects_matching_text_with_wrong_role(self):
        name = smoke.REQUIRED_ACTIVE_COMBO_NAMES[0]
        label = _Node(name)
        label.get_role = lambda: "label"
        app = _Node("app", [_Node("window", [label])])
        reader = self._reader(app, [], recoveries=1)
        with (
            patch.object(smoke.Atspi, "Role", types.SimpleNamespace(COMBO_BOX="combo"), create=True),
            patch.object(smoke, "scroll_view") as scroll,
            patch.object(smoke.time, "monotonic", side_effect=[1.0] * 100),
        ):
            with self.assertRaisesRegex(AssertionError, name):
                smoke.require_combo_labels_after_transition(
                    app, {name}, 2.0, reader=reader, process=reader.process, scroll_window="synthetic",
                )
            steps = sum(call.kwargs["steps"] for call in scroll.call_args_list)
            self.assertEqual(steps, smoke.SCROLL_STEP_COUNT)
            self.assertEqual(reader.remaining, 1)

    def test_recovers_from_repeated_invalidation_within_the_bound(self):
        reader = self._reader(
            _defunct_tree(), [_defunct_tree(), _defunct_tree(), _healthy_tree()], recoveries=3,
        )
        names = [name for name, _ in reader.read(deadline=float("inf"))]
        self.assertIn("OBDium", names)
        self.assertEqual(reader.remaining, 0)

    def test_invalidation_beyond_the_bound_propagates(self):
        reader = self._reader(
            _defunct_tree(), [_defunct_tree(), _defunct_tree()], recoveries=2,
        )
        with self.assertRaises(smoke.DefunctDescendantError):
            reader.read(deadline=float("inf"))
        self.assertEqual(reader.remaining, 0)

    def test_no_recovery_when_the_process_has_exited(self):
        reader = self._reader(_defunct_tree(), [_healthy_tree()], recoveries=3, alive=False)
        with self.assertRaises(smoke.DefunctDescendantError):
            reader.read(deadline=float("inf"))
        self.assertEqual(reader.remaining, 3)

    def test_no_recovery_to_missing_or_unregistered_application(self):
        for fresh in (None, _Node("app", [])):
            with self.subTest(fresh=fresh):
                reader = self._reader(_defunct_tree(), [fresh], recoveries=3)
                with self.assertRaises(smoke.DefunctDescendantError):
                    reader.read(deadline=float("inf"))
                self.assertEqual(reader.remaining, 3)

    def test_no_recovery_after_the_deadline(self):
        reader = self._reader(_defunct_tree(), [_healthy_tree()], recoveries=3)
        with self.assertRaises(smoke.DefunctDescendantError):
            reader.read(deadline=0.0)
        self.assertEqual(reader.remaining, 3)

    def test_unrelated_failures_are_not_recovered(self):
        reader = self._reader(_Node("app", count=smoke.MAX_TREE_NODES + 1), [_healthy_tree()], recoveries=3)
        with self.assertRaises(RuntimeError) as raised:
            reader.read(deadline=float("inf"))
        self.assertNotIsInstance(raised.exception, smoke.DefunctDescendantError)
        self.assertEqual(reader.remaining, 3)


class ComboScrollSearchTests(unittest.TestCase):
    """The bounded combo search must call scroll_view with its real signature."""

    def test_scroll_search_matches_the_scroll_view_signature(self):
        signature = inspect.signature(smoke.scroll_view)
        calls = []
        reads = {"count": 0}

        def strict_scroll(*args, **kwargs):
            signature.bind(*args, **kwargs)
            calls.append(kwargs)

        def fake_require(application, required, *, reader, deadline):
            reads["count"] += 1
            if reads["count"] < 2:
                raise AssertionError("combo below the viewport")

        originals = (smoke.scroll_view, smoke.require_combo_labels)
        smoke.scroll_view, smoke.require_combo_labels = strict_scroll, fake_require
        try:
            smoke.require_combo_labels_after_transition(
                object(), {"Recorded DTC category"}, time.monotonic() + 2,
                reader=None, process=_Process(), scroll_window="0x1",
            )
        finally:
            smoke.scroll_view, smoke.require_combo_labels = originals
        self.assertEqual(len(calls), 1)
        self.assertTrue(calls[0]["down"])


class RegistrationReadinessTests(unittest.TestCase):
    def test_application_without_window_is_not_registered(self):
        desktop = _Desktop([_Node("app", [])])
        self.assertIsNone(smoke.find_registered_application(desktop, _Process.pid))

    def test_application_with_window_is_registered(self):
        app = _healthy_tree()
        self.assertIs(smoke.find_registered_application(_Desktop([app]), _Process.pid), app)

    def test_unqueryable_application_is_not_registered(self):
        app = _Node("app", [])

        def gone():
            raise _GLibError("atspi_error", 0, "The application no longer exists")

        app.get_child_count = gone
        self.assertIsNone(smoke.find_registered_application(_Desktop([app]), _Process.pid))


class _State:
    def __init__(self, states: set) -> None:
        self.states = states

    def contains(self, state) -> bool:
        return state in self.states


class _UiNode(_Node):
    def __init__(self, name: str, role, states: set | None = None, children: list | None = None):
        super().__init__(name, children)
        self.role = role
        self.states = set(states or ())

    def get_role(self):
        return self.role

    def get_state_set(self) -> _State:
        return _State(self.states)


class _FakeWorkbench:
    """Six navigation toggles, one page heading, and Tab focus order."""

    def __init__(self, focus_order: list[str], *, ignore_shortcuts: bool = False) -> None:
        self.keys: list[str] = []
        self.page = 1
        self.ignore_shortcuts = ignore_shortcuts
        role = smoke.Atspi.Role
        self.navigation = {
            page: _UiNode(name, role.TOGGLE_BUTTON, {"enabled", "focusable"})
            for page, name in smoke.WORKBENCH_PAGES.items()
        }
        self.buttons = {
            name: _UiNode(name, role.PUSH_BUTTON, {"enabled", "focusable"})
            for name in focus_order
        }
        self.focus_order = focus_order
        self.focus_index = -1
        self.heading = _UiNode("", role.LABEL, {"enabled"})
        self.window = _UiNode("window", role.LABEL)
        self.application = _UiNode("app", role.LABEL, children=[self.window])
        self._render()

    def _render(self) -> None:
        state = smoke.Atspi.StateType
        for page, node in self.navigation.items():
            node.states.discard(state.PRESSED)
            node.states.discard(state.FOCUSED)
            if page == self.page:
                node.states.add(state.PRESSED)
        for node in self.buttons.values():
            node.states.discard(state.FOCUSED)
        if self.focus_index < 0:
            self.navigation[self.page].states.add(state.FOCUSED)
        else:
            self.buttons[self.focus_order[self.focus_index]].states.add(state.FOCUSED)
        self.heading.name = smoke.WORKBENCH_PAGES[self.page]
        self.window.children = [
            *self.navigation.values(), self.heading, *self.buttons.values(),
        ]

    def send_key(self, keysym: str) -> None:
        self.keys.append(keysym)
        if keysym.startswith("ctrl+") and not self.ignore_shortcuts:
            self.page = int(keysym.removeprefix("ctrl+"))
            self.focus_index = -1
        elif keysym == "Tab":
            self.focus_index = (self.focus_index + 1) % len(self.focus_order)
        self._render()


class WorkbenchKeyboardPathTests(unittest.TestCase):
    def setUp(self) -> None:
        self._send_key = smoke.send_key

    def tearDown(self) -> None:
        smoke.send_key = self._send_key

    def _use(self, workbench: _FakeWorkbench) -> _FakeWorkbench:
        smoke.send_key = workbench.send_key
        return workbench

    def _navigate(self, workbench, page, deadline):
        return smoke.navigate_to_page(
            workbench.application, page, deadline,
            desktop=_Desktop([]), process=_Process(),
        )

    def test_shortcut_selects_page_with_focused_pressed_navigation_and_heading(self):
        workbench = self._use(_FakeWorkbench(["Start synthetic demo"]))
        self._navigate(workbench, 4, time.monotonic() + 1)
        self.assertEqual(workbench.keys, ["ctrl+4"])
        self.assertEqual(workbench.heading.name, "Synthetic demo")

    def test_shortcut_that_does_not_switch_page_times_out(self):
        workbench = self._use(_FakeWorkbench(["Start synthetic demo"], ignore_shortcuts=True))
        with self.assertRaises(TimeoutError):
            self._navigate(workbench, 4, time.monotonic() + 0.2)

    def test_two_pressed_navigation_buttons_never_count_as_selected(self):
        workbench = self._use(_FakeWorkbench(["Start synthetic demo"]))
        original = workbench._render

        def render_with_stale_selection() -> None:
            original()
            workbench.navigation[1].states.add(smoke.Atspi.StateType.PRESSED)

        workbench._render = render_with_stale_selection
        with self.assertRaises(TimeoutError):
            self._navigate(workbench, 4, time.monotonic() + 0.2)

    def test_duplicate_navigation_button_fails(self):
        workbench = self._use(_FakeWorkbench(["Start synthetic demo"]))
        original = workbench._render

        def render_with_duplicate() -> None:
            original()
            workbench.window.children.append(
                _UiNode("Diagnostics", smoke.Atspi.Role.TOGGLE_BUTTON, {"enabled"})
            )

        workbench._render = render_with_duplicate
        with self.assertRaises(AssertionError):
            self._navigate(workbench, 2, time.monotonic() + 1)

    def test_tab_moves_focus_to_the_button_without_activation(self):
        workbench = self._use(_FakeWorkbench(["List serial ports", "Start synthetic demo"]))
        reader = smoke.TransitionSnapshots(
            workbench.application, _Desktop([]), _Process(), recoveries=0,
        )
        smoke.tab_until_focused(
            workbench.application, "Start synthetic demo", time.monotonic() + 2, reader=reader,
        )
        self.assertEqual(workbench.keys, ["Tab", "Tab"])

    def test_tab_traversal_is_bounded(self):
        workbench = self._use(_FakeWorkbench(["List serial ports", "Connect selected adapter"]))
        reader = smoke.TransitionSnapshots(
            workbench.application, _Desktop([]), _Process(), recoveries=0,
        )
        with self.assertRaises(TimeoutError):
            smoke.tab_until_focused(
                workbench.application, "Start synthetic demo", time.monotonic() + 5,
                reader=reader,
            )
        self.assertEqual(workbench.keys, ["Tab"] * smoke.TAB_TRAVERSAL_LIMIT)


class WorkbenchSafetyAssertionTests(unittest.TestCase):
    def test_landmarks_require_distinct_names_and_correct_roles(self):
        role = smoke.Atspi.Role
        navigation = _UiNode("Main navigation", role.LANDMARK)
        content = _UiNode("Main content", role.LANDMARK)
        label = _UiNode("Main content", role.LABEL)
        for nodes, valid in (
            ([navigation, content], True),
            ([navigation], False),
            ([content], False),
            ([navigation, label], False),
            ([navigation, content, content], False),
        ):
            with self.subTest(nodes=nodes):
                named = smoke.named_nodes(_Node(children=nodes))
                if valid:
                    smoke.require_workbench_landmarks(named)
                else:
                    with self.assertRaises(AssertionError):
                        smoke.require_workbench_landmarks(named)

    def test_synthetic_names_are_forbidden_before_the_demo(self):
        named = [(smoke.SYNTHETIC_RPM_NAME, None), ("OBDium", None)]
        with self.assertRaises(AssertionError):
            smoke.require_absent_names(named, smoke.FORBIDDEN_STARTUP_NAMES, "startup")
        smoke.require_absent_names([("OBDium", None)], smoke.FORBIDDEN_STARTUP_NAMES, "startup")

    def test_startup_contract_keeps_demo_controls_and_values_hidden(self):
        for name in (
            smoke.ACTIVE_DEMO_NAME,
            smoke.SYNTHETIC_HEADING_NAME,
            smoke.SYNTHETIC_RPM_NAME,
            smoke.START_DEMO_NAME,
            smoke.READ_SAMPLE_NAME,
        ):
            self.assertIn(name, smoke.FORBIDDEN_STARTUP_NAMES)
        self.assertIn(smoke.DISCONNECTED_BANNER_NAME, smoke.REQUIRED_TEXT_NAMES)
        self.assertIn(smoke.NO_LIVE_RESULT_NAME, smoke.REQUIRED_TEXT_NAMES)

    def test_smoke_visits_every_workbench_page(self):
        source = SCRIPT.read_text(encoding="utf-8")
        for page in smoke.WORKBENCH_PAGES:
            self.assertRegex(source, rf"navigate_to_page\(\s*application, {page},")

    def test_single_button_checks_count_and_enabled_state(self):
        role = smoke.Atspi.Role
        enabled = _UiNode("Read readiness once", role.PUSH_BUTTON, {"enabled"})
        disabled = _UiNode("Read readiness once", role.PUSH_BUTTON, set())
        smoke.require_single_button([(enabled.name, enabled)], enabled.name, enabled=True)
        with self.assertRaises(AssertionError):
            smoke.require_single_button([(disabled.name, disabled)], disabled.name, enabled=True)
        with self.assertRaises(AssertionError):
            smoke.require_single_button(
                [(enabled.name, enabled), (enabled.name, enabled)], enabled.name, enabled=True,
            )


if __name__ == "__main__":
    unittest.main()
