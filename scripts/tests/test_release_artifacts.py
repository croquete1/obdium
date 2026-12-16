"""Release artifact fixtures; never invoke a build or publish action."""
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path


SCRIPT = Path(__file__).resolve().parents[1] / "ci" / "release-artifacts.py"
SHA = "1" * 40
FORMATS = {
    "linux": {"deb": "obdium.deb", "rpm": "obdium.rpm", "appimage": "obdium.AppImage"},
    "windows": {"msi": "obdium.msi", "nsis": "obdium-setup.exe"},
}


class ReleaseArtifactTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.input = self.root / "download"
        self.output = self.root / "verified"
        self.input.mkdir()
        for platform, formats in FORMATS.items():
            for kind, name in formats.items():
                path = self.root / platform / kind / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes((name + "\n").encode())

    def invoke(self, *args):
        return subprocess.run([sys.executable, str(SCRIPT), *map(str, args)],
                              capture_output=True, text=True, timeout=10)

    def stage(self, platform, sha=SHA):
        return self.invoke("stage", "--platform", platform, "--sha", sha,
                           "--bundle-dir", self.root / platform,
                           "--output", self.input / f"artifacts-{platform}")

    def stage_all(self):
        for platform in FORMATS:
            result = self.stage(platform)
            self.assertEqual(result.returncode, 0, result.stderr)

    def verify(self, sha=SHA):
        return self.invoke("verify", "--sha", sha, "--input", self.input,
                           "--output", self.output)

    def assert_rejected(self, result):
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertFalse(self.output.exists(), "Invalid release exposed an output directory")

    def test_complete_installers_and_manifests_are_verified(self):
        self.stage_all()
        result = self.verify()
        self.assertEqual(result.returncode, 0, result.stderr)
        expected = {name for formats in FORMATS.values() for name in formats.values()}
        self.assertEqual({p.name for p in self.output.iterdir()},
                         expected | {"linux-manifest.json", "windows-manifest.json"})
        self.assertEqual((self.output / "obdium.deb").read_bytes(), b"obdium.deb\n")

    def test_missing_and_duplicate_bundle_are_rejected(self):
        path = self.root / "linux/deb/obdium.deb"
        path.unlink()
        self.assert_rejected(self.stage("linux"))
        path.write_bytes(b"fixture")
        (path.parent / "duplicate.deb").write_bytes(b"fixture")
        self.assert_rejected(self.stage("linux"))

    def test_empty_bundle_is_rejected(self):
        (self.root / "windows/msi/obdium.msi").write_bytes(b"")
        self.assert_rejected(self.stage("windows"))

    def test_missing_platform_is_rejected(self):
        self.assertEqual(self.stage("linux").returncode, 0)
        self.assert_rejected(self.verify())

    def test_tampered_installer_is_rejected_even_at_same_size(self):
        self.stage_all()
        path = self.input / "artifacts-linux/obdium.deb"
        path.write_bytes(b"x" * path.stat().st_size)
        self.assert_rejected(self.verify())

    def test_wrong_source_sha_is_rejected(self):
        self.stage_all()
        self.assert_rejected(self.verify("2" * 40))

    def test_extra_file_is_rejected(self):
        self.stage_all()
        (self.input / "artifacts-windows/extra.exe").write_bytes(b"extra")
        self.assert_rejected(self.verify())

    def test_manifest_path_traversal_is_rejected(self):
        self.stage_all()
        path = self.input / "artifacts-linux/manifest.json"
        data = json.loads(path.read_text())
        data["installers"][0]["name"] = "../obdium.deb"
        path.write_text(json.dumps(data))
        self.assert_rejected(self.verify())

    def test_duplicate_manifest_source_key_is_rejected(self):
        self.stage_all()
        path = self.input / "artifacts-linux/manifest.json"
        original = path.read_text(encoding="utf-8")
        path.write_text('{"source_sha":"' + SHA + '",' + original[1:], encoding="utf-8")
        result = self.verify()
        self.assert_rejected(result)
        self.assertIn("Duplicate manifest key: source_sha", result.stderr)

    def test_duplicate_installer_key_is_rejected(self):
        self.stage_all()
        path = self.input / "artifacts-linux/manifest.json"
        original = path.read_text(encoding="utf-8")
        self.assertIn('"format": "deb"', original)
        path.write_text(original.replace('"format": "deb"', '"format": "deb", "format": "deb"', 1),
                        encoding="utf-8")
        result = self.verify()
        self.assert_rejected(result)
        self.assertIn("Duplicate manifest key: format", result.stderr)

    def test_manifest_missing_format_is_rejected(self):
        self.stage_all()
        path = self.input / "artifacts-linux/manifest.json"
        data = json.loads(path.read_text())
        data["installers"][1]["format"] = "deb"
        path.write_text(json.dumps(data))
        self.assert_rejected(self.verify())


if __name__ == "__main__":
    unittest.main()
