"""Guard honest chart labels, VIN observations and synthetic result presentation."""
import re
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
UI = ROOT / "experiments/slint-preview/ui/main.slint"
THEME = UI.with_name("workbench-theme.slint")


class SlintDiagnosticPresentationTests(unittest.TestCase):
    def setUp(self):
        self.ui = UI.read_text(encoding="utf-8")
        self.theme = THEME.read_text(encoding="utf-8")

    def test_chart_labels_describe_actual_data_not_axis_bounds(self):
        self.assertIn("text: root.chart-range(trend);", self.ui)
        self.assertIn('@tr("Observed range: {} to {} {}", root.measurement-text(trend.minimum, root.language-index), root.measurement-text(trend.maximum, root.language-index), root.unit-text(trend.unit))', self.ui)
        self.assertIn('@tr("Independent automatic vertical scale for each ECU ({}). Axis labels are rounded.", root.unit-text(trend.unit))', self.ui)
        self.assertIn("text: root.live-trend-time-text(trend);", self.ui)
        self.assertIn('@tr("Single observed sample; no time axis.")', self.ui)
        self.assertIn("if !trend.sample-singular : HorizontalBox {", self.ui)
        self.assertIn("commands: trend.commands;", self.ui)
        self.assertIn("text: root.live-trend-summary(trend);", self.ui)

    def test_live_chart_elapsed_span_uses_localized_observed_duration(self):
        self.assertIn("elapsed-span-value: string,", self.ui)
        self.assertIn("elapsed-span-unit: string,", self.ui)
        self.assertIn(
            '@tr("Samples are in read order; elapsed span from oldest to newest: {} {}.", root.measurement-text(trend.elapsed-span-value, root.language-index), trend.elapsed-span-unit)',
            self.ui,
        )
        card = self.ui.split("for trend in root.live-trends: WorkbenchResultCard {", 1)[1]
        card = card.split("visible: root.workbench-page == 2;", 1)[0]
        text = card.split("text: root.live-trend-time-text(trend);", 1)[1].split("}", 1)[0]
        self.assertIn("accessible-role: text;", text)
        self.assertIn("accessible-label: self.text;", text)

    def test_live_chart_gap_and_summary_expose_their_visible_labels(self):
        card = self.ui.split("for trend in root.live-trends: WorkbenchResultCard {", 1)[1]
        card = card.split("visible: root.workbench-page == 2;", 1)[0]
        self.assertIn('if root.live-gap-text(trend) != "" : Text {', card)
        for label in ("live-gap-text", "live-trend-summary"):
            block = card.split(f"text: root.{label}(trend);", 1)[1].split("}", 1)[0]
            self.assertIn("accessible-role: text;", block)
            self.assertIn("accessible-label: self.text;", block)

    def test_chart_warnings_are_conditional_and_explicit(self):
        self.assertRegex(self.ui, r"if root\.live-chart-capacity-reached : WorkbenchAlert \{\s*text: root\.live-chart-capacity-warning;\s*error: false;")
        self.assertRegex(self.ui, r"if root\.live-chart-conversion-failed : WorkbenchAlert \{\s*text: root\.live-chart-conversion-warning;\s*error: true;")
        self.assertIn("fill: root.error ? WorkbenchTheme.error : WorkbenchTheme.warning;", self.theme)
        alert = self.theme.split("export component WorkbenchAlert", 1)[1].split("export component", 1)[0]
        self.assertIn("SeverityMark { error: root.error; }", alert)
        self.assertIn('root.error ? @tr("Error · {}", root.text) : @tr("Warning · {}", root.text)', alert)
        self.assertIn("accessible-label: root.message;", alert)
        self.assertIn("text: root.message;", alert)
        self.assertIn("color: WorkbenchTheme.foreground;", alert)

    def test_vin_no_read_no_data_and_missing_sources_remain_distinct(self):
        self.assertIn("for reply in root.vin-replies: WorkbenchResultCard {", self.ui)
        self.assertIn("for source in root.vin-missing-sources: WorkbenchAlert {", self.ui)
        self.assertIn("vin-no-data-message: root.vin-result-present && root.vin-no-data", self.ui)
        self.assertIn('if root.vin-no-data-message != "" : WorkbenchAlert {', self.ui)
        self.assertIn('if !root.vin-result-present : WorkbenchEmptyState {', self.ui)
        self.assertIn('Text { text: @tr("VIN") + ": " + reply.value; wrap: char-wrap; }', self.ui)
        self.assertIn('visible: root.vin-result-present;', self.ui)

    def test_vin_prerequisites_cannot_present_a_value_in_the_console(self):
        alert = 'if root.console-reply-code == "0900" || root.console-reply-code == "0901" : WorkbenchAlert {'
        card = 'if root.console-reply-code == "0902" : WorkbenchResultCard {'
        self.assertIn(alert, self.ui)
        self.assertIn(card, self.ui)
        warning, result = self.ui.split(alert, 1)[1].split(card, 1)
        self.assertIn("root.vin-outcome", warning)
        self.assertNotIn("vin-replies", warning)
        self.assertIn("for reply in root.vin-replies", result)
        self.assertNotIn("reply.value", result)
        self.assertIn("root.vin-missing-text(source)", result)
        self.assertIn("root.vin-unsupported-text(source)", result)

    def test_synthetic_values_follow_visible_warning_and_active_session(self):
        self.assertRegex(self.ui, r'if root\.demo-active : WorkbenchAlert \{\s*text: root\.synthetic-preview-heading;\s*\}\s*if root\.demo-active : WorkbenchResultCard \{\s*Text \{\s*text: @tr\("Engine speed"\);')
        self.assertIn("if root.demo-active && root.sensor-index >= 0 : WorkbenchResultCard {", self.ui)
        self.assertIn("if root.demo-active && root.dtc-service-index >= 0 : WorkbenchResultCard {", self.ui)
        self.assertEqual(self.ui.count("text: root.rpm-text;"), 1)

    def test_shared_form_labels_and_restore_gate(self):
        self.assertIn('label: @tr("Appearance");', self.ui)
        self.assertIn('out property <string> language-label: @tr("Language");', self.ui)
        self.assertIn('text: root.chart-range(trend);', self.ui)
        self.assertIn('text: root.native-dtc-age-description;', self.ui)
        self.assertIn("root.preferences-backup-available && root.restore-preferences-confirmed", self.ui)
        self.assertIn('private property <string> restore-description: @tr("I understand that restoring replaces the current preference snapshot");', self.ui)
        self.assertEqual(self.ui.count('accessible-label: self.text + ". " + root.restore-description;'), 2)


if __name__ == "__main__":
    unittest.main()
