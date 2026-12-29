from hashlib import sha256
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import Mock, patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "benchmarks"))
import process_metrics as counters
import slint_startup_linux as startup
sys.path.pop(0)


def stat_line(pid=11, session=11, state="R", user=20, system=6, started=800, pages=125):
    return (
        f"{pid} (with ) an\nodd name) {state} 4 5 {session} 0 -1 0 0 0 0 0 {user} "
        f"{system} 88 90 20 0 3 0 {started} 999000 {pages} 4242 5\n"
    ).encode()


class SessionTests(unittest.TestCase):
    def test_only_live_members_of_original_session_count(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for pid, row in {
                11: stat_line(), 12: stat_line(12, started=885, pages=76).replace(
                    b"with ) an\nodd name", b"WebKitWebProces",
                ),
                13: stat_line(13, session=4), 14: stat_line(14, state="Z"),
            }.items():
                directory = root / str(pid)
                directory.mkdir()
                (directory / "stat").write_bytes(row)
            (root / "15").mkdir()  # Exited while iterating.
            snapshot = counters.session_snapshot(11, 800, root)
            self.assertEqual(snapshot.members, {(11, 800): 26, (12, 885): 26})
            self.assertEqual(snapshot.pages, 201)
            self.assertEqual(snapshot.helpers, {b"WebKitWebProces"})
            with self.assertRaisesRegex(RuntimeError, "no longer live"):
                counters.session_snapshot(11, 799, root)
            (root / "11/stat").write_bytes(stat_line(12))
            with self.assertRaisesRegex(ValueError, "identity"):
                counters.session_snapshot(11, 800, root)

    @staticmethod
    def write_proc(root, rows):
        for pid, row in rows.items():
            directory = root / str(pid)
            directory.mkdir(exist_ok=True)
            (directory / "stat").write_bytes(row)

    def test_native_webkit_helpers_rejected_in_either_sample(self):
        units = {"SC_CLK_TCK": 100, "SC_PAGE_SIZE": 4096}
        native = stat_line(12, started=885)
        for name in (b"WebKitNetworkPr", b"WebKitWebProces"):
            helper = native.replace(b"with ) an\nodd name", name)
            for first_row, last_row in ((helper, native), (native, helper), (helper, helper)):
                with (self.subTest(name=name, first=first_row, last=last_row),
                      tempfile.TemporaryDirectory() as tmp):
                    root = Path(tmp)
                    with patch.object(counters.time, "monotonic", side_effect=[22, 27]):
                        self.write_proc(root, {11: stat_line(), 12: first_row})
                        first = counters.session_snapshot(11, 800, root)
                        self.write_proc(root, {11: stat_line(), 12: last_row})
                        last = counters.session_snapshot(11, 800, root)
                    with patch.object(os, "sysconf", create=True, side_effect=units.__getitem__):
                        with self.assertRaisesRegex(RuntimeError, "unexpected WebKit helpers"):
                            counters.usage(7, first, last, False)

    def test_aggregate_rss_must_be_positive_but_zero_idle_cpu_is_valid(self):
        units = {"SC_CLK_TCK": 100, "SC_PAGE_SIZE": 4096}
        for legacy in (False, True):
            def rows(pages):
                result = {11: stat_line(pages=pages)}
                if legacy:
                    for pid, name in enumerate((b"WebKitNetworkPr", b"WebKitWebProces"), 12):
                        result[pid] = stat_line(pid, pages=0).replace(b"with ) an\nodd name", name)
                else:
                    # An unrelated session must not contaminate the native measurement.
                    result[12] = stat_line(12, session=99).replace(
                        b"with ) an\nodd name", b"WebKitWebProces",
                    )
                return result

            with self.subTest(legacy=legacy), tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                with patch.object(counters.time, "monotonic", side_effect=[22, 27, 27]):
                    self.write_proc(root, rows(125))
                    first = counters.session_snapshot(11, 800, root)
                    last = counters.session_snapshot(11, 800, root)
                    self.write_proc(root, rows(0))
                    empty = counters.session_snapshot(11, 800, root)
                with patch.object(os, "sysconf", create=True, side_effect=units.__getitem__):
                    good = counters.usage(7, first, last, legacy)
                    self.assertEqual(good["processes"], 3 if legacy else 1)
                    self.assertEqual(good["idle_rss_bytes"], 125 * units["SC_PAGE_SIZE"])
                    self.assertEqual(good["idle_one_core_pct"], 0)
                    with self.assertRaisesRegex(RuntimeError, "missing resident memory counters"):
                        counters.usage(7, first, empty, legacy)

    def test_truncation_and_invalid_counters_are_not_zero(self):
        for raw in (b"", b"xyz", b"12 (a) R 1", stat_line(user=-1), stat_line(pages=-1)):
            with self.subTest(raw=raw), self.assertRaises(ValueError):
                counters.process_stat(raw)

    def test_cpu_uses_observed_duration_and_rss_uses_page_size(self):
        first = counters.Snapshot(22, {(5, 1): 400, (6, 8): 10, (7, 9): 6}, 22, counters.WEBKIT)
        last = counters.Snapshot(26, {(5, 1): 412, (6, 8): 60, (7, 9): 24}, 42, counters.WEBKIT)
        with self.assertRaisesRegex(RuntimeError, "WebKit"):
            counters.usage(7, first, counters.Snapshot(26, last.members, 42), True)
        units = {"SC_CLK_TCK": 200, "SC_PAGE_SIZE": 16_384}
        with patch.object(os, "sysconf", create=True, side_effect=units.__getitem__):
            self.assertEqual(counters.usage(7, first, last, True), {
                "processes": 3, "startup_interval_s": 15, "startup_cpu_s": 2.08,
                "idle_interval_s": 4, "idle_one_core_pct": 10, "idle_rss_bytes": 688_128,
            })

    def test_process_reuse_changed_set_wrong_time_and_regression_fail(self):
        first = counters.Snapshot(40, {(2, 55): 12}, 10)
        for last in (
            counters.Snapshot(45, {(2, 99): 12}, 10),
            counters.Snapshot(45, {(2, 55): 12, (3, 10): 5}, 10),
            counters.Snapshot(40, {(2, 55): 12}, 10),
            counters.Snapshot(45, {(2, 55): 11}, 10),
        ):
            with self.subTest(last=last), self.assertRaises(RuntimeError):
                counters.usage(25, first, last, False)
        with self.assertRaisesRegex(RuntimeError, "WebKit"):
            counters.usage(25, first, counters.Snapshot(45, first.members, 10), True)


class ProfileTests(unittest.TestCase):
    def test_never_launches_outside_ephemeral_container(self):
        with patch.object(sys, "platform", "win32"), patch.object(startup.subprocess, "Popen") as run:
            with self.assertRaisesRegex(RuntimeError, "container"):
                startup.measure("tauri", "empty", "0" * 64)
            run.assert_not_called()

    def test_webkit_content_and_host_must_share_live_session(self):
        control = Mock()
        control.get_process_id.return_value = 22
        owner = control.get_application.return_value
        sessions = {11: 11, 22: 11, 33: 33}
        with patch.object(os, "getsid", create=True, side_effect=sessions.__getitem__):
            for pid in (11, 22):
                owner.get_process_id.return_value = pid
                startup.require_control_owner(control, 11)
            for child, app in ((33, 11), (22, 33), (0, 11), (22, 0)):
                control.get_process_id.return_value = child
                owner.get_process_id.return_value = app
                with self.subTest(child=child, app=app), self.assertRaises(RuntimeError):
                    startup.require_control_owner(control, 11)

    def test_digest_matches_all_bytes_and_size(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "data"
            path.write_bytes(b"test")
            digest = sha256(b"test").hexdigest()
            startup.checked_file(path, digest, 4)
            for bad_hash, size in [(digest, 3), (digest, 5), ("0" * 64, 4)]:
                with self.subTest(size=size), self.assertRaises(ValueError):
                    startup.checked_file(path, bad_hash, size)
            path.write_bytes(b"Test")
            with self.assertRaises(ValueError):
                startup.checked_file(path, digest, 4)

    def test_profile_preparation_and_preservation_are_observable(self):
        with tempfile.TemporaryDirectory() as tmp, patch.object(startup, "DB_BYTES", 3):
            db = Path(tmp) / "vpic.sqlite"
            lock = db.with_suffix(".sqlite.lock")
            installing = db.with_suffix(".sqlite.installing")
            startup.check_state(db, False, None)
            with self.assertRaises(RuntimeError):
                startup.check_state(db, True, None)
            lock.touch()
            with self.assertRaises(RuntimeError):
                startup.check_state(db, True, None)
            db.write_bytes(b"abc")
            original = db.lstat()
            startup.check_state(db, True, None)
            startup.check_state(db, True, original)
            installing.touch()
            with self.assertRaises(RuntimeError):
                startup.check_state(db, True, original)
            installing.unlink()
            lock.unlink()
            with self.assertRaises(RuntimeError):
                startup.check_state(db, False, None)
            startup.check_state(db, False, original)
            db.rename(db.with_suffix(".old"))
            db.write_bytes(b"abc")
            with self.assertRaisesRegex(RuntimeError, "replaced"):
                startup.check_state(db, False, original)


if __name__ == "__main__":
    unittest.main()
