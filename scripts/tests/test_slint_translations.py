"""Ensure every statically translated Slint string has a PT-PT translation."""
import ast
import re
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
UI_PATH = ROOT / "experiments/slint-preview/ui/main.slint"
CATALOG_PATH = (
    ROOT
    / "experiments/slint-preview/translations/pt_PT/LC_MESSAGES/obdium-slint-preview.po"
)
TRANSLATED_STRING = re.compile(r'@tr\(\s*"((?:[^"\\]|\\.)*)"\s*[,)]')


def quoted_value(value: str) -> str:
    return ast.literal_eval(value)


def read_catalog(path: Path) -> dict[str, str]:
    entries: dict[str, str] = {}
    message_id: str | None = None
    message: str | None = None
    field: str | None = None

    def store_entry() -> None:
        if message_id is not None and message is not None:
            entries[message_id] = message

    for line in path.read_text(encoding="utf-8").splitlines():
        if line.startswith("msgid "):
            store_entry()
            message_id = quoted_value(line.removeprefix("msgid "))
            message = None
            field = "msgid"
        elif line.startswith("msgstr "):
            message = quoted_value(line.removeprefix("msgstr "))
            field = "msgstr"
        elif line.startswith('"') and field == "msgid":
            message_id = (message_id or "") + quoted_value(line)
        elif line.startswith('"') and field == "msgstr":
            message = (message or "") + quoted_value(line)
        else:
            field = None

    store_entry()
    return entries


class SlintTranslationTests(unittest.TestCase):
    def test_dtc_selector_agrees_with_results_and_accessible_names(self):
        catalog = read_catalog(CATALOG_PATH)
        for key in ("Confirmed", "Pending", "Permanent"):
            with self.subTest(category=key):
                heading = catalog[f"{key} DTCs — observed responses"]
                self.assertIn(f" {catalog[key].lower()} —", heading)
        for key in ("DTC category", "Recorded DTC category"):
            self.assertIn("códigos de avaria", catalog[key])

    def test_dtc_headings_keep_the_category_in_pt_pt(self):
        catalog = read_catalog(CATALOG_PATH)
        for category, label in (
            ("Confirmed", catalog["Confirmed trouble codes"]),
            ("Pending", "Códigos de avaria pendentes"),
            ("Permanent", "Códigos de avaria permanentes"),
        ):
            with self.subTest(category=category):
                self.assertEqual(
                    catalog[f"{category} DTCs — observed responses"],
                    f"{label} — respostas observadas",
                )

    def test_pt_pt_preserves_adapter_no_data_token(self):
        catalog = read_catalog(CATALOG_PATH)
        messages = [key for key in catalog if "NO DATA" in key]
        for subject in ("VIN", "custom PID", "readiness"):
            with self.subTest(subject=subject):
                self.assertTrue(any(subject in key for key in messages))
        for key in messages:
            with self.subTest(message=key):
                self.assertIn("NO DATA", catalog[key])

    def test_dynamic_messages_are_included_in_the_catalog_check(self):
        sample = '@tr("Unexpected ECU {}; response rejected.", source)'
        self.assertEqual(TRANSLATED_STRING.findall(sample), ["Unexpected ECU {}; response rejected."])

    def test_every_slint_translation_has_nonempty_pt_pt_text(self):
        source = UI_PATH.read_text(encoding="utf-8")
        keys = {
            quoted_value(f'"{match}"')
            for match in TRANSLATED_STRING.findall(source)
        }
        catalog = read_catalog(CATALOG_PATH)

        self.assertTrue(keys)
        for key in keys:
            with self.subTest(message=key):
                self.assertEqual(key.count("{}"), catalog.get(key, "").count("{}"),
                                 "PT-PT must preserve dynamic values")
        self.assertFalse(keys - catalog.keys(), "missing PT-PT translation")
        self.assertFalse(
            [key for key in keys if not catalog[key].strip()],
            "PT-PT translation must not be empty",
        )

    def test_connection_panel_avoids_conflicting_width_bounds(self):
        source = UI_PATH.read_text(encoding="utf-8")
        panel_start = source.index(
            "Rectangle {\n                visible: root.workbench-connection-open;"
        )
        panel_end = source.index("                clip: true;", panel_start)
        panel_layout = source[panel_start:panel_end]

        self.assertIn(
            "width: root.workbench-connection-open ? (root.width < WorkbenchTheme.compact-breakpoint ? WorkbenchTheme.compact-connection-width : WorkbenchTheme.connection-width) : 0px;",
            panel_layout,
        )
        self.assertNotRegex(panel_layout, r"(?m)^\s*(?:min-width|max-width):")


    def test_workbench_landmarks_have_localized_names_and_stable_ids(self):
        source = UI_PATH.read_text(encoding="utf-8")

        catalog = read_catalog(CATALOG_PATH)
        self.assertEqual(catalog["Main navigation"], "Navegação principal")
        self.assertEqual(catalog["Main content"], "Conteúdo principal")

        self.assertIn(
            'accessible-role: navigation;\n'
            '                accessible-label: @tr("Main navigation");\n'
            '                accessible-id: "workbench-navigation";',
            source,
        )
        self.assertIn(
            'accessible-role: main;\n'
            '                accessible-label: @tr("Main content");\n'
            '                accessible-id: "workbench-main";',
            source,
        )

    def test_native_session_status_is_a_polite_live_region(self):
        source = UI_PATH.read_text(encoding="utf-8")
        status_start = source.index('text: root.native-status;')
        status_end = source.index("                    }", status_start)
        status = source[status_start:status_end]

        self.assertIn("accessible-role: text;", status)
        self.assertIn('accessible-id: "native-session-status";', status)
        self.assertIn("accessible-live-region: polite;", status)


if __name__ == "__main__":
    unittest.main()
