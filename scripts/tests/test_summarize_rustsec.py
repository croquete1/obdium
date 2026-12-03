import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from summarize_rustsec import summarize


class RustSecSummaryTests(unittest.TestCase):
    def test_clean_report(self):
        self.assertEqual(summarize({"vulnerabilities": {"count": 0}, "warnings": {}}),
                         {"vulnerability_count": 0, "warning_count": 0, "warnings": []})

    def test_warning_identity_and_order_without_advisory(self):
        report = {"vulnerabilities": {"count": 1}, "warnings": {
            "yanked": [{"package": {"name": "second", "version": "2.0.0"}, "advisory": None}],
            "unmaintained": [{"package": {"name": "first", "version": "1.0.0"},
                              "advisory": {"id": "RUSTSEC-test"}}]}}
        result = summarize(report)
        self.assertEqual(result["vulnerability_count"], 1)
        self.assertEqual(result["warning_count"], 2)
        self.assertEqual(result["warnings"], [
            {"category": "unmaintained", "name": "first", "version": "1.0.0",
             "advisory": "RUSTSEC-test"},
            {"category": "yanked", "name": "second", "version": "2.0.0", "advisory": None}])

    def test_malformed_reports_fail(self):
        for report in ({"vulnerabilities": {"count": True}, "warnings": {}},
                       {"vulnerabilities": {"count": 0}, "warnings": []},
                       {"vulnerabilities": {"count": 0}, "warnings": {"yanked": [{}]}}):
            with self.subTest(report=report):
                with self.assertRaises((ValueError, KeyError, TypeError)):
                    summarize(report)


if __name__ == "__main__":
    unittest.main()
