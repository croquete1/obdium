"""Ensure every statically translated Slint string has a PT-PT translation."""
import ast
import re
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory


ROOT = Path(__file__).resolve().parents[2]
UI_PATH = ROOT / "experiments/slint-preview/ui/main.slint"
CATALOG_PATH = (
    ROOT
    / "experiments/slint-preview/translations/pt_PT/LC_MESSAGES/obdium-slint-preview.po"
)
TRANSLATED_STRING = re.compile(r'@tr\(\s*"((?:[^"\\]|\\.)*)"\s*[,)]')


def quoted_value(value: str) -> str:
    decoded = ast.literal_eval(value)
    if not isinstance(decoded, str):
        raise ValueError(f"Expected a quoted string, got {value!r}")
    return decoded


def translation_keys(root: Path) -> set[str]:
    return {
        quoted_value(f'"{match}"')
        for component in root.rglob("*.slint")
        for match in TRANSLATED_STRING.findall(component.read_text(encoding="utf-8"))
    }


def read_catalog(path: Path) -> dict[str, str]:
    entries: dict[str, str] = {}
    message_id: str | None = None
    message: str | None = None
    field: str | None = None

    def store_entry() -> None:
        if message_id is None:
            return
        if message is None:
            raise ValueError(f"{path}: missing msgstr for {message_id!r}")
        if message_id in entries:
            raise ValueError(f"{path}: duplicate msgid {message_id!r}")
        entries[message_id] = message

    for line in path.read_text(encoding="utf-8").splitlines():
        if line.startswith("msgid "):
            store_entry()
            message_id = quoted_value(line.removeprefix("msgid "))
            message = None
            field = "msgid"
        elif line.startswith("msgstr "):
            if message_id is None or message is not None:
                raise ValueError(f"{path}: unexpected msgstr for {message_id!r}")
            message = quoted_value(line.removeprefix("msgstr "))
            field = "msgstr"
        elif line.startswith('"') and field == "msgid":
            message_id = (message_id or "") + quoted_value(line)
        elif line.startswith('"') and field == "msgstr":
            message = (message or "") + quoted_value(line)
        elif not line.strip() or line.startswith("#"):
            field = None
        else:
            # This catalogue uses plain singular messages. Extend the reader
            # before adding contexts or plurals so they cannot be silently lost.
            raise ValueError(f"{path}: unsupported PO content {line!r}")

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

    def test_diagnostic_modes_and_ecu_references_use_consistent_pt_pt_terms(self):
        catalog = read_catalog(CATALOG_PATH)
        for key, message in catalog.items():
            for mode in re.findall(r"\bMode ([0-9A-F]{2})\b", key):
                with self.subTest(key=key):
                    self.assertIn(f"modo {mode}", message.lower())
            if re.search(r"\bECUs?\b", key):
                with self.subTest(key=key):
                    self.assertNotRegex(message, r"\bECUs\b")
        page = catalog["Vehicle and ECUs"]
        self.assertEqual(page, "Veículo e ECU")
        self.assertIn(
            f"{page} (Ctrl+3)",
            catalog["{} returned a VIN. View it under Vehicle and ECUs (Ctrl+3)."],
        )
        self.assertEqual(catalog["ECU capabilities"], "Capacidades das ECU")
        self.assertEqual(catalog["Mode 22 data identifier"], "Identificador de dados do modo 22")

    def test_pt_pt_preserves_adapter_no_data_token(self):
        catalog = read_catalog(CATALOG_PATH)
        messages = [key for key in catalog if "NO DATA" in key]
        for subject in ("VIN", "custom PID", "readiness"):
            with self.subTest(subject=subject):
                self.assertTrue(any(subject in key for key in messages))
        for key in messages:
            with self.subTest(message=key):
                self.assertIn("NO DATA", catalog[key])

    def test_catalogue_weight_classes_preserve_units_limits_and_direction(self):
        catalog = read_catalog(CATALOG_PATH)
        classes = {
            key: value for key, value in catalog.items()
            if re.match(r"^Class [1-8][A-H]?: ", key)
        }
        expected = "1 2 3 4 5 6 7 8 1A 1B 1C 1D 2E 2F 2G 2H".split()
        self.assertEqual(len(classes), len(expected))
        self.assertEqual({key.split(":")[0][6:] for key in classes}, set(expected))
        for source, target in classes.items():
            with self.subTest(source=source):
                code, limits = source.split(": ", 1)
                self.assertTrue(target.startswith(f"Classe {code[6:]} \u00b7 "))
                original = limits.replace(",", "")
                translated = target.split(" \u00b7 ", 1)[1].replace("\u00a0", "")
                self.assertEqual(
                    re.findall(r"\d+|lb|kg", translated),
                    re.findall(r"\d+|lb|kg", original),
                )
                for english, portuguese in (
                    ("or less", "ou menos"), ("and above", "ou mais"), (" - ", " a ")
                ):
                    self.assertEqual(translated.count(portuguese), original.count(english))

    def test_dynamic_messages_are_included_in_the_catalog_check(self):
        sample = '@tr("Unexpected ECU {}; response rejected.", source)'
        self.assertEqual(TRANSLATED_STRING.findall(sample), ["Unexpected ECU {}; response rejected."])

    def test_repeated_or_incomplete_messages_are_never_silently_replaced(self):
        first = 'msgid "JSON preferences"\nmsgstr "Preferências em JSON"\n'
        invalid_messages = (
            first + first,
            first + 'msgid "JSON "\n"preferences"\nmsgstr "Outra tradução"\n',
            first + 'msgid "Missing translation"\n',
            'msgid "Missing translation"\n' + first,
            first + 'msgstr "Outra tradução"\n',
            'msgstr "Sem chave"\n' + first,
            first + '\n"orphaned text"\n',
            'msgctxt "unsupported context"\n' + first,
            'msgid 123\nmsgstr "Sem aspas"\n',
            'msgid "Open"\nmsgstr 42\n',
        )
        with TemporaryDirectory() as folder:
            path = Path(folder) / "messages.po"
            for text in invalid_messages:
                with self.subTest(catalog=text):
                    path.write_text(text, encoding="utf-8")
                    with self.assertRaises(ValueError):
                        read_catalog(path)

    def test_catalog_accepts_multiline_keys_text_and_escaped_quotes(self):
        with TemporaryDirectory() as folder:
            path = Path(folder) / "messages.po"
            path.write_text(
                'msgid ""\nmsgstr ""\n"Language: pt_PT\\n"\n\n'
                'msgid "Open "\n"\\"{}\\""\nmsgstr "Abrir "\n"\\"{}\\""\n',
                encoding="utf-8",
            )
            self.assertEqual(
                read_catalog(path),
                {"": "Language: pt_PT\n", 'Open "{}"': 'Abrir "{}"'},
            )

    def test_translation_keys_include_nested_components_and_shared_labels(self):
        with TemporaryDirectory() as folder:
            root = Path(folder)
            (root / "main.slint").write_text('@tr("Open")', encoding="utf-8")
            controls = root / "controls"
            controls.mkdir()
            (controls / "row.slint").write_text(
                '@tr("Open")\n@tr("Entry {}", row.entry)', encoding="utf-8",
            )
            self.assertEqual(translation_keys(root), {"Open", "Entry {}"})

    def test_every_slint_translation_has_nonempty_pt_pt_text(self):
        keys = translation_keys(UI_PATH.parent)
        catalog = read_catalog(CATALOG_PATH)

        self.assertTrue(keys)
        self.assertIn("Language: pt_PT", catalog.get("", "").splitlines())
        for key in keys:
            with self.subTest(message=key):
                self.assertEqual(key.count("{}"), catalog.get(key, "").count("{}"),
                                 "PT-PT must preserve dynamic values")
        self.assertFalse(keys - catalog.keys(), "missing PT-PT translation")
        self.assertEqual(set(catalog) - {""} - keys, set(), "unused PT-PT translation")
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
