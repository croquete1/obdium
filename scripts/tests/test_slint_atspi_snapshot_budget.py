"""Unit tests for the bounded AT-SPI snapshot tolerance (#184).

Runs without PyGObject or an AT-SPI bus: `gi` is replaced by a minimal
stand-in so the classifier, registration readiness and the recovery bound
run in the House Rules job.
"""

from __future__ import annotations

import importlib.util
import sys
import time
import types
import unittest
from pathlib import Path
from unittest.mock import patch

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
        Role=types.SimpleNamespace(PUSH_BUTTON="push-button"),
        StateType=types.SimpleNamespace(ENABLED="enabled"),
    )
    gi.repository = repository
    saved = {name: sys.modules.get(name) for name in ("gi", "gi.repository")}
    sys.modules["gi"] = gi
    sys.modules["gi.repository"] = repository
    try:
        spec = importlib.util.spec_from_file_location("slint_atspi_smoke_budget", SCRIPT)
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
    def __init__(self, name="", children=None, count=None):
        self.name = name
        self.children = children or []
        self.count = count

    def get_child_count(self):
        return len(self.children) if self.count is None else self.count

    def get_child_at_index(self, index):
        return self.children[index]

    def get_name(self):
        return self.name

    def clear_cache(self):
        pass

    def get_process_id(self):
        return 4242


class _Desktop(_Node):
    def __init__(self, application):
        super().__init__("desktop", [application])


class _FlakyApplication(_Node):
    """Exposes a removed descendant for the first `failures` snapshots."""

    def __init__(self, failures):
        super().__init__("app")
        self.failures = failures

    def get_child_count(self):
        return 1

    def get_child_at_index(self, _index):
        if self.failures > 0:
            self.failures -= 1
            return _Node("window", [_Node("gone", count=-1)])
        return _Node("window", [_Node(smoke.ACTIVE_DEMO_NAME)])


class ClassifierTests(unittest.TestCase):
    def test_minus_one_under_the_window_is_a_defunct_descendant(self):
        with self.assertRaises(smoke.DefunctDescendantError):
            list(smoke.children_of(_Node(count=-1), "application/0/3"))

    def test_other_counts_stay_fatal(self):
        for path, count in (("application", -1), ("application/0/1", -2)):
            with self.subTest(path=path, count=count):
                with self.assertRaises(RuntimeError) as raised:
                    list(smoke.children_of(_Node(count=count), path))
                self.assertNotIsInstance(raised.exception, smoke.DefunctDescendantError)


class RegistrationTests(unittest.TestCase):
    def test_application_without_window_is_not_registered(self):
        self.assertIsNone(smoke.find_registered_application(_Desktop(_Node("app")), 4242))

    def test_application_with_window_is_registered(self):
        app = _Node("app", [_Node("window")])
        self.assertIs(smoke.find_registered_application(_Desktop(app), 4242), app)


class SnapshotBudgetTests(unittest.TestCase):
    def test_invalidated_snapshots_within_the_bound_are_absorbed(self):
        budget = smoke.SnapshotBudget(3)
        smoke.wait_for_accessible_name(
            _FlakyApplication(3), smoke.ACTIVE_DEMO_NAME, time.monotonic() + 2, budget=budget,
        )
        self.assertEqual(budget.remaining, 0)

    def test_invalidation_beyond_the_bound_propagates(self):
        with self.assertRaises(smoke.DefunctDescendantError):
            smoke.wait_for_accessible_name(
                _FlakyApplication(4), smoke.ACTIVE_DEMO_NAME, time.monotonic() + 2,
                budget=smoke.SnapshotBudget(3),
            )

    def test_without_a_budget_nothing_is_absorbed(self):
        with self.assertRaises(smoke.DefunctDescendantError):
            smoke.wait_for_accessible_name(
                _FlakyApplication(1), smoke.ACTIVE_DEMO_NAME, time.monotonic() + 2,
            )


class TransitionComboTests(unittest.TestCase):
    def setUp(self):
        self.original = _Node("old")
        self.fresh = _Node("fresh", [_Node("window")])
        self.process = types.SimpleNamespace(pid=4242, poll=lambda: None)
        self.failure = smoke.DefunctDescendantError("removed combo descendant")
        self.budget = smoke.SnapshotBudget(3)

    def verify(self, deadline=None):
        return smoke.verify_transition_combo_labels(
            self.original, {"Recorded sensor"},
            time.monotonic() + 2 if deadline is None else deadline,
            desktop=_Desktop(self.fresh), process=self.process,
            window_id="0x1", budget=self.budget,
        )

    def test_removed_descendant_retries_fresh_registered_application(self):
        with (
            patch.object(smoke, "require_combo_labels",
                         side_effect=[self.failure, None]) as labels,
            patch.object(smoke, "window_status", return_value="present"),
        ):
            self.assertIs(self.verify(), self.fresh)
        self.assertEqual(self.budget.remaining, 2)
        self.assertEqual(labels.call_count, 2)
        self.assertIs(labels.call_args_list[0].args[0], self.original)
        self.assertIs(labels.call_args_list[1].args[0], self.fresh)
        self.assertEqual(labels.call_args_list[1].args[1], {"Recorded sensor"})

    def test_missing_label_is_never_reclassified_as_transient(self):
        with (
            patch.object(smoke, "require_combo_labels",
                         side_effect=AssertionError("missing label")) as labels,
            patch.object(smoke, "window_status") as window,
        ):
            with self.assertRaisesRegex(AssertionError, "missing label"):
                self.verify()
        labels.assert_called_once()
        window.assert_not_called()
        self.assertEqual(self.budget.remaining, 3)

    def test_budget_exhaustion_preserves_original_failure(self):
        self.budget = smoke.SnapshotBudget(0)
        with (
            patch.object(smoke, "require_combo_labels",
                         side_effect=self.failure) as labels,
            patch.object(smoke, "window_status", return_value="present"),
        ):
            with self.assertRaises(smoke.DefunctDescendantError) as raised:
                self.verify()
        self.assertIs(raised.exception, self.failure)
        labels.assert_called_once()

    def test_missing_window_or_registration_is_fatal(self):
        for window, registered in [("missing", self.fresh), ("present", None)]:
            with self.subTest(window=window, registered=registered):
                with (
                    patch.object(smoke, "require_combo_labels",
                                 side_effect=self.failure) as labels,
                    patch.object(smoke, "window_status", return_value=window),
                    patch.object(smoke, "find_registered_application",
                                 return_value=registered),
                ):
                    with self.assertRaises(smoke.DefunctDescendantError):
                        self.verify()
                labels.assert_called_once()
        self.assertEqual(self.budget.remaining, 3)

    def test_dead_process_and_expired_deadline_do_not_read_tree(self):
        with patch.object(smoke, "require_combo_labels") as labels:
            with self.assertRaises(TimeoutError):
                self.verify(deadline=time.monotonic() - 1)
            self.process.poll = lambda: 1
            with self.assertRaisesRegex(RuntimeError, "exited"):
                self.verify()
        labels.assert_not_called()


if __name__ == "__main__":
    unittest.main()
