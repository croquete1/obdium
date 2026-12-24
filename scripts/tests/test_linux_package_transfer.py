"""Exercise real package staging and transfer gates without building or installing."""
import os
import re
import subprocess
import tempfile
import unittest
from pathlib import Path


WORKFLOW = Path(__file__).resolve().parents[2] / ".github/workflows/linux-package-install.yml"
SHA = "1" * 40


class LinuxPackageTransferTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.runner = self.root / "runner"
        self.runner.mkdir()
        self.output = self.runner / "obdium-linux-packages"
        self.env = {**os.environ, "RUNNER_TEMP": str(self.runner), "GITHUB_SHA": SHA}
        for kind in ("deb", "rpm"):
            path = self.root / f"backend/target/release/bundle/{kind}/fixture.{kind}"
            path.parent.mkdir(parents=True)
            path.write_bytes(kind.encode())

    def bodies(self, name):
        pattern = rf"(?m)^      - name: {re.escape(name)}\n((?:        .*\n)+)"
        steps = re.findall(pattern, WORKFLOW.read_text(encoding="utf-8"))
        self.assertTrue(steps)
        bodies = []
        for step in steps:
            command = re.search(r"(?m)^        run: \|\n((?:          .*\n)+)", step)
            self.assertIsNotNone(command)
            bodies.append("\n".join(line[10:] for line in command.group(1).splitlines()))
        return bodies

    def execute(self, body):
        return subprocess.run(["bash", "-e", "-o", "pipefail", "-c", body],
                              cwd=self.root, env=self.env, capture_output=True,
                              text=True, timeout=10)

    def stage(self):
        bodies = self.bodies("Stage exactly one package per format")
        self.assertEqual(len(bodies), 1)
        return self.execute(bodies[0])

    def staged(self):
        result = self.stage()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def assert_transfer(self, success):
        bodies = self.bodies("Verify package transfer before installation")
        self.assertEqual(len(bodies), 2)
        for body in bodies:
            result = self.execute(body)
            self.assertEqual(result.returncode == 0, success, result.stdout + result.stderr)

    def test_both_install_jobs_verify_exact_transfer_before_container(self):
        source = WORKFLOW.read_text(encoding="utf-8")
        for job, kind in (("install-ubuntu", "DEB"), ("install-fedora", "RPM")):
            block = re.search(rf"(?ms)^  {job}:\n(.*?)(?=^  [\w-]+:\n|\Z)", source)
            self.assertIsNotNone(block)
            text = block.group(1)
            self.assertLess(text.index("Download package fixture"),
                            text.index("Verify package transfer before installation"))
            self.assertLess(text.index("Verify package transfer before installation"),
                            text.index(f"Install and verify the {kind} package"))
        self.staged()
        self.assert_transfer(True)

    def test_same_size_corruption_is_rejected(self):
        self.staged()
        for kind in ("deb", "rpm"):
            with self.subTest(kind=kind):
                path = self.output / f"obdium.{kind}"
                original = path.read_bytes()
                path.write_bytes(b"x" * len(original))
                self.assert_transfer(False)
                path.write_bytes(original)

    def test_wrong_sha_and_extra_or_missing_files_are_rejected(self):
        self.staged()
        sha = self.output / "source-sha.txt"
        sha.write_text("2" * 40 + "\n")
        self.assert_transfer(False)
        sha.write_text(SHA + "\n")
        extra = self.output / ".unexpected"
        extra.touch()
        self.assert_transfer(False)
        extra.unlink()
        (self.output / "obdium.rpm").unlink()
        self.assert_transfer(False)

    def test_manifest_paths_are_not_interpreted_and_symlinks_are_rejected(self):
        self.staged()
        manifest = self.output / "SHA256SUMS"
        original = manifest.read_bytes()
        manifest.write_bytes(original.replace(b"obdium.deb", b"../obdium.deb"))
        self.assert_transfer(False)
        manifest.write_bytes(original)
        path = self.output / "obdium.deb"
        path.rename(self.runner / "same.deb")
        path.symlink_to(self.runner / "same.deb")
        self.assert_transfer(False)

    def test_hash_command_failure_is_not_accepted_even_with_matching_output(self):
        self.staged()
        fake = self.root / "bin"
        fake.mkdir()
        helper = fake / "sha256sum"
        helper.write_text('#!/bin/bash\ncat SHA256SUMS\nexit 1\n')
        helper.chmod(0o755)
        self.env["PATH"] = str(fake) + os.pathsep + self.env["PATH"]
        self.assert_transfer(False)

    def test_symlinked_artifact_directory_is_rejected(self):
        self.staged()
        moved = self.runner / "actual"
        self.output.rename(moved)
        self.output.symlink_to(moved, target_is_directory=True)
        self.assert_transfer(False)

    def test_stage_rejects_empty_symlink_and_preexisting_output(self):
        path = self.root / "backend/target/release/bundle/deb/fixture.deb"
        path.write_bytes(b"")
        self.assertNotEqual(self.stage().returncode, 0)
        self.assertFalse(self.output.exists())
        path.unlink()
        target = self.root / "target.deb"
        target.write_bytes(b"deb")
        path.symlink_to(target)
        self.assertNotEqual(self.stage().returncode, 0)
        self.assertFalse(self.output.exists())
        path.unlink()
        path.write_bytes(b"deb")
        self.output.mkdir()
        sentinel = self.output / "sentinel"
        sentinel.write_text("keep")
        self.assertNotEqual(self.stage().returncode, 0)
        self.assertEqual(list(self.output.iterdir()), [sentinel])


if __name__ == "__main__":
    unittest.main()
