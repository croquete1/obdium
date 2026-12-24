"""Regression tests for the strict RustSec CI orchestration (no network or Cargo)."""

import os
from pathlib import Path
import subprocess
import tempfile
import unittest


SCRIPT = Path(__file__).resolve().parents[1] / "ci" / "audit-rustsec.sh"
LOCKS = (
    "backend/Cargo.lock",
    "backend/core/Cargo.lock",
    "experiments/slint-preview/Cargo.lock",
)
MOCK_CARGO = r'''#!/bin/bash
set -eu
[[ "$1" == +1.100.0 ]]
case "$4" in
  */backend/core/*) name=core ;;
  */slint-preview/*) name=slint ;;
  *) name=tauri ;;
esac
if [[ "$2" == fetch ]]; then
  [[ "$3" == --locked && "$4" == --manifest-path ]]
  case "$5" in
    */backend/core/*) name=core ;;
    */slint-preview/*) name=slint ;;
    *) name=tauri ;;
  esac
  printf '%s\n' "$name" >> "$RUNNER_TEMP/fetch-calls"
  if [[ "$name" == core && "$MODE" == fetch_failed ]]; then exit 2; fi
  if [[ "$name" == core && "$MODE" == fetch_mutation ]]; then printf x >> "${5%/*}/Cargo.lock"; fi
  exit 0
fi
[[ "$2" == audit && "$3" == --file &&
   "$5" == --db && "$7" == --no-fetch && "$8" == --deny &&
   "$9" == warnings ]]
if [[ "${10}" == --format && "${11}" == terminal ]]; then
  printf '%s\n' "$name" >> "$RUNNER_TEMP/terminal-calls"
  if [[ "$name" == core && "$MODE" == terminal_mutation ]]; then printf x >> "$4"; fi
  if [[ "$name" == tauri && "$MODE" == index_missing ]]; then
    echo "warning: couldn't open crates.io index: not found"
  fi
elif [[ "${10}" == --json ]]; then
  printf '%s\n' "$name" >> "$RUNNER_TEMP/calls"
  if [[ "$name" == tauri && "$MODE" == bad_json ]]; then
    echo 'bad JSON'
    exit 0
  fi
  if [[ "$name" == core && "$MODE" == yank_missing ]]; then
    echo "error: couldn't check if the package is yanked: not found" >&2
  fi
  clean='{"vulnerabilities":{"found":false,"count":0,"list":[]},"warnings":{}}'
  if [[ "$name" == tauri ]]; then
    case "$MODE" in
      contradictory_finding)
        printf '%s\n' '{"vulnerabilities":{"found":true,"count":1,"list":[{}]},"warnings":{}}'
        exit 0 ;;
      contradictory_count)
        printf '%s\n' '{"vulnerabilities":{"found":false,"count":1,"list":[]},"warnings":{}}'
        exit 0 ;;
      contradictory_list)
        printf '%s\n' '{"vulnerabilities":{"found":false,"count":0,"list":[{}]},"warnings":{}}'
        exit 0 ;;
      warning_with_zero_exit)
        printf '%s\n' '{"vulnerabilities":{"found":false,"count":0,"list":[]},"warnings":{"yanked":[{}]}}'
        exit 0 ;;
      incomplete_json)
        printf '%s\n' '{"vulnerabilities":{"found":false},"warnings":{}}'
        exit 0 ;;
      multiple_documents)
        printf '%s\n' '{"vulnerabilities":{"found":true,"count":1,"list":[{}]},"warnings":{}}' "$clean"
        exit 0 ;;
      empty_json)
        exit 0 ;;
    esac
  fi
  printf '%s\n' "$clean"
  if [[ "$name" == tauri && "$MODE" == early_mutation ]]; then
    printf x >> "$GITHUB_WORKSPACE/backend/core/Cargo.lock"
  fi
  if [[ "$name" == slint && "$MODE" == hidden_staged_change ]]; then
    printf 'staged\n' > "$GITHUB_WORKSPACE/audit-marker.txt"
    git -C "$GITHUB_WORKSPACE" add audit-marker.txt
    printf 'baseline\n' > "$GITHUB_WORKSPACE/audit-marker.txt"
  fi
  if [[ "$name" == slint && "$MODE" == late_symlink ]]; then
    lock="$GITHUB_WORKSPACE/backend/Cargo.lock"
    cp "$lock" "$RUNNER_TEMP/same.lock"
    rm "$lock"
    ln -s "$RUNNER_TEMP/same.lock" "$lock"
  fi
  if [[ "$name" == slint && "$MODE" == mutation ]]; then printf x >> "$4"; fi
else
  exit 3
fi
if [[ "$name" == tauri && "$MODE" == vulnerability ]]; then exit 1; fi
if [[ "$name" == core && "$MODE" == operational ]]; then exit 2; fi
if [[ "$name" == tauri && "$MODE" == disagreement && "${10}" == --format ]]; then exit 1; fi
exit 0
'''


class RustSecOrchestrationTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(prefix="rustsec-ci-")
        self.addCleanup(self.temp.cleanup)
        root = Path(self.temp.name)
        self.repo = root / "repo with spaces"
        self.repo.mkdir()
        self.runner = root / "runner"
        self.runner.mkdir()
        self.report = self.runner / "rustsec-evidence"
        self.report.mkdir()
        (self.runner / "rustsec-advisory-db").mkdir()
        binary_dir = root / "bin"
        binary_dir.mkdir()
        cargo = binary_dir / "cargo"
        cargo.write_text(MOCK_CARGO, encoding="utf-8")
        cargo.chmod(0o755)
        self.env = dict(
            os.environ,
            RUNNER_TEMP=str(self.runner),
            GITHUB_WORKSPACE=str(self.repo),
            PATH=f"{binary_dir}:{os.environ['PATH']}",
        )
        self.git("init", "-q")
        for lock in LOCKS:
            path = self.repo / lock
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text("# synthetic lock\n", encoding="utf-8")
        (self.repo / "audit-marker.txt").write_text("baseline\n", encoding="utf-8")
        self.git("add", ".")
        self.git("-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid",
                 "commit", "-qm", "fixture")
        self.env["GITHUB_SHA"] = self.git("rev-parse", "HEAD").stdout.strip()

    def git(self, *args):
        return subprocess.run(
            ["git", "-C", str(self.repo), *args],
            check=True, capture_output=True, text=True, timeout=10,
        )

    def run_audit(self, mode, *, success, calls=("tauri", "core", "slint"),
                  fetch_calls=None, terminal_calls=None):
        result = subprocess.run(
            ["bash", str(SCRIPT)], cwd=self.runner,
            env=dict(self.env, MODE=mode), capture_output=True, text=True,
            timeout=10,
        )
        self.assertEqual(result.returncode == 0, success, result.stdout + result.stderr)
        for log, expected in (("calls", calls),
                              ("fetch-calls", calls if fetch_calls is None else fetch_calls),
                              ("terminal-calls", calls if terminal_calls is None else terminal_calls)):
            self.assertEqual((self.runner / log).read_text().splitlines(), list(expected))
        statuses = (self.report / "status.tsv").read_text().splitlines()
        self.assertEqual(len(statuses), 3)
        return statuses

    def test_all_clean_locks_pass(self):
        self.assertEqual(self.run_audit("clean", success=True),
                         ["tauri\t0", "core\t0", "slint\t0"])

    def test_finding_does_not_skip_other_targets(self):
        self.assertEqual(self.run_audit("vulnerability", success=False),
                         ["tauri\t1", "core\t0", "slint\t0"])

    def test_operational_failure_does_not_skip_remaining_target(self):
        self.assertEqual(self.run_audit("operational", success=False),
                         ["tauri\t0", "core\t2", "slint\t0"])

    def test_invalid_json_cannot_pass_even_with_zero_exit(self):
        self.run_audit("bad_json", success=False)

    def test_finding_with_zero_exit_cannot_pass(self):
        self.run_audit("contradictory_finding", success=False)

    def test_inconsistent_vulnerability_count_cannot_pass(self):
        self.run_audit("contradictory_count", success=False)

    def test_nonempty_vulnerability_list_cannot_pass(self):
        self.run_audit("contradictory_list", success=False)

    def test_warning_with_zero_exit_cannot_pass(self):
        self.run_audit("warning_with_zero_exit", success=False)

    def test_incomplete_json_cannot_pass(self):
        self.run_audit("incomplete_json", success=False)

    def test_later_clean_document_cannot_hide_finding(self):
        self.run_audit("multiple_documents", success=False)

    def test_empty_json_cannot_pass(self):
        self.run_audit("empty_json", success=False)

    def test_staged_change_hidden_by_worktree_reversion_fails(self):
        self.run_audit("hidden_staged_change", success=False)
        self.assertEqual(self.git("diff", "HEAD", "--", "audit-marker.txt").stdout, "")
        self.assertIn("audit-marker.txt", self.git("diff", "--cached", "--name-only").stdout)

    def test_missing_lock_is_not_regenerated(self):
        missing = self.repo / LOCKS[1]
        missing.unlink()
        self.assertEqual(self.run_audit("missing", success=False, calls=("tauri", "slint")),
                         ["tauri\t0", "core\tmissing-lock", "slint\t0"])
        self.assertFalse(missing.exists())

    def test_lock_mutation_fails_hash_guard(self):
        self.run_audit("mutation", success=False)

    def test_earlier_target_cannot_change_later_reference_lock(self):
        self.assertEqual(self.run_audit("early_mutation", success=False, calls=("tauri", "slint")),
                         ["tauri\t0", "core\tinvalid-lock", "slint\t0"])
        self.assertEqual(len((self.report / "locks.sha256").read_text().splitlines()), 3)

    def test_fetch_mutation_is_rejected_before_both_audit_modes(self):
        self.assertEqual(self.run_audit("fetch_mutation", success=False, calls=("tauri", "slint"),
                                        fetch_calls=("tauri", "core", "slint")),
                         ["tauri\t0", "core\tinvalid-lock", "slint\t0"])

    def test_terminal_mutation_is_rejected_before_json_audit(self):
        self.assertEqual(self.run_audit("terminal_mutation", success=False, calls=("tauri", "slint"),
                                        fetch_calls=("tauri", "core", "slint"),
                                        terminal_calls=("tauri", "core", "slint")),
                         ["tauri\t0", "core\tinvalid-lock", "slint\t0"])

    def test_hidden_preexisting_lock_change_is_not_audited(self):
        self.git("update-index", "--assume-unchanged", LOCKS[1])
        (self.repo / LOCKS[1]).write_text("different\n")
        self.assertEqual(self.run_audit("clean", success=False, calls=("tauri", "slint")),
                         ["tauri\t0", "core\tinvalid-lock", "slint\t0"])

    def test_symlink_lock_with_matching_bytes_is_not_audited(self):
        lock = self.repo / LOCKS[1]
        copy = self.runner / "same.lock"
        copy.write_bytes(lock.read_bytes())
        lock.unlink()
        lock.symlink_to(copy)
        self.assertEqual(self.run_audit("clean", success=False, calls=("tauri", "slint")),
                         ["tauri\t0", "core\tinvalid-lock", "slint\t0"])

    def test_later_target_cannot_replace_already_audited_lock_with_symlink(self):
        self.git("update-index", "--assume-unchanged", LOCKS[0])
        self.run_audit("late_symlink", success=False)
        self.assertTrue((self.repo / LOCKS[0]).is_symlink())

    def test_checkout_sha_mismatch_stops_before_cargo(self):
        self.env["GITHUB_SHA"] = "0" * 40
        result = subprocess.run(["bash", str(SCRIPT)], cwd=self.runner,
                                env=dict(self.env, MODE="clean"), capture_output=True,
                                text=True, timeout=10)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("checkout does not match", result.stdout)
        self.assertFalse((self.runner / "fetch-calls").exists())

    def test_fetch_failure_keeps_auditing_and_fails(self):
        self.run_audit("fetch_failed", success=False)
        self.assertIn("core\t2", (self.report / "index-status.tsv").read_text())

    def test_index_open_warning_is_fatal_even_with_clean_json(self):
        self.run_audit("index_missing", success=False)

    def test_yank_lookup_error_is_fatal_even_with_zero_exit(self):
        self.run_audit("yank_missing", success=False)

    def test_inconsistent_output_modes_are_fatal(self):
        self.run_audit("disagreement", success=False)


if __name__ == "__main__":
    unittest.main()
