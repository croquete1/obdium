"""Release artifact fixtures; never invoke a build or publish action."""
import importlib.util
import json
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock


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

    def assert_rejected(self, result, *, stage_platform=None):
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertFalse(self.output.exists() or self.output.is_symlink(),
                         "Invalid release exposed an output directory")
        self.assert_no_temporary_outputs(self.output.parent)
        if stage_platform is not None:
            stage_output = self.input / f"artifacts-{stage_platform}"
            self.assertFalse(stage_output.exists() or stage_output.is_symlink(),
                             "Rejected stage exposed an output directory")
            self.assert_no_temporary_outputs(self.input)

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
        self.assert_rejected(self.stage("linux"), stage_platform="linux")
        path.write_bytes(b"fixture")
        (path.parent / "duplicate.deb").write_bytes(b"fixture")
        self.assert_rejected(self.stage("linux"), stage_platform="linux")

    def test_empty_bundle_is_rejected(self):
        (self.root / "windows/msi/obdium.msi").write_bytes(b"")
        self.assert_rejected(self.stage("windows"), stage_platform="windows")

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

    def load_helper(self):
        spec = importlib.util.spec_from_file_location("release_artifacts", SCRIPT)
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
        return module

    def assert_no_temporary_outputs(self, parent):
        self.assertEqual(list(parent.glob(".release-*")), [])

    def test_stage_copy_corruption_leaves_no_output(self):
        helper = self.load_helper()
        output = self.input / "artifacts-linux"
        real_copy = shutil.copyfile

        def corrupt(source, destination):
            real_copy(source, destination)
            if Path(destination).suffix == ".deb":
                Path(destination).write_bytes(b"corrupted")

        with mock.patch.object(helper.shutil, "copyfile", side_effect=corrupt):
            with self.assertRaises(ValueError):
                helper.stage("linux", SHA, self.root / "linux", output)
        self.assertFalse(output.exists())
        self.assert_no_temporary_outputs(self.input)

    def test_final_copy_corruption_is_rejected(self):
        self.stage_all()
        helper = self.load_helper()
        real_copy = shutil.copyfile
        for target in ("obdium.deb", "linux-manifest.json"):
            with self.subTest(target=target):
                def corrupt(source, destination):
                    real_copy(source, destination)
                    if Path(destination).name == target:
                        path = Path(destination)
                        path.write_bytes(b"x" * path.stat().st_size)

                with mock.patch.object(helper.shutil, "copyfile", side_effect=corrupt):
                    with self.assertRaisesRegex(ValueError, "Final release copy integrity"):
                        helper.verify(self.input, SHA, self.output)
                self.assertFalse(self.output.exists())
                self.assert_no_temporary_outputs(self.root)

    def test_interrupted_final_copy_leaves_no_partial_directory(self):
        self.stage_all()
        helper = self.load_helper()
        real_copy = shutil.copyfile

        def fail(source, destination):
            real_copy(source, destination)
            if Path(destination).suffix == ".rpm":
                raise OSError("simulated copy failure")

        with mock.patch.object(helper.shutil, "copyfile", side_effect=fail):
            with self.assertRaisesRegex(OSError, "simulated copy failure"):
                helper.verify(self.input, SHA, self.output)
        self.assertFalse(self.output.exists())
        self.assert_no_temporary_outputs(self.root)

    def test_preexisting_output_is_preserved(self):
        self.stage_all()
        self.output.mkdir()
        sentinel = self.output / "existing.txt"
        sentinel.write_text("keep", encoding="utf-8")
        result = self.verify()
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(sentinel.read_text(encoding="utf-8"), "keep")
        self.assertEqual(list(self.output.iterdir()), [sentinel])
        self.assert_no_temporary_outputs(self.root)

    def test_manifest_missing_format_is_rejected(self):
        self.stage_all()
        path = self.input / "artifacts-linux/manifest.json"
        data = json.loads(path.read_text())
        data["installers"][1]["format"] = "deb"
        path.write_text(json.dumps(data))
        self.assert_rejected(self.verify())


    def test_manifest_read_is_bounded_and_rejects_empty_data(self):
        self.stage_all()
        helper = self.load_helper()
        path = self.input / "artifacts-linux/manifest.json"
        for raw in (b"", b" " * (helper.MAX_MANIFEST_BYTES + 1)):
            with self.subTest(length=len(raw)):
                path.write_bytes(raw)
                result = self.verify()
                self.assert_rejected(result)
                self.assertIn("Invalid manifest byte length", result.stderr)

    def test_manifest_exact_byte_limit_is_accepted(self):
        self.stage_all()
        helper = self.load_helper()
        path = self.input / "artifacts-linux/manifest.json"
        raw = path.read_bytes()
        path.write_bytes(raw + b" " * (helper.MAX_MANIFEST_BYTES - len(raw)))
        result = self.verify()
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_nonstandard_json_constants_are_rejected(self):
        self.stage_all()
        path = self.input / "artifacts-linux/manifest.json"
        original = path.read_text()
        for constant in ("NaN", "Infinity", "-Infinity"):
            with self.subTest(constant=constant):
                path.write_text(original.replace('"source_sha": "' + SHA + '"',
                                                 '"source_sha": ' + constant, 1))
                result = self.verify()
                self.assert_rejected(result)
                self.assertIn("Invalid JSON constant", result.stderr)

    def test_deeply_nested_manifest_is_rejected_without_traceback(self):
        self.stage_all()
        path = self.input / "artifacts-linux/manifest.json"
        path.write_text("[" * 4000 + "0" + "]" * 4000)
        result = self.verify()
        self.assert_rejected(result)
        self.assertIn("Manifest nesting exceeds limit", result.stderr)
        self.assertNotIn("Traceback", result.stderr)

    def test_bad_checksum_and_size_fail_before_hashing_installer(self):
        self.stage_all()
        helper = self.load_helper()
        path = self.input / "artifacts-linux/manifest.json"
        original = json.loads(path.read_text())
        for field, value, message in (
            ("sha256", "z" * 64, "Invalid installer SHA-256"),
            ("sha256", 123, "Invalid installer SHA-256"),
            ("sha256", "a" * 63, "Invalid installer SHA-256"),
            ("size", 1, "Installer size mismatch"),
        ):
            with self.subTest(field=field, value=value):
                data = json.loads(json.dumps(original))
                data["installers"][0][field] = value
                path.write_text(json.dumps(data))
                with mock.patch.object(helper, "digest", side_effect=AssertionError("unexpected hashing")):
                    with self.assertRaisesRegex(ValueError, message):
                        helper.verify(self.input, SHA, self.output)
                self.assertFalse(self.output.exists())


if __name__ == "__main__":
    unittest.main()
