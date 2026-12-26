"""Exercise the Linux validator's actual post-copy flow with fake Cargo."""

import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest
from unittest.mock import patch


class DockerManifestCoverageTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.bash = shutil.which("bash")
        if cls.bash is None or shutil.which("sha256sum") is None:
            raise unittest.SkipTest("Bash and sha256sum are required for Linux validator fixtures")
        script = Path(__file__).resolve().parents[1] / "docker" / "validate-linux.sh"
        source = script.read_text(encoding="utf-8")
        cls.flow = "set -euo pipefail\nmode=\"$1\"\n" + source[source.index("manifests=("):]

    def run_fixture(self, manifests, mode="validate", missing_lock=None, mutate=False,
                    maintenance=None, native_support=False, lock_packages=None):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            for manifest in manifests:
                path = root / manifest
                path.parent.mkdir(parents=True, exist_ok=True)
                content = "fixture\n"
                if native_support and manifest == "experiments/slint-preview/Cargo.toml":
                    content = "[features]\ntest-support = []\n"
                path.write_text(content, encoding="utf-8")
                if manifest != missing_lock:
                    lock = "locked\n"
                    if lock_packages and manifest in lock_packages:
                        lock = "version = 4\n" + "".join(
                            f'[[package]]\nname = "{name}"\nversion = "1.0.0"\n'
                            for name in lock_packages[manifest]
                        )
                    path.with_suffix(".lock").write_text(lock, encoding="utf-8")
            for helper in ("scripts/tests/test-core-manifest.sh", "scripts/check-core-manifest.sh",
                           "scripts/tests/test-native-deps.sh", "scripts/check-native-deps.sh"):
                path = root / helper
                path.parent.mkdir(parents=True, exist_ok=True)
                if lock_packages and helper == "scripts/check-native-deps.sh":
                    # Use the repository parser, including its TOML and family checks.
                    checker = Path(__file__).resolve().parents[2] / helper
                    content = checker.read_text(encoding="utf-8")
                else:
                    content = "exit 0\n"
                path.write_text(content, encoding="utf-8", newline="\n")
            if maintenance is not None:
                suite = root / "dev-maintenance"
                suite.mkdir()
                if maintenance != "partial":
                    assertion = "True" if maintenance == "pass" else "False"
                    (suite / "test_maintenance.py").write_text(
                        "import unittest\n"
                        "class MaintenanceFixture(unittest.TestCase):\n"
                        "    def test_maintenance_fixture(self):\n"
                        f"        self.assertTrue({assertion})\n",
                        encoding="utf-8",
                    )
            bin_dir = root / "bin"
            bin_dir.mkdir()
            cargo = bin_dir / "cargo"
            cargo.write_text('''#!/usr/bin/env bash
set -eu
printf '%s\\n' "$*" >> "$CALL_LOG"
if [[ "$1" == test && "$2" == --manifest-path && "$3" == backend/core/Cargo.toml && "$MUTATE" == 1 ]]; then
    printf 'changed\\n' >> backend/core/Cargo.lock
fi
if [[ "$1" == tree ]]; then
    echo 'obdium-core-probe v0.1.0'
    if [[ "$3" == experiments/slint-preview/Cargo.toml ]]; then echo 'slint v1.19.1'; fi
fi
if [[ "$1" == metadata ]]; then printf '{}\\n'; fi
''', encoding="utf-8", newline="\n")
            cargo.chmod(0o755)
            xvfb = bin_dir / "xvfb-run"
            xvfb.write_text("#!/usr/bin/env bash\nexit 0\n", encoding="utf-8", newline="\n")
            xvfb.chmod(0o755)
            # Keep every mktemp call inside this fixture, including failed runs.
            scratch = root / "shell-tmp"
            scratch.mkdir()
            log = root / "calls"
            env = dict(os.environ, PATH=str(bin_dir) + os.pathsep + os.environ["PATH"],
                       TMPDIR=str(scratch), CALL_LOG=str(log), MUTATE="1" if mutate else "0")
            result = subprocess.run([self.bash, "-c", self.flow, "fixture", mode], cwd=root,
                                    env=env, capture_output=True, text=True, timeout=15)
            return result, log.read_text(encoding="utf-8") if log.exists() else ""

    def test_maintenance_suite_is_run_when_present(self):
        result, _ = self.run_fixture(["backend/Cargo.toml"], maintenance="pass")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("Running local development maintenance tests", result.stdout)
        self.assertIn("test_maintenance_fixture", result.stderr)

    def test_maintenance_failure_blocks_validation(self):
        result, _ = self.run_fixture(["backend/Cargo.toml"], maintenance="fail")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("test_maintenance_fixture", result.stderr)
        self.assertNotIn("Linux validation completed", result.stdout)

    def test_partial_maintenance_suite_fails_closed(self):
        result, _ = self.run_fixture(["backend/Cargo.toml"], maintenance="partial")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("missing test_maintenance.py", result.stderr)

    def test_old_checkouts_skip_absent_maintenance_suite(self):
        result, _ = self.run_fixture(["backend/Cargo.toml"])
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("SKIP: local development maintenance is absent", result.stdout)

    def test_fetch_does_not_run_maintenance_suite(self):
        result, _ = self.run_fixture(["backend/Cargo.toml"], "fetch", maintenance="fail")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertNotIn("test_maintenance_fixture", result.stderr)

    def test_fetch_covers_extracted_core(self):
        result, calls = self.run_fixture(["backend/Cargo.toml", "backend/core/Cargo.toml"], "fetch")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("fetch --manifest-path backend/core/Cargo.toml --locked", calls)

    def test_native_tests_use_test_support_but_release_excludes_it(self):
        manifest = "experiments/slint-preview/Cargo.toml"
        result, calls = self.run_fixture(["backend/Cargo.toml", manifest], native_support=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn(f"test --manifest-path {manifest} --locked --features test-support", calls.splitlines())
        self.assertIn(f"build --manifest-path {manifest} --release --locked", calls.splitlines())
        self.assertIn("test --manifest-path backend/Cargo.toml --locked", calls.splitlines())

    def test_legacy_native_manifest_without_feature_remains_supported(self):
        manifest = "experiments/slint-preview/Cargo.toml"
        result, calls = self.run_fixture(["backend/Cargo.toml", manifest])
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn(f"test --manifest-path {manifest} --locked", calls.splitlines())
        self.assertNotIn("--features test-support", calls)

    @patch.dict(os.environ, TMPDIR="bin/cargo")
    def test_manifest_checks_isolate_shell_temporary_files(self):
        # The inherited path names a file, even when the tests run as root.
        result, calls = self.run_fixture(["backend/Cargo.toml", "experiments/core-probe/Cargo.toml"])
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("tree --manifest-path experiments/core-probe/Cargo.toml", calls)
        self.assertIn("Linux validation completed", result.stdout)

    def test_validate_covers_both_core_layouts(self):
        for core in ("backend/core/Cargo.toml", "experiments/core-probe/Cargo.toml"):
            with self.subTest(core=core):
                result, calls = self.run_fixture(["backend/Cargo.toml", core])
                self.assertEqual(result.returncode, 0, result.stderr)
                for command in ("metadata", "fmt", "clippy", "test", "build", "tree"):
                    self.assertIn(f"{command} --manifest-path {core}", calls)

    def test_dependency_boundary_checks_each_package_lockfile(self):
        for manifest, allowed, forbidden in (
            ("backend/core/Cargo.toml", ["obdium-core-probe"], "i-slint-core"),
            ("experiments/core-probe/Cargo.toml", ["obdium-core-probe"], "slint"),
            ("experiments/slint-preview/Cargo.toml", ["obdium-core-probe", "slint"], "wry"),
        ):
            with self.subTest(manifest=manifest):
                def validate(packages):
                    result, _ = self.run_fixture(
                        ["backend/Cargo.toml", manifest], lock_packages={manifest: packages}
                    )
                    return result

                clean = validate(allowed)
                self.assertEqual(clean.returncode, 0, clean.stderr)
                rejected = validate([*allowed, forbidden])
                self.assertEqual(rejected.returncode, 1, rejected.stderr)
                self.assertIn("Forbidden GUI or legacy WebView package in Cargo.lock", rejected.stderr)
                self.assertNotIn("Linux validation completed", rejected.stdout)

    def test_extracted_core_requires_lock_before_cargo(self):
        result, calls = self.run_fixture(["backend/Cargo.toml", "backend/core/Cargo.toml"],
                                         missing_lock="backend/core/Cargo.toml")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("backend/core/Cargo.lock", result.stderr)
        self.assertEqual(calls, "")

    def test_extracted_core_lock_mutation_fails_validation(self):
        result, _ = self.run_fixture(["backend/Cargo.toml", "backend/core/Cargo.toml"], mutate=True)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Cargo manifest or lockfile changed", result.stderr)


if __name__ == "__main__":
    unittest.main()
