"""Guard native Windows coverage without adding a YAML runtime dependency."""
import re
import unittest
from pathlib import Path


WORKFLOW = Path(__file__).resolve().parents[2] / ".github/workflows/house-rules.yml"
JOB = """  maintenance-windows:
    name: Local maintenance / Windows
    if: github.event.action != 'edited' || github.event.changes.base.ref != null
    runs-on: windows-latest
    timeout-minutes: 10
    steps:
      - name: Checkout
        uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1
        with:
          persist-credentials: false
      - name: Test local development maintenance
        run: python -B -m unittest discover -s dev-maintenance -p 'test_*.py' -v
"""


def has_windows_maintenance_job(workflow):
    # Deliberately narrow canonical contract: any structural edit requires
    # reviewing the fixture too, rather than silently accepting a skipped job.
    lines = [line.split(" #", 1)[0].rstrip() for line in workflow.splitlines()
             if line.strip() and not line.lstrip().startswith("#")]
    content = "\n".join(lines) + "\n"
    if len(re.findall(r"(?m)^jobs:", content)) != 1:
        return False
    jobs = re.search(r"(?m)^jobs:\n((?: +[^\n]*\n)+)", content)
    if jobs is None or len(re.findall(r"(?m)^  maintenance-windows:", jobs[1])) != 1:
        return False
    job = re.search(r"(?m)^  maintenance-windows:\n((?: {4,}[^\n]*\n)+)", jobs[1])
    return job is not None and job[0] == JOB


class MaintenanceWindowsCITests(unittest.TestCase):
    def test_actual_workflow_runs_native_windows_suite(self):
        self.assertTrue(has_windows_maintenance_job(WORKFLOW.read_text(encoding="utf-8")))

    def test_missing_or_unrelated_job_is_rejected(self):
        for config in ("jobs:\n  other:\n    runs-on: windows-latest\n",
                       "example:\n" + JOB, "jobs:\n" + JOB + JOB):
            with self.subTest(config=config):
                self.assertFalse(has_windows_maintenance_job(config))

    def test_wrong_platform_or_weakened_job_is_rejected(self):
        for job in (JOB.replace("windows-latest", "ubuntu-24.04"),
                    JOB.replace("github.event.changes.base.ref != null", "false"),
                    JOB.replace("    steps:", "    if: false\n    steps:"),
                    JOB.replace("    steps:", "    continue-on-error: true\n    steps:"),
                    JOB.replace("test_*.py", "test_inventory.py"),
                    JOB.replace("persist-credentials: false", "persist-credentials: true")):
            with self.subTest(job=job):
                self.assertFalse(has_windows_maintenance_job("jobs:\n" + job))

    def test_canonical_job_is_accepted(self):
        self.assertTrue(has_windows_maintenance_job("jobs:\n" + JOB))


if __name__ == "__main__":
    unittest.main()
