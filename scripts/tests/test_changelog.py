import os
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

    def generate(self, version="1.2.3", date="2026-12-01", env=None):
        return subprocess.run(
            [sys.executable, str(ROOT / "scripts/changelog.py"), version, date],
            cwd=self.root, capture_output=True, timeout=10, env=env,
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

    def test_patch_preserves_non_lf_separators(self):
        separators = ("\u2028", "\u2029", "\u0085", "\v", "\f", "\r")
        index_path = self.notes / "README.md"
        index = index_path.read_text(encoding="utf-8")
        for number, separator in enumerate(separators, start=1):
            for minor, autocrlf in enumerate(("false", "true")):
                with self.subTest(separator=ascii(separator), autocrlf=autocrlf):
                    version = f"1.{minor}.{number}"
                    content = (
                        "# Draft\n\n## Portugu\u00eas\n\n- A\u00e7\u00e3o" + separator
                        + "continua\u00e7\u00e3o\n\n## English\n\n- Action\n"
                    ).encode("utf-8")
                    index_line = "# Changes" + separator + "notes"
                    index_bytes = index.replace("# Changes", index_line).encode("utf-8")
                    self.source.write_bytes(content)
                    index_path.write_bytes(index_bytes)
                    result = self.generate(version)
                    self.assertEqual(result.returncode, 0, result.stderr)
                    target = self.notes / f"{version}.md"
                    self.assertFalse(target.exists())
                    self.assertEqual(self.source.read_bytes(), content)
                    self.assertEqual(index_path.read_bytes(), index_bytes)
                    git_apply = ["git", "-c", f"core.autocrlf={autocrlf}", "apply"]
                    checked = subprocess.run([*git_apply, "--check", "-"], cwd=self.root,
                                             input=result.stdout, capture_output=True, timeout=10)
                    self.assertEqual(checked.returncode, 0, checked.stderr)
                    subprocess.run([*git_apply, "-"], cwd=self.root, input=result.stdout,
                                   timeout=10, check=True)
                    header = f"# OBDium {version} \u00b7 2026-12-01\n".encode("utf-8")
                    page = target.read_bytes()
                    if autocrlf == "true":
                        page = page.replace(b"\r\n", b"\n")
                    self.assertEqual(page, header + content.split(b"\n", 1)[1])
                    self.assertIn(index_line.encode("utf-8"), index_path.read_bytes())

    def test_patch_applies_to_tracked_crlf_with_and_without_normalization(self):
        subprocess.run(["git", "init", "-q"], cwd=self.root, timeout=10, check=True)
        index = self.notes / "README.md"
        original_index = index.read_text(encoding="utf-8")
        separators = ("", "\u2028", "\u2029", "\u0085", "\v", "\f", "\r",
                      "\x1c", "\x1d", "\x1e")
        cases = [(autocrlf, separator, crlf, crlf, "no")
                 for autocrlf in ("false", "true") for separator in separators
                 for crlf in (False, True)]
        cases += [
            ("false", "", True, False, "no"), ("false", "", False, True, "no"),
            ("true", "\r", True, False, "no"), ("true", "\r", False, True, "no"),
            ("false", "", True, True, "change"), ("true", "\v", True, True, "change"),
        ]
        for number, (autocrlf, separator, index_crlf, source_crlf, ignore) in enumerate(cases):
            with self.subTest(autocrlf=autocrlf, separator=ascii(separator),
                              index_crlf=index_crlf, source_crlf=source_crlf, ignore=ignore):
                subprocess.run(["git", "config", "core.autocrlf", autocrlf],
                               cwd=self.root, timeout=10, check=True)
                subprocess.run(["git", "config", "apply.ignoreWhitespace", ignore],
                               cwd=self.root, timeout=10, check=True)
                def bytes_for(text, crlf):
                    return text.replace("\n", "\r\n" if crlf else "\n").encode("utf-8")
                index_text = original_index.replace("# Changes", "# Changes" + separator + "notes")
                source_text = ("# Draft\n\n## Português\n\n- Ação" + separator
                               + "continua\n\n## English\n\n- Action\n")
                ib = bytes_for(index_text, index_crlf)
                sb = bytes_for(source_text, source_crlf)
                index.write_bytes(ib)
                self.source.write_bytes(sb)
                subprocess.run(["git", "add", "--", "changelog/README.md", "changelog/unreleased.md"],
                               cwd=self.root, capture_output=True, timeout=10, check=True)
                version = f"7.0.{number}"
                index_before = subprocess.check_output(
                    ["git", "ls-files", "--stage"], cwd=self.root, timeout=10)
                index_eol = subprocess.check_output(
                    ["git", "ls-files", "--eol", "--", "changelog/README.md"],
                    cwd=self.root, timeout=10)
                result = self.generate(version)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(subprocess.check_output(
                    ["git", "ls-files", "--stage"], cwd=self.root, timeout=10), index_before)
                self.assertEqual(index.read_bytes(), ib)
                self.assertEqual(self.source.read_bytes(), sb)
                target = self.notes / f"{version}.md"
                self.assertFalse(target.exists())
                check = subprocess.run(["git", "apply", "--check", "-"], cwd=self.root,
                                       input=result.stdout, capture_output=True, timeout=10)
                self.assertEqual(check.returncode, 0, check.stderr)
                subprocess.run(["git", "apply", "-"], cwd=self.root, input=result.stdout,
                               capture_output=True, timeout=10, check=True)
                page = target.read_bytes().replace(b"\r\n", b"\n").decode("utf-8")
                self.assertEqual(page, f"# OBDium {version} · 2026-12-01\n"
                                 + source_text.split("\n", 1)[1])
                expected = index_text.replace("## Versões · Versions\n",
                    f"## Versões · Versions\n\n- [{version}]({version}.md) · 2026-12-01 · "
                    f"[Release](https://github.com/croquete1/obdium/releases/tag/v{version})\n")
                self.assertEqual(index.read_bytes().replace(b"\r\n", b"\n").decode("utf-8"), expected)
                if index_crlf and (autocrlf == "false" or b"i/-text" in index_eol):
                    self.assertEqual(index.read_bytes(), bytes_for(expected, True))
                if autocrlf == "false" and source_crlf:
                    self.assertIn(b"\r\n", self.source.read_bytes())

    def test_patch_preserves_mixed_index_endings(self):
        subprocess.run(["git", "init", "-q"], cwd=self.root, timeout=10, check=True)
        subprocess.run(["git", "config", "core.autocrlf", "false"],
                       cwd=self.root, timeout=10, check=True)
        index = self.notes / "README.md"
        marker = "## Versões · Versions\n".encode("utf-8")
        ib = b"# Changes\r\n\r\n" + marker + b"\nPrevious entry.\r\n"
        index.write_bytes(ib)
        self.source.write_bytes(self.source.read_text("utf-8").replace("\n", "\r\n").encode("utf-8"))
        subprocess.run(["git", "add", "--", "changelog/README.md", "changelog/unreleased.md"],
                       cwd=self.root, capture_output=True, timeout=10, check=True)
        result = self.generate()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(index.read_bytes(), ib)
        subprocess.run(["git", "apply", "-"], cwd=self.root, input=result.stdout,
                       capture_output=True, timeout=10, check=True)
        entry = ("\n- [1.2.3](1.2.3.md) · 2026-12-01 · "
                 "[Release](https://github.com/croquete1/obdium/releases/tag/v1.2.3)\n").encode("utf-8")
        self.assertEqual(index.read_bytes(), ib.replace(marker, marker + entry))

    def test_git_refusal_emits_no_patch_for_lf_and_crlf(self):
        subprocess.run(["git", "init", "-q"], cwd=self.root, timeout=10, check=True)
        for key, value in (("core.autocrlf", "false"),
                           ("core.whitespace", "blank-at-eol,cr-at-eol")):
            subprocess.run(["git", "config", key, value], cwd=self.root,
                           timeout=10, check=True)
        index = self.notes / "README.md"
        text = index.read_text(encoding="utf-8")
        source = "# Draft\n\n## Português\n\n- Ação  \n\n## English\n\n- Action\n"
        for ending in ("\n", "\r\n"):
            ib = text.replace("\n", ending).encode("utf-8")
            sb = source.replace("\n", ending).encode("utf-8")
            index.write_bytes(ib)
            self.source.write_bytes(sb)
            for whitespace, reason in (("error", b"Git rejected"),
                                       ("fix", b"would modify patch contents"),
                                       ("strip", b"would modify patch contents")):
                with self.subTest(ending=repr(ending), whitespace=whitespace):
                    subprocess.run(["git", "config", "apply.whitespace", whitespace],
                                   cwd=self.root, timeout=10, check=True)
                    result = self.generate()
                    self.assertNotEqual(result.returncode, 0)
                    self.assertEqual(result.stdout, b"")
                    self.assertIn(reason, result.stderr)
                    self.assertEqual(index.read_bytes(), ib)
                    self.assertEqual(self.source.read_bytes(), sb)
                    self.assertFalse((self.notes / "1.2.3.md").exists())

    def test_missing_git_emits_no_unvalidated_patch(self):
        index = self.notes / "README.md"
        index.write_bytes(index.read_text("utf-8").encode("utf-8"))
        self.source.write_bytes(self.source.read_text("utf-8").encode("utf-8"))
        empty_path = self.root / "no-git"
        empty_path.mkdir()
        result = self.generate(env={**os.environ, "PATH": str(empty_path)})
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(result.stdout, b"")
        self.assertIn(b"Git is required", result.stderr)
        self.assertFalse((self.notes / "1.2.3.md").exists())

    def test_invalid_inputs_produce_no_patch(self):
        for version, date in (("../x", "2026-01-01"), ("1.02.3", "2026-01-01"),
                              ("1.2.3", "2026-02-29")):
            result = self.generate(version, date)
            self.assertNotEqual(result.returncode, 0)
            self.assertEqual(result.stdout, b"")
        self.source.write_text("# Draft\n\n## Português\n\n- A\n", encoding="utf-8")
        self.assertNotEqual(self.generate().returncode, 0)
