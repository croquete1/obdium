import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


class ChangelogTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.notes = self.root / "changelog"
        self.notes.mkdir()
        (self.notes / "README.md").write_text(
            "# Changes\n\n## [Por publicar · Unreleased](unreleased.md)\n\n"
            "## Versões · Versions\n", encoding="utf-8"
        )
        self.source = self.notes / "unreleased.md"
        self.source.write_text("# Draft\n\n## Português\n\n- Ação\n\n## English\n\n- Action\n", encoding="utf-8")

    def generate(self, version="1.2.3", date="2026-12-01"):
        return subprocess.run(
            [sys.executable, str(ROOT / "scripts/changelog.py"), version, date],
            cwd=self.root, capture_output=True, timeout=10,
        )

    def test_patch_preserves_both_languages_and_prevents_overwrite(self):
        result = self.generate()
        self.assertEqual(result.returncode, 0, result.stderr)
        target = self.notes / "1.2.3.md"
        self.assertFalse(target.exists())
        subprocess.run(["git", "apply", "-"], cwd=self.root, input=result.stdout,
                       timeout=10, check=True)
        page = target.read_text("utf-8")
        for value in ("Ação", "Action", "2026-12-01"):
            self.assertIn(value, page)
        self.assertIn("(1.2.3.md)", (self.notes / "README.md").read_text("utf-8"))
        self.assertNotIn("Action", self.source.read_text("utf-8"))
        self.assertNotEqual(self.generate("1.2.4").returncode, 0)
        self.source.write_text("# Draft\n\n## Português\n\n- B\n\n## English\n\n- B\n", encoding="utf-8")
        self.assertNotEqual(self.generate().returncode, 0)
        self.assertEqual(target.read_text("utf-8"), page)

    def test_invalid_inputs_produce_no_patch(self):
        for version, date in (("../x", "2026-01-01"), ("1.02.3", "2026-01-01"),
                              ("1.2.3", "2026-02-29")):
            result = self.generate(version, date)
            self.assertNotEqual(result.returncode, 0)
            self.assertEqual(result.stdout, b"")
        self.source.write_text("# Draft\n\n## Português\n\n- A\n", encoding="utf-8")
        self.assertNotEqual(self.generate().returncode, 0)
