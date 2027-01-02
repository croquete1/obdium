"""Guard navigation-only shortcuts and shared native workbench components."""
import re
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
UI = ROOT / "experiments/slint-preview/ui/main.slint"
THEME = UI.with_name("workbench-theme.slint")


class SlintSharedWorkbenchTests(unittest.TestCase):
    def setUp(self):
        self.ui = UI.read_text(encoding="utf-8")
        self.theme = THEME.read_text(encoding="utf-8")

    def test_seven_shortcuts_use_the_same_page_selection_as_pointer(self):
        self.assertIn("navigate(page) => { root.select-workbench-page(page); }", self.ui)
        self.assertIn("if (page >= 1 && page <= 7)", self.ui)
        self.assertIn("root.workbench-navigation-open = true;", self.ui)
        self.assertIn("root.workbench-page = page;", self.ui)
        shortcut_source = self.theme.split("export component WorkbenchShortcutScope", 1)[1]
        shortcut_source = shortcut_source.split("export component WorkbenchChart", 1)[0]
        self.assertEqual(shortcut_source.count("KeyBinding {"), 7)
        for page in range(1, 8):
            self.assertIn(f'keys: @keys(Control + "{page}");', shortcut_source)
            self.assertIn(f"activated => {{ root.navigate({page}); }}", shortcut_source)
            self.assertEqual(self.ui.count(f"clicked => {{ root.select-workbench-page({page}); }}"), 1)
        self.assertEqual(re.findall(r"activated => \{ ([^}]+) \}", shortcut_source),
                         [f"root.navigate({page});" for page in range(1, 8)])
        self.assertIn("focus-on-click: false;", shortcut_source)
        self.assertIn("focus-on-tab-navigation: false;", shortcut_source)

    def test_shared_fields_keep_original_controls_and_accessible_labels(self):
        for label in (
            "Serial port",
            "Host serial baud rate",
            "Vehicle-side OBD protocol",
            "Appearance",
        ):
            self.assertRegex(self.ui, rf'WorkbenchFormField \{{\s*label: @tr\("{re.escape(label)}"\);')
            self.assertIn(f'accessible-label: @tr("{label}");', self.ui)
        self.assertRegex(self.ui, r'WorkbenchFormField \{\s*label: root\.language-label;')
        self.assertIn('accessible-label: root.language-label;', self.ui)
        self.assertIn("baud-choice.current-index, protocol-choice.current-index", self.ui)

    def test_chart_keeps_one_full_path_and_one_bounded_change_overlay(self):
        chart = self.theme.split("export component WorkbenchChart", 1)[1]
        self.assertEqual(chart.count("Path {"), 2)
        self.assertEqual(chart.count("viewbox-width: 1;"), 1)
        self.assertEqual(chart.count("viewbox-height: 1;"), 1)
        self.assertIn("[root.rise-at, root.fall-at]", chart)
        self.assertIn("root.position-x(max(0, end - 2))", chart)
        self.assertIn('commands: i == 0 ? "M 0 1 L 1 0" : "M 0 0 L 1 1"', chart)
        self.assertEqual(chart.count("viewbox-width: 100;"), 1)
        self.assertEqual(chart.count("viewbox-height: 100;"), 1)
        self.assertEqual(chart.count("for centre in ["), 1)
        guides = chart.split("for centre in [", 1)[1].split("] : Rectangle", 1)[0]
        self.assertEqual([item.strip() for item in guides.split(",")], [
            f"{name}-label.y + {name}-label.height / 2" for name in ("top", "middle", "bottom")
        ])
        self.assertIn("commands: root.commands;", chart)
        detail = UI.with_name("trend-inspection.slint").read_text(encoding="utf-8")
        self.assertEqual(self.ui.count("full-commands: trend.commands;"), 2)
        self.assertIn("commands: root.state.zoomed ? root.state.detail.commands : root.full-commands;", detail)
        self.assertEqual(self.ui.count("localize(value) => { return root.measurement-text(value, root.language-index); }"), 2)
        for label, y in (("top", "0.0818"), ("middle", "0.5"), ("bottom", "0.9182")):
            self.assertEqual(self.ui.count(f"full-{label}: trend.tick-{label};"), 2)
            self.assertIn(
                f"tick-{label}: root.localize(root.state.zoomed ? root.state.detail.tick-{label} : root.full-{label});",
                detail,
            )
            self.assertIn(f"text: root.tick-{label};", chart)
            self.assertIn(f"y: 8px + root.graph-height * {y} - self.height / 2;", chart)
        self.assertEqual(chart.count("Path {\n        x: root.tick-gutter;"), 1)
        self.assertIn("for index in root.marks.missing", chart)
        self.assertIn("if root.selected-observed : Rectangle", chart)
        self.assertIn('root.marks.readings[root.selected-position - 1].value != "" : root.marks.cursor-present;', chart)
        self.assertIn("root.marks.readings[root.selected-position - 1].y", chart)
        self.assertIn(": root.marks.cursor-y) / 100", chart)
        self.assertEqual(self.ui.count(":= TrendControls {"), 2)
        self.assertIn("root.position-x(root.marks.latest-index)", chart)
        self.assertEqual(self.ui.count("full-marks: trend.marks;"), 2)
        self.assertIn("marks: root.state.zoomed ? root.state.detail.marks : root.full-marks;", detail)
        self.assertIn("root.marks.offset + root.positions - root.cursor", chart)
        self.assertEqual(chart.count("width: parent.width - root.tick-gutter - 8px;"), 2)
        self.assertIn("text: root.live-trend-summary(trend);", self.ui)

    def test_navigation_and_toolbar_use_shared_layouts(self):
        self.assertEqual(self.ui.count("WorkbenchNavigation {"), 7)
        self.assertEqual(self.ui.count("WorkbenchToolbar {"), 2)
        self.assertIn("root.selected ? WorkbenchTheme.accent : transparent", self.theme)
        self.assertEqual(self.ui.count("root.cancel-operation();"), 1)
        self.assertEqual(self.ui.count("root.disconnect-adapter();"), 1)


if __name__ == "__main__":
    unittest.main()
