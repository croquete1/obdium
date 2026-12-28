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
        self.assertIn("color: root.error ? WorkbenchTheme.error : WorkbenchTheme.warning;", self.theme)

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
        self.assertIn('accessible-label: self.text + ". " + @tr("I understand that restoring replaces the current preference snapshot");', self.ui)

    def test_protocol_evidence_panel_keeps_unknowns_explicit_and_accessible(self):
        self.assertIn("connection-scroll := ScrollView {", self.ui)
        self.assertIn('out property <string> native-protocol-requested-text:', self.ui)
        self.assertIn('out property <string> native-protocol-reported-text:', self.ui)
        self.assertIn('out property <string> native-protocol-ecu-text:', self.ui)
        self.assertIn('out property <string> native-protocol-duration-text:', self.ui)
        self.assertIn('@tr("Adapter report (AT DPN): no validated result in this session")', self.ui)
        self.assertIn('@tr("ECU sources: none confirmed in this session")', self.ui)

        panel = self.ui.split("text: root.native-protocol-evidence-heading;", 1)[1]
        panel = panel.split("\n                        }\n                    }", 1)[0]
        for field in (
            "native-protocol-requested-text",
            "native-protocol-reported-text",
            "native-protocol-ecu-text",
            "native-protocol-duration-text",
            "native-protocol-evidence-note",
        ):
            with self.subTest(field=field):
                text = panel.split(f"text: root.{field};", 1)[1].split("}", 1)[0]
                self.assertIn("accessible-role: text;", text)
                self.assertIn("accessible-label: self.text;", text)

    def test_protocol_note_never_affirms_unconfirmed_correlation(self):
        note = self.ui.split("native-protocol-evidence-note:", 1)[1].split(";", 1)[0]
        self.assertIn("root.native-protocol-evidence-confirmed", note)
        self.assertIn('@tr("Protocol correlation is not confirmed. Probe duration is not a measured CAN bus rate.")', note)

    def test_protocol_positive_evidence_requires_a_valid_report_and_ecu_sources(self):
        self.assertIn("native-protocol-evidence-confirmed:", self.ui)
        evidence = self.ui.split("native-protocol-evidence-confirmed:", 1)[1].split(";", 1)[0]
        for condition in ("!root.native-protocol-probe-pending", "root.native-reported-protocol-number >= 1",
                          "root.native-reported-protocol-number <= 9", 'root.native-confirmed-ecu-sources != ""'):
            self.assertIn(condition, evidence)
        for field in ("native-protocol-reported-text", "native-protocol-ecu-text"):
            value = self.ui.split(field + ":", 1)[1].split(";", 1)[0]
            self.assertIn("root.native-protocol-evidence-confirmed", value)

    def test_probe_duration_requires_confirmed_evidence_and_a_present_value(self):
        duration = self.ui.split("native-protocol-duration-text:", 1)[1].split(";", 1)[0]
        self.assertIn("root.native-protocol-evidence-confirmed", duration)
        self.assertIn("root.native-probe-duration-present", duration)
        self.assertIn('root.native-probe-duration-value != ""', duration)


if __name__ == "__main__":
    unittest.main()
