"""Check workbench result grouping and explicitly declared theme contrast."""
import re
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
UI = ROOT / "experiments/slint-preview/ui/main.slint"
THEME = UI.with_name("workbench-theme.slint")


def luminance(value):
    rgb = [int(value[index:index + 2], 16) / 255 for index in (0, 2, 4)]
    linear = [v / 12.92 if v <= 0.04045 else ((v + 0.055) / 1.055) ** 2.4 for v in rgb]
    return sum(v * weight for v, weight in zip(linear, (0.2126, 0.7152, 0.0722)))


def contrast(first, second):
    light, dark = sorted((luminance(first), luminance(second)), reverse=True)
    return (light + 0.05) / (dark + 0.05)


def theme_pair(theme, token):
    pattern = rf"\b{re.escape(token)}: known-scheme \? \(dark \? #([0-9A-Fa-f]{{6}}) : #([0-9A-Fa-f]{{6}})\)"
    match = re.search(pattern, theme)
    if not match:
        raise AssertionError(f"Missing explicit light/dark palette token: {token}")
    return match.groups()


class SlintResultPresentationTests(unittest.TestCase):
    def setUp(self):
        self.ui = UI.read_text(encoding="utf-8")
        self.theme = THEME.read_text(encoding="utf-8")

    def test_pinned_guides_contrast_against_both_chart_backgrounds(self):
        for fill in ("plot", "panel"):
            for guide in ("control-border", "border"):
                for ink, bg in zip(theme_pair(self.theme, guide), theme_pair(self.theme, fill)):
                    self.assertGreaterEqual(contrast(ink, bg), 3.0, (guide, fill))
            for key in ("chart-violet", "foreground", "warning"):
                for ink, bg in zip(theme_pair(self.theme, key), theme_pair(self.theme, fill)):
                    self.assertGreaterEqual(contrast(ink, bg), 4.5, (key, fill))

    def test_card_cursor_has_a_contrasting_halo_for_every_change_bar(self):
        dashboard = UI.with_name("dashboard.slint").read_text(encoding="utf-8")
        cursor = dashboard.split("if root.interactive : Rectangle {", 1)[1].split(
            "if root.interactive : TimeInspector", 1
        )[0]
        halo, stroke = re.findall(r"border-color: WorkbenchTheme\.([a-z-]+);", cursor)
        for token in ("accent", "warning", "observed", "error", "chart-violet",
                      "chart-magenta", "foreground", stroke):
            for bar, edge in zip(theme_pair(self.theme, token), theme_pair(self.theme, halo)):
                self.assertGreaterEqual(contrast(bar, edge), 3.0, (token, halo))
        for ink, plot in zip(theme_pair(self.theme, stroke), theme_pair(self.theme, "plot")):
            self.assertGreaterEqual(contrast(ink, plot), 4.5)

    def test_graph_guides_have_three_to_one_contrast(self):
        for grid, background in zip(theme_pair(self.theme, "chart-grid"), theme_pair(self.theme, "plot")):
            self.assertGreaterEqual(contrast(grid, background), 3.0)
        for guide, background in zip(theme_pair(self.theme, "scale-guide"), theme_pair(self.theme, "plot")):
            self.assertGreaterEqual(contrast(guide, background), 3.0)
        chart = self.theme.split("export component WorkbenchChart ", 1)[1]
        border = re.search(r"border-color: WorkbenchTheme\.([a-z-]+);", chart)
        self.assertIsNotNone(border)
        for edge, background in zip(theme_pair(self.theme, border[1]), theme_pair(self.theme, "plot")):
            self.assertGreaterEqual(contrast(edge, background), 3.0)
        guides = self.theme.split("for centre in [", 1)[1].split("    Path {", 1)[0]
        for label in ("top-label", "middle-label", "bottom-label"):
            self.assertIn(f"{label}.y + {label}.height / 2", guides)
        self.assertIn("y: round(centre / 1px) * 1px;", guides)
        self.assertIn("height: 1px;", guides)
        self.assertIn("background: WorkbenchTheme.scale-guide;", guides)
        self.assertIn("background: WorkbenchTheme.foreground;", guides)
        self.assertIn("commands: trend.commands;", self.ui)
        self.assertIn("stroke-width: 2.4px;", self.theme)
        self.assertIn("stroke: root.ink;", self.theme)
        for token in ("accent", "warning", "observed", "error", "chart-violet", "chart-magenta"):
            for ink, plot in zip(theme_pair(self.theme, token), theme_pair(self.theme, "plot")):
                self.assertGreaterEqual(contrast(ink, plot), 3.0, token)

    def test_explicit_text_colors_have_four_point_five_contrast(self):
        for token in ("foreground", "accent", "observed", "warning", "error"):
            for background in ("surface", "panel"):
                for foreground, fill in zip(theme_pair(self.theme, token), theme_pair(self.theme, background)):
                    with self.subTest(token=token, background=background, foreground=foreground):
                        self.assertGreaterEqual(contrast(foreground, fill), 4.5)

    def test_replay_error_remains_accessible_without_replay_controls(self):
        notice, controls = self.ui.split("if root.recording-replay-available : VerticalBox {")
        self.assertIn('if root.recording-replay-status != "" : Text {', notice)
        alert = notice.split('if root.recording-replay-status != "" : Text {')[1].split("}")[0]
        self.assertIn("text: root.recording-replay-status;", alert)
        self.assertIn("accessible-label: self.text;", alert)
        self.assertNotIn("text: root.recording-replay-status;", controls)

    def test_inventory_selector_and_observations_are_accessible(self):
        action, card = self.ui.split("if root.pid-inventory-rows.length > 0 : WorkbenchResultCard {")
        self.assertIn('text: @tr("Check PID support by ECU");', action)
        self.assertIn("enabled: root.workbench-page == 3 && root.probe-available && !root.demo-active;", action)
        card = card.split("if root.native-capability-rows.length == 0", 1)[0]
        self.assertIn("text: root.native-capability-age-description;", card)
        self.assertIn('accessible-label: @tr("Data PIDs (hexadecimal)");', card)
        self.assertIn("accessible-role: combobox;", card)
        self.assertIn("root.select-inventory-range(self.current-index);", card)
        self.assertIn("text: root.pid-inventory-row-text(row);", card)
        self.assertIn("accessible-label: self.text;", card)

    def test_result_cards_follow_existing_observation_conditions(self):
        for predicate in (
            'if root.offline-coverage-text != "" :',
            'if root.scan-coverage-text != "" :',
            'if root.offline-vin-message != "" :',
            "if root.live-result-present :", "if root.native-dtc-result-present :",
            "if root.native-readiness-status-key != ReadinessDisplayStatus.none :",
            "if root.recorded-frames.length > 0 :",
            "if root.native-frame-rows.length > 0 :",
            'if root.console-adapter-result != "" :',
            'if root.console-reply-code == "0100" :',
            'if root.console-reply-code == "0101" :',
            'if root.console-reply-code == "0902" :',
            'if root.console-reply-code != "" && root.live-result-present :',
            'if root.console-reply-code != "" && root.native-dtc-result-present :',
            "if root.pid-inventory-rows.length > 0 :",
            "if root.native-capability-rows.length > 0 :", "if root.recording-summary-present :",
        ):
            self.assertIn(f"{predicate} WorkbenchResultCard {{", self.ui)
        self.assertIn("for trend in root.live-trends: WorkbenchResultCard {", self.ui)
        self.assertIn("if root.custom-pid-result-present : WorkbenchResultCard {", self.ui)
        self.assertIn("for entry in root.custom-pid-monitor-entries : WorkbenchResultCard {", self.ui)
        self.assertIn("for trend in root.recorded-history.charts : WorkbenchResultCard {", self.ui)
        self.assertEqual(self.ui.count("WorkbenchResultCard {"), 27)
        self.assertIn("export component WorkbenchResultCard inherits Rectangle", self.theme)
        self.assertIn("@children", self.theme)

    def test_historical_rows_expose_their_age_and_never_dispatch_a_request(self):
        card = self.ui.split("if root.native-frame-rows.length > 0 : WorkbenchResultCard {", 1)[1]
        card = card.split("Rectangle { height: 1px;", 1)[0]
        self.assertIn("text: root.native-frame-age-description;", card)
        self.assertIn("for row in root.native-frame-rows : Text {", card)
        self.assertIn("text: root.native-frame-row-text(row);", card)
        self.assertIn("accessible-label: self.text;", card)
        self.assertNotIn("root.read-frame()", card)
        self.assertNotIn("root.read-live(", card)

    def test_adapter_identity_card_exposes_the_reply_and_its_limitations(self):
        self.assertIn('console-adapter-result: root.console-reply-code == "ATI" && root.console-adapter-name != ""', self.ui)
        self.assertIn("root.observation-age(root.console-adapter-age)", self.ui)
        card = self.ui.split('if root.console-adapter-result != "" : WorkbenchResultCard {', 1)[1]
        card = card.split('if root.console-reply-code == "0100" :', 1)[0]
        self.assertIn("text: root.console-adapter-result;", card)
        self.assertIn("does not verify firmware authenticity or communication with the vehicle", card)
        self.assertEqual(card.count("accessible-role: text;"), 2)
        self.assertEqual(card.count("accessible-label: self.text;"), 2)
        self.assertNotIn("root.submit-console()", card)

    def test_offline_vin_keeps_keyboard_and_pointer_away_from_vehicle_dispatch(self):
        manual = self.ui.split('text: @tr("Offline VIN inspection");', 1)[1]
        manual = manual.split('visible: root.workbench-page == 4;', 1)[0]
        self.assertIn("accepted(value) => { root.check-entered-vin(); }", manual)
        self.assertIn("clicked => { root.check-entered-vin(); }", manual)
        self.assertIn("edited(value) => { root.edit-offline-vin(value); }", manual)
        self.assertIn("root.clear-entered-vin(); manual-vin.focus();", manual)
        self.assertIn("accessible-live-region: polite;", manual)
        self.assertNotIn("root.read-vin()", manual)

    def test_recorded_chart_keeps_response_text_and_accessible_measurements(self):
        replay = self.ui.split("if root.recording-replay-available : VerticalBox {", 1)[1]
        before, charts = replay.split("recorded-charts := VerticalLayout {", 1)
        self.assertIn("visible: root.recording-replay-available && root.recorded-history.charts.length > 0;", charts)
        self.assertIn("text: root.replay-row-text(row);", before)
        self.assertIn("if root.recorded-history.anonymous : WorkbenchAlert {", before)
        self.assertIn("if root.recorded-history.too-many-sources : WorkbenchAlert {", before)
        self.assertIn("if root.recorded-history.conversion-failed : WorkbenchAlert {", before)
        card = charts.split("for trend in root.recorded-history.charts : WorkbenchResultCard {", 1)[1]
        card = card.split("if root.recording-replay-available && !root.recording-incomplete", 1)[0]
        self.assertIn("text: root.recorded-trend-heading(trend);", card)
        self.assertIn("text: root.recorded-trend-summary(trend);", card)
        self.assertIn("commands: trend.commands;", card)
        self.assertIn("compact: root.height < 640px;", card)
        self.assertIn("text: root.distribution-summary(file-controls.interval, trend.unit);", card)
        self.assertEqual(card.count("accessible-role: text;"), 4)
        self.assertEqual(card.count("accessible-label: self.text;"), 4)
        self.assertNotIn("root.read-live", card)

    def test_chart_is_bounded_and_preserves_summary(self):
        # Compact inspectable trends reserve a second line for gap navigation
        # and range statistics. Panels retain their original height.
        self.assertIn(
            "height: min(root.compact ? (root.marks.readings.length > 0 ? 150px : 176px) : 220px, "
            "max(144px, self.width * 0.4));",
            " ".join(self.theme.split()),
        )
        self.assertEqual(self.ui.count("summary: root.interval-summary(self.interval, trend.unit);"), 2)
        self.assertIn("in property <bool> compact: false;", self.theme)
        self.assertIn("text: root.live-trend-summary(trend);", self.ui)
        self.assertIn('text: @tr("Oldest");', self.ui)
        self.assertIn('text: @tr("Newest");', self.ui)


if __name__ == "__main__":
    unittest.main()
