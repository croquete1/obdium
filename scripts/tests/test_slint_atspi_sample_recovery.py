"""Unit tests for the bounded sample-snapshot recovery in the AT-SPI smoke (#184).

Runs without PyGObject or an AT-SPI bus: `gi` is replaced by a minimal
stand-in so the recovery bound runs in the House Rules job.
"""

from __future__ import annotations

import importlib.util
import sys
import time
import types
import unittest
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
        spec = importlib.util.spec_from_file_location("slint_atspi_smoke_sample", SCRIPT)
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
GONE = ("atspi_error", 0, "The application no longer exists")


class _Node:
    def __init__(self, name="", children=None, gone=False):
        self.name = name
        self.children = children or []
        self.gone = gone

    def get_child_count(self):
        return len(self.children)

    def get_child_at_index(self, index):
        return self.children[index]

    def get_name(self):
        if self.gone:
            raise _GLibError(*GONE)
        return self.name

    def clear_cache(self):
        pass

    def get_process_id(self):
        return 4242


def _invalidated_app():
    return _Node("app", [_Node("window", [_Node("removed", gone=True)])])


def _sample_app():
    return _Node("app", [_Node("window", [
        _Node(smoke.SYNTHETIC_RPM_NAME), _Node("Synthetic sample #1"),
    ])])


class _Desktop:
    def __init__(self, applications):
        self.applications = list(applications)

    def get_child_count(self):
        return 1

    def get_child_at_index(self, _index):
        return self.applications.pop(0) if self.applications else None


class _Process:
    pid = 4242

    def __init__(self, alive=True):
        self.alive = alive

    def poll(self):
        return None if self.alive else 0


def _raises_application_gone(test, call):
    """The raw GLib error, or a classified wrapper caused by it, must propagate."""
    with test.assertRaises(Exception) as raised:
        call()
    error = raised.exception
    cause = error if isinstance(error, _GLibError) else error.__cause__
    test.assertIsInstance(cause, _GLibError)
    test.assertEqual((cause.domain, cause.code, cause.message), GONE)


class SampleSnapshotRecoveryTests(unittest.TestCase):
    def setUp(self):
        self._scroll_view = smoke.scroll_view
        smoke.scroll_view = lambda *_args, **_kwargs: None

    def tearDown(self):
        smoke.scroll_view = self._scroll_view

    def _wait(self, fresh_apps, alive=True):
        smoke.wait_for_accepted_sample(
            _invalidated_app(), "0x1", 1, time.monotonic() + 2, down=False,
            desktop=_Desktop(fresh_apps), process=_Process(alive),
        )

    def test_repeated_invalidation_within_the_bound_is_recovered(self):
        fresh = [_invalidated_app()] * (smoke.SAMPLE_SNAPSHOT_RECOVERIES - 1) + [_sample_app()]
        self._wait(fresh)

    def test_invalidation_beyond_the_bound_propagates(self):
        _raises_application_gone(
            self, lambda: self._wait([_invalidated_app()] * (smoke.SAMPLE_SNAPSHOT_RECOVERIES + 1)),
        )

    def test_no_recovery_after_the_process_exited(self):
        _raises_application_gone(self, lambda: self._wait([_sample_app()], alive=False))

    def test_bound_is_small_and_explicit(self):
        self.assertEqual(smoke.SAMPLE_SNAPSHOT_RECOVERIES, 3)


if __name__ == "__main__":
    unittest.main()
