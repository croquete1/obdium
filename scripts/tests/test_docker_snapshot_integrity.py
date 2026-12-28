"""Run the Windows wrapper against an isolated synthetic Docker/Git fixture."""

import shutil
import subprocess
import sys
import unittest
from pathlib import Path


@unittest.skipUnless(sys.platform == "win32" and shutil.which("pwsh"),
                     "PowerShell Windows fixture required")
class DockerSnapshotIntegrityTests(unittest.TestCase):
    def test_validation_rejects_mutated_source_snapshot_and_build_context(self):
        script = Path(__file__).with_name("test-docker-validation-integrity.ps1")
        result = subprocess.run(
            ["pwsh", "-NoProfile", "-File", str(script)],
            capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=120,
        )
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn("Docker validation snapshot integrity: 5 scenarios passed.", result.stdout)


if __name__ == "__main__":
    unittest.main()
