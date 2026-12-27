"""Exercise shared tracked-output gates in isolated Git repositories."""
import os
import re
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
HELPER = "scripts/ci/check-tracked-output.sh"
IDENTITY = "scripts/ci/check-checkout-identity.sh"
WORKFLOWS = {
    "ci.yml": "Check tracked changes",
    "core-probe.yml": "Verify tracked manifests unchanged",
    "slint-preview.yml": "Verify tracked sources and manifests unchanged",
    "linux-package-install.yml": "Verify tracked files unchanged before package upload",
}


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
        (self.root / HELPER).parent.mkdir(parents=True)
        shutil.copyfile(ROOT / HELPER, self.root / HELPER)
        shutil.copyfile(ROOT / IDENTITY, self.root / IDENTITY)
        self.git("add", ".")
        self.git("-c", "user.name=CI fixture", "-c", "user.email=ci@example.invalid", "commit", "-qm", "baseline")
        self.expected_sha = subprocess.check_output(
            ["git", "-C", str(self.root), "rev-parse", "HEAD"], text=True
        ).strip()

    def git(self, *args):
        subprocess.run(["git", "-C", str(self.root), *args], check=True, capture_output=True)

    def write(self, name, content):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content, encoding="utf-8")

    def gate(self, filename, step_name):
        workflow = (ROOT / ".github/workflows" / filename).read_text(encoding="utf-8")
        step = re.search(
            rf"(?m)^      - name: {re.escape(step_name)}\n((?:        .*\n)+)",
            workflow,
        )
        self.assertIsNotNone(step)
        self.assertIn("shell: bash", step.group(1))
        run = re.search(r"(?m)^        run: (.*)\n", step.group(1))
        self.assertIsNotNone(run)
        command = run.group(1)
        self.assertEqual(command, f'bash "$GITHUB_WORKSPACE/{HELPER}" "$GITHUB_WORKSPACE"')
        return subprocess.run(
            ["bash", "-e", "-o", "pipefail", "-c", command],
            cwd=self.backend,
            env={**os.environ, "GITHUB_WORKSPACE": str(self.root),
                 "GITHUB_SHA": self.expected_sha},
            capture_output=True, text=True,
        )

    def assert_rejected(self, path):
        for filename, step_name in WORKFLOWS.items():
            with self.subTest(workflow=filename):
                result = self.gate(filename, step_name)
                self.assertNotEqual(result.returncode, 0, result.stdout + result.stderr)
                self.assertIn(path, result.stdout + result.stderr)

    def test_clean_and_ignored_build_output_pass(self):
        self.write("backend/target/build-output", "generated\n")
        for filename, step_name in WORKFLOWS.items():
            with self.subTest(workflow=filename):
                result = self.gate(filename, step_name)
                self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_filtered_workflows_trigger_on_helper_changes(self):
        for filename, expected in {
            "core-probe.yml": 2, "slint-preview.yml": 2, "linux-package-install.yml": 2,
        }.items():
            with self.subTest(workflow=filename):
                workflow = (ROOT / ".github/workflows" / filename).read_text(encoding="utf-8")
                self.assertEqual(workflow.count(f"      - '{HELPER}'"), expected)
                self.assertEqual(workflow.count(f"      - '{IDENTITY}'"), expected)
                for event in ("pull_request", "push"):
                    self.assertIn(IDENTITY, self.workflow_paths(filename, event))

    def workflow_paths(self, filename, event):
        workflow = (ROOT / ".github/workflows" / filename).read_text(encoding="utf-8")
        header = workflow.split("\npermissions:", 1)[0]
        block = re.search(
            rf"(?m)^  {event}:\n((?:    .*\n)+)", header,
        )
        self.assertIsNotNone(block, f"{filename}: missing {event}")
        paths = re.findall(r"(?m)^      - '([^']+)'$", block.group(1))
        self.assertEqual(len(paths), len(set(paths)), f"{filename}: duplicate paths")
        if event == "push":
            self.assertIn("    branches: [main]\n", block.group(1))
        return set(paths)

    def test_core_probe_runs_when_prerequisite_installer_changes(self):
        for event in ("pull_request", "push"):
            with self.subTest(event=event):
                self.assertIn("scripts/ci/apt-install.sh",
                              self.workflow_paths("core-probe.yml", event))

    def test_slint_checks_its_license_and_accessibility_inputs(self):
        required = {
            "scripts/ci/apt-install.sh",
            "scripts/dependencies/inventory_f22_licenses.py",
            "scripts/tests/test_inventory_f22_licenses.py",
            "scripts/tests/slint_atspi_smoke.py",
            "scripts/tests/slint_windows_choices.ps1",
            "scripts/benchmarks/windows_process.ps1",
            "scripts/benchmarks/windows_settings.ps1",
        }
        for event in ("pull_request", "push"):
            with self.subTest(event=event):
                self.assertLessEqual(required, self.workflow_paths("slint-preview.yml", event))

    def test_native_push_filters_match_pull_request_filters(self):
        for filename in ("core-probe.yml", "slint-preview.yml"):
            with self.subTest(workflow=filename):
                self.assertEqual(self.workflow_paths(filename, "push"),
                                 self.workflow_paths(filename, "pull_request"))

    def test_native_linux_job_reserves_time_after_apt(self):
        cases = (
            ("core-probe.yml", "core", "Install serial prerequisites only", 25, 13),
            ("slint-preview.yml", "native", "Install Linux native window prerequisites", 45, 20),
        )
        for filename, job, step_name, windows_limit, reserve in cases:
            with self.subTest(workflow=filename):
                workflow = (ROOT / ".github/workflows" / filename).read_text(encoding="utf-8")
                job_block = re.search(
                    rf"(?ms)^  {job}:\n(.*?)(?=^  [\w-]+:\n|\Z)", workflow,
                )
                self.assertIsNotNone(job_block)
                deadline = re.search(
                    r"(?m)^    timeout-minutes: \$\{\{ matrix\.os == 'ubuntu-24\.04' && (\d+) \|\| (\d+) \}\}$",
                    job_block.group(1),
                )
                self.assertIsNotNone(deadline)
                apt_step = re.search(
                    rf"(?m)^      - name: {re.escape(step_name)}\n((?:        .*\n)+)",
                    job_block.group(1),
                )
                self.assertIsNotNone(apt_step)
                apt_limit = re.search(r"(?m)^        timeout-minutes: (\d+)$", apt_step.group(1))
                self.assertIsNotNone(apt_limit)
                self.assertEqual(int(deadline.group(2)), windows_limit)
                self.assertGreaterEqual(
                    int(deadline.group(1)) - int(apt_limit.group(1)), reserve,
                )

    def test_package_gate_precedes_artifact_upload(self):
        workflow = (ROOT / ".github/workflows/linux-package-install.yml").read_text(encoding="utf-8")
        self.assertLess(workflow.index("name: Verify tracked files unchanged before package upload"),
                        workflow.index("name: Upload short-lived install fixtures"))

    def test_both_index_and_worktree_drift_are_reported(self):
        self.write("backend/Cargo.lock", "staged\n")
        self.git("add", "backend/Cargo.lock")
        self.write("frontend/index.html", "changed\n")
        for filename, step_name in WORKFLOWS.items():
            with self.subTest(workflow=filename):
                result = self.gate(filename, step_name)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("backend/Cargo.lock", result.stdout)
                self.assertIn("frontend/index.html", result.stdout)

    def test_schema_diagnostics_do_not_relax_build_gate(self):
        for filename in ("ci.yml", "linux-package-install.yml"):
            with self.subTest(workflow=filename):
                workflow = (ROOT / ".github/workflows" / filename).read_text(encoding="utf-8")
                capture = re.search(
                    r"(?m)^      - name: Capture generated schema drift\n((?:        .*\n)+)",
                    workflow,
                )
                self.assertIsNotNone(capture)
                self.assertIn("failure() && steps.tracked_output.outcome == 'failure'", capture.group(1))
                self.assertIn("diff --no-ext-diff --binary --cached HEAD -- backend/gen/schemas", capture.group(1))
                self.assertIn("diff --no-ext-diff --binary -- backend/gen/schemas", capture.group(1))
                self.assertNotIn("git restore", capture.group(1))
                self.assertNotIn("continue-on-error", capture.group(1))
                upload = re.search(
                    r"(?m)^      - name: Upload generated schema drift for review\n((?:        .*\n)+)",
                    workflow,
                )
                self.assertIsNotNone(upload)
                self.assertIn("failure() && steps.schema_patch.outputs.available == 'true'", upload.group(1))
                self.assertIn("retention-days: 7", upload.group(1))

    def capture_schema_drift(self, filename):
        workflow = (ROOT / ".github/workflows" / filename).read_text(encoding="utf-8")
        step = re.search(
            r"(?m)^      - name: Capture generated schema drift\n((?:        .*\n)+)",
            workflow,
        )
        self.assertIsNotNone(step)
        command = re.search(r"(?m)^        run: \|\n((?:          .*\n)+)", step.group(1))
        self.assertIsNotNone(command)
        script = "\n".join(line[10:] for line in command.group(1).splitlines())
        with tempfile.TemporaryDirectory() as temporary:
            runner = Path(temporary)
            output = runner / "output"
            output.touch()
            result = subprocess.run(
                ["bash", "-e", "-o", "pipefail", "-c", script],
                cwd=self.backend,
                env={**os.environ, "GITHUB_WORKSPACE": str(self.root),
                     "RUNNER_TEMP": str(runner), "GITHUB_OUTPUT": str(output)},
                capture_output=True, text=True,
            )
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            directory = runner / "generated-schemas"
            return (output.read_text(), (directory / "index.patch").read_text(),
                    (directory / "worktree.patch").read_text())

    def test_schema_capture_preserves_staged_and_reverted_worktree(self):
        path = "backend/gen/schemas/desktop-schema.json"
        self.write(path, '{"changed":true}\n')
        self.git("add", path)
        self.write(path, "{}\n")
        for filename in ("ci.yml", "linux-package-install.yml"):
            with self.subTest(workflow=filename):
                output, index, worktree = self.capture_schema_drift(filename)
                self.assertIn("available=true", output)
                self.assertIn(path, index)
                self.assertIn('+{"changed":true}', index)
                self.assertIn('-{"changed":true}', worktree)
                self.assertIn("+{}", worktree)
        self.assert_rejected(path)

    def test_schema_capture_preserves_unstaged_change(self):
        path = "backend/gen/schemas/desktop-schema.json"
        self.write(path, '{"changed":true}\n')
        for filename in ("ci.yml", "linux-package-install.yml"):
            with self.subTest(workflow=filename):
                output, index, worktree = self.capture_schema_drift(filename)
                self.assertIn("available=true", output)
                self.assertEqual(index, "")
                self.assertIn('+{"changed":true}', worktree)
        self.assert_rejected(path)

    def test_schema_capture_ignores_non_schema_drift(self):
        self.write("frontend/index.html", "changed\n")
        for filename in ("ci.yml", "linux-package-install.yml"):
            with self.subTest(workflow=filename):
                output, index, worktree = self.capture_schema_drift(filename)
                self.assertEqual((output, index, worktree), ("", "", ""))
        self.assert_rejected("frontend/index.html")

    def test_missing_identity_helper_fails_closed(self):
        (self.root / IDENTITY).unlink()
        self.assert_rejected("check-checkout-identity.sh")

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


    def test_assume_unchanged_cannot_hide_tracked_drift(self):
        path = "frontend/index.html"
        self.git("update-index", "--assume-unchanged", path)
        self.assert_rejected(path)
        self.write(path, "hidden change\n")
        self.assert_rejected(path)

    def test_skip_worktree_cannot_hide_tracked_drift(self):
        path = "frontend/index.html"
        self.git("update-index", "--skip-worktree", path)
        self.assert_rejected(path)
        self.write(path, "hidden change\n")
        self.assert_rejected(path)

    def test_clean_but_different_head_fails(self):
        self.git("-c", "user.name=CI fixture", "-c", "user.email=ci@example.invalid",
                 "commit", "--allow-empty", "-qm", "different HEAD")
        self.assert_rejected("HEAD differs from GITHUB_SHA")

    def test_missing_or_invalid_checkout_sha_fails(self):
        for sha in ("", "invalid"):
            with self.subTest(sha=sha):
                self.expected_sha = sha
                self.assert_rejected("Missing or invalid GITHUB_SHA")


if __name__ == "__main__":
    unittest.main()
