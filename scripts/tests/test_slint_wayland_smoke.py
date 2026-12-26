"""Wayland window evidence must come from the same configured surface."""
import os
import subprocess
import sys
from pathlib import Path
import tempfile
import unittest
from unittest.mock import Mock, patch

from scripts.tests import slint_wayland_smoke as smoke


TRACE = b"""[1.000] xdg_wm_base@6.get_xdg_surface(new id xdg_surface@7, wl_surface@3)
[1.001] xdg_surface@7.get_toplevel(new id xdg_toplevel@8)
[1.002] xdg_toplevel@8.set_title("OBDium | Slint preview")
[1.003] wl_surface@3.commit()
[1.004] xdg_surface@7.ack_configure(1)
[1.005] wl_surface@3.attach(wl_buffer@10, 0, 0)
[1.006] wl_surface@3.commit()
[1.007]  -> wl_buffer@10.release()
"""
CLIENT = b"Native window smoke passed: disconnected probe/live/DTC/VIN guards, startup, repeat, cancellation, restart, staleness and shutdown\n"


class WaylandSmokeTests(unittest.TestCase):
    def test_compositor_must_release_a_buffer_submitted_to_the_configured_window(self):
        smoke.verify_window(TRACE, CLIENT)
        for before, after in (
            (b"xdg_surface@7.get_toplevel", b"xdg_surface@4.get_toplevel"),
            (b"OBDium | Slint preview", b"Unrelated"),
            (b"xdg_toplevel@8.set_title", b"xdg_toplevel@18.set_title"),
            (b"xdg_surface@7.ack_configure", b"xdg_surface@17.ack_configure"),
            (b"wl_surface@3.attach", b"wl_surface@13.attach"),
            (b"wl_buffer@10,", b"nil,"),
            (b"[1.006] wl_surface@3.commit()", b"[1.006] wl_surface@13.commit()"),
            (b"wl_buffer@10.release()", b"wl_buffer@11.release()"),
            (b"[1.006]", b"[1.005] wl_surface@3.attach(nil, 0, 0)\n[1.006]"),
            (b"[1.006]", b"[1.005] xdg_toplevel@8.destroy()\n[1.006]"),
        ):
            with self.subTest(change=after), self.assertRaises(ValueError):
                smoke.verify_window(TRACE.replace(before, after), CLIENT)

    def test_order_and_full_client_result_are_required(self):
        lines = TRACE.splitlines(keepends=True)
        for left, right in ((0, 1), (4, 6), (5, 6), (6, 7)):
            steps = lines.copy()
            steps[left], steps[right] = steps[right], steps[left]
            with self.subTest(order=(left, right)), self.assertRaises(ValueError):
                smoke.verify_window(b"".join(steps), CLIENT)
        for output in (b"", b"Smoke passed\n", CLIENT + CLIENT, CLIENT.split(b"restart")[0]):
            with self.assertRaises(ValueError):
                smoke.verify_window(TRACE, output)
        with self.assertRaises(ValueError):
            smoke.verify_window(TRACE + b"x" * smoke.LOG_LIMIT, CLIENT)

    if sys.platform == "linux":
        def test_sealed_log_limits_only_output_not_the_graphics_buffer(self):
            with smoke.bounded_log() as log:
                with self.assertRaises(PermissionError):
                    log.truncate(smoke.LOG_LIMIT + 1)
                # A 1440 x 880 surface needs over 4 MiB even before rounding.
                subprocess.run([
                    sys.executable, "-B", "-c",
                    "import tempfile\nwith tempfile.TemporaryFile() as shared:\n"
                    "    shared.truncate(1440 * 880 * 4)\nprint('ok')",
                ], stdout=log, check=True, timeout=5)
                self.assertEqual(smoke.captured(log), b"ok\n")
                log.seek(smoke.LOG_LIMIT - 1)
                self.assertEqual(log.write(b"ab"), 1)
                with self.assertRaises(ValueError):
                    smoke.captured(log)

    def test_a_premature_exit_or_stuck_compositor_never_passes(self):
        ended = Mock()
        ended.poll.return_value = 0
        with self.assertRaises(RuntimeError):
            smoke.stop_weston(ended)
        ended.terminate.assert_not_called()
        stuck = Mock()
        stuck.poll.return_value = None
        stuck.wait.side_effect = [subprocess.TimeoutExpired("weston", 5), -9]
        with self.assertRaises(subprocess.TimeoutExpired):
            smoke.stop_weston(stuck)
        stuck.terminate.assert_called_once()
        stuck.kill.assert_called_once()
        self.assertEqual(stuck.wait.call_count, 2)

    def test_no_display_session_or_environment_override_can_leak_in(self):
        with tempfile.TemporaryDirectory() as name, patch.dict(os.environ, {
            "DISPLAY": ":1", "WAYLAND_DISPLAY": "wayland-0", "WAYLAND_SOCKET": "5",
            "XAUTHORITY": "host", "SLINT_BACKEND": "winit-x11",
            "DBUS_SESSION_BUS_ADDRESS": "host", "OBDIUM_RESOURCE_DATA_DIR": "host",
        }):
            root = Path(name)
            env = smoke.isolated_environment(root)
            for key in ("DISPLAY", "WAYLAND_SOCKET", "XAUTHORITY", "SLINT_BACKEND",
                        "DBUS_SESSION_BUS_ADDRESS", "OBDIUM_RESOURCE_DATA_DIR"):
                self.assertNotIn(key, env)
            self.assertEqual(env["XDG_RUNTIME_DIR"], name)
            self.assertEqual(env["HOME"], name)
            self.assertEqual(env["WAYLAND_DISPLAY"], smoke.DISPLAY_NAME)
            self.assertNotEqual(env["WAYLAND_DISPLAY"], "wayland-0")
