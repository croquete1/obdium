"""Guard responsive workbench structure and unchanged diagnostic access gates."""
import re
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
UI = ROOT / "experiments/slint-preview/ui/main.slint"
THEME = UI.with_name("workbench-theme.slint")


class SlintResponsiveWorkbenchTests(unittest.TestCase):
    def setUp(self):
        self.source = UI.read_text(encoding="utf-8")
        self.theme = THEME.read_text(encoding="utf-8")

    def test_sidebar_can_collapse_without_hidden_focus_targets(self):
        self.assertIn("visible: root.workbench-navigation-open;", self.source)
        self.assertIn("width: root.workbench-navigation-open ? WorkbenchTheme.navigation-width : 0px;", self.source)
        self.assertIn("navigation-toggle.focus();", self.source)
        self.assertIn("connection-toggle.focus();", self.source)
        self.assertEqual(self.source.count("enabled: root.workbench-navigation-open;"), 8)
        # Seven destinations and the shared section link expose their state.
        self.assertEqual(self.source.count("accessible-checkable: true;"), 8)
        self.assertIn("accessible-checked: root.current(index);", self.source)
        for page in range(1, 8):
            self.assertIn(f"accessible-checked: root.workbench-page == {page};", self.source)

    def test_narrow_window_and_connection_width(self):
        self.assertIn("min-width: 960px;", self.source)
        self.assertIn("min-height: 540px;", self.source)
        self.assertIn("compact-connection-width: 270px;", self.theme)
        self.assertIn("compact-breakpoint: 1200px;", self.theme)
        self.assertIn("root.width < WorkbenchTheme.compact-breakpoint", self.source)

    def test_shared_scroll_columns_reserve_overlay_space(self):
        self.assertEqual(self.source.count("WorkbenchColumn {"), 10)
        self.assertIn("padding-right: self.padding + 14px;", self.theme)

    def test_status_and_safety_actions_have_separate_rows(self):
        self.assertRegex(self.source, r'text: root\.native-status;[^{}]*\}\s*\}\s*WorkbenchToolbar \{')
        self.assertEqual(self.source.count("root.disconnect-adapter();"), 1)
        self.assertEqual(self.source.count("root.cancel-operation();"), 1)

    def test_diagnostic_action_pairs_stack_without_duplicate_controls(self):
        pattern = r"VerticalLayout \{\s*alignment: start;\s*padding: WorkbenchTheme\.space-0;\s*spacing: WorkbenchTheme\.space-2;\s*(?:dtc-choice := )?ComboBox \{"
        self.assertEqual(len(re.findall(pattern, self.source)), 2)
        self.assertEqual(self.source.count("root.read-dtcs(dtc-choice.current-index - 1);"), 1)
        self.assertEqual(self.source.count("root.read-live(root.live-index);"), 1)

    def test_restore_warning_visible_and_confirmation_required(self):
        self.assertIn('@tr("Restoring replaces the current preference snapshot.")', self.source)
        self.assertIn('text: @tr("Confirm restore");', self.source)
        self.assertIn('private property <string> restore-description: @tr("I understand that restoring replaces the current preference snapshot");', self.source)
        self.assertEqual(self.source.count('accessible-label: self.text + ". " + root.restore-description;'), 2)
        self.assertIn("checked <=> root.restore-preferences-confirmed;", self.source)
        self.assertIn("root.preferences-backup-available && root.restore-preferences-confirmed", self.source)

    def test_identifiers_and_recording_summaries_wrap(self):
        for expression in ('@tr("VIN") + ": " + reply.value', '@tr("ECU") + " " + root.source-text(reply.source)'):
            self.assertIn(f"Text {{ text: {expression}; wrap: char-wrap; }}", self.source)
        for field in ("entry-summary", "non-empty-response-summary", "empty-response-summary"):
            self.assertIn(f"Text {{ text: root.recording-{field}; wrap: word-wrap; }}", self.source)


if __name__ == "__main__":
    unittest.main()
