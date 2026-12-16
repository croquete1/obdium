"""Verify the legacy release build's lock contract without publishing."""
import re
import subprocess
import tempfile
import unittest
from pathlib import Path


WORKFLOW = Path(__file__).resolve().parents[2] / ".github/workflows/publish.yml"


class PublishLockedBuildTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.backend = self.root / "backend"
        self.backend.mkdir()
        self.git("init", "-q")
        self.git("config", "core.autocrlf", "false")
        for name in ("Cargo.lock", "Cargo.toml"):
            self.write(name, "baseline\n")
        self.git("add", ".")
        self.git("-c", "user.name=CI fixture", "-c", "user.email=ci@example.invalid",
                 "commit", "-qm", "baseline")

    def git(self, *args):
        return subprocess.check_output(["git", "-C", str(self.root), *args], text=True)

    def write(self, name, content):
        (self.backend / name).write_text(content, encoding="utf-8")

    def gate(self):
        source = WORKFLOW.read_text(encoding="utf-8")
        step = re.search(
            r"(?m)^    - name: Verify release manifests unchanged before upload\n((?:      .*\n)+)",
            source,
        )
        self.assertIsNotNone(step)
        self.assertIn("working-directory: backend", step.group(1))
        command = re.search(r"(?m)^      run: \|\n((?:        .*\n)+)", step.group(1))
        self.assertIsNotNone(command)
        script = "\n".join(line[8:] for line in command.group(1).splitlines())
        return subprocess.run(["bash", "-e", "-o", "pipefail", "-c", script],
                              cwd=self.backend, capture_output=True, text=True)

    def test_build_uses_locked_application_graph_before_artifact_upload(self):
        source = WORKFLOW.read_text(encoding="utf-8")
        self.assertIn("cargo metadata --locked --format-version 1 --no-deps", source)
        self.assertIn("cargo tauri build --target " + "$" +
                      "{{ matrix.platform.rust_target }} -- --locked", source)
        self.assertIn("timeout-minutes: 90", source)
        self.assertLess(source.index("name: Verify the locked application graph"),
                        source.index("name: Build release bundles"))
        self.assertLess(source.index("name: Verify release manifests unchanged before upload"),
                        source.index("uses: actions/upload-artifact@"))

    def test_clean_manifests_pass(self):
        result = self.gate()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_unstaged_lock_change_fails(self):
        self.write("Cargo.lock", "changed\n")
        result = self.gate()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Cargo.lock", result.stdout)

    def test_staged_manifest_change_hidden_by_reversion_fails(self):
        self.write("Cargo.toml", "changed\n")
        self.git("add", "backend/Cargo.toml")
        self.write("Cargo.toml", "baseline\n")
        result = self.gate()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Cargo.toml", result.stdout)


if __name__ == "__main__":
    unittest.main()
