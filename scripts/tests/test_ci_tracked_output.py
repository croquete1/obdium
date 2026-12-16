"""Exercise the actual CI tracked-output gate in an isolated Git repository."""
import os
import re
import subprocess
import tempfile
import unittest
from pathlib import Path


WORKFLOW = Path(__file__).resolve().parents[2] / ".github/workflows/ci.yml"


class TrackedOutputTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.backend = self.root / "backend"
        self.git("init", "-q")
        self.git("config", "core.autocrlf", "false")
        self.write("backend/Cargo.lock", "baseline\n")
        self.write("backend/Cargo.toml", "baseline\n")
        self.write("backend/gen/schemas/desktop-schema.json", "{}\n")
        self.write("frontend/index.html", "baseline\n")
        self.write(".gitignore", "target/\n")
        self.git("add", ".")
        self.git("-c", "user.name=CI fixture", "-c", "user.email=ci@example.invalid", "commit", "-qm", "baseline")

    def git(self, *args):
        subprocess.run(["git", "-C", str(self.root), *args], check=True, capture_output=True)

    def write(self, name, content):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content, encoding="utf-8")

    def gate(self):
        workflow = WORKFLOW.read_text(encoding="utf-8")
        step = re.search(r"(?m)^      - name: Check tracked changes\n((?:        .*\n)+)", workflow)
        self.assertIsNotNone(step)
        run = re.search(r"(?m)^        run: (.*)\n((?:          .*\n)*)", step.group(1))
        self.assertIsNotNone(run)
        command = run.group(2) if run.group(1) == "|" else run.group(1)
        return subprocess.run(
            ["bash", "-e", "-o", "pipefail", "-c", command],
            cwd=self.backend,
            env={**os.environ, "GITHUB_WORKSPACE": str(self.root)},
            capture_output=True, text=True,
        )

    def assert_rejected(self, path):
        result = self.gate()
        self.assertNotEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn(path, result.stdout + result.stderr)

    def test_clean_and_ignored_build_output_pass(self):
        self.write("backend/target/build-output", "generated\n")
        self.assertEqual(self.gate().returncode, 0)

    def test_lockfile_drift_fails(self):
        self.write("backend/Cargo.lock", "changed\n")
        self.assert_rejected("Cargo.lock")

    def test_tracked_schema_drift_fails(self):
        self.write("backend/gen/schemas/desktop-schema.json", '{"changed":true}\n')
        self.assert_rejected("backend/gen/schemas/desktop-schema.json")

    def test_drift_outside_backend_fails(self):
        self.write("frontend/index.html", "changed\n")
        self.assert_rejected("frontend/index.html")

    def test_staged_only_change_fails(self):
        self.write("backend/gen/schemas/desktop-schema.json", '{"changed":true}\n')
        self.git("add", "backend/gen/schemas/desktop-schema.json")
        self.assert_rejected("backend/gen/schemas/desktop-schema.json")

    def test_deleted_tracked_file_fails(self):
        (self.root / "frontend/index.html").unlink()
        self.assert_rejected("frontend/index.html")

    def test_index_change_hidden_by_worktree_reversion_fails(self):
        self.write("backend/Cargo.lock", "staged\n")
        self.git("add", "backend/Cargo.lock")
        self.write("backend/Cargo.lock", "baseline\n")
        self.assert_rejected("Cargo.lock")


if __name__ == "__main__":
    unittest.main()
