"""Exercise the dependency preview's real schema capture and final integrity steps."""
import os
import re
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path


WORKFLOW = (Path(__file__).resolve().parents[2] /
            ".github/workflows/dependency-refresh.yml")
SCHEMAS = "backend/gen/schemas/"
LOCKS = ("backend/Cargo.lock", "backend/core/Cargo.lock",
         "experiments/slint-preview/Cargo.lock")
KNOWN = ("acl-manifests.json", "desktop-schema.json", "capabilities.json")
CAPTURE = "Capture candidate Tauri permission schema changes"
VERIFY = "Verify candidate resolutions remain locked"


class DependencyRefreshSchemaEvidenceTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        root = Path(temporary.name)
        self.repo = root / "repo"
        self.repo.mkdir()
        self.runner = root / "runner"
        self.runner.mkdir()
        self.output = self.runner / "output"
        self.output.touch()
        self.bin = root / "bin"
        self.bin.mkdir()
        cargo = self.bin / "cargo"
        cargo.write_text("#!/bin/bash\n[[ \"$1\" == tree ]]\n")
        cargo.chmod(0o755)
        self.env = {**os.environ, "PATH": str(self.bin) + os.pathsep + os.environ["PATH"],
                    "RUNNER_TEMP": str(self.runner), "GITHUB_OUTPUT": str(self.output)}
        self.env["GITHUB_WORKSPACE"] = str(self.repo)
        self.git("init", "-q")
        self.git("config", "core.autocrlf", "false")
        for schema in (*KNOWN, "windows-schema.json", "unexpected.json"):
            self.write(SCHEMAS + schema, "{}\n")
        for lock in LOCKS:
            self.write(lock, "committed\n")
        self.write("backend/Cargo.toml", "committed\n")
        self.write(".gitignore", "backend/gen/schemas/ignored-*.json\n"
                                 "backend/gen/schemas/linux-schema.json\n")
        helper = self.repo / "scripts/ci/check-checkout-identity.sh"
        helper.parent.mkdir(parents=True)
        shutil.copyfile(WORKFLOW.parents[2] / "scripts/ci/check-checkout-identity.sh", helper)
        self.git("add", ".")
        self.git("-c", "user.name=CI fixture", "-c", "user.email=ci@example.invalid",
                 "commit", "-qm", "baseline")
        self.env["GITHUB_SHA"] = self.git("rev-parse", "HEAD").strip()
        for lock in LOCKS:
            self.write(lock, "candidate\n")
        hashes = subprocess.check_output(["sha256sum", *LOCKS], cwd=self.repo)
        (self.runner / "candidate-locks.sha256").write_bytes(hashes)

    def write(self, name, content):
        path = self.repo / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content, encoding="utf-8")

    def git(self, *args):
        return subprocess.check_output(["git", "-C", str(self.repo), *args], text=True)

    def step(self, name):
        workflow = WORKFLOW.read_text(encoding="utf-8")
        step = re.search(rf"(?m)^      - name: {re.escape(name)}\n((?:        .*\n)+)", workflow)
        self.assertIsNotNone(step)
        command = re.search(r"(?m)^        run: \|\n((?:          .*\n)+)", step.group(1))
        self.assertIsNotNone(command)
        script = "\n".join(line[10:] for line in command.group(1).splitlines())
        return subprocess.run(["bash", "-e", "-o", "pipefail", "-c", script],
                              cwd=self.repo, env=self.env, capture_output=True, text=True)

    def capture(self):
        result = self.step(CAPTURE)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        directory = self.runner / "candidate-tauri-schemas"
        return (self.output.read_text(), (directory / "index.patch").read_text(),
                (directory / "worktree.patch").read_text())

    def test_known_linux_schema_is_preserved_then_restored(self):
        for schema in KNOWN:
            self.write(SCHEMAS + schema, '{"changed":true}\n')
        output, index, worktree = self.capture()
        self.assertIn("changed=true", output)
        self.assertEqual(index, "")
        for schema in KNOWN:
            self.assertIn(SCHEMAS + schema, worktree)
        result = self.step(VERIFY)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        for schema in KNOWN:
            self.assertEqual((self.repo / (SCHEMAS + schema)).read_text(), "{}\n")
        self.assertEqual(set(self.git("diff", "--name-only").splitlines()), set(LOCKS))

    def test_windows_and_unexpected_schema_changes_are_preserved_and_rejected(self):
        for schema in ("windows-schema.json", "unexpected.json"):
            self.write(SCHEMAS + schema, '{"changed":true}\n')
        output, index, worktree = self.capture()
        self.assertIn("changed=true", output)
        self.assertEqual(index, "")
        for schema in ("windows-schema.json", "unexpected.json"):
            self.assertIn(SCHEMAS + schema, worktree)
        self.assertNotEqual(self.step(VERIFY).returncode, 0)
        for schema in ("windows-schema.json", "unexpected.json"):
            self.assertEqual((self.repo / (SCHEMAS + schema)).read_text(), '{"changed":true}\n')

    def test_staged_schema_reverted_in_worktree_is_not_hidden(self):
        path = SCHEMAS + "desktop-schema.json"
        self.write(path, '{"changed":true}\n')
        self.git("add", path)
        self.write(path, "{}\n")
        output, index, worktree = self.capture()
        self.assertIn("changed=true", output)
        self.assertIn('+{"changed":true}', index)
        self.assertIn('-{"changed":true}', worktree)
        self.assertNotEqual(self.step(VERIFY).returncode, 0)
        self.assertIn(path, self.git("diff", "--cached", "--name-only"))

    def test_non_schema_staged_change_is_rejected(self):
        self.write("backend/Cargo.toml", "staged\n")
        self.git("add", "backend/Cargo.toml")
        self.write("backend/Cargo.toml", "committed\n")
        self.assertEqual(self.capture(), ("changed=false\n", "", ""))
        self.assertNotEqual(self.step(VERIFY).returncode, 0)

    def test_schema_created_after_capture_is_not_restored(self):
        path = SCHEMAS + "desktop-schema.json"
        self.assertEqual(self.capture(), ("changed=false\n", "", ""))
        self.write(path, '{"late":true}\n')
        result = self.step(VERIFY)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("changed after evidence capture", result.stdout + result.stderr)
        self.assertEqual((self.repo / path).read_text(), '{"late":true}\n')

    def test_schema_changed_again_after_capture_is_not_restored(self):
        path = SCHEMAS + "capabilities.json"
        self.write(path, '{"first":true}\n')
        self.assertIn("changed=true", self.capture()[0])
        self.write(path, '{"second":true}\n')
        result = self.step(VERIFY)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("changed after evidence capture", result.stdout + result.stderr)
        self.assertEqual((self.repo / path).read_text(), '{"second":true}\n')

    def test_missing_capture_evidence_blocks_restoration(self):
        path = SCHEMAS + "acl-manifests.json"
        self.write(path, '{"changed":true}\n')
        self.assertIn("changed=true", self.capture()[0])
        (self.runner / "candidate-tauri-schemas" / "worktree.patch").unlink()
        result = self.step(VERIFY)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("changed after evidence capture", result.stdout + result.stderr)
        self.assertEqual((self.repo / path).read_text(), '{"changed":true}\n')

    def test_untracked_and_ignored_schemas_are_inventoried_and_rejected(self):
        for name in ("new.json", "ignored-new.json"):
            self.write(SCHEMAS + name, '{"new":true}\n')
        output, index, worktree = self.capture()
        self.assertIn("changed=true", output)
        self.assertEqual((index, worktree), ("", ""))
        inventory = self.runner / "candidate-tauri-schemas" / "untracked.txt"
        self.assertEqual(set(inventory.read_text().splitlines()),
                         {SCHEMAS + "new.json", SCHEMAS + "ignored-new.json"})
        result = self.step(VERIFY)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Unexpected untracked candidate schemas", result.stdout + result.stderr)
        for name in ("new.json", "ignored-new.json"):
            self.assertEqual((self.repo / (SCHEMAS + name)).read_text(), '{"new":true}\n')

    def test_new_untracked_schema_after_capture_is_rejected(self):
        self.assertEqual(self.capture(), ("changed=false\n", "", ""))
        path = SCHEMAS + "new.json"
        self.write(path, "{}\n")
        result = self.step(VERIFY)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("inventory changed after evidence capture", result.stdout + result.stderr)
        self.assertTrue((self.repo / path).exists())

    def test_untracked_schema_removed_after_capture_is_rejected(self):
        path = SCHEMAS + "new.json"
        self.write(path, "{}\n")
        self.assertIn("changed=true", self.capture()[0])
        (self.repo / path).unlink()
        result = self.step(VERIFY)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("inventory changed after evidence capture", result.stdout + result.stderr)

    def test_missing_untracked_inventory_is_rejected(self):
        self.assertEqual(self.capture(), ("changed=false\n", "", ""))
        (self.runner / "candidate-tauri-schemas" / "untracked.txt").unlink()
        result = self.step(VERIFY)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("inventory changed after evidence capture", result.stdout + result.stderr)

    def linux_reference(self, content='{"reference":true}\n'):
        path = self.runner / "committed-linux-schema.json"
        path.write_text(content, encoding="utf-8")
        (self.runner / "committed-linux-schema.sha256").write_bytes(
            subprocess.check_output(["sha256sum", str(path)]))
        return path

    def test_committed_reference_is_built_in_separate_worktree(self):
        cargo = self.bin / "cargo"
        cargo.write_text("#!/bin/bash\nset -eu\n"
                         "test \"$*\" = 'check --locked --all-targets'\n"
                         "test \"$(cat Cargo.lock)\" = committed\n"
                         "mkdir -p \"$CARGO_TARGET_DIR\"\n"
                         "printf build > \"$CARGO_TARGET_DIR/output\"\n"
                         "printf '{\"reference\":true}\\n' > gen/schemas/linux-schema.json\n")
        cargo.chmod(0o755)
        result = self.step("Capture committed Linux schema reference")
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual((self.runner / "committed-linux-schema.json").read_text(),
                         '{"reference":true}\n')
        self.assertEqual((self.repo / LOCKS[0]).read_text(), "candidate\n")
        self.assertFalse((self.repo / (SCHEMAS + "linux-schema.json")).exists())
        self.assertEqual(list(self.runner.glob("committed-schema-reference.*")), [])
        self.assertEqual(self.git("worktree", "list", "--porcelain").count("worktree "), 1)
        self.assertTrue((self.runner / "committed-linux-schema.sha256").is_file())

    def test_failed_reference_build_disposes_owned_resources(self):
        cargo = self.bin / "cargo"
        cargo.write_text("#!/bin/bash\nset -eu\n"
                         "mkdir -p \"$CARGO_TARGET_DIR\"\n"
                         "printf build > \"$CARGO_TARGET_DIR/output\"\n"
                         "exit 17\n")
        cargo.chmod(0o755)
        result = self.step("Capture committed Linux schema reference")
        self.assertEqual(result.returncode, 17, result.stdout + result.stderr)
        self.assertEqual(list(self.runner.glob("committed-schema-reference.*")), [])
        self.assertEqual(self.git("worktree", "list", "--porcelain").count("worktree "), 1)
        self.assertFalse((self.runner / "committed-linux-schema.sha256").exists())

    def test_dirty_reference_retains_worktree_but_removes_build_target(self):
        cargo = self.bin / "cargo"
        cargo.write_text("#!/bin/bash\nset -eu\n"
                         "mkdir -p \"$CARGO_TARGET_DIR\"\n"
                         "printf build > \"$CARGO_TARGET_DIR/output\"\n"
                         "printf changed > Cargo.lock\n")
        cargo.chmod(0o755)
        result = self.step("Capture committed Linux schema reference")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Reference worktree retained", result.stderr)
        scratch, = self.runner.glob("committed-schema-reference.*")
        self.assertFalse((scratch / "target").exists())
        self.assertEqual((scratch / "worktree/backend/Cargo.lock").read_text(), "changed")
        self.assertEqual((self.repo / LOCKS[0]).read_text(), "candidate\n")
        self.assertFalse((self.runner / "committed-linux-schema.sha256").exists())

    def test_missing_reference_schema_disposes_owned_resources(self):
        cargo = self.bin / "cargo"
        cargo.write_text("#!/bin/bash\nset -eu\n"
                         "mkdir -p \"$CARGO_TARGET_DIR\"\n"
                         "printf build > \"$CARGO_TARGET_DIR/output\"\n")
        cargo.chmod(0o755)
        result = self.step("Capture committed Linux schema reference")
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(list(self.runner.glob("committed-schema-reference.*")), [])
        self.assertFalse((self.runner / "committed-linux-schema.sha256").exists())

    def test_untracked_reference_file_prevents_unsafe_cleanup(self):
        cargo = self.bin / "cargo"
        cargo.write_text("#!/bin/bash\nset -eu\n"
                         "mkdir -p \"$CARGO_TARGET_DIR\"\n"
                         "printf build > \"$CARGO_TARGET_DIR/output\"\n"
                         "printf '{}' > gen/schemas/linux-schema.json\n"
                         "printf extra > unexpected\n")
        cargo.chmod(0o755)
        result = self.step("Capture committed Linux schema reference")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Reference worktree retained", result.stderr)
        scratch, = self.runner.glob("committed-schema-reference.*")
        self.assertFalse((scratch / "target").exists())
        self.assertEqual((scratch / "worktree/backend/unexpected").read_text(), "extra")

    def test_identical_linux_schema_is_preserved_and_accepted(self):
        reference = self.linux_reference()
        path = SCHEMAS + "linux-schema.json"
        self.write(path, reference.read_text())
        self.assertIn("changed=true", self.capture()[0])
        directory = self.runner / "candidate-tauri-schemas"
        self.assertEqual((directory / "candidate-linux-schema.json").read_bytes(),
                         reference.read_bytes())
        self.assertEqual((directory / "committed-linux-schema.json").read_bytes(),
                         reference.read_bytes())
        result = self.step(VERIFY)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual((self.repo / path).read_bytes(), reference.read_bytes())

    def test_changed_linux_schema_is_not_accepted(self):
        self.linux_reference()
        path = SCHEMAS + "linux-schema.json"
        self.write(path, '{"different":true}\n')
        self.assertIn("changed=true", self.capture()[0])
        result = self.step(VERIFY)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("differs from committed reference", result.stdout + result.stderr)
        self.assertEqual((self.repo / path).read_text(), '{"different":true}\n')

    def test_linux_schema_mutated_after_capture_is_not_accepted(self):
        reference = self.linux_reference()
        path = SCHEMAS + "linux-schema.json"
        self.write(path, '{"different":true}\n')
        self.assertIn("changed=true", self.capture()[0])
        self.write(path, reference.read_text())
        result = self.step(VERIFY)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("differs from committed reference or capture", result.stdout + result.stderr)

    def test_candidate_cannot_omit_schema_generated_by_committed_graph(self):
        self.linux_reference()
        self.assertIn("changed=true", self.capture()[0])
        result = self.step(VERIFY)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("omitted the generated Linux schema", result.stdout + result.stderr)

    def test_linux_schema_without_reference_is_not_accepted(self):
        self.write(SCHEMAS + "linux-schema.json", "{}\n")
        self.assertIn("changed=true", self.capture()[0])
        self.assertNotEqual(self.step(VERIFY).returncode, 0)

    def test_identical_linux_schema_does_not_allow_other_untracked_files(self):
        reference = self.linux_reference()
        self.write(SCHEMAS + "linux-schema.json", reference.read_text())
        self.write(SCHEMAS + "extra.json", "{}\n")
        self.assertIn("changed=true", self.capture()[0])
        result = self.step(VERIFY)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Unexpected untracked candidate schemas", result.stdout + result.stderr)

    def test_linux_schema_symlink_is_not_accepted(self):
        reference = self.linux_reference()
        path = self.repo / (SCHEMAS + "linux-schema.json")
        path.symlink_to(reference)
        self.assertIn("changed=true", self.capture()[0])
        self.assertNotEqual(self.step(VERIFY).returncode, 0)
        self.assertTrue(path.is_symlink())

    def test_hidden_non_candidate_drift_blocks_final_gate_and_staging(self):
        path = "backend/Cargo.toml"
        for flag, unset in (("--assume-unchanged", "--no-assume-unchanged"),
                            ("--skip-worktree", "--no-skip-worktree")):
            with self.subTest(flag=flag):
                self.git("update-index", flag, path)
                self.write(path, "hidden\n")
                self.capture()
                for step in (VERIFY, "Stage validated candidate artifacts"):
                    result = self.step(step)
                    self.assertNotEqual(result.returncode, 0)
                    self.assertIn("index flags hide tracked files", result.stderr)
                self.assertEqual((self.repo / path).read_text(), "hidden\n")
                self.assertFalse((self.runner / "validated-candidates").exists())
                self.git("update-index", unset, path)
                self.write(path, "committed\n")

    def test_wrong_checkout_stops_preview_before_cargo(self):
        self.env["GITHUB_SHA"] = "0" * 40
        cargo = self.bin / "cargo"
        cargo.write_text("#!/bin/bash\ntouch \"$RUNNER_TEMP/cargo-called\"\nexit 0\n")
        for step in ("Verify committed resolutions before previewing updates",
                     "Resolve compatible registry versions for all three targets",
                     VERIFY, "Stage validated candidate artifacts"):
            with self.subTest(step=step):
                result = self.step(step)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("HEAD differs from GITHUB_SHA", result.stderr)
        self.assertFalse((self.runner / "cargo-called").exists())

    def test_cargo_tree_cannot_hide_new_schema_drift(self):
        self.capture()
        cargo = self.bin / "cargo"
        cargo.write_text("#!/bin/bash\nset -eu\n"
                         "git update-index --assume-unchanged backend/gen/schemas/windows-schema.json\n"
                         "printf changed > backend/gen/schemas/windows-schema.json\n")
        result = self.step(VERIFY)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("index flags hide tracked files", result.stderr)
        self.assertEqual((self.repo / (SCHEMAS + "windows-schema.json")).read_text(),
                         "changed")

    def test_late_non_candidate_change_blocks_staging(self):
        self.capture()
        result = self.step(VERIFY)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.write("backend/Cargo.toml", "late\n")
        result = self.step("Stage validated candidate artifacts")
        self.assertNotEqual(result.returncode, 0)
        self.assertFalse((self.runner / "validated-candidates").exists())

    def test_candidate_lock_hash_drift_is_rejected(self):
        self.assertEqual(self.capture(), ("changed=false\n", "", ""))
        self.write(LOCKS[0], "mutated after upload\n")
        self.assertNotEqual(self.step(VERIFY).returncode, 0)

    def test_preview_triggers_cover_its_inputs(self):
        workflow = WORKFLOW.read_text(encoding="utf-8")
        header = workflow.split("\npermissions:", 1)[0]
        block = re.search(r"(?m)^  pull_request:\n((?:    .*\n)+)", header)
        self.assertIsNotNone(block)
        paths = re.findall(r"(?m)^      - '([^']+)'$", block.group(1))
        self.assertEqual(len(paths), len(set(paths)))
        required = {
            "backend/Cargo.toml", "backend/Cargo.lock",
            "backend/core/Cargo.toml", "backend/core/Cargo.lock",
            "experiments/slint-preview/Cargo.toml",
            "experiments/slint-preview/Cargo.lock",
            "experiments/slint-preview/vendor/**/Cargo.toml",
            "backend/build.rs", "backend/tauri.conf.json",
            "backend/capabilities/**", "backend/gen/schemas/**",
            "scripts/ci/apt-install.sh", "scripts/ci/audit-rustsec.sh",
            "scripts/ci/check-checkout-identity.sh",
            "scripts/tests/test_apt_timeout_contract.py",
            "scripts/tests/test_rustsec_audit.py",
            "scripts/tests/test_dependency_refresh_schema_evidence.py",
            ".github/workflows/dependency-refresh.yml",
        }
        self.assertLessEqual(required, set(paths))
        self.assertNotIn("\n  push:", header)
        self.assertIn("cancel-in-progress: false", workflow)
        self.assertLess(workflow.index("name: Install Tauri 2 system prerequisites"),
                        workflow.index("name: Capture committed Linux schema reference"))
        self.assertLess(workflow.index("name: Capture committed Linux schema reference"),
                        workflow.index("name: Resolve compatible registry versions"))

    def test_capture_is_available_after_candidate_failure(self):
        workflow = WORKFLOW.read_text(encoding="utf-8")
        self.assertIn("steps.candidate_check.outcome == 'failure'", workflow)
        self.assertIn("!cancelled() && steps.schemas.outputs.changed == 'true'", workflow)
        self.assertNotIn("continue-on-error", workflow)


    def test_candidate_uploads_require_successful_checks_and_staging(self):
        workflow = WORKFLOW.read_text(encoding="utf-8")
        preview = workflow.split("\n  # Audit committed locks", 1)[0]
        stage = preview.index("name: Stage validated candidate artifacts")
        self.assertLess(preview.index("name: Check candidate on Linux"), stage)
        self.assertLess(preview.index("name: " + VERIFY), stage)
        self.assertIn("id: candidate_integrity", preview)
        stage_block = preview[stage:preview.index("name: Save candidate lockfile for review")]
        self.assertIn("success() && steps.candidate_check.outcome == 'success' && "
                      "steps.candidate_integrity.outcome == 'success'", stage_block)
        for name in ("Save candidate lockfile for review",
                     "Save headless core candidate lockfile for review",
                     "Save Slint candidate lockfile for review",
                     "Save candidate validation manifest"):
            step = re.search(rf"(?m)^      - name: {re.escape(name)}\n((?:        .*\n)+)", preview)
            self.assertIsNotNone(step)
            self.assertGreater(step.start(), stage)
            self.assertIn("success() && steps.candidate_artifacts.outcome == 'success'",
                          step.group(1))
            self.assertIn("/validated-candidates/", step.group(1))
        self.assertNotIn("continue-on-error", preview)

    def test_staged_candidates_match_original_hashes_and_record_scope(self):
        self.capture()
        result = self.step(VERIFY)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        result = self.step("Stage validated candidate artifacts")
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        output = self.runner / "validated-candidates"
        for lock in LOCKS:
            self.assertEqual((output / lock).read_bytes(), (self.repo / lock).read_bytes())
        self.assertEqual((output / "candidate-locks.sha256").read_bytes(),
                         (self.runner / "candidate-locks.sha256").read_bytes())
        scope = (output / "validation-scope.txt").read_text()
        self.assertIn(self.git("rev-parse", "HEAD").strip(), scope)
        self.assertIn("resolution only", scope)
        self.assertIn("not these candidates", scope)

    def test_staging_rejects_late_lock_mutation(self):
        self.capture()
        result = self.step(VERIFY)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.write(LOCKS[1], "mutated after verification\n")
        result = self.step("Stage validated candidate artifacts")
        self.assertNotEqual(result.returncode, 0)
        self.assertFalse((self.runner / "validated-candidates/validation-scope.txt").exists())

    def test_staging_rejects_missing_or_symlink_lock(self):
        for lock in LOCKS:
            with self.subTest(lock=lock):
                path = self.repo / lock
                path.unlink()
                result = self.step("Stage validated candidate artifacts")
                self.assertNotEqual(result.returncode, 0)
                self.assertFalse((self.runner / "validated-candidates/validation-scope.txt").exists())
                shutil.rmtree(self.runner / "validated-candidates")
                path.symlink_to(self.runner / "candidate-locks.sha256")
                result = self.step("Stage validated candidate artifacts")
                self.assertNotEqual(result.returncode, 0)
                self.assertFalse((self.runner / "validated-candidates/validation-scope.txt").exists())
                path.unlink()
                self.write(lock, "candidate\n")
                # The failed stage is never uploaded; reset only the fixture.
                shutil.rmtree(self.runner / "validated-candidates")


if __name__ == "__main__":
    unittest.main()
