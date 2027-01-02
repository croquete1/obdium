"""Guard selection and keyboard focus transfer in workbench navigation."""
import re
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
UI_PATH = ROOT / "experiments/slint-preview/ui/main.slint"
PAGES = (
    ("nav-live", "Live data"),
    ("nav-diagnostics", "Diagnostics"),
    ("nav-vehicle", "Vehicle and ECUs"),
    ("nav-demo", "Synthetic demo"),
    ("nav-recordings", "Offline recordings"),
    ("nav-settings", "Settings"),
    ("nav-console", "Read-only console"),
)


def assert_navigation(test, source):
    for index, (button_id, label) in enumerate(PAGES, 1):
        with test.subTest(page=label):
            pattern = (
                rf"{button_id} := WorkbenchNavigation\s*\{{\s*"
                r"min-height: root\.navigation-row-height;\s*icon: @image-url\(\"[^\"]+\"\);\s*"
                rf'text: @tr\("{re.escape(label)}"\);\s*'
                rf"selected: root\.workbench-page == {index};\s*"
                r"enabled: root\.workbench-navigation-open;\s*"
                r"accessible-role: button;\s*accessible-label: self\.text;\s*"
                r"accessible-checkable: true;\s*"
                rf"accessible-checked: root\.workbench-page == {index};\s*"
                rf"destination: {index};\s*"
                r"move-focus\(page\) => \{ root\.focus-destination\(page\); \}\s*"
                rf"clicked\s*=>\s*\{{\s*root\.select-workbench-page\({index}\);\s*\}}\s*\}}"
            )
            test.assertRegex(source, pattern)
            test.assertIn(f"if (page == {index}) {{ {button_id}.focus(); }}", source)
    test.assertEqual(len(re.findall(r"\bnav-[a-z]+\.focus\(\);", source)), len(PAGES))


class SlintNavigationTests(unittest.TestCase):
    def test_each_page_activation_transfers_focus_to_that_button(self):
        assert_navigation(self, UI_PATH.read_text(encoding="utf-8"))


if __name__ == "__main__":
    unittest.main()
