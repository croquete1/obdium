"""Verify the legacy release build's lock contract without publishing."""
import os
import re
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path


WORKFLOW = Path(__file__).resolve().parents[2] / ".github/workflows/publish.yml"


def resolve_bash():
    candidates = []
    located = shutil.which("bash")
    if located:
        candidates.append(Path(located))
    for key in ("ProgramFiles", "ProgramFiles(x86)"):
        root = os.environ.get(key)
        if root:
            candidates.append(Path(root) / "Git" / "bin" / "bash.exe")

    for candidate in dict.fromkeys(candidates):
        try:
            result = subprocess.run([str(candidate), "--version"], capture_output=True,
                                     text=True, timeout=5)
        except (OSError, subprocess.TimeoutExpired):
            continue
        if result.returncode == 0 and result.stdout.startswith("GNU bash"):
            return str(candidate)
    raise RuntimeError("GNU Bash is required to validate the release workflow")


class PublishLockedBuildTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.bash = resolve_bash()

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
        (self.backend / "gen/schemas").mkdir(parents=True)
        self.write("gen/schemas/desktop-schema.json", "{}\n")
        (self.root / "frontend").mkdir()
        (self.root / "frontend/index.html").write_text("baseline\n", encoding="utf-8")
        (self.root / ".gitignore").write_text("target/\n", encoding="utf-8")
        self.git("add", ".")
        self.git("-c", "user.name=CI fixture", "-c", "user.email=ci@example.invalid",
                 "commit", "-qm", "baseline")
        self.expected_sha = self.git("rev-parse", "HEAD").strip()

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
        self.assertNotIn("working-directory:", step.group(1))
        command = re.search(r"(?m)^      run: \|\n((?:        .*\n)+)", step.group(1))
        self.assertIsNotNone(command)
        script = "\n".join(line[8:] for line in command.group(1).splitlines())
        return subprocess.run([self.bash, "-e", "-o", "pipefail", "-c", script],
                              cwd=self.backend, capture_output=True, text=True,
                              env={**os.environ, "GITHUB_WORKSPACE": str(self.root),
                                   "GITHUB_SHA": self.expected_sha})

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

    def publication_gate(self):
        source = WORKFLOW.read_text(encoding="utf-8")
        step = re.search(
            r"(?m)^      - name: Verify publication checkout\n((?:        .*\n)+)",
            source,
        )
        self.assertIsNotNone(step)
        command = re.search(r"(?m)^        run: \|\n((?:          .*\n)+)", step.group(1))
        self.assertIsNotNone(command)
        script = "\n".join(line[10:] for line in command.group(1).splitlines())
        return subprocess.run([self.bash, "-e", "-o", "pipefail", "-c", script],
                              cwd=self.root, capture_output=True, text=True,
                              env={**os.environ, "GITHUB_WORKSPACE": str(self.root),
                                   "GITHUB_SHA": self.expected_sha}, timeout=10)

    def test_publication_requires_a_protected_tag_and_explicit_authorization(self):
        source = WORKFLOW.read_text(encoding="utf-8")
        trigger = source.split("\nconcurrency:", 1)[0]
        build = source.split("\n  build-binaries:\n", 1)[1].split("\n  publish:\n", 1)[0]
        publish = source.split("\n  publish:\n", 1)[1]
        self.assertIn("workflow_dispatch:", trigger)
        self.assertNotIn("\n  push:", trigger)
        self.assertIn("authorize_publication:", trigger)
        self.assertIn("default: false", trigger)
        self.assertIn("if: ${{ inputs.authorize_publication == true }}", build)
        self.assertIn("if: ${{ inputs.authorize_publication == true }}", publish)
        self.assertEqual(source.count("python scripts/ci/release-target.py"), 2)
        self.assertIn("tag_name: ${{ inputs.release_tag }}", publish)
        self.assertIn("overwrite_files: false", publish)
        self.assertIn("RELEASE_REF_PROTECTED: ${{ github.ref_protected }}", source)
        self.assertIn("timeout-minutes: 5", source)
        self.assertLess(source.index("name: Validate protected release tag and source SHA"),
                        source.index("name: install dependencies (ubuntu only)"))
        self.assertLess(publish.index("name: Verify downloaded installers before release"),
                        publish.index("name: Revalidate protected release tag before publication"))
        self.assertLess(publish.index("name: Revalidate protected release tag before publication"),
                        publish.index("uses: softprops/action-gh-release@"))
        self.assertIn("cancel-in-progress: false", source)

    def test_publication_job_is_bounded_and_checks_checkout_before_transfer(self):
        source = WORKFLOW.read_text(encoding="utf-8")
        publish = source.split("\n  publish:\n", 1)[1]
        self.assertIn("    timeout-minutes: 45\n", publish)
        self.assertLess(publish.index("name: Verify publication checkout"),
                        publish.index("uses: actions/download-artifact@"))
        self.assertLess(publish.index("uses: actions/download-artifact@"),
                        publish.index("name: Verify downloaded installers before release"))
        self.assertLess(publish.index("name: Verify downloaded installers before release"),
                        publish.index("uses: softprops/action-gh-release@"))

    def test_publication_checkout_accepts_only_matching_event_sha(self):
        result = self.publication_gate()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        for sha in ("", "invalid", "0" * 40):
            with self.subTest(sha=sha):
                self.expected_sha = sha
                result = self.publication_gate()
                self.assertNotEqual(result.returncode, 0)

    def test_publication_checkout_rejects_hidden_changes(self):
        path = "frontend/index.html"
        for flag, unset in (("--assume-unchanged", "--no-assume-unchanged"),
                            ("--skip-worktree", "--no-skip-worktree")):
            with self.subTest(flag=flag):
                self.git("update-index", flag, path)
                result = self.publication_gate()
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("index flags hide tracked files", result.stderr)
                self.git("update-index", unset, path)
        (self.root / path).write_text("changed\n")
        result = self.publication_gate()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn(path, result.stdout)

    def test_publication_checkout_rejects_staged_reverted_change(self):
        path = self.root / "frontend/index.html"
        path.write_text("changed\n")
        self.git("add", "frontend/index.html")
        path.write_text("baseline\n")
        result = self.publication_gate()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("frontend/index.html", result.stdout)

    def test_clean_manifests_pass(self):
        result = self.gate()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_ignored_build_output_does_not_fail(self):
        (self.backend / "target").mkdir()
        self.write("target/installer.deb", "fixture\n")
        result = self.gate()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_generated_schema_change_fails(self):
        self.write("gen/schemas/desktop-schema.json", '{"changed":true}\n')
        result = self.gate()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("backend/gen/schemas/desktop-schema.json", result.stdout)

    def test_staged_frontend_change_hidden_by_reversion_fails(self):
        path = self.root / "frontend/index.html"
        path.write_text("changed\n", encoding="utf-8")
        self.git("add", "frontend/index.html")
        path.write_text("baseline\n", encoding="utf-8")
        result = self.gate()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("frontend/index.html", result.stdout)

    def test_deleted_tracked_file_fails(self):
        (self.root / "frontend/index.html").unlink()
        result = self.gate()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("frontend/index.html", result.stdout)

    def test_assume_unchanged_does_not_hide_release_changes(self):
        self.git("update-index", "--assume-unchanged", "frontend/index.html")
        for changed in (False, True):
            with self.subTest(changed=changed):
                if changed:
                    (self.root / "frontend/index.html").write_text("changed\n")
                result = self.gate()
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("frontend/index.html", result.stdout)
                self.assertIn("index flags hide tracked files", result.stderr)

    def test_skip_worktree_does_not_hide_release_changes(self):
        self.git("update-index", "--skip-worktree", "frontend/index.html")
        for changed in (False, True):
            with self.subTest(changed=changed):
                if changed:
                    (self.root / "frontend/index.html").write_text("changed\n")
                result = self.gate()
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("frontend/index.html", result.stdout)
                self.assertIn("index flags hide tracked files", result.stderr)

    def test_clean_but_different_head_fails_before_upload(self):
        self.git("-c", "user.name=CI fixture", "-c", "user.email=ci@example.invalid",
                 "commit", "--allow-empty", "-qm", "other HEAD")
        result = self.gate()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("HEAD differs from GITHUB_SHA", result.stderr)

    def test_missing_or_invalid_event_sha_fails_before_upload(self):
        for value in ("", "invalid"):
            with self.subTest(value=value):
                self.expected_sha = value
                result = self.gate()
                self.assertEqual(result.returncode, 2)
                self.assertIn("Missing or invalid GITHUB_SHA", result.stderr)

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
