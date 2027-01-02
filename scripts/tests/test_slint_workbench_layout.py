"""Guard compact, scrollable workbench layout without changing native controls."""
import re
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
UI = ROOT / "experiments/slint-preview/ui/main.slint"
THEME = UI.with_name("workbench-theme.slint")


class SlintWorkbenchLayoutTests(unittest.TestCase):
    def setUp(self):
        self.source = UI.read_text(encoding="utf-8")
        self.theme = THEME.read_text(encoding="utf-8")

    def test_all_scrollable_columns_use_preferred_child_heights(self):
        columns = re.findall(r"\bVerticalBox\s*\{", self.source)
        aligned = re.findall(r"\bVerticalBox\s*\{\s*alignment: start;", self.source)
        self.assertGreaterEqual(len(columns), 1)
        self.assertEqual(len(columns), len(aligned))
        self.assertEqual(self.source.count("WorkbenchColumn {"), 10)
        self.assertIn("export component WorkbenchColumn inherits VerticalBox {\n    alignment: start;", self.theme)
        pages = re.findall(r"visible: root\.workbench-page == ([1-7]);", self.source)
        self.assertCountEqual(pages, list("123457") + list("37"))
        self.assertEqual(self.source.count("visible: root.workbench-page == 6 && !root.review-active;"), 2)
        self.assertRegex(self.source, r"settings-scroll := ScrollView \{\s*visible: root\.workbench-page == 6 && !root\.review-active;")
        self.assertRegex(self.source, r"review-scroll := ScrollView \{\s*visible: root\.review-active;")
        for name, page in (("diagnostics", 2), ("vehicle", 3), ("settings", 6), ("console", 7)):
            if name == "diagnostics":
                self.assertRegex(self.source, r"diagnostics-links := SectionLinks \{\s*visible: diagnostics-scroll\.visible;\s*active: self.visible;")
                self.assertIn("y: diagnostics-scroll.y - self.height;", self.source)
                continue
            condition = r" && !root\.review-active" if page == 6 else ""
            self.assertRegex(
                self.source,
                rf"{name}-links := SectionLinks \{{\s*visible: root\.workbench-page == {page}{condition};\s*active: self.visible;",
            )

    def test_navigation_rows_use_shared_preferred_height(self):
        self.assertEqual(self.source.count("WorkbenchNavigation {"), 7)
        self.assertIn("preferred-height: WorkbenchTheme.navigation-height;", self.theme)
        self.assertIn("navigation-height: 46px;", self.theme)

    def test_native_form_controls_use_shared_preferred_height(self):
        controls = re.findall(r"(?m)^\s*(?!nav-)[^\n{}]*\b(?:Button|ComboBox) \{\n", self.source)
        controls = [line for line in controls if not re.search(r"\bnav-", line)]
        sized = re.findall(r"\b(?:Button|ComboBox) \{\s*preferred-height: WorkbenchTheme\.(?:control|toolbar)-height;", self.source)
        self.assertGreater(len(controls), 15)
        self.assertEqual(len(controls), len(sized))
        self.assertIn("control-height: 36px;", self.theme)
        self.assertIn("toolbar-height: 32px;", self.theme)

    def test_custom_pid_form_controls_have_shared_height_and_read_gate(self):
        self.assertIn('out property <[string]> unit-choices: [@tr("Select unit"),', self.source)
        for field in ("name", "identifier", "data-length", "formula", "source"):
            with self.subTest(field=field):
                self.assertRegex(
                    self.source,
                    rf"LineEdit \{{\s*preferred-height: WorkbenchTheme.control-height;\s*text <=> root.custom-pid-{field};",
                )
        self.assertRegex(
            self.source,
            r'ComboBox \{\s*preferred-height: WorkbenchTheme.control-height;\s*model: root\.unit-choices;',
        )
        self.assertIn("custom-pid-mode-index", self.source)
        self.assertIn('label: root.custom-pid-mode-index == 1', self.source)
        self.assertRegex(
            self.source,
            r'Button \{\s*preferred-height: WorkbenchTheme.control-height;\s*text: @tr\("Read custom PID once"\);\s*primary: true;\s*enabled: \(root.workbench-page == 2\) && root.custom-pid-read-available;',
        )

    def test_window_body_expands_not_chrome(self):
        self.assertIn("default-font-size: WorkbenchTheme.body-font-size;", self.source)
        self.assertIn("body-font-size: 13px;", self.theme)
        self.assertIn("space-0: 0px;", self.theme)
        self.assertEqual(self.source.count("vertical-stretch: 0;"), 3)
        self.assertRegex(
            self.source,
            r"HorizontalLayout \{\s*vertical-stretch: 1;\s*padding: WorkbenchTheme\.space-0;\s*spacing: WorkbenchTheme\.space-0;",
        )

    def test_connection_fields_have_visible_localized_labels(self):
        for label in ("Serial port", "Host serial baud rate", "Vehicle-side OBD protocol"):
            with self.subTest(label=label):
                self.assertRegex(self.source, rf'WorkbenchFormField \{{\s*label: @tr\("{re.escape(label)}"\);')

    def test_empty_results_never_look_like_observed_zero(self):
        for condition, label in (
            ("!root.live-result-present", "No live result in this session."),
            ("!root.native-dtc-result-present", "No DTC results in this session."),
            ("root.native-readiness-status-key == ReadinessDisplayStatus.none", "No readiness results in this session."),
            ("root.native-capability-rows.length == 0 && root.pid-inventory-rows.length == 0", "No capability results in this session."),
        ):
            with self.subTest(label=label):
                self.assertRegex(self.source, rf'if {re.escape(condition)} : WorkbenchEmptyState \{{\s*text: @tr\("{re.escape(label)}"\);')
        self.assertEqual(self.source.count('@tr("Vehicle reads require a connected diagnostic session.")'), 3)


if __name__ == "__main__":
    unittest.main()
