"""Test screenshot matrix and fail-closed PPM to PNG validation."""
import importlib.util
import tempfile
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location(
    "capture_slint_visual_evidence", ROOT / "scripts/capture_slint_visual_evidence.py"
)
CAPTURE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(CAPTURE)


class SlintVisualEvidenceTests(unittest.TestCase):
    def test_three_scale_guides_require_visible_ticks_and_even_spacing(self):
        for theme, tick, grid in ((1, "25323a", "82939b"), (2, "e5edf0", "61747d")):
            def fixture(middle=250, length=750, offset=0):
                pixels = bytearray(960 * 540 * 3)
                for y in (200, middle, 300):
                    x = 90 + (offset if y == middle else 0)
                    start = (y * 960 + x) * 3
                    line = bytes.fromhex(tick) * 6 + bytes.fromhex(grid) * (length if y == middle else 750)
                    pixels[start:start + len(line)] = line
                return pixels

            CAPTURE.validate_scale_guides(fixture(), 960, 540, theme)
            for image in (fixture(260), fixture(length=16), fixture(offset=5)):
                with self.assertRaisesRegex(ValueError, "scale guides"):
                    CAPTURE.validate_scale_guides(image, 960, 540, theme)

    def test_recorded_chart_requires_both_gap_labels_between_guides(self):
        for theme, color in ((1, "774309"), (2, "ffd598")):
            for first, missing in ((333, 781), (781, 333)):
                pixels = bytearray(960 * 540 * 3)
                for centre in (501, first, missing):
                    if centre == missing:
                        with self.assertRaisesRegex(ValueError, "gap label"):
                            CAPTURE.validate_gap_label(pixels, 960, 315, theme, recorded=True)
                    for y in range(330, 339):
                        for dx in (-9, 7):
                            start = (960 * y + centre + dx) * 3
                            pixels[start:start + 6] = bytes.fromhex(color) * 2
                CAPTURE.validate_gap_label(pixels, 960, 315, theme, recorded=True)

    def test_missing_slot_requires_label_below_the_gap_band(self):
        for theme, color in ((1, "774309"), (2, "ffd598")):
            pixels = bytearray(960 * 540 * 3)
            ink = bytes.fromhex(color)
            for y in range(306, 309):
                start = (960 * y + 497) * 3
                pixels[start:start + 24] = ink * 8
            with self.assertRaisesRegex(ValueError, "gap label"):
                CAPTURE.validate_gap_label(pixels, 960, 300, theme)
            for y in range(314, 320):
                start = (960 * y + 498) * 3
                pixels[start:start + 12] = ink * 4
            CAPTURE.validate_gap_label(pixels, 960, 300, theme)

    def test_custom_scale_needs_five_guides_and_even_elapsed_ticks(self):
        for theme, grid, tick in ((1, "82939b", "25323a"), (2, "61747d", "e5edf0")):
            def fixture(rows=5, shift=0):
                pixels = bytearray(300 * 200 * 3)
                for i in range(rows):
                    start = ((40 + 20 * i) * 300 + 50) * 3
                    pixels[start:start + 600] = bytes.fromhex(grid) * 200
                for i in range(5):
                    start = (130 * 300 + 54 + 48 * i + (shift if i == 2 else 0)) * 3
                    pixels[start:start + 9] = bytes.fromhex(tick) * 3
                return pixels

            CAPTURE.validate_custom_scale(fixture(), 300, 200, theme)
            for broken in (fixture(rows=4), fixture(shift=8)):
                with self.assertRaisesRegex(ValueError, "custom scale"):
                    CAPTURE.validate_custom_scale(broken, 300, 200, theme)

    def test_custom_anchor_requires_two_distinct_time_markers(self):
        for theme, accent, cursor in [(1, "166675", "25323a"), (2, "79cad2", "e5edf0")]:
            def chart(position):
                row = bytearray(600)
                for x in (4, 51, 152):
                    row[3 * x:3 * x + 6] = bytes.fromhex(accent) * 2
                row[3 * position:3 * position + 6] = bytes.fromhex(cursor) * 2
                return bytes(row) * 400

            CAPTURE.validate_custom_anchor(chart(63), 200, 400, theme)
            for x in (51, 98):
                with self.assertRaisesRegex(ValueError, "custom reference"):
                    CAPTURE.validate_custom_anchor(chart(x), 200, 400, theme)

    def test_gap_inspection_rejects_a_clipped_or_missing_ecu_strip(self):
        for theme, color in [(1, "87551d"), (2, "f2bf75")]:
            def strip(count):
                return ((bytes.fromhex(color) * 6 + bytes(3)) * count).ljust(90, bytes(1))

            first, second = strip(3) * 20, strip(4) * 20
            CAPTURE.validate_gap_inspection(first + second, 30, 40, theme)
            for broken in (first + second[:-90] + bytes(90), second + first, first + first):
                with self.assertRaisesRegex(ValueError, "ECU inspection"):
                    CAPTURE.validate_gap_inspection(broken, 30, 40, theme)

    def test_custom_histogram_checks_both_counts_and_baseline(self):
        for theme, color in [(1, "166675"), (2, "79cad2")]:
            def chart(offset, last):
                bars = []
                for x, size in [(offset, 16), (0, 80), (0, 64), (0, last)]:
                    row = (bytes(x * 3) + bytes.fromhex(color) * size).ljust(300, bytes(1))
                    bars.append(row * 12 + bytes(300))
                return b"".join(bars)

            CAPTURE.validate_custom_histogram(chart(0, 16), 100, 52, theme)
            for broken in (chart(4, 16), chart(0, 32)):
                with self.assertRaisesRegex(ValueError, "histogram"):
                    CAPTURE.validate_custom_histogram(broken, 100, 52, theme)

    def test_band_attempts_reject_missing_duplicate_or_misplaced_marks(self):
        for theme, color in [(1, "25323a"), (2, "e5edf0")]:
            def chart(counts):
                tick = bytes.fromhex(color) * 2 + bytes(3)
                return b"".join((tick * count).ljust(120, bytes(1)) * 5 + bytes(120 * 10)
                                for count in counts)

            geometry = (0, 40, [-1, 14, 29, 44])
            CAPTURE.validate_band_attempts(chart([2, 10, 8, 2]), 40, 60, theme, geometry)
            for counts in ([2, 9, 8, 2], [2, 10, 9, 2], [2, 8, 10, 2]):
                with self.assertRaisesRegex(ValueError, "histogram attempts"):
                    CAPTURE.validate_band_attempts(chart(counts), 40, 60, theme, geometry)

    def test_custom_statistics_require_complete_gap_strips_in_source_order(self):
        for theme, color in [(1, "87551d"), (2, "f2bf75")]:
            def strip(count):
                row = ((bytes.fromhex(color) * 10 + bytes(3)) * count).ljust(60 * 3, b"\0")
                return row * 8

            complete = strip(3) + strip(4) + strip(5)
            CAPTURE.validate_custom_statistics(complete, 60, 24, theme)
            chart = ((bytes.fromhex(color) * 8 + bytes(3)) * 5).ljust(180, b"\0") * 3
            CAPTURE.validate_custom_statistics(complete + chart, 60, 27, theme)
            for broken in (strip(4) + strip(3) + strip(5), complete[:-180] + bytes(180),
                           strip(3) + strip(4) + strip(4)):
                with self.assertRaisesRegex(ValueError, "gap strips"):
                    CAPTURE.validate_custom_statistics(broken, 60, 24, theme)

    def test_recording_picker_covers_both_connected_panels_before_opening_a_file(self):
        actual = list(CAPTURE.recording_picker_cases())
        self.assertCountEqual(actual, [
            (5, appearance, lang, *size, "open", 1.0, "recording-picker")
            for appearance in (1, 2) for lang in ("en", "pt_PT") for size in CAPTURE.SIZES
        ])

    def test_hidden_connection_form_keeps_the_pending_timeline_control_case(self):
        actual = list(CAPTURE.collapsed_pending_cases())
        expanded = set(CAPTURE.timeline_session_cases())
        self.assertEqual(len(actual), 4 * len(CAPTURE.SIZES))
        self.assertEqual(len(set(actual)), len(actual))
        for page, appearance, language, width, height, panels, scale, fixture in actual:
            self.assertEqual((page, panels, fixture), (5, "closed", "playback-session-pending"))
            self.assertIn((page, appearance, language, width, height, "open", scale, fixture), expanded)

    def test_recorded_pairs_visit_an_unpaired_instant_with_and_without_navigation(self):
        cases = list(CAPTURE.recorded_pair_cases())
        expected = {
            (5, appearance, language, *size, panels, 1.0, "playback-ecu")
            for appearance in (1, 2)
            for language in ("en", "pt_PT")
            for size in CAPTURE.SIZES
            for panels in ("open", "closed")
        }
        self.assertEqual(len(cases), len(expected))
        self.assertEqual(set(cases), expected)
        self.assertTrue(expected.isdisjoint(CAPTURE.playback_cases()))

    def test_local_pages_keep_the_default_and_the_expanded_connection_views(self):
        default = list(CAPTURE.local_workspace_cases())
        expanded = set(CAPTURE.cases())
        expected = {
            (page, appearance, language, *size, "automatic", 1.0, "default")
            for page in (2, 3, 4, 6, 7)
            for appearance in (1, 2)
            for language in ("en", "pt_PT")
            for size in CAPTURE.SIZES
        }
        self.assertEqual(len(default), len(expected))
        self.assertEqual(set(default), expected)
        for case in default:
            self.assertIn((*case[:5], "open", *case[6:]), expanded)

    def test_matrix_has_every_page_language_theme_and_size(self):
        cases = list(CAPTURE.cases())
        standard = {
            "default", "chart", "recorded-chart", "frame", "imported",
            "capture-consent", "capture-active", "capture-unsaved", "catalogue", "catalogue-install",
        }
        baseline = [case for case in cases if case[-1] in standard]
        self.assertEqual(len(baseline), 197)
        for fixture in standard:
            expected = 89 if fixture == "default" else 12
            self.assertEqual(sum(case[-1] == fixture for case in baseline), expected, fixture)
        self.assertIn((1024, 768), CAPTURE.SIZES)
        self.assertEqual(len(set(cases)), len(cases))
        for page in range(1, 8):
            for appearance in (1, 2):
                for language in ("en", "pt_PT"):
                    for size in CAPTURE.SIZES:
                        self.assertIn((page, appearance, language, *size, "open", 1.0, "default"), cases)
        self.assertEqual({case[-2] for case in cases}, {1.0, 1.25, 1.5, 2.0})
        charts = [case for case in cases if case[-1] == "chart"]
        self.assertEqual(len(charts), 12)
        self.assertEqual(set(charts), {
            (1, appearance, language, *size, "closed", 1.0, "chart")
            for appearance in (1, 2)
            for language in ("en", "pt_PT")
            for size in CAPTURE.SIZES
        })
        self.assertEqual({(case[1], case[2]) for case in charts}, {(1, "en"), (1, "pt_PT"), (2, "en"), (2, "pt_PT")})
        self.assertTrue(all(case[0] == 1 for case in charts))
        imports = {case for case in cases if case[-1] == "imported"}
        self.assertEqual(imports, {
            (6, appearance, language, *size, "open", 1.0, "imported")
            for appearance in (1, 2)
            for language in ("en", "pt_PT")
            for size in CAPTURE.SIZES
        })

    def test_desktop_grids_show_all_four_cursors_with_and_without_navigation(self):
        actual = list(CAPTURE.desktop_grid_cases())
        self.assertEqual(len(actual), 8)
        existing = set(CAPTURE.monitor_cases()) | set(CAPTURE.playback_cases())
        for page, scene in ((1, "monitor-export"), (5, "playback-panels")):
            for theme in (1, 2):
                for language in ("en", "pt_PT"):
                    prefix = (page, theme, language, 1440, 880)
                    self.assertIn((*prefix, "open", 1.0, scene), actual)
                    self.assertIn((*prefix, "closed", 1.0, scene), existing)
        self.assertTrue(existing.isdisjoint(actual))

    def test_expanded_sidebar_ranges_also_fit_the_largest_window(self):
        actual = list(CAPTURE.expanded_sidebar_cases())
        self.assertEqual(len(actual), 8)
        self.assertTrue(set(actual).isdisjoint(CAPTURE.monitor_cases()))
        self.assertEqual(set(actual), {
            (1, theme, language, 1440, 880, "open", 1.0, fixture)
            for theme in (1, 2)
            for language in ("en", "pt_PT")
            for fixture in ("monitor-detail", "monitor-distribution")
        })

    def test_offline_monitor_covers_both_languages_themes_and_each_native_layout(self):
        actual = list(CAPTURE.monitor_cases())
        self.assertEqual(len(actual), 32 * len(CAPTURE.SIZES))
        self.assertTrue(set(actual).isdisjoint(CAPTURE.cases()))
        self.assertEqual(set(actual), {
            (1, theme, language, width, height, "open" if width <= 1024 else "closed", 1.0, fixture)
            for theme in (1, 2)
            for language in ("en", "pt_PT")
            for width, height in CAPTURE.SIZES
            for fixture in ("monitor-selection", "monitor-panels", "monitor-compare", "monitor-histogram",
                            "monitor-export", "monitor-detail", "monitor-distribution", "monitor-ecu")
        })

    def test_active_monitor_includes_pending_cancel_and_all_controls_in_view(self):
        actual = list(CAPTURE.session_monitor_cases())
        self.assertEqual(len(actual), 16 * len(CAPTURE.SIZES))
        self.assertTrue(set(actual).isdisjoint(CAPTURE.monitor_cases()))
        self.assertEqual(set(actual), {
            (1, theme, language, width, height, "open", 1.0, fixture)
            for theme in (1, 2)
            for language in ("en", "pt_PT")
            for width, height in CAPTURE.SIZES
            for fixture in ("monitor-session-selection", "monitor-session-running",
                            "monitor-session-pending", "monitor-session-export")
        })

    def test_timeline_uses_recordings_and_keeps_connection_visible_when_active(self):
        actual = list(CAPTURE.playback_cases())
        self.assertEqual(len(actual), 24 * len(CAPTURE.SIZES))
        self.assertTrue(set(actual).isdisjoint(CAPTURE.cases()))
        self.assertEqual(set(actual), {
            (5, theme, language, width, height,
             "open" if width <= 1024 or fixture == "playback-connected" else "closed", 1.0, fixture)
            for theme in (1, 2)
            for language in ("en", "pt_PT")
            for width, height in CAPTURE.SIZES
            for fixture in ("playback-open", "playback-panels", "playback-compare",
                            "playback-shared", "playback-copy", "playback-connected")
        })

    def test_timeline_session_keeps_file_and_adapter_controls_with_navigation_open(self):
        cases = list(CAPTURE.timeline_session_cases())
        self.assertEqual(len(cases), 16 * len(CAPTURE.SIZES))
        self.assertEqual(set(cases), {
            (5, theme, language, *size, "open", 1.0, fixture)
            for theme in (1, 2)
            for language in ("en", "pt_PT")
            for size in CAPTURE.SIZES
            for fixture in ("playback-session", "playback-session-compare", "playback-session-cursor",
                            "playback-session-pending")
        })
        self.assertTrue(set(cases).isdisjoint(CAPTURE.playback_cases()))
        self.assertTrue(set(cases).isdisjoint(CAPTURE.comparison_cases()))

    def test_closing_the_menu_adds_width_but_does_not_make_the_window_taller(self):
        cases = list(CAPTURE.compact_timeline_cases())
        self.assertEqual(len(cases), 24)
        self.assertEqual(set(cases), {
            (5, theme, language, 960, 540, "closed", 1.0, fixture)
            for theme in (1, 2)
            for language in ("en", "pt_PT")
            for fixture in ("playback-panels", "playback-compare", "playback-cursor",
                            "playback-session", "playback-session-compare", "playback-session-cursor")
        })
        self.assertTrue(set(cases).isdisjoint(CAPTURE.playback_cases()))
        self.assertTrue(set(cases).isdisjoint(CAPTURE.comparison_cases()))
        self.assertTrue(set(cases).isdisjoint(CAPTURE.timeline_session_cases()))

    def test_live_comparison_keeps_both_sidebar_choices_when_the_key_is_needed(self):
        actual = list(CAPTURE.monitor_key_cases())
        self.assertEqual(len(actual), 16 + 4 * len(CAPTURE.SIZES))
        self.assertEqual(set(actual), {
            (1, theme, language, 960, 540, "closed", 1.0, fixture)
            for theme in (1, 2)
            for language in ("en", "pt_PT")
            for fixture in ("monitor-compare", "monitor-cursor", "monitor-session-compare", "monitor-session-cursor")
        } | {
            (1, theme, language, width, height, "open", 1.0, "monitor-session-compare")
            for theme in (1, 2)
            for language in ("en", "pt_PT")
            for width, height in CAPTURE.SIZES
        })
        for group in (CAPTURE.monitor_cases, CAPTURE.session_monitor_cases, CAPTURE.comparison_cases):
            self.assertTrue(set(actual).isdisjoint(group()))

    def test_full_width_monitor_checks_the_key_outside_the_plot_and_the_missing_reading(self):
        width, height = 960, 540
        pixels = bytearray(bytes.fromhex("1b2227") * width * height)

        def fill(x, y, length, rows, color):
            for line in range(y, y + rows):
                start = (width * line + x) * 3
                pixels[start:start + length * 3] = bytes.fromhex(color) * length

        def check(fixture):
            CAPTURE.validate_comparison_viewport(pixels, width, height, 2, fixture, False)

        with self.assertRaisesRegex(ValueError, "full width plot"):
            check("monitor-cursor")
        fill(15, 260, 915, 105, "161d21")
        # A marker inside the chart must never count as a legend entry.
        fill(322, 310, 6, 14, "b7adff")
        fill(525, 311, 54, 11, "79cad2")
        for edge in (31, 881):
            with self.assertRaisesRegex(ValueError, "comparison scale"):
                check("monitor-cursor")
            fill(edge, 377, 19, 9, "e5edf0")
        with self.assertRaisesRegex(ValueError, "last live comparison key"):
            check("monitor-cursor")
        fill(324, 463, 6, 14, "b7adff")
        fill(532, 477, 25, 6, "79cad2")
        with self.assertRaisesRegex(ValueError, "last live comparison value"):
            check("monitor-cursor")
        fill(532, 483, 25, 3, "79cad2")
        fill(356, 498, 138, 6, "e5edf0")
        with self.assertRaisesRegex(ValueError, "comparison limits"):
            check("monitor-compare")
        fill(356, 504, 138, 4, "e5edf0")
        check("monitor-compare")
        with self.assertRaisesRegex(ValueError, "no-sample label"):
            check("monitor-cursor")
        fill(821, 421, 57, 8, "f2bf75")
        check("monitor-cursor")
        with self.assertRaisesRegex(ValueError, "last live comparison key"):
            check("monitor-session-cursor")
        fill(649, 461, 6, 15, "f1a2e8")
        fill(838, 475, 27, 9, "79cad2")
        fill(680, 498, 124, 9, "e5edf0")
        check("monitor-session-cursor")
        check("monitor-session-compare")

    def test_recording_legend_moves_left_when_the_menu_is_closed(self):
        width, height = 960, 540
        pixels = bytearray(bytes.fromhex("1b2227") * width * height)

        def stripe(x, y, length, color):
            start = (width * y + x) * 3
            pixels[start:start + length * 3] = bytes.fromhex(color) * length

        for y in range(310, 501):
            stripe(307, y, 615, "161d21")
        for y in range(514, 524):
            for x in (318, 893):
                stripe(x, y, 18, "ccd4da")
        for menu in (True, False):
            for fixture in ("playback-compare", "playback-session-compare", "playback-session-cursor"):
                with self.assertRaisesRegex(ValueError, "final comparison reading"):
                    CAPTURE.validate_comparison_viewport(pixels, width, height, 2, fixture, menu)
        stripe(26, 471, 6, "f1a2e8")
        for y in range(479, 490):
            stripe(203, y, 32, "79cad2")
        for fixture in ("playback-compare", "playback-session-compare", "playback-session-cursor"):
            CAPTURE.validate_comparison_viewport(pixels, width, height, 2, fixture, False)
            with self.assertRaisesRegex(ValueError, "final comparison reading"):
                CAPTURE.validate_comparison_viewport(pixels, width, height, 2, fixture, True)

    def test_lane_cases_cover_every_size_with_both_time_origins(self):
        cases = list(CAPTURE.lane_cases())
        self.assertEqual(len(cases), 12 * len(CAPTURE.SIZES) + 8)
        self.assertEqual(len(set(cases)), len(cases))
        self.assertTrue(set(cases).isdisjoint(CAPTURE.comparison_cases()))
        for page, appearance, language, width, height, panels, scale, fixture in cases:
            self.assertEqual(page, 5 if fixture.startswith("playback-") else 1)
            self.assertEqual(scale, 1.0)
            self.assertEqual(panels, "open" if width <= 1024 and not fixture.endswith("-wide") else "closed")
            self.assertIn((width, height), CAPTURE.SIZES)
            self.assertIn(language, ("pt_PT", "en"))
            self.assertIn(appearance, (1, 2))

    def test_lane_evidence_rejects_missing_overlapping_and_clipped_readings(self):
        width, height = 960, 540

        def validate(positions, tick=True):
            pixels = bytearray(width * height * 3)
            for y in range(244, 505):
                offset = (y * width + 600) * 3
                pixels[offset:offset + 960] = b"\xff" * 960
            colors = ("166675", "87551d", "24613d", "a43838", "5145ac", "92237f")
            for y, ink in zip(positions, colors):
                offset = (y * width + 710) * 3
                pixels[offset:offset + 450] = bytes.fromhex(ink) * 150
            for y in range(507, 535):
                offset = (y * width + 800) * 3
                pixels[offset:offset + 480] = b"\xff" * 480
                if tick and 515 <= y <= 524:
                    pixels[offset + 210:offset + 240] = bytes.fromhex("25323a") * 10
            CAPTURE.validate_lane_viewport(pixels, width, height, 1, "playback-session-lanes")

        rows = [260, 302, 345, 390, 430, 475]
        validate(rows)
        with self.assertRaisesRegex(ValueError, "missing trace 6"):
            validate(rows[:-1])
        with self.assertRaisesRegex(ValueError, "overlapping trace 6"):
            validate(rows[:-1] + [433])
        with self.assertRaisesRegex(ValueError, "clipped lane time axis"):
            validate(rows, tick=False)

    def test_pins_cover_both_origins_and_keep_the_compact_closed_state(self):
        cases = list(CAPTURE.pinned_lane_cases())
        self.assertEqual(len(cases), len(set(cases)))
        self.assertEqual(len(cases), 8 * (len(CAPTURE.SIZES) + 1))
        for page, fixture in ((1, "monitor-session-pin"), (5, "playback-session-pin")):
            for width, height in CAPTURE.SIZES:
                for mode in (("open", "closed") if width == 960 else ("open" if width <= 1024 else "closed",)):
                    for appearance in (1, 2):
                        for language in ("en", "pt_PT"):
                            self.assertIn((page, appearance, language, width, height, mode, 1.0, fixture), cases)

    def test_range_statistics_cover_the_same_live_and_playback_windows(self):
        cases = list(CAPTURE.interval_cases())
        self.assertEqual(len(cases), 32)
        self.assertEqual(set(cases), {
            (*fields, name.replace("-pin", "-interval"))
            for *fields, name in CAPTURE.pinned_lane_cases()
        })

    def test_inspection_is_captured_for_each_live_and_playback_interval(self):
        cases = list(CAPTURE.inspected_interval_cases())
        self.assertEqual(len(cases), 32)
        self.assertEqual(set(cases), {
            (*fields, name.replace("-interval", "-inspect"))
            for *fields, name in CAPTURE.interval_cases()
        })

    def test_dashboard_covers_live_pages_recording_search_and_missing_replies(self):
        cases = list(CAPTURE.card_cases())
        self.assertEqual(len(cases), 52)
        self.assertEqual(set(cases), {
            *((*fields, view.replace("-pin", "-cards")) for *fields, view in CAPTURE.pinned_lane_cases()),
            *((*fields, "playback-cards") for *fields, view in CAPTURE.pinned_lane_cases()
              if view == "playback-session-pin"),
            *((5, appearance, lang, 960, 540, "open", 1.0, "playback-connected-cards")
              for appearance in (1, 2) for lang in ("pt_PT", "en")),
        })

    def test_dashboard_requires_each_measured_line_gap_reading_statistics_and_action(self):
        width, height = 960, 540
        for theme in (1, 2):
            plot, *colors = CAPTURE.lane_colors(theme)
            ink = bytes.fromhex("25323a" if theme == 1 else "e5edf0")
            border = bytes.fromhex("6f828b" if theme == 1 else "71818a")

            def validate(omit=""):
                pixels = bytearray(plot * (width * height))

                def row(x, y, length, color):
                    start = (width * y + x) * 3
                    pixels[start:start + length * 3] = color * length

                for key, x in enumerate((16, 334, 652), 1):
                    row(x, 300, 290, border)
                    if key == 3 and omit == "bottom":
                        continue
                    row(x, 489, 290, border)
                    if key != 2 or omit != "line":
                        row(x + 6, 403, 231, colors[key - 1])
                    if key == 3 and omit != "gap":
                        for y in range(413, 416):
                            row(x + 254, y, 8, colors[1])
                    for label, top in (("value", 353), ("stats", 425), ("action", 461)):
                        if label != omit or key != 1:
                            for y in range(top, top + 8):
                                color = colors[1] if key == 3 and label == "value" else ink
                                row(x + (235 if label == "action" else 14), y, 32, color)
                CAPTURE.validate_cards(bytes(pixels), width, height, theme, "playback-session-cards", "closed")

            validate()
            for omitted in ("bottom", "line", "gap", "value", "stats", "action"):
                with self.subTest(theme=theme, omitted=omitted), self.assertRaises(ValueError):
                    validate(omitted)

    def test_whole_file_zero_and_gap_cover_both_panel_positions_and_appearances(self):
        cases = list(CAPTURE.file_map_cases())
        self.assertEqual(len(cases), 32)
        self.assertEqual(set(cases), {
            (*fields, view)
            for *fields, name in CAPTURE.interval_cases() if name == "playback-session-interval"
            for view in ("playback-map", "playback-session-map")
        })

    def test_file_map_demands_the_whole_graph_unbroken_rulers_and_unfilled_gaps(self):
        width, height = 960, 540
        top, size = 180, 48
        surface, *inks = CAPTURE.lane_colors(1)
        dark = bytes.fromhex("25323a")

        def validate(*, short=False, hidden=None, bridge=False, missing=False, solid=False, clipped=False,
                     header=False, broken=False, dense_text=False):
            pixels = bytearray(b"\xeb" * (width * height * 3))

            def stroke(x, y, length, color):
                i = (width * y + x) * 3
                pixels[i:i + length * 3] = color * length

            if header:
                # The connection toolbar contains several side-by-side white buttons.
                for y in range(77, 107):
                    for left, length in ((9, 230), (254, 271), (555, 136)):
                        stroke(left, y, length, surface)
            length = 35 if short else size
            for index, ink in enumerate(inks):
                y0 = top + length * index
                for y in range(y0 + 1, y0 + length):
                    stroke(201, y, 754, surface)
                    stroke(451, y, 2, dark)
                    if solid or y % 9 < 5:
                        stroke(646, y, 2, inks[4])
                if index != hidden:
                    stroke(373, y0 + 12, 360, ink)
                if index == 2:
                    if not missing:
                        stroke(222, y0 + 12, 2, inks[1])
                    for center in (451, 659):
                        if not bridge:
                            stroke(center - 12, y0 + 12, 25, surface)
                        stroke(center - 4, y0 + 30, 8, inks[1])
            if dense_text:
                # A bold translated gap label and a reading share several rows.
                for y in range(top + 111, top + 120):
                    stroke(215, y, 122, dark)
                    stroke(750, y, 182, dark)
            if broken:
                for y in range(top + 128, top + 152):
                    stroke(201, y, 754, b"\xeb" * 3)
            bottom = top + length * 6
            for y in range(bottom + 5, bottom + (8 if clipped else 14)):
                stroke(729, y, 6, dark)
            CAPTURE.validate_file_map(bytes(pixels), width, height, 1, "playback-session-map")

        validate()
        validate(header=True)
        validate(header=True, dense_text=True)
        for options in ({"header": True, "hidden": 0}, {"broken": True}, {"short": True},
                        {"hidden": 3}, {"bridge": True}, {"missing": True},
                        {"solid": True}, {"clipped": True}):
            with self.subTest(**options), self.assertRaises(ValueError):
                validate(**options)

    def test_file_map_is_available_with_both_sidebars_at_the_minimum_size(self):
        cases = list(CAPTURE.connected_file_map_cases())
        self.assertEqual(len(cases), 8)
        self.assertEqual(set(cases), {
            (5, appearance, language, 960, 540, "open", 1.0, fixture)
            for appearance in (1, 2) for language in ("pt_PT", "en")
            for fixture in ("playback-connected-map", "playback-connected-map-detail")
        })

    def test_isolated_file_mean_is_complete_and_aligned_with_the_actual_crossing(self):
        self.assertEqual(len(list(CAPTURE.focused_file_map_cases())), 16)
        width, height, line = 960, 540, 325
        green = CAPTURE.lane_colors(1)[3]

        def validate(*, missing=False, clipped=False, offset=0, interrupted=False):
            pixels = bytearray(b"\xff" * width * height * 3)
            if not missing:
                for x in range(510, 760, 10):
                    index = (line * width + x) * 3
                    pixels[index:index + 15] = bytes.fromhex("25323a") * 5
            for y in range(line - 24, line + 25):
                if not interrupted or abs(y - line) > 3:
                    index = (y * width + 620 + y - line) * 3
                    pixels[index:index + 3] = green
            for dy in ([-9] if clipped else [-9, 9]):
                index = ((line + offset + dy) * width + 890) * 3
                pixels[index:index + 12] = green * 4
            CAPTURE.validate_focused_file_map(bytes(pixels), width, height, 1)

        validate()
        for options in ({"missing": True}, {"clipped": True}, {"offset": -8}, {"interrupted": True}):
            with self.subTest(**options), self.assertRaises(ValueError):
                validate(**options)

    def test_selected_sensor_needs_its_time_axis_values_gap_and_extrema(self):
        width, height = 960, 540
        left, right, top, size = 370, 820, 251, 144

        def validate(*, missing=0, bridged=False, omitted_label=None, clipped=False, lost_gap=False):
            pixels = bytearray(b"\xff" * width * height * 3)

            def stripe(x, y, length, ink):
                offset = (y * width + x) * 3
                pixels[offset:offset + 3 * length] = bytes.fromhex(ink) * length

            for y in range(top, top + size):
                stripe(left, y, 2, "5145ac")
                if not clipped:
                    stripe(right, y, 2, "25323a")
            if not lost_gap:
                stripe(left + 10, top + size - 3, 8, "87551d")
            if bridged:
                stripe(left + 6, top + 8, 24, "24613d")
            # Independently tabulated positions within the synthetic viewport.
            for instant, x, y in ((14, 400, 258), (22, 520, 305), (28, 610, 357),
                                  (34, 700, 388), (42, 820, 301)):
                if instant != missing:
                    stripe(x, y, 3, "24613d")
            for value, center in ((58, 258), (25.267, 331), (0, 388)):
                if value != omitted_label:
                    start = center + 3 if value == 25.267 else center - 4
                    for y in range(start, start + 9):
                        stripe(right + 65, y, 4, "24613d" if value == 25.267 else "25323a")
            CAPTURE.validate_inspected_interval(pixels, width, height, 1)

        validate()
        with self.assertRaisesRegex(ValueError, "missing interval cursor"):
            validate(clipped=True)
        for missing in (14, 22, 28, 34, 42):
            with self.assertRaisesRegex(ValueError, f"missing inspected observation at {missing} s"):
                validate(missing=missing)
        for value in (58, 25.267, 0):
            with self.assertRaisesRegex(ValueError, "missing inspected scale label"):
                validate(omitted_label=value)
        with self.assertRaisesRegex(ValueError, "interval gap"):
            validate(bridged=True)
        with self.assertRaisesRegex(ValueError, "interval gap"):
            validate(lost_gap=True)

    def test_interval_table_needs_six_means_and_the_gap_on_the_right_ecu(self):
        width, height = 960, 540

        def validate(omit=0, gap=3, cut=0, overlap=False, ellipsis=0, heading_rows=8, focused=False):
            pixels = bytearray(b"\xff" * (width * height * 3))
            colors = ("166675", "87551d", "24613d", "a43838", "5145ac", "92237f")
            for number, ink in enumerate(colors, 1):
                top = 306 + number * 28 - (12 if number == 6 and overlap else 0)
                for y in range(top - 5, top + 14):
                    border = (y * width + 521) * 3
                    pixels[border:border + 3] = bytes.fromhex(ink)
                for y in range(top, top + 8):
                    if number != ellipsis or y >= top + 6:
                        x = (y * width + 600) * 3
                        pixels[x:x + 21] = bytes.fromhex("25323a") * 7
                    offset = (y * width + 746) * 3
                    if number != omit:
                        pixels[offset:offset + 90] = bytes.fromhex(ink) * 30
                    if number != cut:
                        x = (y * width + 927) * 3
                        pixels[x:x + 12] = bytes.fromhex("87551d" if number == gap else "25323a") * 4
            for y in range(306, 306 + heading_rows):
                x = (y * width + 652) * 3
                pixels[x:x + 21] = bytes.fromhex("25323a") * 7
            if focused:
                left, right = width * 65 // 100, width * 9 // 10
                start = (350 * width + left) * 3
                pixels[start:start + (right - left) * 3] = bytes.fromhex(colors[0]) * (right - left)
            CAPTURE.validate_interval_table(pixels, width, height, 1, "open")

        validate()
        validate(focused=True)
        with self.assertRaisesRegex(ValueError, "missing interval mean 1"):
            validate(focused=True, omit=1)
        with self.assertRaisesRegex(ValueError, "missing interval PID 2"):
            validate(ellipsis=2)
        with self.assertRaisesRegex(ValueError, "clipped interval unit heading"):
            validate(heading_rows=2)
        with self.assertRaisesRegex(ValueError, "missing interval mean 3"):
            validate(omit=3)
        with self.assertRaisesRegex(ValueError, "wrong interval gap marker"):
            validate(gap=2)
        with self.assertRaisesRegex(ValueError, "clipped gap count 6"):
            validate(cut=6)
        with self.assertRaisesRegex(ValueError, "overlapping interval readings"):
            validate(overlap=True)

    def test_pins_require_two_separate_rulers_and_every_compact_reading(self):
        width, height = 960, 540

        def validate(first=450, second=780, readings=6, selected=True):
            pixels = bytearray(width * height * 3)
            if selected and first and second:
                for y in range(270, 510):
                    start = (y * width + first) * 3
                    stop = (y * width + second) * 3
                    pixels[start:stop] = bytes.fromhex("e7eef0") * (second - first)
            for x, ink in ((first, "5145ac"), (second, "25323a")):
                if x is None:
                    continue
                for y in range(270, 510):
                    offset = (y * width + x) * 3
                    pixels[offset:offset + 6] = bytes.fromhex(ink) * 2
            for number in range(readings):
                for y in range(274 + number * 40, 285 + number * 40):
                    offset = (y * width + 280) * 3
                    pixels[offset:offset + 36] = bytes.fromhex("166675") * 12
            CAPTURE.validate_time_pin(pixels, width, height, 1, "monitor-session-pin", "closed")

        validate()
        with self.assertRaisesRegex(ValueError, "missing time ruler"):
            validate(first=None)
        with self.assertRaisesRegex(ValueError, "missing time ruler"):
            validate(second=None)
        with self.assertRaisesRegex(ValueError, "misplaced time reference"):
            validate(first=695, second=710)
        with self.assertRaisesRegex(ValueError, "missing selected interval"):
            validate(selected=False)
        with self.assertRaisesRegex(ValueError, "missing compact lane readings"):
            validate(readings=5)

    def test_lane_scaling_covers_every_compact_view_without_replacing_normal_dpi(self):
        base = set(CAPTURE.lane_cases())
        scaled = list(CAPTURE.scaled_lane_cases())
        self.assertEqual(len(scaled), 60)
        self.assertEqual(set(scaled), {
            (*case[:6], scale, case[-1])
            for case in base if case[3:5] == (960, 540)
            for scale in (1.25, 1.5, 2.0)
        })
        self.assertTrue(base.isdisjoint(scaled))

    def test_double_density_lane_ticks_and_trace_separation_are_measured_in_logical_pixels(self):
        width, height = 1920, 1080

        def validate(last, tick_height):
            pixels = bytearray(bytes.fromhex("e7eef0") * (width * height))
            for y in range(600, 966):
                start = (y * width + 1200) * 3
                pixels[start:start + 1920] = b"\xff" * 1920
            colors = ("166675", "87551d", "24613d", "a43838", "5145ac", "92237f")
            for y, color in zip([620, 680, 740, 800, 860, last], colors):
                start = (y * width + 1420) * 3
                pixels[start:start + 900] = bytes.fromhex(color) * 300
            # The axis starts 25 physical pixels below the plot at 200%.
            for y in range(990, 990 + tick_height):
                start = (y * width + 1820) * 3
                pixels[start:start + 90] = bytes.fromhex("25323a") * 30
            CAPTURE.validate_lane_viewport(pixels, width, height, 1, "playback-session-lanes", 2.0)

        validate(920, 19)
        with self.assertRaisesRegex(ValueError, "overlapping trace 6"):
            validate(884, 19)
        for partial in (0, 10):
            with self.subTest(rows=partial), self.assertRaisesRegex(ValueError, "clipped lane time axis"):
                validate(920, partial)

    def test_comparison_cursor_covers_exact_times_a_gap_and_an_isolated_recording(self):
        actual = list(CAPTURE.comparison_cases())
        self.assertEqual(len(actual), 16 * len(CAPTURE.SIZES))
        self.assertTrue(set(actual).isdisjoint(CAPTURE.monitor_cases()))
        self.assertTrue(set(actual).isdisjoint(CAPTURE.session_monitor_cases()))
        self.assertTrue(set(actual).isdisjoint(CAPTURE.playback_cases()))
        self.assertEqual(set(actual), {
            (page, theme, language, width, height,
             "open" if width <= 1024 or fixture == "monitor-session-cursor" else "closed", 1.0, fixture)
            for theme in (1, 2)
            for language in ("en", "pt_PT")
            for width, height in CAPTURE.SIZES
            for page, fixture in ((1, "monitor-cursor"), (1, "monitor-session-cursor"),
                                  (5, "playback-cursor"), (5, "playback-isolated"))
        })

    def test_comparison_requires_the_final_value_and_both_ends_of_the_time_scale(self):
        width, height = 960, 540
        pixels = bytearray(bytes.fromhex("1b2227") * width * height)

        def stroke(x, y, length, color):
            start = (width * y + x) * 3
            pixels[start:start + length * 3] = bytes.fromhex(color) * length

        def check():
            CAPTURE.validate_comparison_viewport(pixels, width, height, 2, "playback-cursor")

        for y in range(310, 501):
            stroke(515, y, 405, "161d21")
        # A previous value or six rows of the last one do not suffice.
        for y in range(448, 458):
            stroke(419, y, 23, "79cad2")
        stroke(227, 473, 5, "f1a2e8")
        for y in range(481, 487):
            stroke(419, y, 23, "79cad2")
        with self.assertRaisesRegex(ValueError, "final comparison reading"):
            check()
        for y in range(487, 491):
            stroke(419, y, 23, "79cad2")
        for x in (560, 902):
            with self.assertRaisesRegex(ValueError, "comparison time scale"):
                check()
            for y in range(514, 524):
                stroke(x, y, 18, "ccd4da")
        check()
        stroke(515, 529, 405, "161d21")
        with self.assertRaisesRegex(ValueError, "plot or scale"):
            check()

    def test_session_recording_consent_indicator_and_unsaved_warning(self):
        cases = {case for case in CAPTURE.cases() if case[-1].startswith("capture-")}
        self.assertEqual(cases, {
            (6, appearance, language, *size, "open", 1.0, recording)
            for appearance in (1, 2)
            for language in ("en", "pt_PT")
            for size in CAPTURE.SIZES
            for recording in ("capture-consent", "capture-active", "capture-unsaved")
        })

    def test_frame_results_cover_both_languages_themes_and_sizes(self):
        cases = {case for case in CAPTURE.cases() if case[-1] == "frame"}
        self.assertEqual(cases, {
            (2, appearance, language, *size, "closed", 1.0, "frame")
            for appearance in (1, 2)
            for language in ("en", "pt_PT")
            for size in CAPTURE.SIZES
        })

    def test_wide_chart_cases_preserve_source_session_and_base_cases(self):
        actual = list(CAPTURE.wide_chart_cases())
        self.assertEqual(len(actual), len(set(actual)))
        self.assertEqual(set(actual), {
            (page, appearance, language, *size, panels, 1.0, fixture)
            for page, fixture, panels in (
                (1, "monitor-detail-wide", "open"), (1, "monitor-detail-wide", "closed"),
                (1, "monitor-distribution-wide", "open"), (1, "monitor-ecu-wide", "open"),
                (1, "monitor-session-cursor-wide", "open"), (5, "playback-panels-wide", "open"),
                (5, "playback-connected-wide", "open"), (5, "playback-session-cursor-wide", "open"),
            )
            for appearance in (1, 2)
            for language in ("pt_PT", "en")
            for size in CAPTURE.SIZES
        })
        for group in (CAPTURE.monitor_cases, CAPTURE.comparison_cases, CAPTURE.playback_cases,
                      CAPTURE.timeline_session_cases, CAPTURE.trend_inspection_cases):
            self.assertTrue(set(actual).isdisjoint(group()))

    def test_trend_cursor_covers_both_ordinal_charts_at_every_desktop_size(self):
        actual = list(CAPTURE.trend_inspection_cases())
        self.assertEqual(len(actual), len(set(actual)))
        self.assertTrue(set(actual).isdisjoint(CAPTURE.cases()))
        self.assertEqual(set(actual), {
            (page, appearance, language, *size, "closed", 1.0, fixture)
            for page, fixture in ((1, "chart-cursor"), (5, "recorded-chart-cursor"), (5, "recorded-chart-reference"),
                                  (5, "recorded-chart-distribution"), (1, "chart-zoom"),
                                  (5, "recorded-chart-zoom"))
            for appearance in (1, 2)
            for language in ("en", "pt_PT")
            for size in CAPTURE.SIZES
        })

    def test_zoom_preserves_absolute_interval_and_both_limits(self):
        width, height = 960, 540
        left, top, size = 581, 321, 332

        def image(span, offset, bottom=True):
            pixels = bytearray(width * height * 3)

            def paint(x, y, length, color):
                at = (y * width + x) * 3
                pixels[at:at + length * 3] = bytes.fromhex(color) * length

            paint(left, top, size, "82939b")
            if bottom:
                paint(left, top + 35, size, "82939b")
            paint(left + offset, top + 2, span, "5145ac")
            return pixels

        def check(pixels, recorded=True):
            CAPTURE.validate_trend_overview(pixels, width, height, 1, recorded)

        check(image(135, 54))
        check(image(158, 87), recorded=False)
        for invalid in [image(135, 54, False), image(158, 87), image(135, 75), image(125, 54)]:
            with self.assertRaisesRegex(ValueError, "overview"):
                check(invalid)

    def test_trend_cursor_distinguishes_the_recorded_marker_from_a_live_gap(self):
        width, height = 960, 540

        def image(x, ring, length=140):
            pixels = bytearray(width * height * 3)
            for step in range(length):
                spread = 5 if ring and 28 <= step <= 34 else 1
                offset = 3 * ((100 + step) * width + x - spread)
                pixels[offset:offset + 6 * spread] = bytes.fromhex("87551d") * (2 * spread)
            return bytes(pixels)

        def check(pixels, recorded):
            CAPTURE.validate_trend_cursor(pixels, width, height, 1, recorded)

        check(image(501, False), False)
        check(image(557, True), True)
        comparison = bytearray(image(557, True))
        with self.assertRaisesRegex(ValueError, "missing reference"):
            CAPTURE.validate_trend_cursor(comparison, width, height, 1, True, True)
        for y in range(100, 240):
            offset = 3 * (y * width + 221)
            comparison[offset:offset + 3] = bytes.fromhex("166675")
        with self.assertRaisesRegex(ValueError, "missing interval minimum"):
            CAPTURE.validate_trend_cursor(comparison, width, height, 1, True, True)
        for y in range(176, 193):
            offset = 3 * (y * width + 410)
            comparison[offset:offset + 210] = bytes.fromhex("25323a") * 70
        with self.assertRaisesRegex(ValueError, "selection mean"):
            CAPTURE.validate_trend_cursor(comparison, width, height, 1, True, True)
        for x in range(221, 550, 14):
            offset = 3 * (148 * width + x)
            comparison[offset:offset + 21] = bytes.fromhex("24613d") * 7
        CAPTURE.validate_trend_cursor(comparison, width, height, 1, True, True)
        for pixels, recorded in (
            (image(557, False), True), (image(501, True), False),
            (image(557, True), False), (image(557, True, 62), True),
            (image(501, False)[:-3], False),
        ):
            with self.assertRaises(ValueError):
                check(pixels, recorded)

    def test_recorded_chart_covers_both_languages_themes_and_sizes(self):
        cases = {case for case in CAPTURE.cases() if case[-1] == "recorded-chart"}
        self.assertEqual(cases, {
            (5, appearance, language, *size, "closed", 1.0, "recorded-chart")
            for appearance in (1, 2)
            for language in ("en", "pt_PT")
            for size in CAPTURE.SIZES
        })

    def test_catalogue_result_and_confirmation_cover_both_viewports(self):
        cases = {case for case in CAPTURE.cases() if case[-1].startswith("catalogue")}
        self.assertEqual(cases, {
            (3, appearance, language, *size, "open", 1.0, fixture)
            for appearance in (1, 2)
            for language in ("en", "pt_PT")
            for size in CAPTURE.SIZES
            for fixture in ("catalogue", "catalogue-install")
        })

    def test_render_report_must_confirm_actual_size_and_scale(self):
        good = "Visual evidence: 1920x1080, Slint scale 2\n"
        self.assertEqual(CAPTURE.validate_render_report(good, 1920, 1080, 2.0), 2.0)
        for report in ("", good + good, good.replace("scale 2", "scale 1"), good.replace("1920", "960")):
            with self.subTest(report=report), self.assertRaises(ValueError):
                CAPTURE.validate_render_report(report, 1920, 1080, 2.0)

    def test_chart_statistics_fit_below_the_cursor_without_a_detached_unit(self):
        for theme, plot, ink, edge, surface in (
            (1, "ffffff", "25323a", "cad6db", "f5f7f8"),
            (2, "161d21", "e5edf0", "71818a", "1b2227"),
        ):
            with self.subTest(theme=theme):
                pixels = bytearray.fromhex(plot * (440 * 120))

                def bar(y, lines, length, color):
                    for row in range(y, y + lines):
                        start = row * 440 * 3
                        pixels[start:start + length * 3] = bytes.fromhex(color) * length

                def check():
                    CAPTURE.validate_card_statistics(pixels, 440, theme, 0, 440, 16)

                for y in (16, 36, 56):
                    bar(y, 10, 390, ink)
                # The panel may be clipped even if all three lines are legible.
                bar(75, 45, 440, surface)
                with self.assertRaisesRegex(ValueError, "missing chart bottom"):
                    check()
                bar(74, 1, 440, edge)
                check()
                bar(56, 10, 440, plot)
                with self.assertRaisesRegex(ValueError, "chart statistics"):
                    check()
                bar(56, 10, 390, ink)
                bar(74, 21, 440, plot)
                bar(94, 1, 440, edge)
                bar(76, 8, 14, ink)  # Only the unit wrapped to the next line.
                with self.assertRaisesRegex(ValueError, "chart statistics"):
                    check()
                # A centred field on the right can connect two lines of
                # text on the left into a single, overly tall ink band.
                for row in range(65, 77):
                    start = (row * 440 + 290) * 3
                    pixels[start:start + 270] = bytes.fromhex(ink) * 90
                with self.assertRaisesRegex(ValueError, "chart statistics"):
                    check()

    def test_connected_playback_requires_both_chart_columns_after_the_sidebar(self):
        width, height = 1440, 880
        pixels = bytearray(bytes.fromhex("161d21") * width * height)

        def chart(x, top):
            for y in range(top, top + 90):
                start = (width * y + x) * 3
                pixels[start:start + 6] = bytes.fromhex("f2bf75") * 2
            for y in range(top + 136, top + 145):
                start = (width * y + x) * 3
                pixels[start:start + 36] = bytes.fromhex("79cad2") * 12

        for top in (290, 615):
            chart(325, top)  # Adapter panel content cannot replace a trace.
            chart(1320, top)
        for top in (290, 615):
            with self.assertRaisesRegex(ValueError, "missing monitor chart"):
                CAPTURE.validate_monitor_viewport(pixels, width, height, 2, side_panel=True)
            chart(895, top)
        # A horizontal segment can coincide with a grid line for three
        # scanlines. The cursor is still continuous across all of them.
        for y in range(650, 653):
            start = (width * y + 1000) * 3
            pixels[start:start + 900] = bytes.fromhex("61747d") * 300
        CAPTURE.validate_monitor_viewport(pixels, width, height, 2, side_panel=True)

    def test_pending_playback_with_closed_panels_checks_each_caption_in_its_own_column(self):
        width, height = 1440, 880
        pixels = bytearray(bytes.fromhex("ffffff") * width * height)

        def paint(x, top, rows, color):
            for y in range(top, top + rows):
                start = (width * y + x) * 3
                pixels[start:start + 6] = bytes.fromhex(color) * 2

        def validate():
            CAPTURE.validate_monitor_viewport(
                pixels, width, height, 1, side_panel=True, menu_open=False,
            )

        for top in (347, 584):
            for x in (595, 1302):
                paint(x, top, 76, "87551d")
            paint(740, top + 111, 10, "166675")
        # A visible right-hand caption must never complete the left card.
        paint(21, 458, 10, "166675")
        paint(21, 695, 2, "166675")
        with self.assertRaisesRegex(ValueError, "clipped cursor caption: 1440x880, row 659"):
            validate()
        paint(21, 695, 10, "166675")
        validate()
        paint(740, 458, 10, "ffffff")
        with self.assertRaisesRegex(ValueError, "clipped cursor caption: 1440x880, row 422"):
            validate()

    def test_connected_first_chart_reaches_the_actual_gutter_after_the_wide_menu(self):
        # The left card spans x=546..973 with the icon menu. The y labels
        # and a marker cover 55 pixels on three rows across the cursor.
        width, height = 1440, 880
        pixels = bytearray(width * height * 3)

        def paint(x, y, count, colour):
            start = (y * width + x) * 3
            pixels[start:start + count * 3] = bytes.fromhex(colour) * count

        for top in (314, 575):
            for x, cursor in ((547, 916), (985, 1354)):
                for y in range(top, top + 86):
                    paint(x, y, 426, "ffffff")
                    paint(cursor, y, 2, "87551d")
                for y in range(top + 118, top + 127):
                    paint(x + 10, y, 12, "166675")
        for y in range(353, 356):
            paint(555, y, 55, "25323a")
        CAPTURE.validate_monitor_viewport(pixels, width, height, 1, side_panel=True)
        for y in range(353, 356):
            paint(916, y, 2, "ffffff")
        with self.assertRaisesRegex(ValueError, "missing monitor chart"):
            CAPTURE.validate_monitor_viewport(pixels, width, height, 1, side_panel=True)

    def test_cursor_survives_crosshair_and_value_but_not_a_broken_stroke(self):
        for theme, plot, cursor, tick, caption in (
            (1, "ffffff", "87551d", "25323a", "166675"),
            (2, "161d21", "f2bf75", "e5edf0", "79cad2"),
        ):
            pixels = bytearray(1440 * 880 * 3)

            def paint(x, y, length, color):
                start = (y * 1440 + x) * 3
                pixels[start:start + length * 3] = bytes.fromhex(color) * length

            for top in (314, 566):
                for left in (554, 992):
                    for y in range(top, top + 72):
                        paint(left, y, 412, plot)
                        paint(left + 362, y, 2, cursor)
                    for y in range(top + 108, top + 117):
                        paint(left, y, 12, caption)
            for y in range(348, 352):
                paint(560, y, 36, tick)
                for x in range(618, 910, 12):
                    paint(x, y, 2, tick)
            CAPTURE.validate_monitor_viewport(pixels, 1440, 880, theme, side_panel=True)
            for y in range(348, 352):
                paint(916, y, 2, plot)
            with self.assertRaisesRegex(ValueError, "missing monitor chart"):
                CAPTURE.validate_monitor_viewport(pixels, 1440, 880, theme, side_panel=True)

    def test_connected_playback_requires_a_cursor_across_the_antialiased_grid(self):
        # A horizontal temperature segment touching the half-pixel centre
        # guide on Linux covers four rows. Only the cursor crosses all four.
        for scheme, colors in (
            (1, ("ffffff", "87551d", "166675", "a43838", "ecd7d7", "c0c9cd")),
            (2, ("161d21", "f2bf75", "79cad2", "f2a5a4", "41383a", "3b474e")),
        ):
            with self.subTest(scheme=scheme):
                self.check_antialiased_grid(scheme, colors)

    def check_antialiased_grid(self, scheme, colors):
        width, height = 1440, 880
        plot, cursor, caption, line, edge, guide = map(bytes.fromhex, colors)
        pixels = bytearray(plot * width * height)

        def draw(x, y, length, color):
            start = (y * width + x) * 3
            pixels[start:start + length * 3] = color * length

        for top in (389, 635):
            for x in (890, 1342):
                for y in range(top, top + 76):
                    draw(x, y, 2, cursor)
                for y in range(top + 110, top + 119):
                    draw(x, y, 12, caption)
        for y in range(671, 675):
            if y in (672, 673):
                draw(1040, y, 277, guide)
                draw(1317, y, 64, line)
            else:
                draw(1317, y, 80, edge)
            draw(1342, y, 2, cursor)
        CAPTURE.validate_monitor_viewport(pixels, width, height, scheme, side_panel=True)
        for y in range(671, 675):
            draw(1342, y, 2, plot)
        with self.assertRaisesRegex(ValueError, "missing monitor chart"):
            CAPTURE.validate_monitor_viewport(pixels, width, height, scheme, side_panel=True)

    def test_menu_only_layout_requires_two_rows_to_its_right(self):
        width, height = 1440, 880
        pixels = bytearray(bytes.fromhex("ffffff") * width * height)

        def chart(x, top):
            for y in range(top, top + 90):
                start = (width * y + x) * 3
                pixels[start:start + 6] = bytes.fromhex("87551d") * 2
            for y in range(top + 136, top + 145):
                start = (width * y + x) * 3
                pixels[start:start + 36] = bytes.fromhex("166675") * 12

        for top in (290, 615):
            chart(154, top)  # Menu content is not the first plot.
            chart(1320, top)
        for top in (290, 615):
            with self.assertRaisesRegex(ValueError, "missing monitor chart"):
                CAPTURE.validate_monitor_viewport(pixels, width, height, 1, menu_open=True)
            chart(710, top)
        CAPTURE.validate_monitor_viewport(pixels, width, height, 1, menu_open=True)

    def test_menu_closed_checks_the_left_aligned_caption_without_counting_sidebar_text(self):
        width, height = 960, 540
        pixels = bytearray(bytes.fromhex("161d21") * width * height)

        def caption(x):
            for y in range(510, 520):
                start = (width * y + x) * 3
                pixels[start:start + 36] = bytes.fromhex("79cad2") * 12

        for y in range(380, 457):
            start = (width * y + 835) * 3
            pixels[start:start + 6] = bytes.fromhex("f2bf75") * 2
        caption(244)
        with self.assertRaisesRegex(ValueError, "clipped cursor caption"):
            CAPTURE.validate_monitor_viewport(pixels, width, height, 2, menu_open=False)
        caption(292)
        CAPTURE.validate_monitor_viewport(pixels, width, height, 2, menu_open=False)
        with self.assertRaisesRegex(ValueError, "clipped cursor caption"):
            CAPTURE.validate_monitor_viewport(pixels, width, height, 2, menu_open=True)

    def test_expanded_checks_follow_the_rendered_view_and_available_panels(self):
        for theme in (1, 2):
            check = CAPTURE.expanded_checks
            self.assertEqual(check("monitor-detail", "open", theme), (theme, False, False))
            self.assertEqual(check("monitor-detail-wide", "closed", theme), (theme, False, True))
            self.assertEqual(check("monitor-distribution", "open", theme), (theme, True, False))
            self.assertEqual(check("monitor-distribution-wide", "open", theme), (theme, True, True))
            self.assertEqual(check("playback-panels-wide", "open", theme), (theme, False, True))
            self.assertEqual(check("playback-connected-wide", "open", theme), (theme, False, False))
            self.assertIsNone(check("monitor-distribution", "closed", theme))
            self.assertIsNone(check("monitor-ecu-wide", "open", theme))
            self.assertIsNone(check("playback-compare", "closed", theme))

    def test_recorded_peak_marks_the_first_tie_at_four_seconds_instead_of_the_cursor(self):
        for theme, color in ((1, "166675"), (2, "79cad2")):
            pixels = bytearray(960 * 540 * 3)
            ink = bytes.fromhex(color)

            def mark(x):
                for top in range(321, 490, 9):
                    for y in range(top, top + 4):
                        offset = 3 * (960 * y + x)
                        pixels[offset:offset + 6] = ink * 2

            edge = bytes.fromhex("82939b" if theme == 1 else "61747d")

            def frame(left, color):
                for x in (left, 933):
                    for y in range(315, 490):
                        offset = 3 * (960 * y + x)
                        pixels[offset:offset + 3] = color

            frame(511, edge)
            mark(669)  # 12 s cursor, no unique pair
            with self.assertRaisesRegex(ValueError, "missing peak"):
                CAPTURE.validate_file_peak(pixels, theme)
            mark(605)
            with self.assertRaisesRegex(ValueError, "missing signed mean"):
                CAPTURE.validate_file_peak(pixels, theme)
            guide = bytes.fromhex("24613d" if theme == 1 else "8dd4ab")
            for x in range(270, 460, 14):
                offset = 3 * (960 * 380 + x)
                pixels[offset:offset + 21] = guide * 7
            CAPTURE.validate_file_peak(pixels, theme)

            # A text-only menu is 24 px narrower. Keeping the old peak at
            # x=605 would now put it over the wrong pair of observations.
            frame(511, bytes(3))
            with self.assertRaisesRegex(ValueError, "peak frame"):
                CAPTURE.validate_file_peak(pixels, theme)
            frame(487, edge)
            with self.assertRaisesRegex(ValueError, "missing peak"):
                CAPTURE.validate_file_peak(pixels, theme)
            mark(581)
            CAPTURE.validate_file_peak(pixels, theme)

    def test_difference_time_ticks_are_even_and_opaque(self):
        for theme, color in ((1, "25323a"), (2, "e5edf0")):
            pixels = bytearray(250 * 10 * 3)
            for x in (20, 70, 170, 220, 136):
                for y in range(3, 7):
                    offset = (250 * y + x) * 3
                    pixels[offset:offset + 9] = bytes.fromhex(color) * 3
            with self.assertRaisesRegex(ValueError, "uneven"):
                CAPTURE.validate_pair_ticks(pixels, 250, 0, 0, theme)
            for y in range(3, 7):
                offset = (250 * y + 120) * 3
                pixels[offset:offset + 9] = bytes.fromhex(color) * 3
            CAPTURE.validate_pair_ticks(pixels, 250, 0, 0, theme)

    def test_difference_plot_leaves_room_for_the_jump_controls_in_both_themes(self):
        for theme, border in ((1, "82939b"), (2, "61747d")):
            width, height = 960, 540
            edge = bytes.fromhex(border) * 224

            def check(rows):
                pixels = bytearray(width * height * 3)
                for x, y in rows:
                    start = (width * y + x) * 3
                    pixels[start:start + len(edge)] = edge
                CAPTURE.validate_pair_viewport(pixels, width, height, theme)

            check([(242, 362), (242, 461), (516, 309), (516, 498)])
            check([(21, 336), (21, 435)])
            with self.assertRaisesRegex(ValueError, "clipped unpaired controls"):
                check([(218, 381), (218, 480)])
            with self.assertRaisesRegex(ValueError, "missing difference plot"):
                check([(516, 309), (516, 498)])
            with self.assertRaisesRegex(ValueError, "missing difference plot"):
                check([(21, 362), (242, 461)])
            with self.assertRaisesRegex(ValueError, "missing difference plot"):
                check([(9, 361), (9, 430)])

    def test_wide_view_requires_more_space_than_the_normal_open_menu(self):
        for theme, accent in ((1, "166675"), (2, "79cad2")):
            width, height = 960, 540
            pixels = bytearray(width * height * 3)

            def paint(left, y, length):
                start = (width * y + left) * 3
                pixels[start:start + length * 3] = bytes.fromhex(accent) * length

            paint(510, 200, 400)
            paint(510, 505, 400)
            CAPTURE.validate_expanded_viewport(pixels, width, height, theme)
            with self.assertRaisesRegex(ValueError, "wide chart"):
                CAPTURE.validate_expanded_viewport(pixels, width, height, theme, wide=True)
            paint(280, 200, 640)
            # Extending just one edge must not disguise a cropped card.
            with self.assertRaisesRegex(ValueError, "wide chart"):
                CAPTURE.validate_expanded_viewport(pixels, width, height, theme, wide=True)
            paint(280, 505, 640)
            CAPTURE.validate_expanded_viewport(pixels, width, height, theme, wide=True)
            pixels[:] = bytes(len(pixels))
            paint(280, 300, 640)
            paint(280, 505, 640)
            with self.assertRaisesRegex(ValueError, "wide chart"):
                CAPTURE.validate_expanded_viewport(pixels, width, height, theme, wide=True)

    def test_expanded_plot_needs_a_complete_frame_beyond_the_sidebar(self):
        for theme, accent in ((1, "166675"), (2, "79cad2")):
            width, height = 960, 540
            pixels = bytearray(width * height * 3)

            def paint(x, y, length):
                start = (width * y + x) * 3
                pixels[start:start + length * 3] = bytes.fromhex(accent) * length

            paint(510, 286, 400)
            paint(35, 505, 400)  # Sidebar content cannot close the card.
            for x in range(510, 901, 65):
                paint(x, 480, 60)  # Separate bars must not pass as an edge.
            with self.assertRaisesRegex(ValueError, "clipped expanded chart"):
                CAPTURE.validate_expanded_viewport(pixels, width, height, theme)
            paint(510, 524, 400)
            CAPTURE.validate_expanded_viewport(pixels, width, height, theme)

    def test_wide_histogram_edges_and_bars_cannot_substitute_for_table_rows(self):
        width, height = 1440, 880
        for theme, accent in ((1, "166675"), (2, "79cad2")):
            pixels = bytearray(width * height * 3)

            def paint(x, y, length):
                start = (width * y + x) * 3
                pixels[start:start + length * 3] = bytes.fromhex(accent) * length

            for y in (297, 841):
                paint(530, y, 874)
            for y in range(489, 810):
                paint(565, y, 131)
            with self.assertRaisesRegex(ValueError, "missing or wrapped interval limits"):
                CAPTURE.validate_expanded_viewport(pixels, width, height, theme, True)
            for y in (376, 401):
                paint(206, y, 278)
            CAPTURE.validate_expanded_viewport(pixels, width, height, theme, True)
            paint(206, 437, 278)
            with self.assertRaisesRegex(ValueError, "missing or wrapped interval limits"):
                CAPTURE.validate_expanded_viewport(pixels, width, height, theme, True)

    def test_interval_cells_do_not_split_the_last_decimal_in_a_selected_bin(self):
        for size in (0, 25, 36):
            width, height = 960, 540
            pixels = bytearray(width * height * 3)
            for x, row, count in ((510, 300, 400), (510, 510, 400),
                                  (210, 398, 218), (210, 398 + size, 218)):
                start = (width * row + x) * 3
                pixels[start:start + count * 3] = bytes.fromhex("166675") * count
            # The selected navigation row shares the interval outline ink.
            for y in range(135, 150):
                start = (width * y + 10) * 3
                pixels[start:start + 196 * 3] = bytes.fromhex("166675") * 196
            if size == 25:
                CAPTURE.validate_expanded_viewport(pixels, width, height, 1, True)
            else:
                with self.assertRaisesRegex(ValueError, "missing or wrapped interval limits"):
                    CAPTURE.validate_expanded_viewport(pixels, width, height, 1, True)

    def test_monitor_export_requires_the_actual_plot_and_its_caption(self):
        # A nonuniform image and even an intact graph can hide the reading.
        width, height = 960, 540
        pixels = bytearray(b"\xff\xff\xff" * width * height)

        def stroke(x, y, size, color):
            start = (width * y + x) * 3
            pixels[start:start + size * 3] = bytes.fromhex(color) * size

        with tempfile.TemporaryDirectory() as directory:
            source = Path(directory) / "monitor.ppm"
            target = Path(directory) / "monitor.png"

            def convert():
                source.write_bytes(b"P6\n960 540\n255\n" + pixels)
                CAPTURE.convert_ppm(source, target, width, height, monitor_theme=1)

            for y in range(90, 180):
                stroke(127, y, 2, "87551d")  # Only in the sidebar.
            with self.assertRaisesRegex(ValueError, "missing monitor chart"):
                convert()
            for y in range(330, 408):
                if y not in (350, 351, 372, 392):
                    stroke(802, y, 2, "87551d")
            for y in range(470, 472):
                stroke(482, y, 16, "166675")
            with self.assertRaisesRegex(ValueError, "clipped cursor caption"):
                convert()
            self.assertFalse(target.exists())
            for y in range(472, 479):
                stroke(482, y, 16, "166675")
            with self.assertRaisesRegex(ValueError, "missing chart bottom"):
                convert()
            stroke(470, 528, 472, "cad6db")
            stroke(470, 529, 472, "f5f7f8")
            for y in range(488, 498):
                stroke(482, y, 200, "25323a")
            with self.assertRaisesRegex(ValueError, "chart statistics"):
                convert()
            self.assertFalse(target.exists())
            for y in range(506, 516):
                stroke(482, y, 240, "25323a")
            convert()
            self.assertTrue(target.is_file())

    def test_a_sloping_amber_trace_cannot_pass_as_a_vertical_cursor(self):
        width, height = 960, 540
        pixels = bytearray(bytes.fromhex("ffffff") * width * height)
        for y in range(330, 408):
            start = (width * y + 500 + y) * 3
            pixels[start:start + 6] = bytes.fromhex("87551d") * 2
        for y in range(458, 467):
            start = (width * y + 495) * 3
            pixels[start:start + 36] = bytes.fromhex("166675") * 12
        with self.assertRaisesRegex(ValueError, "missing monitor chart"):
            CAPTURE.validate_monitor_viewport(pixels, width, height, 1)

    def test_wide_monitor_must_include_both_bottom_charts(self):
        width, height = 1440, 880
        pixels = bytearray(bytes.fromhex("161d21") * width * height)
        for x, top in ((580, 280), (1300, 280), (580, 556), (1300, 556)):
            for y in range(top, top + 82):
                start = (width * y + x) * 3
                pixels[start:start + 3] = bytes.fromhex("f2bf75")
            start = (width * (top + 140) + x - 360) * 3
            for _ in range(9):
                pixels[start:start + 3] = bytes.fromhex("79cad2")
                start += width * 3
            if (x, top) != (1300, 556):
                with self.assertRaisesRegex(ValueError, "missing monitor chart"):
                    CAPTURE.validate_monitor_viewport(pixels, width, height, 2)
        CAPTURE.validate_monitor_viewport(pixels, width, height, 2)

    def test_valid_pixels_produce_png_and_digest(self):
        with tempfile.TemporaryDirectory() as directory:
            source = Path(directory) / "source.ppm"
            target = Path(directory) / "target.png"
            source.write_bytes(b"P6\n2 1\n255\n\x00\x00\x00\xff\xff\xff")
            digest = CAPTURE.convert_ppm(source, target, 2, 1)
            self.assertTrue(target.read_bytes().startswith(b"\x89PNG\r\n\x1a\n"))
            self.assertEqual(digest, CAPTURE.hashlib.sha256(target.read_bytes()).hexdigest())

    def test_rejects_bad_dimensions_truncation_uniform_and_extra_bytes(self):
        for payload in (
            b"P6\n1 2\n255\n\x00\x00\x00\xff\xff\xff",
            b"P6\n2 1\n255\n\x00\x00\x00",
            b"P6\n2 1\n255\n\xff\xff\xff\xff\xff\xff",
            b"P6\n2 1\n255\n\x00\x00\x00\xff\xff\xff\x00",
        ):
            with self.subTest(payload=payload), tempfile.TemporaryDirectory() as directory:
                source = Path(directory) / "source.ppm"
                target = Path(directory) / "target.png"
                source.write_bytes(payload)
                with self.assertRaises(ValueError):
                    CAPTURE.convert_ppm(source, target, 2, 1)
                self.assertFalse(target.exists())

    def test_visual_mode_returns_before_production_services(self):
        source = (ROOT / "experiments/slint-preview/src/main.rs").read_text(encoding="utf-8")
        main = source.split("fn main() ->", 1)[1]
        self.assertLess(
            main.index("return visual_evidence::run(args);"),
            main.index("RuntimePaths::for_current_user"),
        )


if __name__ == "__main__":
    unittest.main()
