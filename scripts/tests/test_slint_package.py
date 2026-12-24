"""Regression tests for the native installation fixtures."""
from pathlib import Path
import tempfile
import xml.etree.ElementTree as ET
import unittest

from scripts.ci import slint_package as package


class PackageTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.binary = package.NAME + ".exe"
        for name in [
            "LICENSE", "backend/data/private.log",
            "experiments/slint-preview/target/release/" + self.binary,
            *("backend/data/" + item for item in package.DATA),
        ]:
            path = self.root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(b"fixture")
        self.files = package.inventory(self.root, self.binary)

    def test_portable_roundtrip_excludes_unrelated_files(self):
        installed = package.portable(self.root, self.files)
        package.verify(installed, self.files)
        self.assertFalse((installed / "data/private.log").exists())
        self.assertEqual((installed / self.binary).read_bytes(), b"fixture")

    def test_rejects_same_length_corruption_after_first_check(self):
        installed = package.portable(self.root, self.files)
        package.verify(installed, self.files)
        (installed / "data/model-pids.sqlite").write_bytes(b"changed")
        with self.assertRaisesRegex(ValueError, "mismatch"):
            package.verify(installed, self.files)

    def test_simultaneous_source_and_install_changes_do_not_redefine_the_manifest(self):
        installed = package.portable(self.root, self.files)
        package.verify(installed, self.files)
        (self.root / "LICENSE").write_bytes(b"changed")
        (installed / "LICENSE").write_bytes(b"changed")
        with self.assertRaisesRegex(ValueError, "mismatch"):
            package.verify(installed, self.files)

    def test_verification_does_not_depend_on_the_source_tree_after_staging(self):
        installed = package.portable(self.root, self.files)
        (self.root / "LICENSE").unlink()
        package.verify(installed, self.files)

    def test_rejects_missing_database(self):
        (self.root / "backend/data/vpic.sqlite.xz").unlink()
        with self.assertRaisesRegex(ValueError, "vpic"):
            package.inventory(self.root, self.binary)

    def test_rejects_unexpected_output(self):
        installed = package.portable(self.root, self.files)
        (installed / "settings.json").write_bytes(b"{}")
        with self.assertRaisesRegex(ValueError, "Unexpected"):
            package.verify(installed, self.files)

    def test_windows_installers_share_the_portable_manifest(self):
        ci = package.ROOT / "scripts/ci"
        wix = ET.parse(ci / "slint-preview.wxs")
        sources = [item.attrib["Source"] for item in wix.findall(".//{*}File")]
        nsis = (ci / "slint-preview.nsi").read_text(encoding="utf-8")
        directives = [line.strip()[6:-1] for line in nsis.splitlines()
                      if line.strip().startswith('File "')]
        expected = ["payload/" + name for name in self.files]
        for files in (sources, directives):
            self.assertCountEqual([path.replace(chr(92), "/") for path in files], expected)
