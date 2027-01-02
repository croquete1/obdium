"""Synthetic negative controls for the Windows presentation probe."""
from pathlib import Path
import queue
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "benchmarks"))
try:
    import frame_stage
    import window_frames as probe
finally:
    sys.path.pop(0)


class PresentedFrames(unittest.TestCase):
    def test_initial_window_can_deliver_identical_frames_continuously(self):
        from types import SimpleNamespace
        from unittest.mock import patch

        capture = SimpleNamespace(dll=SimpleNamespace(begin_chart=lambda *_: 0),
                                  read=lambda rect: (100, 42))
        clock = iter(i / 10 for i in range(120))
        with patch.object(probe.time, "monotonic", side_effect=lambda: next(clock)):
            probe.Capture.start(capture, SimpleNamespace(pid=1), 960, 540)
        self.assertTrue(capture.active)

    def test_frame_timestamp_must_be_reached_before_closing_the_observation(self):
        from types import SimpleNamespace
        from unittest.mock import patch

        def collect(end):
            # A frame can be delivered before its compositor timestamp.
            time_at_read = [120]
            frames = iter([(105, 21), (140, 42)])
            capture = SimpleNamespace(now=lambda: time_at_read[0], read=lambda _: next(frames))

            def clock():
                yield from [0, 0.01, 0.03]
                time_at_read[0] = end
                yield 0.13

            with patch.object(probe.time, "monotonic", side_effect=clock()):
                return probe.Capture.collect(capture, 100, (0, 0, 960, 540))

        self.assertEqual(collect(150), [(105, 21), (140, 42)])
        with self.assertRaises(ValueError):
            collect(130)

    def test_early_delivery_of_last_frame_waits_for_its_unmodified_timestamp(self):
        from types import SimpleNamespace
        from unittest.mock import Mock, patch

        capture = SimpleNamespace(now=Mock(side_effect=[1_000_000, 1_014_322]),
                                  read=lambda _: (1_014_321, 42))
        with patch.object(probe.time, "monotonic", side_effect=[0, 0.119, 0.121]), \
                patch.object(probe.time, "sleep") as wait:
            frames = probe.Capture.collect(capture, 900_000, (0, 0, 960, 540))
        self.assertEqual(frames, [(1_014_321, 42)])
        wait.assert_called_once_with(0.0014321)

    def test_reject_large_clock_disagreement_without_waiting(self):
        from types import SimpleNamespace
        from unittest.mock import patch

        capture = SimpleNamespace(now=lambda: 1_000_000, read=lambda _: (2_000_000, 42))
        with patch.object(probe.time, "monotonic", side_effect=[0, 0.119, 0.121]), \
                patch.object(probe.time, "sleep") as wait, self.assertRaises(ValueError):
            probe.Capture.collect(capture, 900_000, (0, 0, 960, 540))
        wait.assert_not_called()

    def test_processing_keeps_its_native_scope_and_rejects_bad_timings(self):
        for tauri, name in [(True, "chartUpdateMs"), (False, "modelUpdateMs")]:
            report = {name: {"median": 0.1, "p95": 0.3}}
            self.assertEqual(probe.update_cost(report, tauri), report)
            for median, p95 in [(True, 1), (-1, 0), (2, 1), (0, float("inf")), (float("nan"), 2)]:
                with self.subTest(name=name, median=median, p95=p95), self.assertRaises(ValueError):
                    probe.update_cost({name: {"median": median, "p95": p95}}, tauri)

    def test_timeout_identifies_the_exact_handshake_step(self):
        from unittest.mock import Mock

        events = Mock()
        events.get.side_effect = queue.Empty
        with self.assertRaisesRegex(TimeoutError, "READY 1.*1440x810"):
            probe.marker(events, "READY", 1, 1440, 810)
        events.get.assert_called_once_with(timeout=10)

    def test_only_final_uninterrupted_match_counts(self):
        frames = [(200, 21), (350, 42), (400, 23), (710, 42), (730, 42)]
        self.assertEqual(probe.observe(frames, 100, 21, 42), (42, 0.061))

    def test_reject_stale_reordered_unpainted_or_wrong_frames(self):
        for frames in ([], [(10, 23), (200, 42)], [(250, 42), (210, 42)],
                       [(200, 42), (200, 42)], [(200, 21)], [(200, 17)],
                       [(100, 42)], [(30000100, 42)]):
            with self.subTest(frames=frames), self.assertRaises(ValueError):
                probe.observe(frames, 100, 21, 42)

    def test_chart_region_must_belong_to_current_update_and_fit(self):
        events = queue.Queue()
        for row in ("HOLD 4 -1 0 960 540", "HOLD 4 0 0 960 541", "HOLD 4 1 0 960 540",
                    "HOLD 4 0 0 0 20", "HOLD 3 0 0 960 540", "READY 4"):
            events.put("OBDIUM_FRAME " + row)
            with self.subTest(row=row), self.assertRaises(ValueError):
                probe.marker(events, "HOLD", 4, 960, 540)
        events.put("OBDIUM_FRAME HOLD 4 20 50 940 490")
        self.assertEqual(probe.marker(events, "HOLD", 4, 960, 540), (20, 50, 940, 490))

    def test_refuse_missing_or_ambiguous_staging_hooks(self):
        for source in ("", "send send"):
            with self.assertRaises(ValueError):
                frame_stage.replace_once(source, "send", "observe")

    def test_require_nine_states_and_all_five_measured_repetitions(self):
        import io
        from types import SimpleNamespace

        def run(change=None, moved=None):
            events = queue.Queue()
            for sequence in range(1, 55):
                events.put(f"OBDIUM_FRAME READY {sequence}")
                height = 100 if sequence <= 2 or sequence == moved else 120
                events.put(f"OBDIUM_FRAME HOLD {sequence} 0 0 240 {height}")
            samples = iter(range(54))

            def collect(start, rect):
                index = next(samples)
                # The renderer can use a different backend during warm-up.
                digest = index % 9 + (20 if index < 9 else 0)
                if change and index == change[0]:
                    digest = change[1]
                return [(start + 500, digest)]

            capture = SimpleNamespace(start=lambda *_: None, now=lambda: 100, collect=collect)
            return probe.series(SimpleNamespace(stdin=io.BytesIO()), capture, events, 960, 540)

        self.assertEqual(run(), [0.05] * 45)
        for moved in (10, 19, 54):
            with self.subTest(moved=moved), self.assertRaisesRegex(ValueError, "geometry"):
                run(moved=moved)
        for change in ((4, 20), (12, 45), (53, 44), (50, 4)):
            with self.subTest(change=change), self.assertRaises(ValueError):
                run(change)
