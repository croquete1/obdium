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
        self.assertEqual(len(cases), 269)
        self.assertEqual({case for case in cases if case[-1] not in standard}, {
            (7, appearance, language, *size, "open", 1.0, "console-response")
            for appearance in (1, 2)
            for language in ("en", "pt_PT")
            for size in CAPTURE.SIZES
        } | {
            (6, appearance, language, *size, "open", 1.0, fixture)
            for appearance in (1, 2)
            for language in ("en", "pt_PT")
            for size in CAPTURE.SIZES
            for fixture in ("preference-import", "preference-restore")
        } | {
            (3, appearance, language, *size, "open", 1.0, fixture)
            for appearance in (1, 2)
            for language in ("en", "pt_PT")
            for size in CAPTURE.SIZES
            for fixture in ("catalogue-save", "catalogue-tauri", "catalogue-empty")
        })
        imports = {case for case in cases if case[-1] == "imported"}
        self.assertEqual(imports, {
            (6, appearance, language, *size, "open", 1.0, "imported")
            for appearance in (1, 2)
            for language in ("en", "pt_PT")
            for size in CAPTURE.SIZES
        })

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
            for fixture in ("catalogue", "catalogue-install", "catalogue-empty", "catalogue-save", "catalogue-tauri")
        })

    def test_render_report_must_confirm_actual_size_and_scale(self):
        good = "Visual evidence: 1920x1080, Slint scale 2\n"
        self.assertEqual(CAPTURE.validate_render_report(good, 1920, 1080, 2.0), 2.0)
        for report in ("", good + good, good.replace("scale 2", "scale 1"), good.replace("1920", "960")):
            with self.subTest(report=report), self.assertRaises(ValueError):
                CAPTURE.validate_render_report(report, 1920, 1080, 2.0)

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
