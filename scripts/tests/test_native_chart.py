"""Regression checks for native chart evidence, without WebView or a vehicle."""

import importlib.util
import unittest
from pathlib import Path


SOURCE = Path(__file__).resolve().parents[1] / "benchmarks/native_chart.py"
SPEC = importlib.util.spec_from_file_location("native_chart", SOURCE)
probe = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(probe)


def evidence():
    return {
        "viewport": {"width": 960, "height": 540, "deviceScaleFactor": 1.5},
        "chartUpdateMs": {"median": 1.0, "p95": 1.5},
        "nextFramePairMs": {"median": 10, "p95": 20},
        "traceRowsPerCycle": 9, "measuredCycles": 5, "warmupCycles": 1,
        "updates": 45, "nativeEvents": 115, "distinctCanvasDigests": 9,
        "capacityVerification": {
            "oldestRetainedValue": 810, "latestRetainedValue": 1400,
            "inputRows": 61, "retainedRows": 60, "visibleCanvasChanged": True,
        },
    }


class NativeChartTest(unittest.TestCase):
    def test_exact_viewport_and_scale(self):
        report = evidence()
        probe.validate(report, 150)
        with self.assertRaises(ValueError):
            probe.validate(report, 100)
        report["viewport"]["width"] = 959
        with self.assertRaises(ValueError):
            probe.validate(report, 150)

    def test_requires_native_delivery_and_visible_retained_samples(self):
        for key in ("updates", "nativeEvents", "distinctCanvasDigests"):
            report = evidence()
            report[key] -= 1
            with self.subTest(key=key), self.assertRaises(ValueError):
                probe.validate(report, 150)
        for key, value in (("visibleCanvasChanged", False), ("inputRows", 60), ("retainedRows", 59)):
            report = evidence()
            report["capacityVerification"][key] = value
            with self.subTest(key=key), self.assertRaises(ValueError):
                probe.validate(report, 150)

    def test_rejects_nonfinite_or_reversed_timing(self):
        for key in ("chartUpdateMs", "nextFramePairMs"):
            for value in (0, float("nan"), float("inf")):
                report = evidence()
                report[key]["p95"] = value
                with self.subTest(key=key, value=value), self.assertRaises(ValueError):
                    probe.validate(report, 150)

    def test_rejects_mismatched_cycle_or_retained_endpoints(self):
        for key in ("traceRowsPerCycle", "measuredCycles", "warmupCycles",
                    "oldestRetainedValue", "latestRetainedValue"):
            report = evidence()
            fields = report if key in report else report["capacityVerification"]
            fields[key] += 1
            with self.subTest(key=key), self.assertRaises(ValueError):
                probe.validate(report, 150)

    def test_rejects_boolean_metrics_and_impossible_frame_order(self):
        for key, value in (("chartUpdateMs", True), ("nextFramePairMs", 0.5)):
            report = evidence()
            report[key]["median"] = value
            with self.subTest(key=key), self.assertRaises(ValueError):
                probe.validate(report, 150)
