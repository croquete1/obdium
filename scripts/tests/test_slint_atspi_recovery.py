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
    repository.Atspi = types.SimpleNamespace()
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


if __name__ == "__main__":
    unittest.main()
